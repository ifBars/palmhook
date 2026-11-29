//! Keys and pad buttons a mod reads itself and keeps from the title while
//! it does (an open mod menu). A runtime's input layer drops them before
//! the title sees them; [`key`] and [`pad_buttons`] are atomic loads.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Owners that capture: (owner, keys, pad buttons).
static CAPTURES: Mutex<Vec<(u32, [u64; 4], u16)>> = Mutex::new(Vec::new());
/// Unions over every owner, read lock-free on each input poll.
static KEYS: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static BUTTONS: AtomicU32 = AtomicU32::new(0);

/// Keep `keys` (a set of Windows virtual keys, bit `vk % 64` of word
/// `vk / 64`) and the XInput `pad_buttons` from the title for `owner`.
/// All zero releases them.
pub fn set(owner: u32, keys: [u64; 4], pad_buttons: u16) {
    let mut all = CAPTURES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|c| c.0 != owner);
    if keys != [0; 4] || pad_buttons != 0 {
        all.push((owner, keys, pad_buttons));
    }
    for (word, slot) in KEYS.iter().enumerate() {
        slot.store(all.iter().fold(0, |k, c| k | c.1[word]), Ordering::Release);
    }
    BUTTONS.store(
        u32::from(all.iter().fold(0u16, |b, c| b | c.2)),
        Ordering::Release,
    );
}

/// XInput `wButtons` bits the title must not see.
pub fn pad_buttons() -> u16 {
    BUTTONS.load(Ordering::Acquire) as u16
}

/// Whether the title must not see virtual key `vk`.
pub fn key(vk: u8) -> bool {
    KEYS[usize::from(vk / 64)].load(Ordering::Acquire) >> (vk % 64) & 1 != 0
}

pub fn release(owner: u32) {
    set(owner, [0; 4], 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_combine_per_owner() {
        let mut keys = [0u64; 4];
        keys[1] |= 1 << (0x65 - 64);
        set(1, keys, 0x1000);
        set(2, [0; 4], 0x2000);
        assert!(key(0x65));
        assert!(!key(0x66));
        assert_eq!(pad_buttons(), 0x3000);
        release(1);
        assert!(!key(0x65));
        assert_eq!(pad_buttons(), 0x2000);
        release(2);
        assert_eq!(pad_buttons(), 0);
    }
}
