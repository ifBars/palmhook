//! The script hook: a detour on a frequently called native wrapper that
//! either records passive counters (`observe`) or, once per game frame, runs
//! the companions on the calling title script thread (`tick`).

use std::cell::Cell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::HostInfo;
use crate::abi;
use crate::detour::Detour;
use crate::sites::ScriptHookSites;

/// The title's native call context: argument cells, result cells, status.
/// The wrappers read only these three fields; the tail stays zero.
#[repr(C)]
pub struct NativeContext {
    pub args: *mut u64,
    pub results: *mut u64,
    pub status: i32,
    reserved: [u32; 11],
}

impl NativeContext {
    pub fn new(args: *mut u64, results: *mut u64) -> Self {
        Self {
            args,
            results,
            status: 0,
            reserved: [0; 11],
        }
    }
}

type Wrapper = unsafe extern "win64" fn(*mut NativeContext);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Count calls, threads, statuses, callers and handles. Calls nothing.
    Observe,
    /// Observe, and run the companion once per game frame.
    Tick,
}

struct State {
    mode: Mode,
    base: usize,
    size: usize,
    sites: &'static ScriptHookSites,
    trampoline: Wrapper,
    companions: Vec<Companion>,
    _detour: Detour,
}

static STATE: OnceLock<State> = OnceLock::new();
/// The runtime that asked for the hook, for [`shutdown`]'s settings.
static INFO: OnceLock<HostInfo> = OnceLock::new();

thread_local! {
    /// Set while this thread runs the companion; our own wrapper calls see it.
    static IN_TICK: Cell<bool> = const { Cell::new(false) };
}

/// The mods folder: `PALMHOOK_MODS_DIR` or `<prefix>MODS_DIR`, else `mods`
/// beside the executable.
pub fn mods_dir(info: &HostInfo) -> Option<PathBuf> {
    if let Some((_, dir)) = info.var_os("MODS_DIR") {
        return Some(PathBuf::from(dir));
    }
    Some(std::env::current_exe().ok()?.parent()?.join("mods"))
}

/// Every `*.dll` in `dir`, by file name (case-insensitive), so a mod's
/// position is its name's. A missing folder has none.
pub fn mods_in(dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dlls: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")))
        .collect();
    dlls.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    dlls
}

/// The companions a launch names: the mods folder's DLLs, then any listed in
/// `PALMHOOK_COMPANION` or `<prefix>COMPANION` (separated by `;`).
pub fn companions_from_env(info: &HostInfo) -> Vec<CompanionSource> {
    let mut out: Vec<PathBuf> = mods_dir(info).map(|d| mods_in(&d)).unwrap_or_default();
    if let Some((_, list)) = info.var_os("COMPANION") {
        for part in list
            .to_string_lossy()
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let path = PathBuf::from(part);
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out.into_iter().map(CompanionSource::Dll).collect()
}

/// Install the hook a launch asks for. `<prefix>SCRIPT_HOOK=observe|tick`
/// (or `PALMHOOK_SCRIPT_HOOK`) chooses; unset, the hook ticks when the mods
/// folder (or `<prefix>COMPANION`) has a companion and is not installed
/// otherwise; `0` never installs it. A request that cannot be honored
/// (unknown build, changed bytes, no companion started) is an error, so a
/// run never claims a hook it does not have.
///
/// # Safety
/// `base..base+size` is the mapped title image, imports bound, and no title
/// code has run yet.
pub unsafe fn install_from_env(
    info: &HostInfo,
    base: usize,
    size: usize,
    build_blake3: &str,
) -> Result<Option<Mode>> {
    let _ = INFO.set(*info);
    let companions = companions_from_env(info);
    let asked = info.var_os("SCRIPT_HOOK");
    let hook_var = asked
        .as_ref()
        .map_or_else(|| info.var_name("SCRIPT_HOOK"), |(n, _)| n.clone());
    let companion_var = info.var_name("COMPANION");
    let mode = match asked.as_ref().map(|(_, v)| v.to_string_lossy()).as_deref() {
        Some("0") => return Ok(None),
        None if companions.is_empty() => return Ok(None),
        None | Some("tick") => Mode::Tick,
        Some("observe") => Mode::Observe,
        Some(other) => bail!("{hook_var}={other}: expected observe or tick"),
    };
    let Some(sites) = crate::sites::for_build(build_blake3) else {
        bail!(
            "mods or {hook_var} ask for the script hook but build {build_blake3} has no script hook sites"
        );
    };
    let companions = match mode {
        Mode::Observe => Vec::new(),
        Mode::Tick if companions.is_empty() => {
            bail!(
                "{hook_var}=tick found no companion: put mods in {:?} or set {companion_var}",
                mods_dir(info)
            )
        }
        Mode::Tick => companions,
    };
    let log = info
        .var_os("SCRIPT_HOOK_LOG")
        .map(|(_, v)| PathBuf::from(v));
    // SAFETY: per this function's contract.
    unsafe { install(info, base, size, sites, mode, companions, log)? };
    Ok(Some(mode))
}

/// Where a tick companion comes from.
pub enum CompanionSource {
    /// A DLL exporting `vi_companion_init_v3`, `_v2` or `_v1`.
    Dll(PathBuf),
    /// An in-process version 1 entry point (tests and built-in companions).
    Init(abi::Init),
    /// An in-process version 2 entry point.
    InitV2(abi::InitV2),
    /// An in-process version 3 entry point.
    InitV3(abi::InitV3),
}

/// Install the hook for `sites` in the image at `base`.
///
/// # Safety
/// As [`install_from_env`]. Only one install per process succeeds.
pub unsafe fn install(
    info: &HostInfo,
    base: usize,
    size: usize,
    sites: &'static ScriptHookSites,
    mode: Mode,
    companions: Vec<CompanionSource>,
    log: Option<PathBuf>,
) -> Result<()> {
    let _ = INFO.set(*info);
    if (mode == Mode::Tick) == companions.is_empty() {
        bail!("tick mode needs companions; observe mode takes none");
    }
    let mut tick_prologue = Vec::new();
    for site in [&sites.tick, &sites.timer] {
        if site.rva as usize + site.prologue_len > size {
            bail!("{} at {:#x} lies outside the image", site.name, site.rva);
        }
        // SAFETY: inside the mapped image, checked above.
        let bytes = unsafe {
            std::slice::from_raw_parts((base + site.rva as usize) as *const u8, site.prologue_len)
        };
        if !site.matches(bytes) {
            bail!(
                "{} at {:#x} does not match the recorded bytes; not hooking",
                site.name,
                site.rva
            );
        }
        if std::ptr::eq(site, &sites.tick) {
            tick_prologue = bytes.to_vec();
        }
    }
    let requested = companions.len();
    let mut started = Vec::with_capacity(requested);
    for (i, source) in companions.into_iter().enumerate() {
        let owner = i as u32 + 1;
        // SAFETY: loading the user's companions before title code runs.
        match unsafe { Companion::start(info, source, owner, base, size, sites.blake3) } {
            Ok(companion) => started.push(companion),
            // One broken or declining mod does not stop the others.
            Err(error) => {
                tracing::warn!(%error, "companion not started");
                println!("companion      not started: {error:#}");
            }
        }
    }
    if requested > 0 && started.is_empty() {
        bail!("none of the {requested} companion(s) started");
    }
    let companions = started;
    let target = base + sites.tick.rva as usize;
    // SAFETY: bytes verified above (by hash, read from this image); title
    // code has not run.
    let detour =
        unsafe { Detour::install(target, &tick_prologue, tick_hook as *const () as usize)? };
    // SAFETY: the trampoline runs the relocated prologue with the same ABI.
    let trampoline: Wrapper = unsafe { std::mem::transmute::<usize, Wrapper>(detour.trampoline()) };
    if STATE
        .set(State {
            mode,
            base,
            size,
            sites,
            trampoline,
            companions,
            _detour: detour,
        })
        .is_err()
    {
        bail!("script hook installed twice");
    }
    if let Some(path) = log {
        start_receipt_writer(path);
    }
    println!(
        "script hook    {:?} on {} at +{:#x} ({})",
        mode, sites.tick.name, sites.tick.rva, sites.label
    );
    Ok(())
}

/// Tell the companions the session ends, and drop what they showed or
/// held. Best-effort.
pub fn shutdown() {
    for companion in STATE
        .get()
        .map(|s| s.companions.as_slice())
        .unwrap_or_default()
    {
        // SAFETY: the companion's own entry point.
        unsafe { (companion.api.shutdown)() };
        crate::overlay::clear_owner(companion.owner);
        crate::capture::release(companion.owner);
    }
    if let Some((_, path)) = INFO.get().and_then(|info| info.var_os("SCRIPT_HOOK_LOG")) {
        let _ = write_receipt(&PathBuf::from(path));
    }
}

unsafe extern "win64" fn tick_hook(ctx: *mut NativeContext) {
    let Some(state) = STATE.get() else { return };
    // SAFETY: the title's own call, forwarded unchanged.
    unsafe { (state.trampoline)(ctx) };
    if IN_TICK.with(Cell::get) {
        return; // the companion's own PLAYER_PED_ID calls
    }
    // SAFETY: `ctx` is the title's live context for this call.
    unsafe { OBSERVED.record(state, ctx) };
    if state.mode == Mode::Tick {
        tick(state);
    }
}

static LAST_TIMER: AtomicU32 = AtomicU32::new(0);
static TICKING: AtomicBool = AtomicBool::new(false);
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn tick(state: &State) {
    if state.companions.is_empty() {
        return;
    }
    let timer = read_game_timer(state);
    if timer == LAST_TIMER.load(Ordering::Relaxed) {
        return;
    }
    if TICKING.swap(true, Ordering::Acquire) {
        return; // another title thread is ticking this frame
    }
    if LAST_TIMER.swap(timer, Ordering::Relaxed) != timer {
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
        let info = abi::TickV1 {
            size: std::mem::size_of::<abi::TickV1>() as u32,
            game_timer: timer,
            sequence,
            // SAFETY: plain query.
            thread_id: unsafe { GetCurrentThreadId() },
            reserved: 0,
        };
        IN_TICK.with(|t| t.set(true));
        for companion in &state.companions {
            // A companion is `extern "C"`: a panic there aborts rather than unwinds.
            // SAFETY: the companion's entry point with a valid tick record.
            unsafe { (companion.api.tick)(&info) };
        }
        IN_TICK.with(|t| t.set(false));
        OBSERVED.ticks.fetch_add(1, Ordering::Relaxed);
    }
    TICKING.store(false, Ordering::Release);
}

fn read_game_timer(state: &State) -> u32 {
    let mut result = [0_u64; abi::RESULT_CELLS];
    let mut args = [0_u64; abi::ARG_CELLS];
    let mut ctx = NativeContext::new(args.as_mut_ptr(), result.as_mut_ptr());
    // SAFETY: the verified, lock-free GET_GAME_TIMER wrapper on a title thread.
    unsafe {
        let wrapper: Wrapper =
            std::mem::transmute::<usize, Wrapper>(state.base + state.sites.timer.rva as usize);
        wrapper(&mut ctx);
    }
    result[0] as u32
}

/// `call_wrapper` for the companion.
unsafe extern "C" fn host_call_wrapper(rva: u32, args: *mut u64, results: *mut u64) -> i32 {
    let Some(state) = STATE.get() else {
        return abi::CALL_WRONG_PHASE;
    };
    if !IN_TICK.with(Cell::get) {
        return abi::CALL_WRONG_PHASE;
    }
    if args.is_null() || results.is_null() {
        return abi::CALL_BAD_ARGUMENT;
    }
    if !looks_like_wrapper(state, rva) {
        return abi::CALL_BAD_WRAPPER;
    }
    let mut ctx = NativeContext::new(args, results);
    // SAFETY: a native wrapper (checked) called on the ticking title thread
    // with buffers of at least ARG_CELLS and RESULT_CELLS cells (ABI rule).
    unsafe {
        let wrapper: Wrapper = std::mem::transmute::<usize, Wrapper>(state.base + rva as usize);
        wrapper(&mut ctx);
    }
    OBSERVED.companion_calls.fetch_add(1, Ordering::Relaxed);
    abi::CALL_OK
}

/// Every native wrapper in this build tests `[rcx+0x10]` in its first bytes.
/// The hooked wrapper now starts with our jump; its bytes were verified at
/// install, and calling it reaches the trampoline through the hook.
fn looks_like_wrapper(state: &State, rva: u32) -> bool {
    if rva == state.sites.tick.rva {
        return true;
    }
    let start = rva as usize;
    if start + 32 > state.size {
        return false;
    }
    // SAFETY: inside the mapped image.
    let head = unsafe { std::slice::from_raw_parts((state.base + start) as *const u8, 32) };
    head[..16].windows(4).any(|w| w == [0x83, 0x79, 0x10, 0x00])
}

unsafe extern "C" fn host_log(level: u32, text: *const u8, len: usize) {
    if text.is_null() || len > 4096 {
        return;
    }
    // SAFETY: the companion passes a valid buffer of `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(text, len) };
    let message = String::from_utf8_lossy(bytes);
    match level {
        0 => tracing::error!(target: "companion", "{message}"),
        1 => tracing::warn!(target: "companion", "{message}"),
        2 => tracing::info!(target: "companion", "{message}"),
        _ => tracing::debug!(target: "companion", "{message}"),
    }
}

/// `overlay_submit` for version 2 companions.
unsafe extern "C" fn host_overlay_submit(
    owner: u32,
    layer: u32,
    pixels: *const u8,
    width: u32,
    height: u32,
    stride: u32,
    x: i32,
    y: i32,
) -> i32 {
    let picture = (!pixels.is_null()).then_some((pixels, width, height, stride));
    // SAFETY: the companion's buffer of `height` rows `stride` apart (ABI rule).
    match unsafe { crate::overlay::submit(owner, layer, picture, x, y) } {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn host_display_size(width: *mut u32, height: *mut u32) -> i32 {
    let Some((w, h)) = crate::overlay::display_size() else {
        return -1;
    };
    if width.is_null() || height.is_null() {
        return -1;
    }
    // SAFETY: the companion's own out parameters.
    unsafe {
        width.write(w);
        height.write(h);
    }
    0
}

unsafe extern "C" fn host_input_capture(owner: u32, keys: *const u64, pad_buttons: u32) -> i32 {
    let keys = if keys.is_null() {
        [0; 4]
    } else {
        // SAFETY: four words, as the ABI asks.
        unsafe {
            [
                keys.read(),
                keys.add(1).read(),
                keys.add(2).read(),
                keys.add(3).read(),
            ]
        }
    };
    crate::capture::set(owner, keys, pad_buttons as u16);
    0
}

struct Companion {
    api: &'static abi::CompanionV1,
    owner: u32,
}

enum Entry {
    V1(abi::Init),
    V2(abi::InitV2),
    V3(abi::InitV3),
}

/// `text` as a pointer and length, followed by a zero byte, kept for the
/// process.
fn leak_text(text: &str) -> (*const u8, usize) {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    (Box::leak(bytes.into_boxed_slice()).as_ptr(), text.len())
}

impl Companion {
    /// # Safety
    /// Loads and initializes trusted in-process code.
    unsafe fn start(
        info: &HostInfo,
        source: CompanionSource,
        owner: u32,
        base: usize,
        size: usize,
        blake3_hex: &str,
    ) -> Result<Self> {
        let (entry, name) = match source {
            CompanionSource::Init(init) => (Entry::V1(init), "built-in".to_owned()),
            CompanionSource::InitV2(init) => (Entry::V2(init), "built-in".to_owned()),
            CompanionSource::InitV3(init) => (Entry::V3(init), "built-in".to_owned()),
            // SAFETY: per this function's contract.
            CompanionSource::Dll(path) => {
                (unsafe { Self::load(&path)? }, path.display().to_string())
            }
        };
        let mut blake3 = [0_u8; 32];
        for (i, byte) in blake3.iter_mut().enumerate() {
            *byte = u8::from_str_radix(blake3_hex.get(2 * i..2 * i + 2).unwrap_or("00"), 16)
                .unwrap_or(0);
        }
        // The host record lives for the process; the companion may keep it.
        let (api, expected) = match entry {
            Entry::V1(init) => {
                let host: &'static abi::HostV1 = Box::leak(Box::new(abi::HostV1 {
                    size: std::mem::size_of::<abi::HostV1>() as u32,
                    version: abi::VERSION,
                    image_base: base as u64,
                    image_size: size as u64,
                    build_blake3: blake3,
                    call_wrapper: host_call_wrapper,
                    log: host_log,
                }));
                // SAFETY: the companion's documented entry point.
                (unsafe { init(host) }, abi::VERSION)
            }
            Entry::V2(init) => {
                let host: &'static abi::HostV2 = Box::leak(Box::new(abi::HostV2 {
                    size: std::mem::size_of::<abi::HostV2>() as u32,
                    version: abi::VERSION_2,
                    image_base: base as u64,
                    image_size: size as u64,
                    build_blake3: blake3,
                    call_wrapper: host_call_wrapper,
                    log: host_log,
                    owner,
                    reserved: 0,
                    overlay_submit: host_overlay_submit,
                    display_size: host_display_size,
                    input_capture: host_input_capture,
                }));
                // SAFETY: the companion's documented entry point.
                (unsafe { init(host) }, abi::VERSION_2)
            }
            Entry::V3(init) => {
                let (host_name, host_name_len) = leak_text(info.name);
                let (host_version, host_version_len) = leak_text(info.version);
                let host: &'static abi::HostV3 = Box::leak(Box::new(abi::HostV3 {
                    size: std::mem::size_of::<abi::HostV3>() as u32,
                    version: abi::VERSION_3,
                    image_base: base as u64,
                    image_size: size as u64,
                    build_blake3: blake3,
                    call_wrapper: host_call_wrapper,
                    log: host_log,
                    owner,
                    reserved: 0,
                    overlay_submit: host_overlay_submit,
                    display_size: host_display_size,
                    input_capture: host_input_capture,
                    host_name,
                    host_name_len,
                    host_version,
                    host_version_len,
                    capabilities: info.capabilities & abi::CAP_KNOWN,
                }));
                // SAFETY: the companion's documented entry point.
                (unsafe { init(host) }, abi::VERSION_3)
            }
        };
        if api.is_null() {
            bail!("companion {name} declined to start");
        }
        // SAFETY: non-null and owned by the companion for the process lifetime.
        let api: &'static abi::CompanionV1 = unsafe { &*api };
        if api.version != expected || (api.size as usize) < std::mem::size_of::<abi::CompanionV1>()
        {
            bail!(
                "companion {name} speaks ABI {} (size {}), expected {expected}",
                api.version,
                api.size,
            );
        }
        println!("companion      {name} (ABI {}, owner {owner})", api.version);
        Ok(Self { api, owner })
    }

    /// # Safety
    /// Loads trusted in-process code.
    unsafe fn load(path: &std::path::Path) -> Result<Entry> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a valid, NUL-terminated path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            bail!(
                "loading companion {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            );
        }
        // SAFETY: a loaded module and NUL-terminated names; the exported
        // symbols have the documented signatures.
        unsafe {
            if let Some(init) = GetProcAddress(module, abi::INIT_V3_SYMBOL.as_ptr()) {
                return Ok(Entry::V3(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    abi::InitV3,
                >(init)));
            }
            if let Some(init) = GetProcAddress(module, abi::INIT_V2_SYMBOL.as_ptr()) {
                return Ok(Entry::V2(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    abi::InitV2,
                >(init)));
            }
            let init = GetProcAddress(module, abi::INIT_SYMBOL.as_ptr()).with_context(|| {
                format!(
                    "{} exports none of vi_companion_init_v3, _v2 or _v1",
                    path.display()
                )
            })?;
            Ok(Entry::V1(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                abi::Init,
            >(init)))
        }
    }
}

const SLOTS: usize = 32;

/// Bounded, lock-free counters for the receipt.
struct Observed {
    calls: AtomicU64,
    ticks: AtomicU64,
    companion_calls: AtomicU64,
    status_zero: AtomicU64,
    status_positive: AtomicU64,
    status_negative: AtomicU64,
    last_nonzero_status: AtomicI32,
    threads: [AtomicU32; SLOTS],
    thread_calls: [AtomicU64; SLOTS],
    callers: [AtomicU32; SLOTS],
    caller_calls: [AtomicU64; SLOTS],
    handle_lo: AtomicU64,
    handle_hi: AtomicU64,
    handle_changes: AtomicU64,
}

#[allow(clippy::declare_interior_mutable_const)]
const ZERO32: AtomicU32 = AtomicU32::new(0);
#[allow(clippy::declare_interior_mutable_const)]
const ZERO64: AtomicU64 = AtomicU64::new(0);

static OBSERVED: Observed = Observed {
    calls: AtomicU64::new(0),
    ticks: AtomicU64::new(0),
    companion_calls: AtomicU64::new(0),
    status_zero: AtomicU64::new(0),
    status_positive: AtomicU64::new(0),
    status_negative: AtomicU64::new(0),
    last_nonzero_status: AtomicI32::new(0),
    threads: [ZERO32; SLOTS],
    thread_calls: [ZERO64; SLOTS],
    callers: [ZERO32; SLOTS],
    caller_calls: [ZERO64; SLOTS],
    handle_lo: AtomicU64::new(0),
    handle_hi: AtomicU64::new(0),
    handle_changes: AtomicU64::new(0),
};

/// Count `value` in a fixed table; values beyond its capacity are dropped.
fn bump(keys: &[AtomicU32; SLOTS], counts: &[AtomicU64; SLOTS], value: u32) {
    if value == 0 {
        return;
    }
    for (key, count) in keys.iter().zip(counts) {
        let current = key.load(Ordering::Relaxed);
        if current == value
            || (current == 0
                && key
                    .compare_exchange(0, value, Ordering::Relaxed, Ordering::Relaxed)
                    .map_or_else(|found| found == value, |_| true))
        {
            count.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
}

impl Observed {
    /// # Safety
    /// `ctx` is the title's live context; its result cells were just written.
    unsafe fn record(&self, state: &State, ctx: *mut NativeContext) {
        let n = self.calls.fetch_add(1, Ordering::Relaxed);
        // SAFETY: per the caller.
        let (status, results) = unsafe { ((*ctx).status, (*ctx).results) };
        match status {
            0 => self.status_zero.fetch_add(1, Ordering::Relaxed),
            s if s > 0 => self.status_positive.fetch_add(1, Ordering::Relaxed),
            _ => self.status_negative.fetch_add(1, Ordering::Relaxed),
        };
        if status != 0 {
            self.last_nonzero_status.store(status, Ordering::Relaxed);
        }
        // SAFETY: plain query.
        bump(&self.threads, &self.thread_calls, unsafe {
            GetCurrentThreadId()
        });
        if n < 256 || n.is_multiple_of(1024) {
            let mut frame: *mut c_void = std::ptr::null_mut();
            // SAFETY: captures our caller's return address into `frame`.
            let got = unsafe { RtlCaptureStackBackTrace(1, 1, &mut frame, std::ptr::null_mut()) };
            let at = frame as usize;
            if got == 1 && at >= state.base && at < state.base + state.size {
                bump(&self.callers, &self.caller_calls, (at - state.base) as u32);
            }
        }
        if !results.is_null() {
            // SAFETY: PLAYER_PED_ID wrote two result cells.
            let (lo, hi) = unsafe { (results.read(), results.add(1).read()) };
            let lo_changed = self.handle_lo.swap(lo, Ordering::Relaxed) != lo;
            let hi_changed = self.handle_hi.swap(hi, Ordering::Relaxed) != hi;
            if lo_changed || hi_changed {
                self.handle_changes.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn table(keys: &[AtomicU32; SLOTS], counts: &[AtomicU64; SLOTS], hex: bool) -> String {
    let items: Vec<String> = keys
        .iter()
        .zip(counts)
        .filter(|(k, _)| k.load(Ordering::Relaxed) != 0)
        .map(|(k, c)| {
            let key = k.load(Ordering::Relaxed);
            let key = if hex {
                format!("\"{key:#x}\"")
            } else {
                key.to_string()
            };
            format!("[{key},{}]", c.load(Ordering::Relaxed))
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn write_receipt(path: &std::path::Path) -> std::io::Result<()> {
    let o = &OBSERVED;
    let state = STATE.get();
    let json = format!(
        "{{\"build\":\"{}\",\"mode\":\"{:?}\",\"site\":\"{}\",\"calls\":{},\"ticks\":{},\"companion_calls\":{},\
\"status\":{{\"zero\":{},\"positive\":{},\"negative\":{},\"last_nonzero\":{}}},\
\"threads\":{},\"caller_rvas\":{},\"last_handle\":[\"{:#x}\",\"{:#x}\"],\"handle_changes\":{}}}\n",
        state.map_or("", |s| s.sites.blake3),
        state.map(|s| s.mode),
        state.map_or("", |s| s.sites.tick.name),
        o.calls.load(Ordering::Relaxed),
        o.ticks.load(Ordering::Relaxed),
        o.companion_calls.load(Ordering::Relaxed),
        o.status_zero.load(Ordering::Relaxed),
        o.status_positive.load(Ordering::Relaxed),
        o.status_negative.load(Ordering::Relaxed),
        o.last_nonzero_status.load(Ordering::Relaxed),
        table(&o.threads, &o.thread_calls, false),
        table(&o.callers, &o.caller_calls, true),
        o.handle_lo.load(Ordering::Relaxed),
        o.handle_hi.load(Ordering::Relaxed),
        o.handle_changes.load(Ordering::Relaxed),
    );
    let partial = path.with_extension("partial");
    std::fs::write(&partial, json)?;
    std::fs::rename(partial, path)
}

fn start_receipt_writer(path: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("script-hook-receipt".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(2));
                if let Err(error) = write_receipt(&path) {
                    tracing::warn!(%error, "script hook receipt not written");
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_tables_count_known_keys_and_drop_overflow() {
        let keys: [AtomicU32; SLOTS] = [ZERO32; SLOTS];
        let counts: [AtomicU64; SLOTS] = [ZERO64; SLOTS];
        for value in 1..=(SLOTS as u32 + 5) {
            bump(&keys, &counts, value);
        }
        bump(&keys, &counts, 3);
        bump(&keys, &counts, 0);
        assert_eq!(counts[2].load(Ordering::Relaxed), 2);
        assert_eq!(
            counts
                .iter()
                .map(|c| c.load(Ordering::Relaxed))
                .sum::<u64>(),
            SLOTS as u64 + 1
        );
        assert!(table(&keys, &counts, true).starts_with("[[\"0x1\",1]"));
    }

    #[test]
    fn mods_load_in_file_name_order_and_only_dlls() {
        let dir = std::env::temp_dir().join(format!("palmhook-mods-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b_menu.dll", "A_coop.DLL", "readme.txt", "c.dll.disabled"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let names: Vec<String> = mods_in(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["A_coop.DLL", "b_menu.dll"]);
        assert!(mods_in(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn context_layout_matches_the_wrappers() {
        assert_eq!(std::mem::offset_of!(NativeContext, args), 0x00);
        assert_eq!(std::mem::offset_of!(NativeContext, results), 0x08);
        assert_eq!(std::mem::offset_of!(NativeContext, status), 0x10);
    }
}
