//! A fake title for companion tests. It answers the profiled Xbox 1.0.2.1
//! wrappers by RVA with cells laid out as the disassembly shows, and moves a
//! puppeted ped toward its task target at a speed set by the task's move
//! speed. It models nothing else about the game.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use palmhook::NativeError;
use palmhook::scarlett::{
    ARG_CELLS, MutationPolicy, RESULT_CELLS, ScarlettBackend, WrapperInvoker, XBOX_1_0_2_1,
};
use palmhook_companion::runtime::{Mode, Report, Runtime};
use palmhook_story_coop::Protagonist;

#[derive(Default)]
pub struct World {
    pub local: Option<Protagonist>,
    pub positions: HashMap<[u64; 2], [f32; 3]>,
    pub velocities: HashMap<[u64; 2], [f32; 3]>,
    /// Puppet move orders: target and move speed (1 walk, 2 run, 3 sprint).
    pub orders: HashMap<[u64; 2], ([f32; 3], f32)>,
    pub tasks: Vec<([u64; 2], [f32; 3])>,
    pub snaps: Vec<([u64; 2], [f32; 3])>,
    pub held: Vec<[u64; 2]>,
    pub released: Vec<[u64; 2]>,
    pub faded_out: bool,
    pub camera_yaw: f32,
}

impl World {
    /// Move ordered peds toward their targets for `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        for (ped, (target, speed)) in self.orders.clone() {
            let metres_per_second = match speed as i32 {
                0 | 1 => 1.6,
                2 => 5.0,
                _ => 7.0,
            };
            let position = self.positions.entry(ped).or_default();
            let delta = [
                target[0] - position[0],
                target[1] - position[1],
                target[2] - position[2],
            ];
            let distance = (delta[0].powi(2) + delta[1].powi(2) + delta[2].powi(2)).sqrt();
            let step = (metres_per_second * dt).min(distance);
            if distance > 1e-4 {
                for i in 0..3 {
                    position[i] += delta[i] / distance * step;
                }
            }
        }
    }
}

pub fn ped(who: Protagonist) -> [u64; 2] {
    [0x7FF0_0000_1000 + who as u64, 2]
}

pub fn character(who: Protagonist) -> [u64; 2] {
    [0x7FF0_0000_2000 + who as u64, 3]
}

fn sign_extended(hash: u32) -> u64 {
    i64::from(hash as i32) as u64
}

#[derive(Clone)]
pub struct FakeTitle(pub Arc<Mutex<World>>);

impl WrapperInvoker for FakeTitle {
    fn call(
        &mut self,
        rva: u32,
        args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError> {
        let mut world = self.0.lock().unwrap();
        let handle = [args[0], args[1]];
        let vector = |r: &mut [u64; RESULT_CELLS], v: [f32; 3]| {
            r[0] = u64::from(v[0].to_bits()) | (u64::from(v[1].to_bits()) << 32);
            r[1] = u64::from(v[2].to_bits());
        };
        let read_vector = |at: usize| {
            [
                f32::from_bits(args[at] as u32),
                f32::from_bits((args[at] >> 32) as u32),
                f32::from_bits(args[at + 1] as u32),
            ]
        };
        let local = world.local.unwrap();
        match rva {
            0x04501320 => results[0] = 0,
            0x04500A90 => results[0] = sign_extended(local.character_name_hash()),
            0x04504480 => [results[0], results[1]] = ped(local),
            0x04BD3B00 => {
                let who = Protagonist::ALL
                    .into_iter()
                    .find(|w| sign_extended(w.character_name_hash()) == args[0])
                    .expect("known name hash");
                [results[0], results[1]] = character(who);
            }
            0x04BCE040 => {
                let who = Protagonist::ALL
                    .into_iter()
                    .find(|&w| character(w) == handle)
                    .unwrap();
                [results[0], results[1]] = ped(who);
            }
            0x03C07510 => results[0] = u64::from(world.positions.contains_key(&handle)),
            0x03C09D00 => vector(results, world.positions[&handle]),
            0x03C09ED0 => results[0] = u64::from(90.0_f32.to_bits()),
            0x03C0AAB0 => vector(
                results,
                world.velocities.get(&handle).copied().unwrap_or_default(),
            ),
            0x044C1430 => results[0] = u64::from(handle == ped(local)), // running
            0x044C14B0 | 0x044C09C0 | 0x04BD0EA0 | 0x04BCFF40 | 0x04BD1410 | 0x04BF5E90
            | 0x04BD0030 => results[0] = 0,
            0x03CD4910 => results[0] = u64::from(world.faded_out),
            0x03CD1FC0 => {
                assert_eq!(args[0], 2, "rotation order");
                vector(results, [0.0, 0.0, world.camera_yaw]);
            }
            0x0445FE00 | 0x03CCE040 | 0x03CD3D20 => results[0] = 0,
            0x04BD5CB0 | 0x04BD95E0 => {
                if args[2] == 1 {
                    world.held.push(handle);
                }
            }
            0x044C5BE0 => {
                let target = read_vector(2);
                let speed = f32::from_bits(args[4] as u32);
                world.tasks.push((handle, target));
                world.orders.insert(handle, (target, speed));
            }
            0x03C136D0 => {
                let position = read_vector(2);
                world.positions.insert(handle, position);
                world.orders.remove(&handle);
                world.snaps.push((handle, position));
            }
            0x044BD630 => {
                world.orders.remove(&handle);
            }
            0x044C7850 => world.released.push(handle),
            0x044C3900 | 0x03C13B80 | 0x044C6EF0 => {}
            other => panic!("unexpected wrapper {other:#x}"),
        }
        Ok(())
    }
}

pub fn machine(local: Protagonist, mode: Mode) -> (Runtime<FakeTitle>, Arc<Mutex<World>>) {
    let world = Arc::new(Mutex::new(World {
        local: Some(local),
        ..World::default()
    }));
    {
        let mut w = world.lock().unwrap();
        w.positions.insert(ped(Protagonist::Jason), [0.0, 0.0, 0.0]);
        w.positions.insert(ped(Protagonist::Lucia), [2.0, 2.0, 0.0]);
    }
    let verified = XBOX_1_0_2_1.iter().map(|spec| spec.native).collect();
    let backend = ScarlettBackend::new(
        FakeTitle(Arc::clone(&world)),
        verified,
        MutationPolicy::Allow,
    );
    let runtime = Runtime::new(
        backend,
        mode,
        Report::default(),
        Arc::new(Mutex::new(String::new())),
    );
    (runtime, world)
}

/// A TCP proxy that adds a fixed one-way delay in each direction.
pub fn delay_proxy(target: SocketAddr, delay: Duration) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for client in listener.incoming() {
            let Ok(client) = client else { break };
            let Ok(server) = TcpStream::connect(target) else {
                continue;
            };
            let _ = client.set_nodelay(true);
            let _ = server.set_nodelay(true);
            let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            thread::spawn(move || pipe(client, server, delay));
            thread::spawn(move || pipe(s2, c2, delay));
        }
    });
    address
}

fn pipe(mut from: TcpStream, to: TcpStream, delay: Duration) {
    let (send, receive) = mpsc::channel::<(Instant, Vec<u8>)>();
    let mut out = to.try_clone().unwrap();
    let writer = thread::spawn(move || {
        for (due, chunk) in receive {
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                thread::sleep(wait);
            }
            if out.write_all(&chunk).is_err() {
                break;
            }
        }
        let _ = out.shutdown(Shutdown::Both);
    });
    let mut buffer = [0_u8; 4096];
    while let Ok(n) = from.read(&mut buffer) {
        if n == 0
            || send
                .send((Instant::now() + delay, buffer[..n].to_vec()))
                .is_err()
        {
            break;
        }
    }
    drop(send);
    let _ = writer.join();
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}
