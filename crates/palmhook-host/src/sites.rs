//! Per-build sites for the opt-in script hook ([`crate::install`]).
//!
//! A site is only used when the executable's BLAKE3 matches and the mapped
//! bytes equal the recorded prologue, so an unknown or changed build is never
//! patched. Offsets and bytes were read statically from the executable and
//! its wrapper disassembly. The Xbox 1.0.2.1 sites run in game under
//! ScarlettPort with the Palmhook adapter.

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

/// A native wrapper at a fixed RVA with known leading bytes.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub name: &'static str,
    pub rva: u32,
    /// The wrapper's leading bytes. For a hooked site these are exactly the
    /// whole instructions relocated into the trampoline; they must not
    /// contain RIP-relative operands or relative branches.
    pub prologue: &'static [u8],
}

/// Grand Theft Auto VI Xbox 1.0.2.1 (`game_scarlett_master.exe`, SHA-256
/// e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993).
pub const XBOX_1_0_2_1: ScriptHookSites = ScriptHookSites {
    blake3: "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93",
    label: "GTA VI Xbox 1.0.2.1",
    tick: Site {
        name: "PLAYER_PED_ID",
        rva: 0x0450_4480,
        // push rsi; push rdi; push rbx; sub rsp, 0x30;
        // cmp dword [rcx+0x10], 0; mov rsi, rcx   (then `js` at +14)
        prologue: &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
        ],
    },
    timer: Site {
        name: "GET_GAME_TIMER",
        rva: 0x03E8_5810,
        // push rsi; sub rsp, 0x20; cmp dword [rcx+0x10], 0; mov rsi, rcx
        prologue: &[
            0x56, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
        ],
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
        // The tick prologue must cover a 14-byte absolute jump.
        assert!(XBOX_1_0_2_1.tick.prologue.len() >= 14);
    }
}
