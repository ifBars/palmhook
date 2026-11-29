//! Palmhook as one DLL in VIctory-NVIDIA's mods folder (`%LOCALAPPDATA%\victory\mods`), with
//! no rebuilt runtime: the runtime loads this DLL and calls its `victory_mod_*` exports at the
//! moments the Palmhook adapter patch otherwise wires in (prototype for the upstream proposal).
//!
//! - `victory_mod_title_ready`: install the script hook on the mapped title
//!   ([`palmhook_host::install`]) and start the companions.
//! - `victory_mod_present`: draw the companions' pictures over the frame
//!   ([`palmhook_overlay_d3d12::ModLayer`]) with the device, list and memory the runtime lends.
//! - `victory_mod_captured`: the keys and pad buttons the companions take
//!   ([`palmhook_host::capture`]).
//! - `victory_mod_title_exited`: stop them ([`palmhook_host::shutdown`]).
//!
//! The companions (`palmhook_menu.dll`, `palmhook_lua.dll`, ...) live in a `palmhook` folder
//! beside this DLL: the runtime loads every DLL at the top of its mods folder itself, so they
//! must not be there. `PALMHOOK_MODS_DIR` or `VICTORY_MODS_DIR` names another folder, and the
//! other host settings (`VICTORY_SCRIPT_HOOK`, `VICTORY_COMPANION`, `VICTORY_SCRIPT_HOOK_LOG`)
//! work as they do with the adapter.

#![cfg(windows)]

use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::Mutex;

use palmhook_host::{CompanionSource, HostInfo, Mode, abi};
use palmhook_overlay_d3d12::{ModLayer, OverlayTarget};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::core::{Interface, PCWSTR};

/// VIctory-NVIDIA, as version 3 companions see it.
const HOST: HostInfo = HostInfo {
    name: "VIctory-NVIDIA",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "VICTORY_",
    capabilities: abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE | abi::CAP_DISPLAY_SIZE,
};

/// `VictoryTitle` (the runtime's `victory_gpu::mods::Title`).
#[repr(C)]
pub struct Title {
    size: u32,
    base: usize,
    image_size: usize,
    blake3: *const c_char,
}

/// `VictoryPresent` (the runtime's `victory_gpu::mods::Present`).
#[repr(C)]
pub struct Present {
    size: u32,
    width: u32,
    height: u32,
    format: u32,
    state: u32,
    device: *mut c_void,
    list: *mut c_void,
    back: *mut c_void,
    host: *const c_void,
    keep: unsafe extern "C" fn(*const c_void, *mut c_void),
    rtv: unsafe extern "C" fn(*const c_void, *mut c_void) -> usize,
    upload: unsafe extern "C" fn(*const c_void, u64, *mut *mut c_void, *mut *mut u8) -> bool,
}

/// `VictoryCaptured` (the runtime's `victory_gpu::mods::Captured`).
#[repr(C)]
pub struct Captured {
    size: u32,
    pad_buttons: u16,
    keys: [u8; 32],
}

/// The folder of this DLL.
fn own_folder() -> Option<PathBuf> {
    let mut module = HMODULE::default();
    let mut name = [0u16; 1024];
    // SAFETY: an address inside this DLL; a buffer of the given size.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_folder as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        let len = GetModuleFileNameW(Some(module), &mut name) as usize;
        PathBuf::from(String::from_utf16_lossy(&name[..len]))
            .parent()
            .map(Into::into)
    }
}

/// The companions: the mods folder's DLLs, then `VICTORY_COMPANION`'s.
fn companions() -> Vec<CompanionSource> {
    let dir = HOST
        .var_os("MODS_DIR")
        .map(|(_, dir)| PathBuf::from(dir))
        .or_else(|| own_folder().map(|f| f.join("palmhook")));
    let mut dlls = dir.map(|d| palmhook_host::mods_in(&d)).unwrap_or_default();
    if let Some((_, list)) = HOST.var_os("COMPANION") {
        for part in list
            .to_string_lossy()
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let path = PathBuf::from(part);
            if !dlls.contains(&path) {
                dlls.push(path);
            }
        }
    }
    dlls.into_iter().map(CompanionSource::Dll).collect()
}

fn install(base: usize, size: usize, blake3: &str) -> anyhow::Result<Option<Mode>> {
    let companions = companions();
    let mode = match HOST
        .var_os("SCRIPT_HOOK")
        .map(|(_, v)| v.to_string_lossy().into_owned())
        .as_deref()
    {
        Some("0") => return Ok(None),
        None if companions.is_empty() => return Ok(None),
        None | Some("tick") => Mode::Tick,
        Some("observe") => Mode::Observe,
        Some(other) => anyhow::bail!("VICTORY_SCRIPT_HOOK={other}: expected observe or tick"),
    };
    let Some(sites) = palmhook_host::sites::for_build(blake3) else {
        anyhow::bail!("build {blake3} has no script hook sites");
    };
    let companions = if mode == Mode::Observe {
        Vec::new()
    } else {
        companions
    };
    let log = HOST
        .var_os("SCRIPT_HOOK_LOG")
        .map(|(_, v)| PathBuf::from(v));
    // SAFETY: the runtime calls `victory_mod_title_ready` with the mapped title, imports bound,
    // before any of its code runs.
    unsafe { palmhook_host::install(&HOST, base, size, sites, mode, companions, log)? };
    Ok(Some(mode))
}

/// # Safety
/// The runtime's call: `title` describes the mapped title, which has not run yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn victory_mod_title_ready(title: *const Title) {
    // SAFETY: per this function's contract.
    let title = unsafe { &*title };
    if (title.size as usize) < size_of::<Title>() {
        eprintln!("palmhook: the runtime's VictoryTitle is older than this DLL; mods stay off");
        return;
    }
    // SAFETY: a NUL-terminated hex string the runtime keeps for the call.
    let blake3 = unsafe { CStr::from_ptr(title.blake3) }.to_string_lossy();
    match install(title.base, title.image_size, &blake3) {
        Ok(Some(mode)) => println!("palmhook       {mode:?} through the mods folder"),
        Ok(None) => {
            println!("palmhook       no companions in the palmhook folder: nothing installed")
        }
        Err(e) => eprintln!("palmhook       not installed: {e:#}"),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn victory_mod_title_exited(_code: u32) {
    palmhook_host::shutdown();
}

/// The runtime's present, as the shared overlay sees it.
struct Target<'a> {
    present: &'a Present,
    device: &'a ID3D12Device,
    list: &'a ID3D12GraphicsCommandList,
}

impl OverlayTarget for Target<'_> {
    fn device(&self) -> &ID3D12Device {
        self.device
    }

    fn list(&self) -> &ID3D12GraphicsCommandList {
        self.list
    }

    fn keep(&self, resource: &ID3D12Resource) {
        // SAFETY: the runtime's function and host for this present; a live resource.
        unsafe { (self.present.keep)(self.present.host, resource.as_raw()) }
    }

    fn rtv(&self, back: &ID3D12Resource) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: as above.
        D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: unsafe { (self.present.rtv)(self.present.host, back.as_raw()) },
        }
    }

    fn upload(&self, bytes: u64) -> Option<(ID3D12Resource, *mut u8)> {
        let (mut resource, mut data) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: as above, with two writable slots.
        if !unsafe { (self.present.upload)(self.present.host, bytes, &mut resource, &mut data) } {
            return None;
        }
        // SAFETY: a live resource the runtime lent; cloned, so this one holds its own reference.
        unsafe { ID3D12Resource::from_raw_borrowed(&resource) }
            .cloned()
            .map(|r| (r, data))
    }
}

static LAYER: Mutex<Option<ModLayer>> = Mutex::new(None);

/// # Safety
/// The runtime's call: `present` and the objects it names are live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn victory_mod_present(present: *const Present) {
    // SAFETY: per this function's contract.
    let present = unsafe { &*present };
    if (present.size as usize) < size_of::<Present>() {
        return;
    }
    // SAFETY: borrowed COM pointers, live for the call.
    let (device, list, back) = unsafe {
        (
            ID3D12Device::from_raw_borrowed(&present.device),
            ID3D12GraphicsCommandList::from_raw_borrowed(&present.list),
            ID3D12Resource::from_raw_borrowed(&present.back),
        )
    };
    let (Some(device), Some(list), Some(back)) = (device, list, back) else {
        return;
    };
    let state = D3D12_RESOURCE_STATES(present.state as i32);
    let mut layer = LAYER.lock().unwrap_or_else(|e| e.into_inner());
    layer.get_or_insert_with(ModLayer::new).draw(
        &Target {
            present,
            device,
            list,
        },
        back,
        (present.width, present.height),
        DXGI_FORMAT(present.format as i32),
        (state, state),
    );
}

/// # Safety
/// The runtime's call: `out` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn victory_mod_captured(out: *mut Captured) {
    // SAFETY: per this function's contract.
    let out = unsafe { &mut *out };
    if (out.size as usize) < size_of::<Captured>() {
        return;
    }
    out.pad_buttons |= palmhook_host::capture::pad_buttons();
    for vk in 0..=255u8 {
        if palmhook_host::capture::key(vk) {
            out.keys[usize::from(vk / 8)] |= 1 << (vk % 8);
        }
    }
}
