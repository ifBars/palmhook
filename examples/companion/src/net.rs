//! The companion's network side. A worker thread owns the multiplayer
//! session (and, on the host, the room server); the game thread only swaps
//! small values in shared slots and never waits on I/O.

use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use palmhook_multiplayer::World;
use palmhook_multiplayer::endpoint::Endpoint;
use palmhook_multiplayer::protocol::{ActorState, Role, Snapshot};
use palmhook_multiplayer::relay::host_via_relay;
use palmhook_multiplayer::secure::JoinCode;
use palmhook_multiplayer::session::{Session, SessionConfig};
use palmhook_multiplayer::transport::{ServerConfig, serve};

const PUMP: Duration = Duration::from_millis(5);
const RETRY: Duration = Duration::from_secs(2);

/// How this machine takes part in a session.
#[derive(Clone, Debug)]
pub struct CoopSettings {
    /// Where to join. A host joins its own in-process server.
    pub endpoint: Option<Endpoint>,
    pub room: String,
    pub host: Option<HostSettings>,
}

#[derive(Clone, Debug)]
pub struct HostSettings {
    pub code: Option<JoinCode>,
    /// Accept players directly on this address (port forwarded, LAN, VPN).
    pub listen: Option<SocketAddr>,
    /// Also host through this relay.
    pub relay: Option<SocketAddr>,
}

#[derive(Default)]
struct Slots {
    outgoing: Option<ActorState>,
    incoming: Option<Snapshot>,
    observations: Vec<serde_json::Value>,
    status: String,
    rtt_ms: f64,
    states_sent: u64,
    connects: u64,
}

/// Status the receipt records.
#[derive(Clone, Debug, Default)]
pub struct LinkStatus {
    pub status: String,
    pub endpoint: String,
    pub rtt_ms: f64,
    pub states_sent: u64,
    pub connects: u64,
    /// Addresses the companion itself listens on or dials, for the
    /// title-offline evidence.
    pub endpoints: Vec<String>,
}

pub struct Link {
    slots: Arc<Mutex<Slots>>,
    stop: Arc<AtomicBool>,
    endpoints: Vec<String>,
    endpoint: String,
}

fn describe(endpoint: &Endpoint) -> String {
    format!("{endpoint:?}")
}

impl Link {
    /// Start hosting (if configured) and the session worker for `role`.
    pub fn start(
        settings: CoopSettings,
        role: Role,
        world: impl FnOnce() -> World,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut endpoints = Vec::new();
        let mut endpoint = settings.endpoint;
        let mut host_world = None;
        if let Some(host) = &settings.host {
            let world = Arc::new(Mutex::new(world()));
            host_world = Some(Arc::clone(&world));
            // This machine's own player joins over loopback.
            let local = TcpListener::bind("127.0.0.1:0")?;
            let local_address = local.local_addr()?;
            endpoints.push(format!("listen {local_address} (this machine)"));
            {
                let world = Arc::clone(&world);
                thread::Builder::new()
                    .name("vi-coop-local-server".into())
                    .spawn(move || serve(local, world, ServerConfig::local()))?;
            }
            if let Some(listen) = host.listen {
                let code = host.code.ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "direct hosting needs VI_COOP_CODE",
                    )
                })?;
                let listener = TcpListener::bind(listen)?;
                endpoints.push(format!("listen {}", listener.local_addr()?));
                let world = Arc::clone(&world);
                thread::Builder::new()
                    .name("vi-coop-direct-server".into())
                    .spawn(move || serve(listener, world, ServerConfig::network(code)))?;
            }
            if let Some(relay) = host.relay {
                let code = host.code.ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "relay hosting needs VI_COOP_CODE",
                    )
                })?;
                endpoints.push(format!("relay {relay}"));
                let (world, stop) = (Arc::clone(&world), Arc::clone(&stop));
                thread::Builder::new()
                    .name("vi-coop-relay-host".into())
                    .spawn(move || {
                        while !stop.load(Ordering::Relaxed) {
                            let _ = host_via_relay(
                                relay,
                                Arc::clone(&world),
                                ServerConfig::network(code),
                                Arc::clone(&stop),
                            );
                            thread::sleep(RETRY);
                        }
                    })?;
            }
            endpoint = Some(Endpoint::Loopback(local_address));
        }
        let endpoint = endpoint.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "coop needs VI_COOP_ENDPOINT or VI_COOP_HOST",
            )
        })?;
        if settings.host.is_none() {
            endpoints.push(format!("dial {}", describe(&endpoint)));
        }
        let slots = Arc::new(Mutex::new(Slots {
            status: "connecting".into(),
            ..Slots::default()
        }));
        {
            let (slots, stop, room) =
                (Arc::clone(&slots), Arc::clone(&stop), settings.room.clone());
            thread::Builder::new()
                .name("vi-coop-link".into())
                .spawn(move || run(endpoint, room, role, &slots, &stop, host_world))?;
        }
        Ok(Self {
            slots,
            stop,
            endpoints,
            endpoint: describe(&endpoint),
        })
    }

    /// Offer the newest local sample. Never blocks: a busy slot skips it.
    pub fn offer(&self, state: ActorState) {
        if let Ok(mut slots) = self.slots.try_lock() {
            slots.outgoing = Some(state);
        }
    }

    /// Take the newest snapshot if one arrived. Never blocks.
    pub fn latest(&self) -> Option<Snapshot> {
        self.slots
            .try_lock()
            .ok()
            .and_then(|mut slots| slots.incoming.take())
    }

    /// Queue a trusted observation for the host's room (ignored on guests).
    pub fn observe(&self, observation: serde_json::Value) {
        if let Ok(mut slots) = self.slots.try_lock()
            && slots.observations.len() < 16
        {
            slots.observations.push(observation);
        }
    }

    pub fn status(&self) -> LinkStatus {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        LinkStatus {
            status: slots.status.clone(),
            endpoint: self.endpoint.clone(),
            rtt_ms: slots.rtt_ms,
            states_sent: slots.states_sent,
            connects: slots.connects,
            endpoints: self.endpoints.clone(),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn set_status(slots: &Mutex<Slots>, status: String) {
    if let Ok(mut slots) = slots.lock() {
        slots.status = status;
    }
}

fn run(
    endpoint: Endpoint,
    room: String,
    role: Role,
    slots: &Mutex<Slots>,
    stop: &AtomicBool,
    host_world: Option<Arc<Mutex<World>>>,
) {
    while !stop.load(Ordering::Relaxed) {
        let session = match Session::connect(
            endpoint,
            room.clone(),
            role.clone(),
            SessionConfig::default(),
        ) {
            Ok(session) => session,
            Err(error) => {
                set_status(slots, format!("connect failed: {error}"));
                thread::sleep(RETRY);
                continue;
            }
        };
        if let Ok(mut s) = slots.lock() {
            s.status = format!("joined {room} as {role}");
            s.connects += 1;
        }
        while !stop.load(Ordering::Relaxed) {
            if let Some(reason) = session.closed() {
                set_status(slots, format!("disconnected: {reason}"));
                break;
            }
            let (outgoing, observations) = match slots.lock() {
                Ok(mut s) => (s.outgoing.take(), std::mem::take(&mut s.observations)),
                Err(_) => break,
            };
            if let Some(state) = outgoing {
                session.offer_state(state);
            }
            if let Some(world) = &host_world
                && !observations.is_empty()
                && let Ok(mut world) = world.lock()
            {
                for observation in &observations {
                    let _ = world.observe(&room, observation);
                }
            }
            let snapshot = session.take_snapshot();
            let stats = session.stats();
            if let Ok(mut s) = slots.lock() {
                if snapshot.is_some() {
                    s.incoming = snapshot;
                }
                s.rtt_ms = stats.rtt_ms;
                s.states_sent = stats.states_sent;
            }
            thread::sleep(PUMP);
        }
        drop(session);
        thread::sleep(RETRY);
    }
}
