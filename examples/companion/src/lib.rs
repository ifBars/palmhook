//! Palmhook companion: the in-title side of Palmhook and story co-op.
//!
//! A runtime with the Palmhook host (ScarlettPort, VIctory-NVIDIA) loads
//! this DLL from its `mods` folder or `<PREFIX>COMPANION=<this dll>` and
//! calls [`vi_companion_init_v3`], or [`vi_companion_init_v1`] on hosts
//! older than version 3. Each tick runs on a title script thread; native
//! calls go through the engine's `call_wrapper`, and the multiplayer client
//! runs on its own worker thread.
//!
//! | Variable | Meaning |
//! | --- | --- |
//! | `VI_COMPANION_MODE` | `observe` (default, read-only) or `coop` |
//! | `VI_COMPANION_MUTATION` | `1` lets `coop` drive the partner; default off |
//! | `VI_COOP_PORT`, `VI_COOP_ROOM` | Loopback server port and room (default `story`) |
//! | `VI_COMPANION_LOG` | JSON receipt path, rewritten every 2 s |

pub mod abi;
pub mod net;
pub mod pad;
pub mod runtime;
pub mod trace;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use palmhook::scarlett::{
    ARG_CELLS, RESULT_CELLS, ScarlettBackend, WrapperInvoker, XBOX_1_0_2_1, XBOX_1_0_2_1_BLAKE3,
    wrapper_matches,
};
use palmhook::{Native, NativeError};

use runtime::{Report, Runtime, settings_from_env};

/// Calls wrappers through the engine.
pub struct HostInvoker(&'static abi::HostV1);

impl WrapperInvoker for HostInvoker {
    fn call(
        &mut self,
        rva: u32,
        args: &mut [u64; ARG_CELLS],
        results: &mut [u64; RESULT_CELLS],
    ) -> Result<(), NativeError> {
        // SAFETY: buffers match the ABI's cell counts; the engine validates
        // the RVA and refuses calls outside a tick.
        match unsafe { (self.0.call_wrapper)(rva, args.as_mut_ptr(), results.as_mut_ptr()) } {
            abi::CALL_OK => Ok(()),
            abi::CALL_WRONG_PHASE => Err(NativeError::WrongPhase),
            _ => Err(NativeError::CallFailed),
        }
    }
}

fn log(host: &abi::HostV1, level: u32, message: &str) {
    // SAFETY: the engine's logger with a valid buffer.
    unsafe { (host.log)(level, message.as_ptr(), message.len()) };
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Check every profiled wrapper in the mapped image. Returns the natives
/// that passed and the names that did not.
///
/// # Safety
/// `base..base+size` is the mapped title image.
pub unsafe fn verify_wrappers(base: usize, size: usize) -> (Vec<Native>, Vec<String>) {
    let mut verified = Vec::new();
    let mut failed = Vec::new();
    for spec in XBOX_1_0_2_1 {
        let start = spec.rva as usize;
        let len = 0x100.min(size.saturating_sub(start));
        // SAFETY: inside the image per the caller.
        let code = unsafe { std::slice::from_raw_parts((base + start) as *const u8, len) };
        if len > 16 && wrapper_matches(code, spec.hash) {
            verified.push(spec.native);
        } else {
            failed.push(spec.native.info().name.to_string());
        }
    }
    (verified, failed)
}

struct Global {
    runtime: Mutex<Runtime<HostInvoker>>,
}

static GLOBAL: OnceLock<Global> = OnceLock::new();

unsafe extern "C" fn tick(info: *const abi::TickV1) {
    let Some(global) = GLOBAL.get() else { return };
    if info.is_null() {
        return;
    }
    // SAFETY: the engine passes a valid record for the duration of the call.
    let info = unsafe { &*info };
    // Ticks are serialized by the engine; a held lock means a bug, so skip.
    if let Ok(mut runtime) = global.runtime.try_lock() {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.tick(info.game_timer, info.thread_id)
        }));
        if result.is_err() {
            *runtime.report.errors.entry("panic".into()).or_default() += 1;
        }
    }
}

unsafe extern "C" fn shutdown() {
    if let Some(path) = std::env::var_os("VI_COMPANION_LOG")
        && let Some(global) = GLOBAL.get()
        && let Ok(runtime) = global.runtime.try_lock()
    {
        let _ = std::fs::write(path, runtime.report.to_json());
    }
}

static API: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION,
    tick,
    shutdown,
};

static API_V3: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION_3,
    tick,
    shutdown,
};

static HOST_ABOUT: OnceLock<abi::HostAbout> = OnceLock::new();

/// The runtime hosting this companion, when its host speaks version 3.
pub fn host_about() -> Option<&'static abi::HostAbout> {
    HOST_ABOUT.get()
}

/// Engine entry point for version 1 hosts. Returns null to decline (wrong
/// ABI, build or settings).
///
/// # Safety
/// `host` is the engine's host record, valid for the process lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vi_companion_init_v1(host: *const abi::HostV1) -> *const abi::CompanionV1 {
    if host.is_null() {
        return std::ptr::null();
    }
    // SAFETY: per the contract; the engine leaks the record for the process.
    let host: &'static abi::HostV1 = unsafe { &*host };
    if host.version != abi::VERSION || (host.size as usize) < std::mem::size_of::<abi::HostV1>() {
        return std::ptr::null();
    }
    // SAFETY: as above.
    unsafe { start(host, None, &API) }
}

/// Engine entry point for version 3 hosts, preferred over version 1: the
/// same companion, told which runtime hosts it.
///
/// # Safety
/// `host` is the engine's host record, valid for the process lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vi_companion_init_v3(host: *const abi::HostV3) -> *const abi::CompanionV1 {
    if host.is_null() {
        return std::ptr::null();
    }
    // SAFETY: per the contract; the engine leaks the record for the process.
    let host: &'static abi::HostV3 = unsafe { &*host };
    if host.version < abi::VERSION_3 || (host.size as usize) < std::mem::size_of::<abi::HostV3>() {
        return std::ptr::null();
    }
    let about = abi::HostAbout::read(host);
    // SAFETY: as above.
    unsafe { start(host.as_v1(), Some(about), &API_V3) }
}

/// # Safety
/// `host` is the engine's host record, valid for the process lifetime.
unsafe fn start(
    host: &'static abi::HostV1,
    about: Option<abi::HostAbout>,
    api: &'static abi::CompanionV1,
) -> *const abi::CompanionV1 {
    if let Some(about) = &about {
        log(
            host,
            2,
            &format!(
                "palmhook-companion: hosted by {} {} (capabilities {:#x})",
                about.name, about.version, about.capabilities
            ),
        );
    }
    if hex(&host.build_blake3) != XBOX_1_0_2_1_BLAKE3 {
        log(host, 0, "palmhook-companion: unsupported build; declining");
        return std::ptr::null();
    }
    let settings = match settings_from_env() {
        Ok(settings) => settings,
        Err(message) => {
            log(host, 0, &format!("palmhook-companion: {message}"));
            return std::ptr::null();
        }
    };
    // SAFETY: the engine describes its mapped image.
    let (verified, failed) =
        unsafe { verify_wrappers(host.image_base as usize, host.image_size as usize) };
    let report = Report {
        mode: settings.mode.name().into(),
        verified_wrappers: verified.len(),
        failed_wrappers: failed.clone(),
        mutation: settings.mutation == palmhook::scarlett::MutationPolicy::Allow,
        host: about.clone(),
        ..Report::default()
    };
    log(
        host,
        2,
        &format!(
            "palmhook-companion: {} wrappers verified, {} failed {:?}",
            verified.len(),
            failed.len(),
            failed
        ),
    );
    let backend = ScarlettBackend::new(HostInvoker(host), verified, settings.mutation);
    let published = Arc::new(Mutex::new(report.to_json()));
    let mut runtime = Runtime::new(backend, settings.mode, report, Arc::clone(&published));
    if let Some(path) = &settings.record {
        match trace::Recorder::create(path) {
            Ok(recorder) => runtime.set_recorder(recorder),
            Err(error) => {
                log(
                    host,
                    0,
                    &format!("palmhook-companion: cannot record to {}: {error}", path.display()),
                );
                return std::ptr::null();
            }
        }
    }
    if GLOBAL
        .set(Global {
            runtime: Mutex::new(runtime),
        })
        .is_err()
    {
        return std::ptr::null();
    }
    if let Some(about) = about {
        let _ = HOST_ABOUT.set(about);
    }
    if let Some(path) = std::env::var_os("VI_COMPANION_LOG") {
        let _ = std::thread::Builder::new()
            .name("palmhook-companion-receipt".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let json = published.lock().map(|r| r.clone()).unwrap_or_default();
                    let partial = std::path::Path::new(&path).with_extension("partial");
                    if std::fs::write(&partial, json).is_ok() {
                        let _ = std::fs::rename(&partial, &path);
                    }
                }
            });
    }
    api
}
