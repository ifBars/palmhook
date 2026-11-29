//! `export_mod!` against a fake host record: build check, ticks, overlay,
//! input capture and shutdown. No game code runs; the fake image is empty,
//! so no wrapper verifies and natives report themselves unavailable.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use palmhook::companion::{Host, Mod, Picture, Tick, abi};
use palmhook::scarlett::XBOX_1_0_2_1_BLAKE3;
use palmhook::{NativeContext, NativeError};

static TICKS: AtomicU64 = AtomicU64::new(0);
static SUBMITS: AtomicU32 = AtomicU32::new(0);
static HIDES: AtomicU32 = AtomicU32::new(0);
static CAPTURE: Mutex<Option<([u64; 4], u32)>> = Mutex::new(None);
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<Option<NativeError>> = Mutex::new(None);

struct Probe;

impl Mod for Probe {
    fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, tick: Tick) {
        TICKS.store(tick.sequence, Ordering::SeqCst);
        *LAST_ERROR.lock().unwrap() = game.player_ped_id().err();
        if tick.sequence == 1 {
            let mut picture = Picture::new(4, 2);
            picture.fill_rect(0, 0, 4, 2, [255, 255, 255, 255]);
            assert!(host.show(0, &picture, 10, 20));
            host.capture_input(&[0x75], 0x0001);
        }
    }

    fn shutdown(&mut self, host: &Host) {
        host.log_info("bye");
    }
}

palmhook::export_mod!("probe", Probe);

unsafe extern "C" fn call_wrapper(_rva: u32, _args: *mut u64, _results: *mut u64) -> i32 {
    -1
}
unsafe extern "C" fn log(_level: u32, text: *const u8, len: usize) {
    let text = unsafe { std::slice::from_raw_parts(text, len) };
    LOG.lock()
        .unwrap()
        .push(String::from_utf8_lossy(text).into_owned());
}
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn overlay_submit(
    _owner: u32,
    _layer: u32,
    pixels: *const u8,
    width: u32,
    height: u32,
    stride: u32,
    _x: i32,
    _y: i32,
) -> i32 {
    if pixels.is_null() {
        HIDES.fetch_add(1, Ordering::SeqCst);
    } else {
        assert_eq!((width, height, stride), (4, 2, 16));
        SUBMITS.fetch_add(1, Ordering::SeqCst);
    }
    0
}
unsafe extern "C" fn display_size(width: *mut u32, height: *mut u32) -> i32 {
    unsafe {
        *width = 1920;
        *height = 1080;
    }
    0
}
unsafe extern "C" fn input_capture(_owner: u32, keys: *const u64, pad: u32) -> i32 {
    let keys = unsafe { std::slice::from_raw_parts(keys, 4) };
    *CAPTURE.lock().unwrap() = Some(([keys[0], keys[1], keys[2], keys[3]], pad));
    0
}

fn blake3(hex: &str) -> [u8; 32] {
    let mut out = [0; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

fn host(build: [u8; 32]) -> &'static abi::HostV3 {
    const NAME: &str = "FakeRuntime";
    const VERSION: &str = "0.0.1";
    Box::leak(Box::new(abi::HostV3 {
        v2: abi::HostV2 {
            size: std::mem::size_of::<abi::HostV3>() as u32,
            version: 3,
            // Nothing is read: the image is too small for any wrapper.
            image_base: 0x1000,
            image_size: 0x10,
            build_blake3: build,
            call_wrapper,
            log,
            owner: 7,
            reserved: 0,
            overlay_submit,
            display_size,
            input_capture,
        },
        host_name: NAME.as_ptr(),
        host_name_len: NAME.len(),
        host_version: VERSION.as_ptr(),
        host_version_len: VERSION.len(),
        capabilities: abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE | abi::CAP_DISPLAY_SIZE,
    }))
}

#[test]
fn exported_mod_runs_through_the_abi() {
    // Another build: declined.
    let other = host([0xAB; 32]);
    assert!(unsafe { vi_companion_init_v3(other) }.is_null());
    assert!(
        LOG.lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("unsupported game build"))
    );
    // Null and old records: declined.
    assert!(unsafe { vi_companion_init_v3(std::ptr::null()) }.is_null());

    let good = host(blake3(XBOX_1_0_2_1_BLAKE3));
    let api = unsafe { vi_companion_init_v3(good) };
    assert!(!api.is_null());
    let api = unsafe { &*api };
    assert_eq!(api.version, 3);
    assert!(
        LOG.lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("probe: hosted by FakeRuntime 0.0.1"))
    );

    let tick = abi::TickV1 {
        size: 24,
        game_timer: 1000,
        sequence: 1,
        thread_id: 1,
        reserved: 0,
    };
    unsafe { (api.tick)(&tick) };
    assert_eq!(TICKS.load(Ordering::SeqCst), 1);
    assert_eq!(SUBMITS.load(Ordering::SeqCst), 1);
    // F6 is virtual key 0x75: bit 0x75 of word 1.
    assert_eq!(
        *CAPTURE.lock().unwrap(),
        Some(([0, 1 << (0x75 - 64), 0, 0], 1))
    );
    // No wrapper verified in the empty image.
    assert!(matches!(
        *LAST_ERROR.lock().unwrap(),
        Some(NativeError::Unavailable(_))
    ));

    unsafe { (api.shutdown)() };
    assert_eq!(HIDES.load(Ordering::SeqCst), 4);
    assert_eq!(*CAPTURE.lock().unwrap(), Some(([0; 4], 0)));
    assert!(LOG.lock().unwrap().iter().any(|l| l == "probe: bye"));

    // A second start in the same process is refused.
    assert!(unsafe { vi_companion_init_v3(good) }.is_null());
}
