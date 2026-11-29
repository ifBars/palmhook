//! End-to-end tick path in its own process (the hook is installed once per
//! process): a fake image holds two fake wrappers with the real build's
//! prologues, a fake game timer, and an in-process companion. No title runs.

use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};

use palmhook_host::sites::{ScriptHookSites, Site, XBOX_1_0_2_1};
use palmhook_host::{CompanionSource, HostInfo, Mode, NativeContext, abi, install};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
};

/// The wrappers' opening instructions, assembled by hand (the sites store only
/// their length and FNV-1a hash): push rsi; push rdi; push rbx; sub rsp, 0x30;
/// cmp dword [rcx+0x10], 0; mov rsi, rcx.
const TICK_PROLOGUE: [u8; 14] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
];
/// push rsi; sub rsp, 0x20; cmp dword [rcx+0x10], 0; mov rsi, rcx.
const TIMER_PROLOGUE: [u8; 12] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE,
];

const PED_RVA: u32 = 0x100;
const TIMER_RVA: u32 = 0x400;
const DATA_RVA: usize = 0x800;
const SIZE: usize = 0x1000;

/// PLAYER_PED_ID stand-in: the real 14-byte prologue, then it writes the
/// handle [42, 7] to the result cells.
fn ped_wrapper() -> Vec<u8> {
    let mut code = TICK_PROLOGUE.to_vec();
    code.extend([0x78, 0x13]); // js end
    code.extend([0x48, 0x8B, 0x46, 0x08]); // mov rax, [rsi+8]
    code.extend([0x48, 0xC7, 0x00, 0x2A, 0x00, 0x00, 0x00]); // mov qword [rax], 42
    code.extend([0x48, 0xC7, 0x40, 0x08, 0x07, 0x00, 0x00, 0x00]); // mov qword [rax+8], 7
    code.extend([0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3]); // end: epilogue
    code
}

/// GET_GAME_TIMER stand-in: the real prologue, then it returns the u32 at `timer`.
fn timer_wrapper(timer: usize) -> Vec<u8> {
    let mut code = TIMER_PROLOGUE.to_vec();
    code.extend([0x48, 0xB8]);
    code.extend((timer as u64).to_le_bytes()); // mov rax, timer
    code.extend([0x8B, 0x00]); // mov eax, [rax]
    code.extend([0x48, 0x8B, 0x4E, 0x08]); // mov rcx, [rsi+8]
    code.extend([0x48, 0x89, 0x01]); // mov [rcx], rax
    code.extend([0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]); // add rsp,0x20; pop rsi; ret
    code
}

static HOST: AtomicPtr<abi::HostV1> = AtomicPtr::new(std::ptr::null_mut());
static TICKS: AtomicU64 = AtomicU64::new(0);
static LAST_TIMER: AtomicU32 = AtomicU32::new(0);
static HANDLE_LO: AtomicU64 = AtomicU64::new(0);
static BAD_RVA_RESULT: AtomicI32 = AtomicI32::new(1);

unsafe extern "C" fn tick(info: *const abi::TickV1) {
    // SAFETY: the engine passes a valid record and kept the host record alive.
    let (info, host) = unsafe { (&*info, &*HOST.load(Ordering::SeqCst)) };
    TICKS.fetch_add(1, Ordering::SeqCst);
    LAST_TIMER.store(info.game_timer, Ordering::SeqCst);
    let mut args = [0_u64; abi::ARG_CELLS];
    let mut results = [0_u64; abi::RESULT_CELLS];
    // A nested PLAYER_PED_ID call goes through the detour without re-ticking.
    // SAFETY: valid buffers of the ABI's sizes.
    let status = unsafe { (host.call_wrapper)(PED_RVA, args.as_mut_ptr(), results.as_mut_ptr()) };
    assert_eq!(status, abi::CALL_OK);
    HANDLE_LO.store(results[0], Ordering::SeqCst);
    // SAFETY: as above; the RVA holds data, not a wrapper.
    let bad =
        unsafe { (host.call_wrapper)(DATA_RVA as u32, args.as_mut_ptr(), results.as_mut_ptr()) };
    BAD_RVA_RESULT.store(bad, Ordering::SeqCst);
}

unsafe extern "C" fn shutdown() {}

static COMPANION: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION,
    tick,
    shutdown,
};

unsafe extern "C" fn init(host: *const abi::HostV1) -> *const abi::CompanionV1 {
    HOST.store(host as *mut _, Ordering::SeqCst);
    &COMPANION
}

/// A second, version 2 companion: it ticks after the first and uses the
/// overlay and input capture.
static HOST2: AtomicPtr<abi::HostV2> = AtomicPtr::new(std::ptr::null_mut());
static TICKS2: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn tick2(_info: *const abi::TickV1) {
    // SAFETY: the engine keeps the host record alive.
    let host = unsafe { &*HOST2.load(Ordering::SeqCst) };
    TICKS2.fetch_add(1, Ordering::SeqCst);
    let pixels = [255_u8, 255, 255, 255];
    let mut keys = [0_u64; 4];
    keys[1] = 1 << (0x65 - 64);
    // SAFETY: a 1x1 picture and four key words, as the ABI asks.
    unsafe {
        assert_eq!(
            (host.overlay_submit)(host.owner, 0, pixels.as_ptr(), 1, 1, 4, 64, 72),
            0
        );
        assert_eq!((host.input_capture)(host.owner, keys.as_ptr(), 0x1000), 0);
    }
}

static COMPANION2: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION_2,
    tick: tick2,
    shutdown,
};

unsafe extern "C" fn init2(host: *const abi::HostV2) -> *const abi::CompanionV1 {
    HOST2.store(host as *mut _, Ordering::SeqCst);
    &COMPANION2
}

/// A third, version 3 companion: it only reads the host description.
static HOST3: AtomicPtr<abi::HostV3> = AtomicPtr::new(std::ptr::null_mut());
static TICKS3: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn tick3(_info: *const abi::TickV1) {
    TICKS3.fetch_add(1, Ordering::SeqCst);
}

static COMPANION3: abi::CompanionV1 = abi::CompanionV1 {
    size: std::mem::size_of::<abi::CompanionV1>() as u32,
    version: abi::VERSION_3,
    tick: tick3,
    shutdown,
};

unsafe extern "C" fn init3(host: *const abi::HostV3) -> *const abi::CompanionV1 {
    HOST3.store(host as *mut _, Ordering::SeqCst);
    &COMPANION3
}

/// A version 3 companion that answers with a version 2 record is refused.
unsafe extern "C" fn init3_wrong(_host: *const abi::HostV3) -> *const abi::CompanionV1 {
    &COMPANION2
}

const INFO: HostInfo = HostInfo {
    name: "Test runtime",
    version: "1.2.3",
    env_prefix: "PALMHOOK_TEST_TICK_",
    capabilities: abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE | (1 << 40),
};

fn text(ptr: *const u8, len: usize) -> &'static str {
    // SAFETY: the host's leaked UTF-8 text, followed by a zero byte.
    unsafe {
        assert_eq!(ptr.add(len).read(), 0, "text ends with a zero byte");
        std::str::from_utf8(std::slice::from_raw_parts(ptr, len)).unwrap()
    }
}

#[test]
fn the_companion_ticks_once_per_game_frame_on_the_calling_thread() {
    // SAFETY: a fresh read-write-execute block for the fake image.
    let base = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            SIZE,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        )
    } as usize;
    assert_ne!(base, 0);
    let timer = base + DATA_RVA + 0x100;
    let write = |rva: usize, bytes: &[u8]| {
        // SAFETY: inside the block.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (base + rva) as *mut u8, bytes.len())
        }
    };
    write(PED_RVA as usize, &ped_wrapper());
    write(TIMER_RVA as usize, &timer_wrapper(timer));
    let set_timer = |value: u32| unsafe { (timer as *mut u32).write_volatile(value) };

    let sites: &'static ScriptHookSites = Box::leak(Box::new(ScriptHookSites {
        blake3: XBOX_1_0_2_1.blake3,
        label: "fake image",
        tick: Site {
            rva: PED_RVA,
            ..XBOX_1_0_2_1.tick
        },
        timer: Site {
            rva: TIMER_RVA,
            ..XBOX_1_0_2_1.timer
        },
    }));
    // SAFETY: the fake image is ours and nothing executes it yet.
    unsafe {
        install(
            &INFO,
            base,
            SIZE,
            sites,
            Mode::Tick,
            vec![
                CompanionSource::Init(init),
                CompanionSource::InitV2(init2),
                CompanionSource::InitV3(init3_wrong),
                CompanionSource::InitV3(init3),
            ],
            None,
        )
    }
    .unwrap();

    type Wrapper = unsafe extern "win64" fn(*mut NativeContext);
    // SAFETY: the detoured fake wrapper keeps the wrapper ABI.
    let player_ped_id: Wrapper = unsafe { std::mem::transmute(base + PED_RVA as usize) };
    let call = || {
        let mut args = [0_u64; abi::ARG_CELLS];
        let mut results = [0_u64; abi::RESULT_CELLS];
        let mut ctx = NativeContext::new(args.as_mut_ptr(), results.as_mut_ptr());
        // SAFETY: a title-style call with valid buffers.
        unsafe { player_ped_id(&mut ctx) };
        results
    };

    set_timer(1000);
    assert_eq!(call()[..2], [42, 7], "the title still gets its result");
    assert_eq!(TICKS.load(Ordering::SeqCst), 1);
    assert_eq!(LAST_TIMER.load(Ordering::SeqCst), 1000);
    assert_eq!(
        HANDLE_LO.load(Ordering::SeqCst),
        42,
        "companion called a wrapper"
    );
    assert_eq!(BAD_RVA_RESULT.load(Ordering::SeqCst), abi::CALL_BAD_WRAPPER);

    call();
    call();
    assert_eq!(
        TICKS.load(Ordering::SeqCst),
        1,
        "same game frame, no new tick"
    );
    set_timer(1033);
    call();
    assert_eq!(TICKS.load(Ordering::SeqCst), 2);
    assert_eq!(
        TICKS2.load(Ordering::SeqCst),
        2,
        "every companion ticks each frame"
    );
    assert_eq!(TICKS3.load(Ordering::SeqCst), 2);

    // The version 3 companion is owner 4 (owner 3 declined by answering
    // with the wrong version) and sees the runtime's description; unknown
    // capability bits never reach it.
    // SAFETY: the host record outlives the process.
    let host3 = unsafe { &*HOST3.load(Ordering::SeqCst) };
    assert_eq!((host3.version, host3.owner), (abi::VERSION_3, 4));
    assert_eq!(host3.size as usize, std::mem::size_of::<abi::HostV3>());
    assert_eq!(text(host3.host_name, host3.host_name_len), "Test runtime");
    assert_eq!(text(host3.host_version, host3.host_version_len), "1.2.3");
    assert_eq!(
        host3.capabilities,
        abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE
    );
    assert_eq!(host3.image_base, base as u64);

    // The version 2 companion is owner 2; its picture and capture are shared.
    // SAFETY: the host record outlives the process.
    let host2 = unsafe { &*HOST2.load(Ordering::SeqCst) };
    assert_eq!((host2.version, host2.owner), (abi::VERSION_2, 2));
    let shown = palmhook_host::overlay::current();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].owner, shown[0].x, shown[0].y, shown[0].width),
        (2, 64, 72, 1)
    );
    assert!(palmhook_host::capture::key(0x65));
    assert_eq!(palmhook_host::capture::pad_buttons(), 0x1000);
    let (mut w, mut h) = (0, 0);
    // SAFETY: room for both answers.
    assert_eq!(
        unsafe { (host2.display_size)(&mut w, &mut h) },
        -1,
        "nothing presented yet"
    );
    palmhook_host::overlay::set_display_size(1920, 1080);
    assert_eq!(unsafe { (host2.display_size)(&mut w, &mut h) }, 0);
    assert_eq!((w, h), (1920, 1080));
    palmhook_host::shutdown();
    assert!(
        palmhook_host::overlay::current().is_empty(),
        "shutdown hides what mods showed"
    );
    assert_eq!(
        palmhook_host::capture::pad_buttons(),
        0,
        "and releases their inputs"
    );

    // Outside a tick the companion cannot call into the title.
    // SAFETY: the host record outlives the process.
    let host = unsafe { &*HOST.load(Ordering::SeqCst) };
    let mut args = [0_u64; abi::ARG_CELLS];
    let mut results = [0_u64; abi::RESULT_CELLS];
    let status = unsafe { (host.call_wrapper)(PED_RVA, args.as_mut_ptr(), results.as_mut_ptr()) };
    assert_eq!(status, abi::CALL_WRONG_PHASE);
    assert_eq!(host.image_base, base as u64);
    assert_eq!(host.build_blake3[0], 0xB9);
}
