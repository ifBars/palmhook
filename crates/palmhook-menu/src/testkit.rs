//! Test-only helpers for bounded in-game runs, off unless their variable is
//! set, so a normal launch pays nothing for them.
//!
//! - `VI_MOD_MENU_KEYS_FILE`: key names written to this file (`F4`,
//!   `NUMPAD5`, `BACK`, ...; whitespace separated) are pressed one after
//!   another, each held for two frames and released for two, then the file
//!   is removed. The menu reads them as if typed, without window focus.
//! - `VI_MOD_MENU_LOG`: a JSON-lines receipt of what the menu did: start-up
//!   facts, scripted keys, menu events and their results, overlay submits,
//!   and every two seconds a status read through the SDK.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use palmhook::{Native, NativeContext};
use serde_json::{Value, json};

use crate::input::{Raw, vk};

pub fn key_code(name: &str) -> Option<u8> {
    Some(match name.to_ascii_uppercase().as_str() {
        "F4" => vk::F4,
        "F5" => vk::F5,
        "F8" => vk::F8,
        "BACK" | "BACKSPACE" => vk::BACK,
        "NUMPAD0" | "NUM0" => vk::NUMPAD0,
        "NUMPAD2" | "NUM2" | "DOWN" => vk::NUMPAD2,
        "NUMPAD4" | "NUM4" | "LEFT" => vk::NUMPAD4,
        "NUMPAD5" | "NUM5" | "SELECT" => vk::NUMPAD5,
        "NUMPAD6" | "NUM6" | "RIGHT" => vk::NUMPAD6,
        "NUMPAD7" | "NUM7" | "PREVTAB" => vk::NUMPAD7,
        "NUMPAD8" | "NUM8" | "UP" => vk::NUMPAD8,
        "NUMPAD9" | "NUM9" | "NEXTTAB" => vk::NUMPAD9,
        _ => return None,
    })
}

/// Keys pressed from a file, one at a time.
pub struct ScriptedKeys {
    path: PathBuf,
    queue: VecDeque<u8>,
    /// Frames into the current key: 0-1 held, 2-3 released.
    phase: u8,
}

impl ScriptedKeys {
    pub fn from_env() -> Option<ScriptedKeys> {
        let path = PathBuf::from(std::env::var_os("VI_MOD_MENU_KEYS_FILE")?);
        Some(ScriptedKeys {
            path,
            queue: VecDeque::new(),
            phase: 0,
        })
    }

    /// Add this frame's scripted key to `raw`; returns a key name pressed now.
    pub fn apply(&mut self, raw: &mut Raw, receipt: Option<&mut Receipt>) -> Option<u8> {
        if self.queue.is_empty()
            && let Ok(text) = std::fs::read_to_string(&self.path)
        {
            let _ = std::fs::remove_file(&self.path);
            let mut unknown = Vec::new();
            for name in text.split_whitespace() {
                match key_code(name) {
                    Some(code) => self.queue.push_back(code),
                    None => unknown.push(name.to_string()),
                }
            }
            if let Some(r) = receipt {
                r.write(json!({"kind": "keys_file", "keys": text.split_whitespace().collect::<Vec<_>>(), "unknown": unknown}));
            }
        }
        let key = *self.queue.front()?;
        let pressed = (self.phase == 0).then_some(key);
        if self.phase < 2 {
            raw.press_key(key);
        }
        self.phase += 1;
        if self.phase == 4 {
            self.phase = 0;
            self.queue.pop_front();
        }
        pressed
    }
}

/// The JSON-lines receipt.
pub struct Receipt {
    file: std::fs::File,
    start: Instant,
    status_at: Option<Instant>,
}

const STATUS_EVERY: Duration = Duration::from_secs(2);

impl Receipt {
    pub fn from_env() -> Option<Receipt> {
        let path = PathBuf::from(std::env::var_os("VI_MOD_MENU_LOG")?);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Receipt {
            file,
            start: Instant::now(),
            status_at: None,
        })
    }

    pub fn write(&mut self, mut entry: Value) {
        if let Value::Object(map) = &mut entry {
            map.insert(
                "t".into(),
                json!((self.start.elapsed().as_secs_f64() * 1000.0).round() / 1000.0),
            );
        }
        let _ = writeln!(self.file, "{entry}");
        let _ = self.file.flush();
    }

    /// Every two seconds, what the SDK reads about the player and world.
    pub fn status(&mut self, now: Instant, n: &mut NativeContext) {
        if self.status_at.is_some_and(|t| now - t < STATUS_EVERY) {
            return;
        }
        self.status_at = Some(now);
        let mut s = serde_json::Map::new();
        let err = |what: &str, e: palmhook::NativeError, s: &mut serde_json::Map<String, Value>| {
            s.insert(format!("{what}_error"), json!(e.to_string()));
        };
        match n.player_ped_id() {
            Ok(ped) => {
                s.insert("ped_none".into(), json!(ped.is_none()));
                match n.get_entity_coords(ped) {
                    Ok(p) => drop(s.insert("position".into(), json!([p.x, p.y, p.z]))),
                    Err(e) => err("position", e, &mut s),
                }
                match n.get_entity_heading(ped) {
                    Ok(h) => drop(s.insert("heading".into(), json!(h))),
                    Err(e) => err("heading", e, &mut s),
                }
                match n.get_entity_health(ped) {
                    Ok(h) => drop(s.insert("health".into(), json!(h))),
                    Err(e) => err("health", e, &mut s),
                }
                match n.get_player_wanted_level(ped) {
                    Ok(w) => drop(s.insert("wanted".into(), json!(w))),
                    Err(e) => err("wanted", e, &mut s),
                }
                match n.get_vehicle_ped_is_using(ped) {
                    Ok(v) => drop(s.insert("in_vehicle".into(), json!(!v.is_none()))),
                    Err(e) => err("vehicle", e, &mut s),
                }
            }
            Err(e) => err("ped", e, &mut s),
        }
        match (n.get_clock_hours(), n.get_clock_minutes()) {
            (Ok(h), Ok(m)) => drop(s.insert("clock".into(), json!(format!("{h:02}:{m:02}")))),
            (Err(e), _) | (_, Err(e)) => err("clock", e, &mut s),
        }
        match n.get_frame_time() {
            Ok(t) => drop(s.insert("frame_ms".into(), json!((t * 1000.0 * 10.0).round() / 10.0))),
            Err(e) => err("frame_time", e, &mut s),
        }
        if let Ok(screen) = n.predicate(Native::IsScreenFadedOut) {
            s.insert("faded_out".into(), json!(screen));
        }
        s.insert("kind".into(), json!("status"));
        self.write(Value::Object(s));
    }
}
