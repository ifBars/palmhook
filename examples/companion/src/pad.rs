//! The bench controller, read directly through XInput. The engine must hide
//! the same slot from the title (`SCARLETT_HIDE_PADS`), or the controller
//! would move both protagonists.

use palmhook_story_coop::game::PadInput;

/// A source of bench input. Tests supply their own.
pub trait PadReader: Send {
    /// `None` while no controller is connected in the slot.
    fn read(&mut self) -> Option<PadInput>;
}

/// XInput's recommended left-thumbstick dead zone.
const LEFT_DEAD_ZONE: f32 = 7849.0;
const BUTTON_BACK: u16 = 0x0020;
const BUTTON_A: u16 = 0x1000;
const BUTTON_X: u16 = 0x4000;

/// Stick axis from XInput's signed 16-bit range to -1..1, dead zone removed.
fn axis(value: i16) -> f32 {
    let v = f32::from(value);
    let magnitude = v.abs();
    if magnitude <= LEFT_DEAD_ZONE {
        return 0.0;
    }
    ((magnitude - LEFT_DEAD_ZONE) / (32767.0 - LEFT_DEAD_ZONE)).min(1.0) * v.signum()
}

/// Bench mapping: left stick moves, A sprints, X jumps, View/Back toggles.
pub fn convert(buttons: u16, left_x: i16, left_y: i16) -> PadInput {
    PadInput {
        move_x: axis(left_x),
        move_y: axis(left_y),
        sprint: buttons & BUTTON_A != 0,
        jump: buttons & BUTTON_X != 0,
        toggle: buttons & BUTTON_BACK != 0,
    }
}

#[cfg(windows)]
pub struct XInputPad {
    pub slot: u32,
}

#[cfg(windows)]
impl PadReader for XInputPad {
    fn read(&mut self) -> Option<PadInput> {
        use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
        let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer; XInput fills it or reports no device.
        if unsafe { XInputGetState(self.slot, &mut state) } != 0 {
            return None;
        }
        let pad = state.Gamepad;
        Some(convert(pad.wButtons, pad.sThumbLX, pad.sThumbLY))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_lose_the_dead_zone_and_buttons_map_to_bench_actions() {
        let still = convert(0, 7000, -7000);
        assert_eq!((still.move_x, still.move_y), (0.0, 0.0));
        let full = convert(BUTTON_A | BUTTON_X, i16::MAX, i16::MIN);
        assert_eq!(full.move_x, 1.0);
        assert_eq!(full.move_y, -1.0);
        assert!(full.sprint && full.jump && !full.toggle);
        assert!(convert(BUTTON_BACK, 0, 0).toggle);
        let half = convert(0, 20308, 0).move_x;
        assert!((half - 0.5).abs() < 0.01, "{half}");
    }
}
