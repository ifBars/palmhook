//! Puppet tracking under added network latency (CONTROL-SYNC M6, synthetic).
//!
//! Two companion runtimes over fake titles join an encrypted story server,
//! each through a proxy that adds a fixed one-way delay. Jason runs a 24 m
//! square at 5 m/s on his machine; Lucia's machine drives its Jason puppet,
//! which the fake title moves at the task's gait speed. Every tick records the
//! distance between the puppet and Jason's true position. The fake title's
//! movement model is ours, so these numbers describe the planner and network
//! path, not the game. Run with
//! `cargo test --release --test impairment -- --ignored --nocapture`; set
//! `VI_IMPAIRMENT_RECEIPT` to write a JSON receipt.

mod common;

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{delay_proxy, machine, ped};
use palmhook_companion::net::CoopSettings;
use palmhook_companion::runtime::Mode;
use palmhook_multiplayer::endpoint::Endpoint;
use palmhook_multiplayer::secure::JoinCode;
use palmhook_multiplayer::transport::{ServerConfig, serve};
use palmhook_story_coop::Protagonist;
use palmhook_story_coop::game::PuppetConfig;

const TICK: Duration = Duration::from_millis(33);
const RUN: Duration = Duration::from_secs(10);
const WARMUP: Duration = Duration::from_secs(2);
const SPEED: f32 = 5.0;
const SIDE: f32 = 24.0;

fn path(t: f32) -> ([f32; 3], [f32; 3]) {
    let s = (t * SPEED) % (4.0 * SIDE);
    let (leg, along) = ((s / SIDE) as u32, s % SIDE);
    match leg {
        0 => ([along, 0.0, 0.0], [SPEED, 0.0, 0.0]),
        1 => ([SIDE, along, 0.0], [0.0, SPEED, 0.0]),
        2 => ([SIDE - along, SIDE, 0.0], [-SPEED, 0.0, 0.0]),
        _ => ([0.0, SIDE - along, 0.0], [0.0, -SPEED, 0.0]),
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    sorted[((sorted.len() - 1) as f32 * p).round() as usize]
}

fn run(delay_ms: u64, compensate: bool) -> serde_json::Value {
    let code = JoinCode::generate().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = listener.local_addr().unwrap();
    let world = Arc::new(Mutex::new(palmhook_story_coop::demo_world()));
    thread::spawn(move || serve(listener, world, ServerConfig::network(code)));
    let delay = Duration::from_millis(delay_ms);
    let mode = |address| Mode::Coop {
        settings: CoopSettings {
            endpoint: Some(Endpoint::Direct { address, code }),
            room: "story".into(),
            host: None,
        },
        link: None,
    };
    let (mut jason, jason_world) = machine(Protagonist::Jason, mode(delay_proxy(server, delay)));
    let (mut lucia, lucia_world) = machine(Protagonist::Lucia, mode(delay_proxy(server, delay)));
    // Baseline: the first planner (no latency compensation, no catch-up gait).
    lucia.set_puppet_config(if compensate {
        PuppetConfig::default()
    } else {
        PuppetConfig {
            compensate_latency: false,
            catch_up_distance: f32::INFINITY,
            ..PuppetConfig::default()
        }
    });

    let started = Instant::now();
    let mut errors = Vec::new();
    let mut timer = 100_000_u32;
    let mut next = started;
    while started.elapsed() < RUN {
        let t = started.elapsed().as_secs_f32();
        let (position, velocity) = path(t);
        {
            let mut w = jason_world.lock().unwrap();
            w.positions.insert(ped(Protagonist::Jason), position);
            w.velocities.insert(ped(Protagonist::Jason), velocity);
        }
        jason.tick(timer, 1);
        lucia.tick(timer, 2);
        lucia_world.lock().unwrap().advance(TICK.as_secs_f32());
        if started.elapsed() > WARMUP {
            let puppet = lucia_world.lock().unwrap().positions[&ped(Protagonist::Jason)];
            let error =
                ((puppet[0] - position[0]).powi(2) + (puppet[1] - position[1]).powi(2)).sqrt();
            errors.push(error);
        }
        timer = timer.wrapping_add(33);
        next += TICK;
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
    }
    errors.sort_by(f32::total_cmp);
    let w = lucia_world.lock().unwrap();
    let snaps = w
        .snaps
        .iter()
        .filter(|(h, _)| *h == ped(Protagonist::Jason))
        .count();
    let tasks = w
        .tasks
        .iter()
        .filter(|(h, _)| *h == ped(Protagonist::Jason))
        .count();
    let link = lucia.report.link.clone().unwrap_or_default();
    let result = serde_json::json!({
        "added_one_way_delay_ms": delay_ms,
        "planner": if compensate { "compensated with catch-up" } else { "baseline" },
        "samples": errors.len(),
        "error_m": {
            "median": percentile(&errors, 0.5),
            "p95": percentile(&errors, 0.95),
            "max": errors.last(),
        },
        "puppet_snaps": snaps,
        "puppet_tasks": tasks,
        "guest_rtt_ms": link.rtt_ms,
        "guest_states_sent": link.states_sent,
        "jason_errors": jason.report.errors,
        "lucia_errors": lucia.report.errors,
    });
    println!("{result}");
    result
}

#[test]
#[ignore = "real-time measurement, about 70 seconds"]
fn puppet_tracking_error_under_added_latency() {
    let results: Vec<_> = [false, true]
        .into_iter()
        .flat_map(|compensate| [0, 100, 250].map(|delay| run(delay, compensate)))
        .collect();
    if let Some(path) = std::env::var_os("VI_IMPAIRMENT_RECEIPT") {
        let receipt = serde_json::json!({
            "kind": "synthetic puppet tracking (fake titles, loopback, fixed-delay proxies)",
            "model": {
                "owner_path": "24 m square at 5 m/s, sampled every 33 ms",
                "puppet_motion": "fake title moves 1.6/5/7 m/s for task speed 1/2/3 toward the task target",
                "delay": "same fixed one-way delay added to each player's link to the server",
                "transport": "Noise NNpsk0 direct sessions, pipelined at 33 ms",
                "warmup_s": WARMUP.as_secs(),
                "run_s": RUN.as_secs(),
            },
            "limits": "Does not model the game's locomotion, collision, task latency or frame pacing.",
            "results": results,
        });
        std::fs::write(path, serde_json::to_string_pretty(&receipt).unwrap()).unwrap();
    }
    for result in &results {
        assert!(
            result["jason_errors"].as_object().unwrap().is_empty(),
            "{result}"
        );
        assert!(
            result["lucia_errors"].as_object().unwrap().is_empty(),
            "{result}"
        );
    }
    let median = |i: usize| results[i]["error_m"]["median"].as_f64().unwrap();
    assert!(median(0) < 3.0, "baseline tracking {}", results[0]);
    assert!(
        median(5) < median(2),
        "compensation and catch-up help at 250 ms"
    );
    // Latency must not throttle the state stream (pipelining).
    let sent = |i: usize| results[i]["guest_states_sent"].as_f64().unwrap();
    for (fast, slow) in [(0, 2), (3, 5)] {
        assert!(
            sent(slow) > 0.8 * sent(fast),
            "state rate fell under latency: {} vs {}",
            results[slow],
            results[fast]
        );
    }
}
