//! Loads a real companion DLL across the C ABI against a fake image. Skipped
//! unless `PALMHOOK_TEST_COMPANION` (or `SCARLETT_TEST_COMPANION`) names the DLL (for example the
//! `palmhook-companion` release build). No title runs. In the fake image no profiled
//! wrapper exists, so the companion must start, tick, and refuse every native.

use std::path::PathBuf;

use palmhook_host::sites::{ScriptHookSites, Site, XBOX_1_0_2_1};
use palmhook_host::{CompanionSource, HostInfo, Mode, NativeContext, abi, install, shutdown};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
};

const PED_RVA: u32 = 0x100;
const TIMER_RVA: u32 = 0x400;
const SIZE: usize = 0x1000;

#[test]
fn a_real_companion_loads_ticks_and_refuses_unverified_wrappers() {
    let Some(dll) = ["PALMHOOK_TEST_COMPANION", "SCARLETT_TEST_COMPANION"]
        .into_iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
    else {
        eprintln!("PALMHOOK_TEST_COMPANION not set; skipping");
        return;
    };
    let receipt =
        std::env::temp_dir().join(format!("companion-dll-test-{}.json", std::process::id()));
    // SAFETY: set before any other thread exists in this test process.
    unsafe {
        std::env::set_var("VI_COMPANION_LOG", &receipt);
        std::env::remove_var("VI_COMPANION_MODE");
        std::env::remove_var("VI_COMPANION_MUTATION");
    }
    // SAFETY: a fresh block for the fake image.
    let base = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            SIZE,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        )
    } as usize;
    let timer = base + 0x900;
    let mut ped = XBOX_1_0_2_1.tick.prologue.to_vec();
    ped.extend([0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3]);
    let mut clock = XBOX_1_0_2_1.timer.prologue.to_vec();
    clock.extend([0x48, 0xB8]);
    clock.extend((timer as u64).to_le_bytes());
    clock.extend([0x8B, 0x00, 0x48, 0x8B, 0x4E, 0x08, 0x48, 0x89, 0x01]);
    clock.extend([0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]);
    // SAFETY: inside the block.
    unsafe {
        std::ptr::copy_nonoverlapping(
            ped.as_ptr(),
            (base + PED_RVA as usize) as *mut u8,
            ped.len(),
        );
        std::ptr::copy_nonoverlapping(
            clock.as_ptr(),
            (base + TIMER_RVA as usize) as *mut u8,
            clock.len(),
        );
    }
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
    // SAFETY: our fake image; nothing executes it yet.
    unsafe {
        install(
            &HostInfo {
                name: "Test runtime",
                version: "0",
                env_prefix: "PALMHOOK_TEST_DLL_",
                capabilities: abi::CAP_KNOWN,
            },
            base,
            SIZE,
            sites,
            Mode::Tick,
            vec![CompanionSource::Dll(dll)],
            None,
        )
    }
    .unwrap();

    type Wrapper = unsafe extern "win64" fn(*mut NativeContext);
    // SAFETY: the detoured fake wrapper keeps the wrapper ABI.
    let call: Wrapper = unsafe { std::mem::transmute(base + PED_RVA as usize) };
    for frame in 1..=3_u32 {
        // SAFETY: writing the fake timer.
        unsafe { (timer as *mut u32).write_volatile(frame * 33) };
        let mut args = [0_u64; abi::ARG_CELLS];
        let mut results = [0_u64; abi::RESULT_CELLS];
        let mut ctx = NativeContext::new(args.as_mut_ptr(), results.as_mut_ptr());
        // SAFETY: a title-style call.
        unsafe { call(&mut ctx) };
    }
    shutdown();
    let json = std::fs::read_to_string(&receipt).expect("companion wrote its receipt at shutdown");
    let _ = std::fs::remove_file(&receipt);
    assert!(json.contains("\"ticks\":3"), "{json}");
    assert!(json.contains("\"verified_wrappers\":0"), "{json}");
    assert!(json.contains("unavailable"), "{json}");
    assert!(json.contains("\"mode\":\"observe\""), "{json}");
    // A version 3 companion records the runtime hosting it.
    assert!(json.contains("\"name\":\"Test runtime\""), "{json}");
}
