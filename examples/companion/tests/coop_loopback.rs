//! Two companion runtimes over fake titles share a real story server: on
//! loopback, and through a relay with one companion hosting. This exercises
//! marshaling, the runtime and the network path. It says nothing about how
//! the real title behaves.

mod common;

use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use common::{World, machine, ped};
use palmhook_companion::net::{CoopSettings, HostSettings};
use palmhook_companion::runtime::Mode;
use palmhook_multiplayer::endpoint::Endpoint;
use palmhook_multiplayer::relay::{RelayConfig, run_relay};
use palmhook_multiplayer::secure::JoinCode;
use palmhook_story_coop::Protagonist;

fn coop(endpoint: Option<Endpoint>, host: Option<HostSettings>) -> Mode {
    Mode::Coop {
        settings: CoopSettings {
            endpoint,
            room: "story".into(),
            host,
        },
        link: None,
    }
}

fn story_server() -> Endpoint {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        palmhook_multiplayer::transport::serve_local(listener, palmhook_story_coop::demo_world())
    });
    Endpoint::Loopback(address)
}

/// Tick both machines with Jason running east until Lucia's machine has
/// snapped and tasked its Jason puppet a few times.
fn run_until_puppeted(
    jason: &mut palmhook_companion::runtime::Runtime<common::FakeTitle>,
    jason_world: &std::sync::Mutex<World>,
    lucia: &mut palmhook_companion::runtime::Runtime<common::FakeTitle>,
    lucia_world: &std::sync::Mutex<World>,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut timer = 10_000_u32;
    loop {
        jason_world
            .lock()
            .unwrap()
            .positions
            .get_mut(&ped(Protagonist::Jason))
            .unwrap()[0] += 0.5;
        jason.tick(timer, 1);
        lucia.tick(timer, 2);
        timer += 33;
        let w = lucia_world.lock().unwrap();
        let snapped = w.snaps.iter().any(|(h, _)| *h == ped(Protagonist::Jason));
        let moved = w
            .tasks
            .iter()
            .filter(|(h, _)| *h == ped(Protagonist::Jason))
            .count();
        if snapped && moved >= 3 {
            return;
        }
        drop(w);
        assert!(
            Instant::now() < deadline,
            "no puppet movement: {:?}",
            lucia.report
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn each_machine_streams_its_protagonist_and_puppets_the_other() {
    let server = story_server();
    let (mut jason_pc, jason_world) = machine(Protagonist::Jason, coop(Some(server), None));
    let (mut lucia_pc, lucia_world) = machine(Protagonist::Lucia, coop(Some(server), None));
    jason_world
        .lock()
        .unwrap()
        .positions
        .insert(ped(Protagonist::Jason), [20.0, 0.0, 0.0]);
    run_until_puppeted(&mut jason_pc, &jason_world, &mut lucia_pc, &lucia_world);

    assert!(
        jason_pc.report.errors.is_empty(),
        "{:?}",
        jason_pc.report.errors
    );
    assert!(
        lucia_pc.report.errors.is_empty(),
        "{:?}",
        lucia_pc.report.errors
    );
    assert_eq!(lucia_pc.report.local, Some(Protagonist::Lucia));
    let lucia = lucia_world.lock().unwrap();
    let jason_now = jason_world.lock().unwrap().positions[&ped(Protagonist::Jason)];
    assert!(
        lucia.held.contains(&ped(Protagonist::Jason)),
        "puppet held from story AI"
    );
    let (_, snap) = lucia
        .snaps
        .iter()
        .find(|(h, _)| *h == ped(Protagonist::Jason))
        .unwrap();
    assert!(
        snap[0] > 8.0,
        "snapped to the far owner position, got {snap:?}"
    );
    let (_, last) = lucia
        .tasks
        .iter()
        .rev()
        .find(|(h, _)| *h == ped(Protagonist::Jason))
        .unwrap();
    assert!(
        last[0] > 20.0 && last[0] <= jason_now[0] + 5.0,
        "task {last:?} vs owner {jason_now:?}"
    );
    assert!(
        lucia
            .tasks
            .iter()
            .all(|(h, _)| *h != ped(Protagonist::Lucia))
    );
}

#[test]
fn a_hosting_companion_and_a_guest_meet_through_a_relay() {
    let relay_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let relay = relay_listener.local_addr().unwrap();
    thread::spawn(move || run_relay(relay_listener, RelayConfig::default()));
    let code = JoinCode::generate().unwrap();
    let host = HostSettings {
        code: Some(code),
        listen: None,
        relay: Some(relay),
    };
    let (mut jason_pc, jason_world) = machine(Protagonist::Jason, coop(None, Some(host)));
    jason_world
        .lock()
        .unwrap()
        .positions
        .insert(ped(Protagonist::Jason), [20.0, 0.0, 0.0]);
    // The host registers with the relay on its first tick.
    jason_pc.tick(1, 1);
    thread::sleep(Duration::from_millis(300));
    let guest = Endpoint::Relay { relay, code };
    let (mut lucia_pc, lucia_world) = machine(Protagonist::Lucia, coop(Some(guest), None));
    run_until_puppeted(&mut jason_pc, &jason_world, &mut lucia_pc, &lucia_world);

    // And the host's machine drives its Lucia puppet from the guest's stream.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !jason_world
        .lock()
        .unwrap()
        .held
        .contains(&ped(Protagonist::Lucia))
    {
        jason_pc.tick(50_000 + lucia_pc.report.ticks as u32 * 33, 1);
        lucia_pc.tick(50_000 + lucia_pc.report.ticks as u32 * 33, 2);
        assert!(Instant::now() < deadline, "host never puppeted Lucia");
        thread::sleep(Duration::from_millis(20));
    }
    let host_link = jason_pc.report.link.clone().unwrap();
    let guest_link = lucia_pc.report.link.clone().unwrap();
    assert!(
        host_link.endpoints.iter().any(|e| e.starts_with("relay ")),
        "{host_link:?}"
    );
    assert!(
        guest_link.endpoints.iter().any(|e| e.contains("relay")),
        "{guest_link:?}"
    );
    assert_eq!(guest_link.connects, 1);
    assert!(jason_pc.report.errors.is_empty() && lucia_pc.report.errors.is_empty());
}

#[test]
fn a_fade_releases_the_puppet_and_resets_handles() {
    let (mut runtime, world) = machine(Protagonist::Jason, coop(Some(story_server()), None));
    runtime.tick(1000, 1);
    assert_eq!(runtime.report.local, Some(Protagonist::Jason));
    assert_eq!(runtime.report.partner_present_ticks, 1);
    world.lock().unwrap().faded_out = true;
    runtime.tick(1033, 1);
    assert!(runtime.report.suspension.faded_out);
    let ticks_with_partner = runtime.report.partner_present_ticks;
    runtime.tick(1066, 1);
    assert_eq!(
        runtime.report.partner_present_ticks, ticks_with_partner,
        "no sampling while faded"
    );
    world.lock().unwrap().faded_out = false;
    runtime.tick(1100, 1);
    assert_eq!(runtime.report.partner_present_ticks, ticks_with_partner + 1);
    assert!(
        runtime.report.errors.is_empty(),
        "{:?}",
        runtime.report.errors
    );
}
