//! Companion ABI, mirrored from the shared host's
//! `crates/palmhook-host/src/abi.rs`. Version 2 extends
//! version 1's host record with an overlay surface and input capture;
//! version 3 adds the runtime's name, version and capabilities. The menu
//! exports `vi_companion_init_v3` and, for older hosts, `vi_companion_init_v2`.

pub const VERSION_2: u32 = 2;
pub const VERSION_3: u32 = 3;
pub const OVERLAY_LAYERS: u32 = 4;
pub const ARG_CELLS: usize = 16;
pub const RESULT_CELLS: usize = 4;

pub const CALL_OK: i32 = 0;
pub const CALL_WRONG_PHASE: i32 = -2;

pub type CallWrapper = unsafe extern "C" fn(rva: u32, args: *mut u64, results: *mut u64) -> i32;
pub type Log = unsafe extern "C" fn(level: u32, text: *const u8, len: usize);

/// Show premultiplied RGBA8 `pixels` (rows `stride` bytes apart) at `x, y`
/// on the presented picture, over the title's; null pixels hide it. Each
/// owner has up to [`OVERLAY_LAYERS`] layers, drawn in order. The engine
/// copies the pixels before returning. 0 on success.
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

/// The presented picture's size in pixels; 0 when known, -1 before the
/// first present.
pub type DisplaySize = unsafe extern "C" fn(width: *mut u32, height: *mut u32) -> i32;

/// Keep these inputs from the title until the next call: `keys` is a
/// 256-bit set of Windows virtual keys (four words, bit `vk % 64` of word
/// `vk / 64`), `pad_buttons` an XInput `wButtons` mask applied to every
/// host pad. All zero releases them. 0 on success.
pub type InputCapture = unsafe extern "C" fn(owner: u32, keys: *const u64, pad_buttons: u32) -> i32;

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

/// The runtime draws overlay pictures.
pub const CAP_OVERLAY: u64 = 1 << 0;
/// The runtime keeps captured inputs from the title.
pub const CAP_INPUT_CAPTURE: u64 = 1 << 1;
/// The runtime reports the presented size.
pub const CAP_DISPLAY_SIZE: u64 = 1 << 2;

/// Version 2's record followed by the runtime's description.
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
    /// UTF-8, `host_name_len` bytes (then a zero byte).
    pub host_name: *const u8,
    pub host_name_len: usize,
    pub host_version: *const u8,
    pub host_version_len: usize,
    /// `CAP_*` bits.
    pub capabilities: u64,
}

impl HostV3 {
    /// Version 2's view of the same record (its first 104 bytes).
    pub fn as_v2(&self) -> &HostV2 {
        // SAFETY: both are `repr(C)` and version 3 starts with version 2's
        // fields, in order.
        unsafe { &*(self as *const HostV3).cast::<HostV2>() }
    }
}

/// The runtime a version 3 host describes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostAbout {
    pub name: String,
    pub version: String,
    pub capabilities: u64,
}

impl HostAbout {
    pub fn read(host: &HostV3) -> HostAbout {
        let text = |ptr: *const u8, len: usize| {
            if ptr.is_null() || len > 256 {
                return String::new();
            }
            // SAFETY: the host's text of `len` bytes, kept for the process.
            String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
        };
        HostAbout {
            name: text(host.host_name, host.host_name_len),
            version: text(host.host_version, host.host_version_len),
            capabilities: host.capabilities,
        }
    }
}

#[repr(C)]
pub struct TickV1 {
    pub size: u32,
    pub game_timer: u32,
    pub sequence: u64,
    pub thread_id: u32,
    pub reserved: u32,
}

#[repr(C)]
pub struct CompanionV1 {
    pub size: u32,
    pub version: u32,
    pub tick: unsafe extern "C" fn(tick: *const TickV1),
    pub shutdown: unsafe extern "C" fn(),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Must equal the engine's `abi::tests::layout_is_stable`.
    #[test]
    fn layout_matches_the_engine() {
        assert_eq!(std::mem::size_of::<HostV2>(), 104);
        assert_eq!(std::mem::offset_of!(HostV2, call_wrapper), 56);
        assert_eq!(std::mem::offset_of!(HostV2, owner), 72);
        assert_eq!(std::mem::offset_of!(HostV2, overlay_submit), 80);
        assert_eq!(std::mem::offset_of!(HostV2, input_capture), 96);
        assert_eq!(std::mem::size_of::<TickV1>(), 24);
        assert_eq!(std::mem::size_of::<CompanionV1>(), 24);
        assert_eq!(std::mem::size_of::<HostV3>(), 144);
        assert_eq!(std::mem::offset_of!(HostV3, input_capture), 96);
        assert_eq!(std::mem::offset_of!(HostV3, host_name), 104);
        assert_eq!(std::mem::offset_of!(HostV3, host_name_len), 112);
        assert_eq!(std::mem::offset_of!(HostV3, host_version), 120);
        assert_eq!(std::mem::offset_of!(HostV3, host_version_len), 128);
        assert_eq!(std::mem::offset_of!(HostV3, capabilities), 136);
    }
}
