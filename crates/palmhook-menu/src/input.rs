//! Keyboard and controller bindings.
//!
//! | Action | Keyboard | Controller |
//! | --- | --- | --- |
//! | Open or close | F4, F5 or F8 | RB + X, or RB + D-pad right |
//! | Up / down | Numpad 8 / 2 | D-pad up / down |
//! | Decrease / increase | Numpad 4 / 6 | D-pad left / right |
//! | Select or toggle | Numpad 5 | A |
//! | Back or close | Numpad 0, Backspace | B |
//! | Previous / next tab | Numpad 7 / 9 | LB / RB (pressed alone) |
//!
//! Held directions repeat. While the menu is open the engine keeps these
//! inputs from the title ([`captured`]).

use std::time::{Duration, Instant};

use crate::menu::Command;
use crate::render::Device;

pub mod vk {
    pub const BACK: u8 = 0x08;
    pub const F4: u8 = 0x73;
    pub const F5: u8 = 0x74;
    pub const F8: u8 = 0x77;
    pub const NUMPAD0: u8 = 0x60;
    pub const NUMPAD2: u8 = 0x62;
    pub const NUMPAD4: u8 = 0x64;
    pub const NUMPAD5: u8 = 0x65;
    pub const NUMPAD6: u8 = 0x66;
    pub const NUMPAD7: u8 = 0x67;
    pub const NUMPAD8: u8 = 0x68;
    pub const NUMPAD9: u8 = 0x69;
    /// Every key the menu reads.
    pub const ALL: [u8; 12] = [
        BACK, F4, F5, F8, NUMPAD0, NUMPAD2, NUMPAD4, NUMPAD5, NUMPAD6, NUMPAD7, NUMPAD8, NUMPAD9,
    ];
}

/// XInput `wButtons` bits.
pub mod pad {
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    /// Every button the menu reads while open.
    pub const MENU: u16 = UP | DOWN | LEFT | RIGHT | LB | RB | A | B | X;
}

const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(80);

/// One reading of the host's input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    /// Windows virtual keys held, bit `vk % 64` of word `vk / 64`.
    pub keys: [u64; 4],
    /// XInput buttons held on any connected pad.
    pub pad: u16,
}

impl Raw {
    pub fn key(&self, vk: u8) -> bool {
        self.keys[usize::from(vk / 64)] >> (vk % 64) & 1 != 0
    }

    pub fn press_key(&mut self, vk: u8) {
        self.keys[usize::from(vk / 64)] |= 1 << (vk % 64);
    }
}

/// Inputs to keep from the title while the menu is open.
pub fn captured(open: bool) -> ([u64; 4], u16) {
    let mut keys = Raw::default();
    // The open keys stay ours either way, so the title never sees them.
    for key in [vk::F4, vk::F5, vk::F8] {
        keys.press_key(key);
    }
    if !open {
        return (keys.keys, 0);
    }
    for key in vk::ALL {
        keys.press_key(key);
    }
    (keys.keys, pad::MENU)
}

#[derive(Default)]
struct Repeat {
    since: Option<Instant>,
    last: Option<Instant>,
}

impl Repeat {
    /// Whether a held input fires now.
    fn fire(&mut self, held: bool, now: Instant) -> bool {
        if !held {
            *self = Repeat::default();
            return false;
        }
        match (self.since, self.last) {
            (None, _) => {
                self.since = Some(now);
                self.last = Some(now);
                true
            }
            (Some(since), Some(last))
                if now - since >= REPEAT_DELAY && now - last >= REPEAT_EVERY =>
            {
                self.last = Some(now);
                true
            }
            _ => false,
        }
    }
}

pub struct Input {
    previous: Raw,
    repeats: [Repeat; 4],
    /// A bumper was used for a combination while held, so its release is
    /// not a tab switch.
    bumper_combo: bool,
    pub device: Device,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            previous: Raw::default(),
            repeats: Default::default(),
            bumper_combo: false,
            device: Device::Keyboard,
        }
    }
}

impl Input {
    pub fn update(&mut self, raw: Raw, now: Instant, open: bool) -> Vec<Command> {
        let prev = self.previous;
        self.previous = raw;
        let key_down = |vk: u8| raw.key(vk) && !prev.key(vk);
        let pad_down = |b: u16| raw.pad & b != 0 && prev.pad & b == 0;
        let pad_up = |b: u16| raw.pad & b == 0 && prev.pad & b != 0;
        if raw.keys != prev.keys && raw.keys.iter().any(|w| *w != 0) {
            self.device = Device::Keyboard;
        }
        if raw.pad != prev.pad && raw.pad != 0 {
            self.device = Device::Gamepad;
        }

        let mut out = Vec::new();
        let rb = raw.pad & pad::RB != 0;
        if key_down(vk::F4) || key_down(vk::F5) || key_down(vk::F8) {
            out.push(Command::Toggle);
        }
        if rb && (pad_down(pad::X) || pad_down(pad::RIGHT)) {
            self.bumper_combo = true;
            out.push(Command::Toggle);
            // The D-pad press that toggled is not also an increase.
            self.repeats[3].since = Some(now);
            self.repeats[3].last = Some(now);
            return out;
        }
        if !open {
            if pad_up(pad::RB) {
                self.bumper_combo = false;
            }
            return out;
        }
        let held = [
            raw.key(vk::NUMPAD8) || raw.pad & pad::UP != 0,
            raw.key(vk::NUMPAD2) || raw.pad & pad::DOWN != 0,
            raw.key(vk::NUMPAD4) || raw.pad & pad::LEFT != 0,
            raw.key(vk::NUMPAD6) || (raw.pad & pad::RIGHT != 0 && !rb),
        ];
        let commands = [Command::Up, Command::Down, Command::Left, Command::Right];
        for ((repeat, held), command) in self.repeats.iter_mut().zip(held).zip(commands) {
            if repeat.fire(held, now) {
                out.push(command);
            }
        }
        if key_down(vk::NUMPAD5) || pad_down(pad::A) {
            out.push(Command::Select);
        }
        if key_down(vk::NUMPAD0) || key_down(vk::BACK) || pad_down(pad::B) {
            out.push(Command::Back);
        }
        if key_down(vk::NUMPAD7) {
            out.push(Command::PreviousTab);
        }
        if key_down(vk::NUMPAD9) {
            out.push(Command::NextTab);
        }
        // A bumper switches tabs on release, unless it was part of a combination.
        if rb && raw.pad & !pad::RB & !prev.pad != 0 {
            self.bumper_combo = true;
        }
        if pad_up(pad::LB) {
            out.push(Command::PreviousTab);
        }
        if pad_up(pad::RB) && !std::mem::take(&mut self.bumper_combo) {
            out.push(Command::NextTab);
        }
        out
    }
}

/// Reads the host's keyboard (only while one of this process's windows has
/// the focus) and XInput pads.
#[cfg(windows)]
pub mod host {
    use super::{Raw, vk};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    /// Asking XInput about an empty slot is slow; look again this often.
    const EMPTY_SLOT_RECHECK: Duration = Duration::from_secs(1);

    #[derive(Default)]
    pub struct Reader {
        empty_until: [Option<Instant>; 4],
    }

    fn focused() -> bool {
        let mut process = 0;
        // SAFETY: plain queries; a null window gives process 0.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
            process == GetCurrentProcessId()
        }
    }

    impl Reader {
        pub fn read(&mut self) -> Raw {
            let mut raw = Raw::default();
            if focused() {
                for key in vk::ALL {
                    // SAFETY: a plain query.
                    if unsafe { GetAsyncKeyState(i32::from(key)) } < 0 {
                        raw.press_key(key);
                    }
                }
            }
            let now = Instant::now();
            for slot in 0..4 {
                if self.empty_until[slot].is_some_and(|until| now < until) {
                    continue;
                }
                let mut state = XINPUT_STATE::default();
                // SAFETY: room for the state.
                if unsafe { XInputGetState(slot as u32, &mut state) } != 0 {
                    self.empty_until[slot] = Some(now + EMPTY_SLOT_RECHECK);
                    continue;
                }
                raw.pad |= state.Gamepad.wButtons;
            }
            raw
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[u8]) -> Raw {
        let mut raw = Raw::default();
        for &k in list {
            raw.press_key(k);
        }
        raw
    }

    fn buttons(b: u16) -> Raw {
        Raw {
            pad: b,
            ..Raw::default()
        }
    }

    #[test]
    fn function_keys_toggle_and_numpad_navigates() {
        let mut input = Input::default();
        let t = Instant::now();
        assert_eq!(
            input.update(keys(&[vk::F4]), t, false),
            vec![Command::Toggle]
        );
        assert!(
            input.update(keys(&[vk::F4]), t, true).is_empty(),
            "held is not pressed again"
        );
        input.update(Raw::default(), t, true);
        assert_eq!(
            input.update(keys(&[vk::NUMPAD2]), t, true),
            vec![Command::Down]
        );
        assert!(
            input
                .update(keys(&[vk::NUMPAD2]), t + Duration::from_millis(100), true)
                .is_empty()
        );
        assert_eq!(
            input.update(keys(&[vk::NUMPAD2]), t + Duration::from_millis(450), true),
            vec![Command::Down]
        );
        assert_eq!(
            input.update(keys(&[vk::NUMPAD5]), t, true),
            vec![Command::Select]
        );
        assert_eq!(
            input.update(keys(&[vk::BACK]), t, true),
            vec![Command::Back]
        );
        assert_eq!(input.device, Device::Keyboard);
    }

    #[test]
    fn closed_menu_ignores_navigation() {
        let mut input = Input::default();
        let t = Instant::now();
        assert!(
            input
                .update(keys(&[vk::NUMPAD8, vk::NUMPAD5]), t, false)
                .is_empty()
        );
        assert!(input.update(buttons(pad::A | pad::UP), t, false).is_empty());
    }

    #[test]
    fn bumper_combinations_toggle_without_switching_tabs() {
        let mut input = Input::default();
        let t = Instant::now();
        input.update(buttons(pad::RB), t, false);
        assert_eq!(
            input.update(buttons(pad::RB | pad::X), t, false),
            vec![Command::Toggle]
        );
        assert!(
            input.update(Raw::default(), t, true).is_empty(),
            "RB release after a combo is no tab switch"
        );
        // RB + D-pad right closes, without an increase.
        input.update(buttons(pad::RB), t, true);
        assert_eq!(
            input.update(buttons(pad::RB | pad::RIGHT), t, true),
            vec![Command::Toggle]
        );
        assert!(input.update(Raw::default(), t, false).is_empty());
        // RB alone switches tabs on release.
        input.update(buttons(pad::RB), t, true);
        assert_eq!(
            input.update(Raw::default(), t, true),
            vec![Command::NextTab]
        );
        input.update(buttons(pad::LB), t, true);
        assert_eq!(
            input.update(Raw::default(), t, true),
            vec![Command::PreviousTab]
        );
        assert_eq!(input.device, Device::Gamepad);
    }

    #[test]
    fn dpad_and_face_buttons_navigate() {
        let mut input = Input::default();
        let t = Instant::now();
        assert_eq!(
            input.update(buttons(pad::RIGHT), t, true),
            vec![Command::Right]
        );
        input.update(Raw::default(), t, true);
        assert_eq!(
            input.update(buttons(pad::A), t, true),
            vec![Command::Select]
        );
        assert_eq!(input.update(buttons(pad::B), t, true), vec![Command::Back]);
    }

    #[test]
    fn capture_covers_the_menu_inputs_only_while_open() {
        let (closed_keys, closed_pad) = captured(false);
        assert_eq!(closed_pad, 0);
        let closed = Raw {
            keys: closed_keys,
            pad: 0,
        };
        assert!(closed.key(vk::F4) && !closed.key(vk::NUMPAD5));
        let (open_keys, open_pad) = captured(true);
        let open = Raw {
            keys: open_keys,
            pad: open_pad,
        };
        assert!(open.key(vk::NUMPAD5) && open.key(vk::BACK));
        assert_eq!(open_pad & pad::A, pad::A);
    }
}
