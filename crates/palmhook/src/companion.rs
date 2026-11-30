//! Write a mod as a companion DLL without touching the C ABI.
//!
//! A runtime with the Palmhook host (ScarlettPort or VIctory-NVIDIA with the
//! Palmhook adapter) loads every DLL in its `mods` folder and calls the
//! newest companion entry point the DLL exports. [`export_mod!`] exports
//! `vi_companion_init_v3` and `vi_companion_init_v2` for a type that
//! implements [`Mod`]. The helper then:
//!
//! - declines to start on any build other than Xbox 1.0.2.1 (by the BLAKE3
//!   the host reports);
//! - checks every profiled wrapper in the mapped image with
//!   [`wrapper_matches`] and lets the mod call only those that pass;
//! - allows state-changing natives only when `VI_COMPANION_MUTATION=1`;
//! - turns on the native trace when `PALMHOOK_TRACE_NATIVES` is set;
//! - calls [`Mod::tick`] once per game frame on the title's script thread,
//!   and stops panics at the boundary.
//!
//! ```no_run
//! use palmhook::NativeContext;
//! use palmhook::companion::{Host, Mod, Tick};
//!
//! #[derive(Default)]
//! struct Hello;
//!
//! impl Mod for Hello {
//!     fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, _tick: Tick) {
//!         if let Ok(ped) = game.player_ped_id() {
//!             let health = game.get_entity_health(ped).unwrap_or(-1);
//!             host.log_info(&format!("health {health}"));
//!         }
//!     }
//! }
//!
//! palmhook::export_mod!("hello-mod", Hello::default());
//! ```
//!
//! The ABI itself is documented in `docs/companion-abi.md`.

use std::sync::{Mutex, OnceLock};

use crate::scarlett::{
    ARG_CELLS, MutationPolicy, NativeTrace, RESULT_CELLS, ScarlettBackend, WrapperInvoker,
    XBOX_1_0_2_1, XBOX_1_0_2_1_BLAKE3, wrapper_matches,
};
use crate::{Native, NativeContext, NativeError};

/// The companion ABI records, versions 2 and 3. They must match the host's
/// `palmhook-host` `abi` module byte for byte.
pub mod abi {
    pub const VERSION_2: u32 = 2;
    pub const VERSION_3: u32 = 3;
    /// Overlay layers per companion.
    pub const OVERLAY_LAYERS: u32 = 4;

    pub const CALL_OK: i32 = 0;
    pub const CALL_WRONG_PHASE: i32 = -2;

    /// The runtime draws overlay pictures.
    pub const CAP_OVERLAY: u64 = 1 << 0;
    /// The runtime keeps captured inputs from the title.
    pub const CAP_INPUT_CAPTURE: u64 = 1 << 1;
    /// The runtime reports the presented size.
    pub const CAP_DISPLAY_SIZE: u64 = 1 << 2;

    pub type CallWrapper = unsafe extern "C" fn(rva: u32, args: *mut u64, results: *mut u64) -> i32;
    pub type Log = unsafe extern "C" fn(level: u32, text: *const u8, len: usize);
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
    pub type DisplaySize = unsafe extern "C" fn(width: *mut u32, height: *mut u32) -> i32;
    pub type InputCapture =
        unsafe extern "C" fn(owner: u32, keys: *const u64, pad_buttons: u32) -> i32;

    #[repr(C)]
    pub struct HostV2 {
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
    }

    #[repr(C)]
    pub struct HostV3 {
        pub v2: HostV2,
        pub host_name: *const u8,
        pub host_name_len: usize,
        pub host_version: *const u8,
        pub host_version_len: usize,
        pub capabilities: u64,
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
}

/// A mod's code. One value lives for the whole process.
pub trait Mod: Send + 'static {
    /// One game frame, on the title's script thread. Keep it short: do file
    /// and network work on your own threads.
    fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, tick: Tick);

    /// The runtime is shutting down (best effort). The helper hides this
    /// mod's overlay layers and releases its inputs afterwards.
    fn shutdown(&mut self, _host: &Host) {}
}

/// The frame a tick belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    /// The title's game timer (milliseconds) that started this tick.
    pub game_timer: u32,
    /// 1 on the first tick, then 2, 3, ...
    pub sequence: u64,
}

/// The runtime a version 3 host describes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostAbout {
    /// `ScarlettPort` or `VIctory-NVIDIA`.
    pub name: String,
    pub version: String,
    /// `abi::CAP_*` bits.
    pub capabilities: u64,
}

/// Log levels the host understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
}

/// A premultiplied RGBA8 picture for the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Picture {
    /// Largest side the host accepts.
    pub const MAX_SIDE: u32 = 4096;

    /// A transparent picture, clamped to 1..=[`Self::MAX_SIDE`] each way.
    pub fn new(width: u32, height: u32) -> Picture {
        let (width, height) = (
            width.clamp(1, Self::MAX_SIDE),
            height.clamp(1, Self::MAX_SIDE),
        );
        Picture {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    /// A picture from rows of `width * 4` premultiplied RGBA bytes, the
    /// layout tiny-skia and most rasterisers produce. `None` when a side is
    /// 0 or over [`Self::MAX_SIDE`], or the length does not match.
    pub fn from_premultiplied(width: u32, height: u32, pixels: Vec<u8>) -> Option<Picture> {
        let sides = 1..=Self::MAX_SIDE;
        (sides.contains(&width)
            && sides.contains(&height)
            && pixels.len() == width as usize * height as usize * 4)
            .then_some(Picture {
                width,
                height,
                pixels,
            })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Rows of `width * 4` bytes, premultiplied RGBA.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Set one pixel to a straight (not premultiplied) RGBA colour. Points
    /// outside the picture are ignored.
    pub fn set(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let at = (y as usize * self.width as usize + x as usize) * 4;
        let a = u16::from(rgba[3]);
        let mul = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        self.pixels[at..at + 4].copy_from_slice(&[
            mul(rgba[0]),
            mul(rgba[1]),
            mul(rgba[2]),
            rgba[3],
        ]);
    }

    /// Fill a rectangle with a straight RGBA colour, clipped to the picture.
    pub fn fill_rect(&mut self, x: i32, y: i32, width: u32, height: u32, rgba: [u8; 4]) {
        for row in y..y.saturating_add(height as i32) {
            for col in x..x.saturating_add(width as i32) {
                self.set(col, row, rgba);
            }
        }
    }
}

/// What the mod can ask of the runtime besides natives.
pub struct Host {
    raw: &'static abi::HostV2,
    about: Option<HostAbout>,
    name: &'static str,
    mutation: bool,
    verified: usize,
}

impl Host {
    /// The runtime's name, version and capabilities. `None` on a version 2
    /// host, which does not describe itself.
    pub fn about(&self) -> Option<&HostAbout> {
        self.about.as_ref()
    }

    /// Whether the runtime does what an `abi::CAP_*` bit says. A version 2
    /// host does not say; this assumes yes for it.
    pub fn has(&self, capability: u64) -> bool {
        self.about
            .as_ref()
            .is_none_or(|about| about.capabilities & capability != 0)
    }

    /// The name given to [`export_mod!`].
    pub fn mod_name(&self) -> &'static str {
        self.name
    }

    /// Whether state-changing natives are allowed (`VI_COMPANION_MUTATION=1`).
    pub fn mutation_allowed(&self) -> bool {
        self.mutation
    }

    /// How many wrappers passed the check at start-up.
    pub fn verified_natives(&self) -> usize {
        self.verified
    }

    /// Write a line to the runtime's log, prefixed with the mod's name.
    pub fn log(&self, level: LogLevel, message: &str) {
        let line = format!("{}: {message}", self.name);
        // SAFETY: the host's logger with a valid buffer.
        unsafe { (self.raw.log)(level as u32, line.as_ptr(), line.len()) };
    }

    pub fn log_info(&self, message: &str) {
        self.log(LogLevel::Info, message);
    }

    pub fn log_error(&self, message: &str) {
        self.log(LogLevel::Error, message);
    }

    /// The presented picture's size, once the first frame was shown.
    pub fn display_size(&self) -> Option<(u32, u32)> {
        let (mut width, mut height) = (0, 0);
        // SAFETY: the host's function with room for both answers.
        let code = unsafe { (self.raw.display_size)(&mut width, &mut height) };
        (code == 0 && width > 0 && height > 0).then_some((width, height))
    }

    /// Show `picture` on overlay `layer` (0 to 3) with its top left corner at
    /// `x, y`, until replaced or hidden. Submit only when the picture
    /// changes: the runtime uploads each submit once and draws it every
    /// frame. Returns false when the host refused it.
    pub fn show(&self, layer: u32, picture: &Picture, x: i32, y: i32) -> bool {
        if layer >= abi::OVERLAY_LAYERS {
            return false;
        }
        // SAFETY: the host copies the pixels before returning.
        let code = unsafe {
            (self.raw.overlay_submit)(
                self.raw.owner,
                layer,
                picture.pixels.as_ptr(),
                picture.width,
                picture.height,
                picture.width * 4,
                x,
                y,
            )
        };
        code == 0
    }

    /// Hide overlay `layer`.
    pub fn hide(&self, layer: u32) {
        // SAFETY: null pixels hide the layer.
        unsafe {
            (self.raw.overlay_submit)(self.raw.owner, layer, std::ptr::null(), 0, 0, 0, 0, 0)
        };
    }

    /// Keep these Windows virtual keys and XInput buttons from the title
    /// until the next call. Capture only while the mod uses them.
    pub fn capture_input(&self, keys: &[u8], pad_buttons: u16) {
        let mut set = [0_u64; 4];
        for &vk in keys {
            set[usize::from(vk / 64)] |= 1 << (vk % 64);
        }
        // SAFETY: four words, as the ABI asks.
        unsafe { (self.raw.input_capture)(self.raw.owner, set.as_ptr(), u32::from(pad_buttons)) };
    }

    /// Give every captured input back to the title.
    pub fn release_input(&self) {
        self.capture_input(&[], 0);
    }
}

/// Keyboard state, read the way the menu does (`GetAsyncKeyState`), so it
/// works whether or not the game window has focus.
pub mod keys {
    /// Whether a Windows virtual key is held now.
    #[cfg(windows)]
    pub fn is_down(vk: u8) -> bool {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetAsyncKeyState(vk: i32) -> i16;
        }
        // SAFETY: a plain Win32 query.
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    }

    #[cfg(not(windows))]
    pub fn is_down(_vk: u8) -> bool {
        false
    }

    /// Turns "held" readings into one press each.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Edge {
        was_down: bool,
    }

    impl Edge {
        /// True on the first reading of a press, false while it is held.
        pub fn pressed(&mut self, down: bool) -> bool {
            let pressed = down && !self.was_down;
            self.was_down = down;
            pressed
        }
    }

    pub const F6: u8 = 0x75;
    pub const F7: u8 = 0x76;
    pub const F9: u8 = 0x78;
    pub const F10: u8 = 0x79;
}

struct HostInvoker(&'static abi::HostV2);

impl WrapperInvoker for HostInvoker {
    fn call(
        &mut self,
        rva: u32,
        args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError> {
        // SAFETY: buffers match the ABI's cell counts; the host checks the
        // RVA and refuses calls outside a tick.
        match unsafe { (self.0.call_wrapper)(rva, args.as_mut_ptr(), results.as_mut_ptr()) } {
            abi::CALL_OK => Ok(()),
            abi::CALL_WRONG_PHASE => Err(NativeError::WrongPhase),
            _ => Err(NativeError::CallFailed),
        }
    }
}

type State = (Box<dyn Mod>, ScarlettBackend<HostInvoker>);

struct Runtime {
    host: Host,
    state: Mutex<State>,
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

unsafe extern "C" fn tick(info: *const abi::TickV1) {
    let Some(runtime) = RUNTIME.get() else { return };
    let Ok(mut state) = runtime.state.try_lock() else {
        return;
    };
    let tick = if info.is_null() {
        Tick {
            game_timer: 0,
            sequence: 0,
        }
    } else {
        // SAFETY: the host's tick record for this call.
        let info = unsafe { &*info };
        Tick {
            game_timer: info.game_timer,
            sequence: info.sequence,
        }
    };
    let (game_mod, backend) = &mut *state;
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut natives = NativeContext::new(backend);
        game_mod.tick(&mut natives, &runtime.host, tick);
    }));
    if caught.is_err() {
        runtime.host.log_error("tick panicked");
    }
}

unsafe extern "C" fn shutdown() {
    let Some(runtime) = RUNTIME.get() else { return };
    if let Ok(mut state) = runtime.state.lock() {
        let game_mod = &mut state.0;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            game_mod.shutdown(&runtime.host);
        }));
    }
    for layer in 0..abi::OVERLAY_LAYERS {
        runtime.host.hide(layer);
    }
    runtime.host.release_input();
}

static API_V2: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION_2,
    tick,
    shutdown,
};

static API_V3: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION_3,
    tick,
    shutdown,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Check every profiled wrapper's leading bytes and embedded hash in a
/// mapped image. Returns the natives that passed and the number that failed.
///
/// # Safety
/// `image_base..image_base + image_size` must be readable memory, as the
/// host's record describes.
pub unsafe fn verify_wrappers(image_base: u64, image_size: u64) -> (Vec<Native>, usize) {
    let mut verified = Vec::new();
    let mut failed = 0;
    for spec in XBOX_1_0_2_1 {
        let start = spec.rva as usize;
        let len = 0x100.min((image_size as usize).saturating_sub(start));
        if len <= 16 {
            failed += 1;
            continue;
        }
        // SAFETY: inside the mapped image, per the caller.
        let code =
            unsafe { std::slice::from_raw_parts((image_base as usize + start) as *const u8, len) };
        if wrapper_matches(code, spec.hash) {
            verified.push(spec.native);
        } else {
            failed += 1;
        }
    }
    (verified, failed)
}

fn start(
    raw: &'static abi::HostV2,
    about: Option<HostAbout>,
    name: &'static str,
    make: fn() -> Box<dyn Mod>,
    api: &'static abi::CompanionV1,
) -> *const abi::CompanionV1 {
    let mut host = Host {
        raw,
        about,
        name,
        mutation: std::env::var_os("VI_COMPANION_MUTATION").is_some_and(|v| v == "1"),
        verified: 0,
    };
    if let Some(about) = &host.about {
        host.log_info(&format!(
            "hosted by {} {} (capabilities {:#x})",
            about.name, about.version, about.capabilities
        ));
    }
    if hex(&raw.build_blake3) != XBOX_1_0_2_1_BLAKE3 {
        host.log_error("unsupported game build (BLAKE3 is not Xbox 1.0.2.1); declining");
        return std::ptr::null();
    }
    // SAFETY: the host describes its mapped image.
    let (verified, failed) = unsafe { verify_wrappers(raw.image_base, raw.image_size) };
    host.verified = verified.len();
    host.log_info(&format!(
        "{} wrappers verified, {failed} failed; changes {}",
        verified.len(),
        if host.mutation { "allowed" } else { "refused" }
    ));
    let policy = if host.mutation {
        MutationPolicy::Allow
    } else {
        MutationPolicy::Deny
    };
    let allow_hazards = crate::hazards::allowed_from_env();
    if allow_hazards {
        host.log_info("PALMHOOK_ALLOW_HAZARDS=1: natives known to crash the game will run");
    }
    let backend = ScarlettBackend::new(HostInvoker(raw), verified, policy)
        .with_hazards_allowed(allow_hazards)
        .with_trace(NativeTrace::from_env());
    let game_mod = match std::panic::catch_unwind(make) {
        Ok(game_mod) => game_mod,
        Err(_) => {
            host.log_error("constructor panicked; declining");
            return std::ptr::null();
        }
    };
    let runtime = Runtime {
        host,
        state: Mutex::new((game_mod, backend)),
    };
    if RUNTIME.set(runtime).is_err() {
        return std::ptr::null();
    }
    api
}

/// Entry point behind [`export_mod!`] for version 2 hosts.
///
/// # Safety
/// `host` is null or the host's record, valid for the process lifetime.
#[doc(hidden)]
pub unsafe fn init_v2(
    host: *const abi::HostV2,
    name: &'static str,
    make: fn() -> Box<dyn Mod>,
) -> *const abi::CompanionV1 {
    if host.is_null() {
        return std::ptr::null();
    }
    // SAFETY: per the contract; the host keeps the record for the process.
    let host: &'static abi::HostV2 = unsafe { &*host };
    if host.version < abi::VERSION_2 || (host.size as usize) < std::mem::size_of::<abi::HostV2>() {
        return std::ptr::null();
    }
    start(host, None, name, make, &API_V2)
}

/// Entry point behind [`export_mod!`] for version 3 hosts.
///
/// # Safety
/// `host` is null or the host's record, valid for the process lifetime.
#[doc(hidden)]
pub unsafe fn init_v3(
    host: *const abi::HostV3,
    name: &'static str,
    make: fn() -> Box<dyn Mod>,
) -> *const abi::CompanionV1 {
    if host.is_null() {
        return std::ptr::null();
    }
    // SAFETY: per the contract; the host keeps the record for the process.
    let host: &'static abi::HostV3 = unsafe { &*host };
    if host.v2.version < abi::VERSION_3
        || (host.v2.size as usize) < std::mem::size_of::<abi::HostV3>()
    {
        return std::ptr::null();
    }
    let text = |ptr: *const u8, len: usize| {
        if ptr.is_null() || len > 256 {
            return String::new();
        }
        // SAFETY: the host's text of `len` bytes, kept for the process.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
    };
    let about = HostAbout {
        name: text(host.host_name, host.host_name_len),
        version: text(host.host_version, host.host_version_len),
        capabilities: host.capabilities,
    };
    start(&host.v2, Some(about), name, make, &API_V3)
}

/// Export a [`Mod`] as a companion DLL: `export_mod!("my-mod", MyMod::new())`.
///
/// The crate must be a `cdylib`. With unwinding enabled, the helper catches
/// panics from the constructor, tick and shutdown before returning to the host.
#[macro_export]
macro_rules! export_mod {
    ($name:expr, $make:expr) => {
        /// Companion entry point for version 3 hosts.
        ///
        /// # Safety
        /// Called by the Palmhook host with its record.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn vi_companion_init_v3(
            host: *const $crate::companion::abi::HostV3,
        ) -> *const $crate::companion::abi::CompanionV1 {
            fn make() -> ::std::boxed::Box<dyn $crate::companion::Mod> {
                ::std::boxed::Box::new($make)
            }
            // SAFETY: forwarded from the host.
            unsafe { $crate::companion::init_v3(host, $name, make) }
        }

        /// Companion entry point for version 2 hosts.
        ///
        /// # Safety
        /// Called by the Palmhook host with its record.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn vi_companion_init_v2(
            host: *const $crate::companion::abi::HostV2,
        ) -> *const $crate::companion::abi::CompanionV1 {
            fn make() -> ::std::boxed::Box<dyn $crate::companion::Mod> {
                ::std::boxed::Box::new($make)
            }
            // SAFETY: forwarded from the host.
            unsafe { $crate::companion::init_v2(host, $name, make) }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::abi::*;

    /// Must equal palmhook-host's `abi::tests::layout_is_stable`.
    #[test]
    fn layout_matches_the_host() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<HostV2>(), 104);
        assert_eq!(offset_of!(HostV2, call_wrapper), 56);
        assert_eq!(offset_of!(HostV2, owner), 72);
        assert_eq!(offset_of!(HostV2, overlay_submit), 80);
        assert_eq!(offset_of!(HostV2, input_capture), 96);
        assert_eq!(size_of::<HostV3>(), 144);
        assert_eq!(offset_of!(HostV3, host_name), 104);
        assert_eq!(offset_of!(HostV3, host_name_len), 112);
        assert_eq!(offset_of!(HostV3, host_version), 120);
        assert_eq!(offset_of!(HostV3, host_version_len), 128);
        assert_eq!(offset_of!(HostV3, capabilities), 136);
        assert_eq!(size_of::<TickV1>(), 24);
        assert_eq!(size_of::<CompanionV1>(), 24);
    }

    #[test]
    fn pictures_are_premultiplied_and_clipped() {
        let mut p = super::Picture::new(2, 2);
        p.set(0, 0, [255, 128, 0, 128]);
        assert_eq!(&p.pixels()[..4], &[128, 64, 0, 128]);
        p.fill_rect(-5, -5, 100, 100, [255, 255, 255, 255]);
        assert!(p.pixels().iter().all(|&b| b == 255));
        assert_eq!(super::Picture::new(0, 99999).width(), 1);
        assert_eq!(super::Picture::new(0, 99999).height(), 4096);
    }

    #[test]
    fn key_edges_fire_once_per_press() {
        let mut edge = super::keys::Edge::default();
        assert!(edge.pressed(true));
        assert!(!edge.pressed(true));
        assert!(!edge.pressed(false));
        assert!(edge.pressed(true));
    }
}
