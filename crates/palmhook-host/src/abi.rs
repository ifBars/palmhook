//! The companion ABI. A companion is a DLL exporting `vi_companion_init_v3`,
//! `vi_companion_init_v2` or `vi_companion_init_v1`; the host calls the
//! newest one it finds. Version 2's host record extends version 1's with an
//! owner id, an overlay surface and input capture; version 3's extends
//! version 2's with the host runtime's name, version and capabilities.
//! Structs carry their own size so either side can reject a mismatch; no
//! Rust types cross the boundary. The same layout is documented for
//! companion authors in `docs/companion-abi.md`, and mirrored for Rust mods
//! in `palmhook::companion::abi`.

pub const VERSION: u32 = 1;
pub const VERSION_2: u32 = 2;
pub const VERSION_3: u32 = 3;
pub const INIT_SYMBOL: &[u8] = b"vi_companion_init_v1\0";
pub const INIT_V2_SYMBOL: &[u8] = b"vi_companion_init_v2\0";
pub const INIT_V3_SYMBOL: &[u8] = b"vi_companion_init_v3\0";

/// Cells a companion must provide for wrapper arguments and results.
pub const ARG_CELLS: usize = 16;
pub const RESULT_CELLS: usize = 4;

/// `call_wrapper` results.
pub const CALL_OK: i32 = 0;
/// The RVA is outside the image or does not start like a native wrapper.
pub const CALL_BAD_WRAPPER: i32 = -1;
/// Not on a title script thread inside the tick callback.
pub const CALL_WRONG_PHASE: i32 = -2;
/// A null buffer.
pub const CALL_BAD_ARGUMENT: i32 = -3;

/// [`HostV3::capabilities`]: the runtime draws `overlay_submit` pictures.
pub const CAP_OVERLAY: u64 = 1 << 0;
/// The runtime keeps `input_capture` inputs from the title.
pub const CAP_INPUT_CAPTURE: u64 = 1 << 1;
/// The runtime reports the presented size to `display_size`.
pub const CAP_DISPLAY_SIZE: u64 = 1 << 2;
/// Every bit defined so far; the rest are reserved and zero.
pub const CAP_KNOWN: u64 = CAP_OVERLAY | CAP_INPUT_CAPTURE | CAP_DISPLAY_SIZE;

pub type CallWrapper = unsafe extern "C" fn(rva: u32, args: *mut u64, results: *mut u64) -> i32;
pub type Log = unsafe extern "C" fn(level: u32, text: *const u8, len: usize);

/// What the engine gives the companion.
#[repr(C)]
pub struct HostV1 {
    pub size: u32,
    pub version: u32,
    pub image_base: u64,
    pub image_size: u64,
    /// BLAKE3 of the original title executable.
    pub build_blake3: [u8; 32],
    /// Call a native wrapper by image RVA. Only valid during `tick`.
    pub call_wrapper: CallWrapper,
    /// 0 error, 1 warning, 2 info, 3 debug.
    pub log: Log,
}

/// Show premultiplied RGBA8 `pixels` (rows `stride` bytes apart) at `x, y`
/// on the presented picture, over the title's; null pixels hide the layer.
/// Each owner has [`crate::overlay::LAYERS`] layers, drawn in order.
/// The engine copies the pixels before returning. 0 on success, -1 refused.
pub type OverlaySubmit = unsafe extern "C" fn(
    owner: u32,
    layer: u32,
    pixels: *const u8,
    width: u32,
    height: u32,
    stride: u32,
    x: i32,
    y: i32,
) -> i32;

/// The presented picture's size in pixels: 0, or -1 before the first present.
pub type DisplaySize = unsafe extern "C" fn(width: *mut u32, height: *mut u32) -> i32;

/// Keep inputs from the title until the next call: `keys` points at four
/// words, a set of Windows virtual keys (bit `vk % 64` of word `vk / 64`),
/// `pad_buttons` is an XInput `wButtons` mask for every host pad. All zero
/// releases them. 0 on success.
pub type InputCapture = unsafe extern "C" fn(owner: u32, keys: *const u64, pad_buttons: u32) -> i32;

/// What the engine gives a version 2 companion: version 1's record, then
/// its owner id and the overlay and input functions.
#[repr(C)]
pub struct HostV2 {
    pub size: u32,
    pub version: u32,
    pub image_base: u64,
    pub image_size: u64,
    pub build_blake3: [u8; 32],
    pub call_wrapper: CallWrapper,
    pub log: Log,
    /// This companion's identity for the calls below.
    pub owner: u32,
    pub reserved: u32,
    pub overlay_submit: OverlaySubmit,
    pub display_size: DisplaySize,
    pub input_capture: InputCapture,
}

pub type InitV2 = unsafe extern "C" fn(host: *const HostV2) -> *const CompanionV1;

/// What the engine gives a version 3 companion: version 2's record, then
/// a description of the runtime hosting it.
#[repr(C)]
pub struct HostV3 {
    pub size: u32,
    pub version: u32,
    pub image_base: u64,
    pub image_size: u64,
    pub build_blake3: [u8; 32],
    pub call_wrapper: CallWrapper,
    pub log: Log,
    pub owner: u32,
    pub reserved: u32,
    pub overlay_submit: OverlaySubmit,
    pub display_size: DisplaySize,
    pub input_capture: InputCapture,
    /// The runtime's name, UTF-8, `host_name_len` bytes followed by a zero
    /// byte (`"ScarlettPort"`, `"VIctory-NVIDIA"`).
    pub host_name: *const u8,
    pub host_name_len: usize,
    /// The runtime's version, UTF-8, the same way.
    pub host_version: *const u8,
    pub host_version_len: usize,
    /// `CAP_*` bits: what the runtime actually does with the functions
    /// above. They are always callable; without a bit their effect is not
    /// seen (pictures not drawn, inputs not withheld, no display size).
    pub capabilities: u64,
}

pub type InitV3 = unsafe extern "C" fn(host: *const HostV3) -> *const CompanionV1;

/// Passed to every tick.
#[repr(C)]
pub struct TickV1 {
    pub size: u32,
    /// The title's game timer that started this tick (milliseconds, wraps).
    pub game_timer: u32,
    /// Ticks delivered so far, starting at 1.
    pub sequence: u64,
    /// OS thread the tick runs on.
    pub thread_id: u32,
    pub reserved: u32,
}

/// What the companion gives back. Its `version` is the version of the
/// entry point the host called.
#[repr(C)]
pub struct CompanionV1 {
    pub size: u32,
    pub version: u32,
    /// Runs on a title script thread, at most once per game frame.
    pub tick: unsafe extern "C" fn(tick: *const TickV1),
    /// Best-effort; the title may end the process without it.
    pub shutdown: unsafe extern "C" fn(),
}

pub type Init = unsafe extern "C" fn(host: *const HostV1) -> *const CompanionV1;

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn layout_is_stable() {
        assert_eq!(size_of::<HostV1>(), 72);
        assert_eq!(offset_of!(HostV1, call_wrapper), 56);
        assert_eq!(size_of::<TickV1>(), 24);
        assert_eq!(size_of::<CompanionV1>(), 24);
        assert_eq!(size_of::<HostV2>(), 104);
        assert_eq!(offset_of!(HostV2, owner), 72);
        assert_eq!(offset_of!(HostV2, overlay_submit), 80);
        assert_eq!(offset_of!(HostV2, input_capture), 96);
    }

    #[test]
    fn version_3_extends_version_2_unchanged() {
        assert_eq!(size_of::<HostV3>(), 144);
        // The first 104 bytes are version 2's, field for field.
        assert_eq!(
            offset_of!(HostV3, build_blake3),
            offset_of!(HostV2, build_blake3)
        );
        assert_eq!(
            offset_of!(HostV3, call_wrapper),
            offset_of!(HostV2, call_wrapper)
        );
        assert_eq!(offset_of!(HostV3, log), offset_of!(HostV2, log));
        assert_eq!(offset_of!(HostV3, owner), offset_of!(HostV2, owner));
        assert_eq!(
            offset_of!(HostV3, overlay_submit),
            offset_of!(HostV2, overlay_submit)
        );
        assert_eq!(
            offset_of!(HostV3, display_size),
            offset_of!(HostV2, display_size)
        );
        assert_eq!(
            offset_of!(HostV3, input_capture),
            offset_of!(HostV2, input_capture)
        );
        assert_eq!(offset_of!(HostV3, host_name), 104);
        assert_eq!(offset_of!(HostV3, host_name_len), 112);
        assert_eq!(offset_of!(HostV3, host_version), 120);
        assert_eq!(offset_of!(HostV3, host_version_len), 128);
        assert_eq!(offset_of!(HostV3, capabilities), 136);
        assert_eq!(CAP_KNOWN, 0b111);
    }
}
