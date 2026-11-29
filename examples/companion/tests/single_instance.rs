//! Single-instance co-op testing over a fake title: a controller drives the
//! partner (bench), and a recorded stream drives the partner (replay). The
//! fake title's camera, movement and handles are ours; these tests check the
//! companion's wiring, not the game.

mod common;

use std::sync::{Arc, Mutex};

use common::{machine, ped};
use palmhook_companion::pad::PadReader;
use palmhook_companion::runtime::Mode;
use palmhook_companion::trace::{Recorder, Replay, load};
use palmhook_story_coop::Protagonist;
use palmhook_story_coop::game::{Bench, BenchConfig, PadInput};

#[derive(Clone, Default)]
struct ScriptedPad(Arc<Mutex<Option<PadInput>>>);

impl PadReader for ScriptedPad {
    fn read(&mut self) -> Option<PadInput> {
        *self.0.lock().unwrap()
    }
}

fn set(pad: &ScriptedPad, input: Option<PadInput>) {
    *pad.0.lock().unwrap() = input;
}

#[test]
fn the_controller_drives_lucia_relative_to_the_camera_and_can_hand_her_back() {
    let pad = ScriptedPad::default();
    let mode = Mode::Bench {
        pad: Box::new(pad.clone()),
        bench: Bench::new(BenchConfig::default()),
    };
    // The player is Jason; Lucia starts at (2, 2).
    let (mut runtime, world) = machine(Protagonist::Jason, mode);
    world.lock().unwrap().camera_yaw = 90.0; // the camera faces -X
    let lucia = ped(Protagonist::Lucia);
    let start = world.lock().unwrap().positions[&lucia];

    set(
        &pad,
        Some(PadInput {
            move_y: 1.0,
            ..PadInput::default()
        }),
    );
    let mut timer = 1000;
    for _ in 0..60 {
        runtime.tick(timer, 1);
        world.lock().unwrap().advance(0.1);
        timer += 100; // 10 FPS
    }
    let moved = world.lock().unwrap().positions[&lucia];
    assert!(
        moved[0] < start[0] - 10.0,
        "stick up runs toward -X: {start:?} -> {moved:?}"
    );
    assert!((moved[1] - start[1]).abs() < 1.0, "{moved:?}");
    assert!(
        world.lock().unwrap().held.contains(&lucia),
        "held from story AI"
    );
    assert!(
        world.lock().unwrap().snaps.is_empty(),
        "the leash keeps the puppet from snapping"
    );
    assert_eq!(runtime.report.camera_yaw, Some(90.0));
    assert_eq!(runtime.report.pad_connected, Some(true));
    // Jason is never driven.
    assert!(
        world
            .lock()
            .unwrap()
            .tasks
            .iter()
            .all(|(h, _)| *h != ped(Protagonist::Jason))
    );

    // Let go of the stick: she stops near where she is.
    set(&pad, Some(PadInput::default()));
    for _ in 0..10 {
        runtime.tick(timer, 1);
        world.lock().unwrap().advance(0.1);
        timer += 100;
    }
    let stopped = world.lock().unwrap().positions[&lucia];
    runtime.tick(timer, 1);
    world.lock().unwrap().advance(0.1);
    let still = world.lock().unwrap().positions[&lucia];
    assert!(
        (still[0] - stopped[0]).abs() < 0.05,
        "{stopped:?} -> {still:?}"
    );

    // The View button hands her back to her story schedule.
    set(
        &pad,
        Some(PadInput {
            toggle: true,
            ..PadInput::default()
        }),
    );
    runtime.tick(timer + 100, 1);
    assert!(world.lock().unwrap().released.contains(&lucia));
    assert_eq!(runtime.report.bench_active, Some(false));
    // A disconnected controller is reported, not an error.
    set(&pad, None);
    runtime.tick(timer + 200, 1);
    assert_eq!(runtime.report.pad_connected, Some(false));
    assert!(
        runtime.report.errors.is_empty(),
        "{:?}",
        runtime.report.errors
    );
}

#[test]
fn a_recorded_run_replays_as_the_partner() {
    let path = std::env::temp_dir().join(format!("vi-bench-trace-{}.jsonl", std::process::id()));
    // Run 1: Jason walks a line while the companion records him.
    {
        let (mut runtime, world) = machine(Protagonist::Jason, Mode::Observe);
        runtime.set_recorder(Recorder::create(&path).unwrap());
        for n in 0..50 {
            world
                .lock()
                .unwrap()
                .positions
                .insert(ped(Protagonist::Jason), [n as f32 * 0.5, 10.0, 0.0]);
            runtime.tick(5000 + n * 100, 1);
        }
        assert_eq!(runtime.report.recorded, 50);
    }
    let trace = loop {
        if let Ok(trace) = load(&path)
            && trace.len() == 50
        {
            break trace;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let _ = std::fs::remove_file(&path);

    // Run 2: Lucia's player loads the same scene; the recording drives the
    // partner (Jason here) with 150 ms of simulated latency.
    let (mut runtime, world) = machine(
        Protagonist::Lucia,
        Mode::Replay(Replay::new(trace, 150, false)),
    );
    let jason = ped(Protagonist::Jason);
    for n in 0..80 {
        runtime.tick(90_000 + n * 100, 1);
        world.lock().unwrap().advance(0.1);
    }
    let end = world.lock().unwrap().positions[&jason];
    assert!(
        (end[0] - 24.5).abs() < 2.0 && (end[1] - 10.0).abs() < 1.0,
        "puppet retraced the run: {end:?}"
    );
    assert_eq!(runtime.report.replay_progress, Some((50, 50, 0)));
    assert!(
        runtime.report.errors.is_empty(),
        "{:?}",
        runtime.report.errors
    );
}
