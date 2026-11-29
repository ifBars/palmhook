//! Per-build sites for the opt-in script hook ([`crate::install`]).
//!
//! A site is only used when the executable's BLAKE3 matches and the mapped
//! bytes at the site hash to the recorded value, so an unknown or changed
//! build is never patched. Offsets were read statically from the executable
//! and its wrapper disassembly. No bytes of the game are stored here: a site
//! records the length of the wrapper's opening instructions and their FNV-1a
//! hash, and the host reads the bytes from the mapped image at run time. The
//! Xbox 1.0.2.1 sites run in game under ScarlettPort and VIctory-NVIDIA with
//! the Palmhook adapter.

/// One build's hook sites.
#[derive(Debug, Clone, Copy)]
pub struct ScriptHookSites {
    /// BLAKE3 of the original executable, hex.
    pub blake3: &'static str,
    /// Our label for logs and receipts.
    pub label: &'static str,
    /// Wrapper whose calls drive the per-frame tick (`PLAYER_PED_ID`).
    pub tick: Site,
    /// Lock-free wrapper read to detect a new game frame (`GET_GAME_TIMER`).
    pub timer: Site,
}

/// A native wrapper at a fixed RVA whose opening instructions are known by
/// length and hash.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub name: &'static str,
    pub rva: u32,
    /// Bytes of whole instructions at the wrapper's start. For a hooked site
    /// these are exactly the instructions relocated into the trampoline; the
    /// recorded ones contain no RIP-relative operands or relative branches.
    pub prologue_len: usize,
    /// FNV-1a 64 of those bytes in the build this site belongs to.
    pub prologue_fnv1a64: u64,
}

impl Site {
    /// Whether `bytes` (read from the mapped image at this site) are the
    /// recorded opening instructions.
    pub fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.prologue_len && fnv1a64(bytes) == self.prologue_fnv1a64
    }
}

/// FNV-1a, 64-bit.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Grand Theft Auto VI Xbox 1.0.2.1 (`game_scarlett_master.exe`, SHA-256
/// e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993).
pub const XBOX_1_0_2_1: ScriptHookSites = ScriptHookSites {
    blake3: "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93",
    label: "GTA VI Xbox 1.0.2.1",
    tick: Site {
        name: "PLAYER_PED_ID",
        rva: 0x0450_4480,
        // Saves rsi, rdi and rbx, reserves stack, tests the context's status
        // and keeps the context pointer (then a `js` at +14).
        prologue_len: 14,
        prologue_fnv1a64: 0x20d3_b19f_29de_0e8d,
    },
    timer: Site {
        name: "GET_GAME_TIMER",
        rva: 0x03E8_5810,
        // Saves rsi, reserves stack, tests the status, keeps the context.
        prologue_len: 12,
        prologue_fnv1a64: 0x93c9_d3f3_8b93_8343,
    },
};

pub const ALL: &[ScriptHookSites] = &[XBOX_1_0_2_1];

/// The sites for a build, by the BLAKE3 hash of its executable.
pub fn for_build(blake3_hex: &str) -> Option<&'static ScriptHookSites> {
    ALL.iter()
        .find(|s| s.blake3.eq_ignore_ascii_case(blake3_hex))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_found_only_for_their_build() {
        assert!(for_build(&XBOX_1_0_2_1.blake3.to_uppercase()).is_some());
        assert!(for_build("00").is_none());
    }

    // The tick prologue must cover a 14-byte absolute jump.
    const _: () = assert!(XBOX_1_0_2_1.tick.prologue_len >= 14);

    #[test]
    fn the_recorded_hashes_are_of_whole_instructions_of_these_lengths() {
        assert_eq!(XBOX_1_0_2_1.tick.prologue_len, 14);
        assert_eq!(XBOX_1_0_2_1.timer.prologue_len, 12);
    }

    #[test]
    fn fnv1a64_matches_the_reference_values() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        let site = Site {
            name: "x",
            rva: 0,
            prologue_len: 1,
            prologue_fnv1a64: fnv1a64(b"a"),
        };
        assert!(site.matches(b"a"));
        assert!(!site.matches(b"b"));
        assert!(!site.matches(b"aa"));
    }
}
