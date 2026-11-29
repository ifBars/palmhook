//! Recording the local protagonist's stream and replaying a recording as
//! the partner, so one game instance can exercise the network puppet path
//! with real movement (CONTROL-SYNC M6). One JSON `ActorState` per line.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::{self, SyncSender};
use std::thread;

use palmhook_multiplayer::protocol::ActorState;

/// Appends samples from a writer thread; the game thread only queues them.
pub struct Recorder {
    sender: SyncSender<ActorState>,
    dropped: u64,
}

impl Recorder {
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        let (sender, receiver) = mpsc::sync_channel::<ActorState>(1024);
        thread::Builder::new()
            .name("palmhook-companion-recorder".into())
            .spawn(move || {
                for state in receiver {
                    let line = serde_json::to_string(&state).unwrap_or_default();
                    if writeln!(file, "{line}").is_err() {
                        break;
                    }
                }
                let _ = file.flush();
            })?;
        Ok(Self { sender, dropped: 0 })
    }

    /// Queue a sample. Never blocks: when the writer falls behind, the
    /// sample is dropped and counted.
    pub fn record(&mut self, state: ActorState) {
        if self.sender.try_send(state).is_err() {
            self.dropped += 1;
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

/// Read a recording. Lines that are not samples are an error.
pub fn load(path: &Path) -> io::Result<Vec<ActorState>> {
    let mut trace = Vec::new();
    for (number, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let state: ActorState = serde_json::from_str(&line).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("line {}: {error}", number + 1),
            )
        })?;
        if !state.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("line {}: invalid sample", number + 1),
            ));
        }
        trace.push(state);
    }
    if trace.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "empty recording",
        ));
    }
    Ok(trace)
}

/// Plays a recording against the local game timer.
pub struct Replay {
    trace: Vec<ActorState>,
    delay_ms: u32,
    looping: bool,
    cursor: usize,
    origin: Option<u32>,
    sample: u32,
    pub loops: u64,
}

impl Replay {
    pub fn new(trace: Vec<ActorState>, delay_ms: u32, looping: bool) -> Self {
        Self {
            trace,
            delay_ms,
            looping,
            cursor: 0,
            origin: None,
            sample: 0,
            loops: 0,
        }
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.cursor, self.trace.len())
    }

    /// Samples due at local time `now`, renumbered so the puppet accepts
    /// them across loops. `delay_ms` models added network latency.
    pub fn due(&mut self, now: u32) -> Vec<ActorState> {
        let origin = *self.origin.get_or_insert(now);
        let first = self.trace[0].time_ms;
        let elapsed = now.wrapping_sub(origin);
        let mut out = Vec::new();
        while let Some(state) = self.trace.get(self.cursor) {
            let at = state
                .time_ms
                .wrapping_sub(first)
                .wrapping_add(self.delay_ms);
            if at > elapsed {
                return out;
            }
            self.sample = self.sample.wrapping_add(1);
            out.push(ActorState {
                sample: self.sample,
                time_ms: origin.wrapping_add(at),
                ..*state
            });
            self.cursor += 1;
        }
        if self.looping {
            // Start over from now.
            self.cursor = 0;
            self.loops += 1;
            self.origin = Some(now);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palmhook_multiplayer::protocol::Gait;

    fn sample(sample: u32, time_ms: u32, x: f32) -> ActorState {
        ActorState {
            sample,
            time_ms,
            position: [x, 0.0, 0.0],
            heading: 0.0,
            velocity: [0.0; 3],
            gait: Gait::Walk,
            flags: Default::default(),
        }
    }

    #[test]
    fn recordings_round_trip_through_a_file() {
        let path = std::env::temp_dir().join(format!("vi-trace-{}.jsonl", std::process::id()));
        let mut recorder = Recorder::create(&path).unwrap();
        for n in 1..=5 {
            recorder.record(sample(n, n * 33, n as f32));
        }
        drop(recorder);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let trace = loop {
            match load(&path) {
                Ok(trace) if trace.len() == 5 => break trace,
                _ if std::time::Instant::now() < deadline => {
                    thread::sleep(std::time::Duration::from_millis(20))
                }
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(trace[4], sample(5, 165, 5.0));
        std::fs::write(&path, "{\"nonsense\":1}\n").unwrap();
        assert!(load(&path).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn replay_follows_the_local_clock_with_delay_and_loops() {
        let trace = vec![
            sample(7, 5000, 0.0),
            sample(8, 5100, 1.0),
            sample(9, 5200, 2.0),
        ];
        let mut replay = Replay::new(trace, 50, true);
        assert!(
            replay.due(900).is_empty(),
            "the first sample waits for the delay"
        );
        let first = replay.due(950);
        assert_eq!(
            (first.len(), first[0].sample, first[0].time_ms),
            (1, 1, 950)
        );
        assert_eq!(replay.due(1100).len(), 1);
        let last = replay.due(1250);
        assert_eq!((last.len(), last[0].position[0]), (1, 2.0));
        assert_eq!(replay.loops, 1, "looped after the last sample");
        let again = replay.due(1300);
        assert_eq!(
            (again.len(), again[0].sample, again[0].position[0]),
            (1, 4, 0.0)
        );
        let mut once = Replay::new(vec![sample(1, 0, 0.0)], 0, false);
        assert_eq!(once.due(10).len(), 1);
        assert!(once.due(1000).is_empty());
        assert_eq!(once.progress(), (1, 1));
    }
}
