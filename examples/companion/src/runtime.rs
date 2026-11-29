//! What the companion does on each tick. Generic over the wrapper invoker so
//! it can be exercised against a fake title.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use palmhook::scarlett::{MutationPolicy, ScarlettBackend, WrapperInvoker};
use palmhook::{EntityRef, NativeContext, NativeError};
use palmhook_multiplayer::protocol::ActorState;
use palmhook_story_coop::Protagonist;
use palmhook_story_coop::game::{
    Bench, BenchConfig, BenchStep, Frame, Identity, PhaseGate, Puppet, PuppetConfig, Suspension,
    sample_actor,
};

use crate::net::{CoopSettings, HostSettings, Link, LinkStatus};
use crate::pad::PadReader;
use crate::trace::{Recorder, Replay};
use palmhook_multiplayer::endpoint::Endpoint;
use palmhook_multiplayer::secure::JoinCode;
use palmhook_story_coop::story::{StoryObservation, StoryPhase};

/// Bounded summary for the receipt.
#[derive(Debug, Default)]
pub struct Report {
    pub mode: String,
    pub verified_wrappers: usize,
    pub failed_wrappers: Vec<String>,
    pub mutation: bool,
    pub ticks: u64,
    pub first_timer: Option<u32>,
    pub last_timer: u32,
    pub threads: BTreeMap<u32, u64>,
    pub errors: BTreeMap<String, u64>,
    pub local: Option<Protagonist>,
    pub partner_present_ticks: u64,
    pub identity_changes: u64,
    pub suspension: Suspension,
    pub suspension_changes: u64,
    pub last_local: Option<ActorState>,
    pub last_partner: Option<ActorState>,
    pub puppet_commands: u64,
    pub link: Option<LinkStatus>,
    pub observations_published: u64,
    pub recorded: u64,
    pub record_dropped: u64,
    pub pad_connected: Option<bool>,
    pub bench_active: Option<bool>,
    pub camera_yaw: Option<f32>,
    pub replay_progress: Option<(usize, usize, u64)>,
    /// The runtime, when its host speaks ABI version 3.
    pub host: Option<crate::abi::HostAbout>,
}

impl Report {
    fn error(&mut self, error: &NativeError) {
        if self.errors.len() < 32 || self.errors.contains_key(&error.to_string()) {
            *self.errors.entry(error.to_string()).or_default() += 1;
        }
    }

    pub fn to_json(&self) -> String {
        let state = |s: &Option<ActorState>| {
            s.map(|s| {
                serde_json::json!({"position": s.position, "heading": s.heading,
                "velocity": s.velocity, "gait": s.gait, "flags": s.flags})
            })
        };
        serde_json::json!({
            "host": self.host.as_ref().map(|h| serde_json::json!({
                "name": h.name, "version": h.version, "capabilities": h.capabilities,
            })),
            "mode": self.mode,
            "verified_wrappers": self.verified_wrappers,
            "failed_wrappers": self.failed_wrappers,
            "mutation": self.mutation,
            "ticks": self.ticks,
            "first_timer": self.first_timer,
            "last_timer": self.last_timer,
            "threads": self.threads.iter().map(|(t, n)| [u64::from(*t), *n]).collect::<Vec<_>>(),
            "errors": self.errors,
            "local": self.local,
            "partner_present_ticks": self.partner_present_ticks,
            "identity_changes": self.identity_changes,
            "suspension": {
                "switching": self.suspension.switching,
                "faded_out": self.suspension.faded_out,
                "loading": self.suspension.loading,
                "cinematic": self.suspension.cinematic,
            },
            "suspension_changes": self.suspension_changes,
            "last_local": state(&self.last_local),
            "last_partner": state(&self.last_partner),
            "puppet_commands": self.puppet_commands,
            "link": self.link.as_ref().map(|l| serde_json::json!({
                "status": l.status, "endpoint": l.endpoint, "rtt_ms": l.rtt_ms,
                "states_sent": l.states_sent, "connects": l.connects, "endpoints": l.endpoints})),
            "observations_published": self.observations_published,
            "recorded": self.recorded,
            "record_dropped": self.record_dropped,
            "pad_connected": self.pad_connected,
            "bench_active": self.bench_active,
            "camera_yaw": self.camera_yaw,
            "replay_progress": self.replay_progress,
        })
        .to_string()
    }
}

// Built once per process; boxing the larger variant buys nothing.
#[allow(clippy::large_enum_variant)]
pub enum Mode {
    /// Read-only: identity, both actors' state and phase predicates (M2).
    Observe,
    /// Stream the local protagonist and drive the partner as a puppet.
    Coop {
        settings: CoopSettings,
        link: Option<Link>,
    },
    /// One instance: a local controller drives the partner.
    Bench {
        pad: Box<dyn PadReader>,
        bench: Bench,
    },
    /// One instance: a recorded stream drives the partner.
    Replay(Replay),
}

impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Coop { .. } => "coop",
            Self::Bench { .. } => "bench",
            Self::Replay(_) => "replay",
        }
    }
}

/// Everything the environment configures.
pub struct Settings {
    pub mode: Mode,
    pub mutation: MutationPolicy,
    /// Record the local protagonist's stream here (any mode).
    pub record: Option<std::path::PathBuf>,
}

pub struct Runtime<I> {
    backend: ScarlettBackend<I>,
    mode: Mode,
    phase: PhaseGate,
    identity: Option<Identity>,
    puppet: Puppet,
    sample: u32,
    recorder: Option<Recorder>,
    pub report: Report,
    /// Latest serialized report for the receipt writer.
    published: Arc<Mutex<String>>,
}

/// Publish the report every this many ticks.
const PUBLISH_EVERY: u64 = 30;

impl<I: WrapperInvoker> Runtime<I> {
    pub fn new(
        backend: ScarlettBackend<I>,
        mode: Mode,
        report: Report,
        published: Arc<Mutex<String>>,
    ) -> Self {
        Self {
            backend,
            mode,
            phase: PhaseGate::default(),
            identity: None,
            puppet: Puppet::new(PuppetConfig::default()),
            sample: 0,
            recorder: None,
            report,
            published,
        }
    }

    /// Record the local protagonist's samples.
    pub fn set_recorder(&mut self, recorder: Recorder) {
        self.recorder = Some(recorder);
    }

    /// Replace the puppet planner settings (tests and tuning).
    pub fn set_puppet_config(&mut self, config: PuppetConfig) {
        self.puppet = Puppet::new(config);
    }

    pub fn tick(&mut self, game_timer: u32, thread_id: u32) {
        let mut report = std::mem::take(&mut self.report);
        report.ticks += 1;
        report.first_timer.get_or_insert(game_timer);
        report.last_timer = game_timer;
        if report.threads.len() < 16 || report.threads.contains_key(&thread_id) {
            *report.threads.entry(thread_id).or_default() += 1;
        }
        if let Err(error) = self.step(game_timer, &mut report) {
            report.error(&error);
        }
        if let Mode::Coop {
            link: Some(link), ..
        } = &self.mode
        {
            report.link = Some(link.status());
        }
        if report.ticks % PUBLISH_EVERY == 1
            && let Ok(mut published) = self.published.try_lock()
        {
            *published = report.to_json();
        }
        self.report = report;
    }

    fn step(&mut self, timer: u32, report: &mut Report) -> Result<(), NativeError> {
        let mut natives = NativeContext::new(&mut self.backend);
        let (suspension, changed) = self.phase.update(&mut natives)?;
        if changed {
            report.suspension = suspension;
            report.suspension_changes += 1;
            // The host is the story authority: publish the phase it observes.
            if let Mode::Coop {
                settings,
                link: Some(link),
            } = &self.mode
                && settings.host.is_some()
                && settings.room == "prologue"
            {
                let phase = if suspension.any() {
                    StoryPhase::Cinematic
                } else {
                    StoryPhase::Together
                };
                link.observe(StoryObservation::Phase { phase }.to_value());
                report.observations_published += 1;
            }
        }
        if suspension.any() {
            // Hand the partner back before its handle can go stale.
            if let Some(identity) = self.identity.take() {
                let release = self.puppet.release();
                if !identity.partner_ped.is_none() && !release.is_empty() {
                    report.puppet_commands += release.len() as u64;
                    self.puppet
                        .apply(&release, &mut natives, identity.partner_ped)?;
                }
            }
            self.backend.world_reset();
            return Ok(());
        }
        let Some(identity) = Identity::resolve(&mut natives)? else {
            return Ok(()); // the player controls neither protagonist
        };
        if self.identity != Some(identity) {
            report.identity_changes += 1;
        }
        self.identity = Some(identity);
        report.local = Some(identity.local);
        self.sample = self.sample.wrapping_add(1);
        let local = sample_actor(&mut natives, identity.local_ped, self.sample, timer)?;
        report.last_local = Some(local);
        if let Some(recorder) = &mut self.recorder {
            recorder.record(local);
            report.recorded += 1;
            report.record_dropped = recorder.dropped();
        }
        let partner_position = if identity.partner_ped.is_none() {
            None
        } else {
            report.partner_present_ticks += 1;
            let partner = sample_actor(&mut natives, identity.partner_ped, self.sample, timer)?;
            report.last_partner = Some(partner);
            Some(partner.position)
        };

        match &mut self.mode {
            Mode::Observe => return Ok(()),
            Mode::Coop { settings, link } => {
                let link = match link {
                    Some(link) => link,
                    None => {
                        let started = Link::start(
                            settings.clone(),
                            identity.local.role(),
                            palmhook_story_coop::demo_world,
                        )
                        .map_err(|_| NativeError::CallFailed)?;
                        link.insert(started)
                    }
                };
                link.offer(local);
                self.puppet.set_latency_ms(link.status().rtt_ms as f32);
                if let Some(snapshot) = link.latest() {
                    let partner_role = identity.local.partner().role();
                    if let Some(state) = snapshot
                        .actors
                        .iter()
                        .find(|actor| actor.role == partner_role)
                        .and_then(|actor| actor.state)
                    {
                        self.puppet.push(state);
                    }
                }
            }
            Mode::Bench { pad, bench } => {
                let input = pad.read();
                report.pad_connected = Some(input.is_some());
                let Some(position) = partner_position else {
                    return Ok(());
                };
                let camera = match NativeContext::new(&mut self.backend)
                    .invoke(palmhook::Native::GetGameplayCamRot, &[])?
                {
                    palmhook::Value::Vector(rotation) => rotation.z,
                    _ => return Err(NativeError::InvalidResult),
                };
                report.camera_yaw = Some(camera);
                self.puppet.set_latency_ms(0.0);
                match bench.step(input.unwrap_or_default(), camera, position, timer) {
                    BenchStep::Drive(state) => {
                        report.bench_active = Some(true);
                        self.puppet.push(state);
                    }
                    BenchStep::Release => {
                        report.bench_active = Some(false);
                        let release = self.puppet.release();
                        report.puppet_commands += release.len() as u64;
                        let mut natives = NativeContext::new(&mut self.backend);
                        return self
                            .puppet
                            .apply(&release, &mut natives, identity.partner_ped);
                    }
                    BenchStep::Idle => {
                        report.bench_active = Some(false);
                        return Ok(());
                    }
                }
            }
            Mode::Replay(replay) => {
                self.puppet.set_latency_ms(0.0);
                for state in replay.due(timer) {
                    self.puppet.push(state);
                }
                let (at, total) = replay.progress();
                report.replay_progress = Some((at, total, replay.loops));
            }
        }
        let (Some(position), false) = (partner_position, identity.partner_ped == EntityRef::NONE)
        else {
            return Ok(());
        };
        let mut natives = NativeContext::new(&mut self.backend);
        if !natives.supports(palmhook::Native::TaskGoStraightToCoord) {
            return Ok(()); // mutation disabled: stream and observe only
        }
        let commands = self.puppet.plan(position, timer);
        report.puppet_commands += commands.len() as u64;
        self.puppet
            .apply(&commands, &mut natives, identity.partner_ped)
    }
}

/// Parse companion settings from the environment.
pub fn settings_from_env() -> Result<Settings, String> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let (mut mode, mutation) = settings_from(get)?;
    if let Mode::Bench { pad, .. } = &mut mode {
        *pad = real_pad(get("VI_BENCH_PAD").as_deref())?;
    }
    if let Mode::Replay(replay) = &mut mode {
        let file = get("VI_REPLAY_FILE").ok_or("replay mode needs VI_REPLAY_FILE")?;
        let trace = crate::trace::load(std::path::Path::new(&file))
            .map_err(|e| format!("VI_REPLAY_FILE {file}: {e}"))?;
        let delay = get("VI_REPLAY_DELAY_MS")
            .map(|v| {
                v.parse::<u32>()
                    .map_err(|_| "VI_REPLAY_DELAY_MS must be milliseconds")
            })
            .transpose()?
            .unwrap_or(0);
        *replay = Replay::new(trace, delay, get("VI_REPLAY_LOOP").as_deref() == Some("1"));
    }
    Ok(Settings {
        mode,
        mutation,
        record: get("VI_COMPANION_RECORD").map(std::path::PathBuf::from),
    })
}

fn bench_slot(value: Option<&str>) -> Result<u32, String> {
    match value.unwrap_or("0").parse::<u32>() {
        Ok(slot) if slot < 4 => Ok(slot),
        _ => Err("VI_BENCH_PAD must be a controller slot 0-3".into()),
    }
}

#[cfg(windows)]
fn real_pad(value: Option<&str>) -> Result<Box<dyn PadReader>, String> {
    Ok(Box::new(crate::pad::XInputPad {
        slot: bench_slot(value)?,
    }))
}

#[cfg(not(windows))]
fn real_pad(_: Option<&str>) -> Result<Box<dyn PadReader>, String> {
    Err("bench mode needs Windows XInput".into())
}

/// A pad that reads nothing, replaced by the real reader after parsing.
struct NoPad;

impl PadReader for NoPad {
    fn read(&mut self) -> Option<palmhook_story_coop::game::PadInput> {
        None
    }
}

fn address(value: &str, name: &str) -> Result<std::net::SocketAddr, String> {
    use std::net::ToSocketAddrs;
    value
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .ok_or_else(|| format!("{name}: cannot resolve {value}"))
}

/// Settings from a variable lookup (the environment, or a table in tests).
///
/// | Variable | Meaning |
/// | --- | --- |
/// | `VI_COOP_ENDPOINT` | `loopback:PORT`, `direct:HOST:PORT` or `relay:HOST:PORT` |
/// | `VI_COOP_CODE` | Join code for `direct`, `relay` and hosting |
/// | `VI_COOP_HOST` | `1`: host the room in this companion |
/// | `VI_COOP_HOST_LISTEN` | Host: accept players directly on `IP:PORT` |
/// | `VI_COOP_HOST_RELAY` | Host: also host through relay `HOST:PORT` |
/// | `VI_COOP_PORT` | Older form of `loopback:PORT` |
pub fn settings_from(
    get: impl Fn(&str) -> Option<String>,
) -> Result<(Mode, MutationPolicy), String> {
    let mutation = match get("VI_COMPANION_MUTATION").as_deref() {
        None | Some("0") => MutationPolicy::Deny,
        Some("1") => MutationPolicy::Allow,
        Some(other) => return Err(format!("VI_COMPANION_MUTATION={other}: expected 0 or 1")),
    };
    let mode = match get("VI_COMPANION_MODE").as_deref() {
        None | Some("observe") => Mode::Observe,
        Some("coop") => {
            let code = get("VI_COOP_CODE")
                .map(|c| {
                    c.parse::<JoinCode>()
                        .map_err(|e| format!("VI_COOP_CODE: {e}"))
                })
                .transpose()?;
            let need_code = |what: &str| code.ok_or_else(|| format!("{what} needs VI_COOP_CODE"));
            let host = match get("VI_COOP_HOST").as_deref() {
                None | Some("0") => None,
                Some("1") => {
                    let listen = get("VI_COOP_HOST_LISTEN")
                        .map(|v| address(&v, "VI_COOP_HOST_LISTEN"))
                        .transpose()?;
                    let relay = get("VI_COOP_HOST_RELAY")
                        .map(|v| address(&v, "VI_COOP_HOST_RELAY"))
                        .transpose()?;
                    if listen.is_some() || relay.is_some() {
                        need_code("hosting for other machines")?;
                    }
                    Some(HostSettings {
                        code,
                        listen,
                        relay,
                    })
                }
                Some(other) => return Err(format!("VI_COOP_HOST={other}: expected 0 or 1")),
            };
            let endpoint = match (get("VI_COOP_ENDPOINT"), get("VI_COOP_PORT")) {
                (Some(spec), _) => Some(match spec.split_once(':') {
                    Some(("loopback", port)) => Endpoint::Loopback(address(
                        &format!("127.0.0.1:{port}"),
                        "VI_COOP_ENDPOINT",
                    )?),
                    Some(("direct", target)) => Endpoint::Direct {
                        address: address(target, "VI_COOP_ENDPOINT")?,
                        code: need_code("a direct endpoint")?,
                    },
                    Some(("relay", target)) => Endpoint::Relay {
                        relay: address(target, "VI_COOP_ENDPOINT")?,
                        code: need_code("a relay endpoint")?,
                    },
                    _ => {
                        return Err("VI_COOP_ENDPOINT: expected loopback:PORT, \
                                    direct:HOST:PORT or relay:HOST:PORT"
                            .into());
                    }
                }),
                (None, Some(port)) => Some(Endpoint::Loopback(address(
                    &format!("127.0.0.1:{port}"),
                    "VI_COOP_PORT",
                )?)),
                (None, None) => None,
            };
            match (&host, &endpoint) {
                (Some(_), Some(_)) => {
                    return Err("a host joins its own room; unset VI_COOP_ENDPOINT".into());
                }
                (None, None) => return Err("coop needs VI_COOP_ENDPOINT or VI_COOP_HOST=1".into()),
                _ => {}
            }
            let room = get("VI_COOP_ROOM").unwrap_or_else(|| "story".into());
            Mode::Coop {
                settings: CoopSettings {
                    endpoint,
                    room,
                    host,
                },
                link: None,
            }
        }
        Some("bench") => {
            let slot = bench_slot(get("VI_BENCH_PAD").as_deref())?;
            // The title must not also see this controller.
            let hidden = get("SCARLETT_HIDE_PADS").unwrap_or_default();
            if !hidden.split(',').any(|s| s.trim() == slot.to_string()) {
                return Err(format!(
                    "bench mode reads controller slot {slot}; set SCARLETT_HIDE_PADS={slot} so the title ignores it"
                ));
            }
            let frame = match get("VI_BENCH_FRAME").as_deref() {
                None | Some("camera") => Frame::Camera,
                Some("world") => Frame::World,
                Some(other) => {
                    return Err(format!("VI_BENCH_FRAME={other}: expected camera or world"));
                }
            };
            Mode::Bench {
                pad: Box::new(NoPad),
                bench: Bench::new(BenchConfig {
                    frame,
                    flip_yaw: get("VI_BENCH_FLIP_YAW").as_deref() == Some("1"),
                    ..BenchConfig::default()
                }),
            }
        }
        Some("replay") => Mode::Replay(Replay::new(vec![Default::default()], 0, false)),
        Some(other) => {
            return Err(format!(
                "VI_COMPANION_MODE={other}: expected observe, coop, bench or replay"
            ));
        }
    };
    if matches!(mode, Mode::Bench { .. } | Mode::Replay(_)) && mutation != MutationPolicy::Allow {
        return Err(format!(
            "{} mode drives the partner; set VI_COMPANION_MUTATION=1",
            mode.name()
        ));
    }
    if matches!(mode, Mode::Observe) && mutation == MutationPolicy::Allow {
        return Err("observe mode is read-only; unset VI_COMPANION_MUTATION".into());
    }
    Ok((mode, mutation))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(vars: &[(&str, &str)]) -> Result<(Mode, MutationPolicy), String> {
        let table: std::collections::HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        settings_from(|name| table.get(name).cloned())
    }

    const COOP: (&str, &str) = ("VI_COMPANION_MODE", "coop");

    #[test]
    fn settings_require_codes_off_this_machine_and_one_role() {
        let code = JoinCode::generate().unwrap().to_string();
        assert!(matches!(
            parse(&[]),
            Ok((Mode::Observe, MutationPolicy::Deny))
        ));
        assert!(parse(&[("VI_COMPANION_MUTATION", "1")]).is_err());
        assert!(parse(&[COOP]).is_err());
        assert!(parse(&[COOP, ("VI_COOP_ENDPOINT", "direct:127.0.0.1:9")]).is_err());
        assert!(parse(&[COOP, ("VI_COOP_ENDPOINT", "loopback:9")]).is_ok());
        assert!(parse(&[COOP, ("VI_COOP_PORT", "9")]).is_ok());
        let relay = parse(&[
            COOP,
            ("VI_COOP_ENDPOINT", "relay:127.0.0.1:41740"),
            ("VI_COOP_CODE", &code),
        ]);
        assert!(matches!(
            relay,
            Ok((
                Mode::Coop {
                    settings: CoopSettings {
                        endpoint: Some(Endpoint::Relay { .. }),
                        ..
                    },
                    ..
                },
                _
            ))
        ));
        assert!(
            parse(&[
                COOP,
                ("VI_COOP_HOST", "1"),
                ("VI_COOP_HOST_LISTEN", "0.0.0.0:41731")
            ])
            .is_err()
        );
        assert!(parse(&[COOP, ("VI_COOP_HOST", "1")]).is_ok());
        assert!(
            parse(&[
                COOP,
                ("VI_COOP_HOST", "1"),
                ("VI_COOP_ENDPOINT", "loopback:9")
            ])
            .is_err()
        );
        assert!(parse(&[COOP, ("VI_COOP_PORT", "9"), ("VI_COOP_CODE", "nope")]).is_err());
    }

    #[test]
    fn bench_needs_mutation_and_a_controller_hidden_from_the_title() {
        let bench = ("VI_COMPANION_MODE", "bench");
        let mutation = ("VI_COMPANION_MUTATION", "1");
        assert!(parse(&[bench]).is_err());
        assert!(
            parse(&[bench, mutation]).is_err(),
            "SCARLETT_HIDE_PADS missing"
        );
        assert!(
            parse(&[bench, mutation, ("SCARLETT_HIDE_PADS", "1")]).is_err(),
            "wrong slot hidden"
        );
        assert!(matches!(
            parse(&[bench, mutation, ("SCARLETT_HIDE_PADS", "0")]),
            Ok((Mode::Bench { .. }, MutationPolicy::Allow))
        ));
        assert!(
            parse(&[
                bench,
                mutation,
                ("VI_BENCH_PAD", "2"),
                ("SCARLETT_HIDE_PADS", "0, 2")
            ])
            .is_ok()
        );
        assert!(
            parse(&[
                bench,
                mutation,
                ("VI_BENCH_PAD", "7"),
                ("SCARLETT_HIDE_PADS", "7")
            ])
            .is_err()
        );
        assert!(parse(&[("VI_COMPANION_MODE", "replay")]).is_err());
        assert!(parse(&[("VI_COMPANION_MODE", "replay"), mutation]).is_ok());
    }
}
