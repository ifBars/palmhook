//! The few things that need the operating system: which processes run, an
//! executable's file version, opening a link, and whether the console window
//! closes when the installer exits.
//!
//! None of it needs administrator rights. On systems other than Windows the
//! functions answer "unknown", so the crate still builds and its tests run.

use std::path::{Path, PathBuf};

/// Which of these executables are running now, by file name.
///
/// A process counts when its image is one of the given files. A process with
/// the same file name whose image path cannot be read counts too, to be safe;
/// one that runs from another folder (a second copy of the runtime) does not.
pub fn running(paths: &[PathBuf]) -> Vec<String> {
    imp::running(paths)
}

/// The file version from the executable's version resource, such as `0.5.7.0`.
/// Many runtime builds carry none.
pub fn file_version(path: &Path) -> Option<String> {
    imp::file_version(path)
}

/// Opens a link in the default browser. False when that did not work.
pub fn open_url(url: &str) -> bool {
    imp::open_url(url)
}

/// True when the console belongs to this process alone: it was started by a
/// double click or a drop, and the window closes at exit.
pub fn owns_console() -> bool {
    imp::owns_console()
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::ffi::c_void;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows_sys::Win32::System::Console::GetConsoleProcessList;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// The full path of a process's image, when this user may ask for it.
    fn image_path(pid: u32) -> Option<PathBuf> {
        // SAFETY: OpenProcess takes no pointers; the handle is checked and
        // closed below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; 1 << 15];
        let mut len = buffer.len() as u32;
        // SAFETY: `buffer` has `len` elements and `len` is a valid in/out pointer.
        let ok = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) };
        // SAFETY: `process` is a handle this function opened.
        unsafe { CloseHandle(process) };
        (ok != 0).then(|| PathBuf::from(OsString::from_wide(&buffer[..len as usize])))
    }

    fn same_file(a: &Path, b: &Path) -> bool {
        let resolve = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        resolve(a)
            .to_string_lossy()
            .eq_ignore_ascii_case(&resolve(b).to_string_lossy())
    }

    pub fn running(paths: &[PathBuf]) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        // SAFETY: a process snapshot takes no pointers; the handle is checked
        // and closed below.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        // SAFETY: PROCESSENTRY32W is plain data, valid when zeroed.
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: `entry` is a valid PROCESSENTRY32W with dwSize set, and
        // `snapshot` is a live snapshot handle.
        let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let named: Vec<&PathBuf> = paths
                .iter()
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name))
                })
                .collect();
            if !named.is_empty() && !found.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
                let ours = match image_path(entry.th32ProcessID) {
                    Some(image) => named.iter().any(|p| same_file(p, &image)),
                    None => true,
                };
                if ours {
                    found.push(name);
                }
            }
            // SAFETY: as for Process32FirstW.
            more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
        }
        // SAFETY: `snapshot` is a handle this function opened.
        unsafe { CloseHandle(snapshot) };
        found
    }

    pub fn file_version(path: &Path) -> Option<String> {
        let path = wide(path.as_os_str());
        let mut ignored = 0u32;
        // SAFETY: `path` is NUL-terminated and `ignored` is a valid out pointer.
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), &mut ignored) };
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: `data` has the `size` bytes the call may write.
        if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
            return None;
        }
        let root = wide(std::ffi::OsStr::new("\\"));
        let mut info: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: `data` holds a version block from GetFileVersionInfoW; the
        // out pointers are valid. `info` points into `data`.
        let ok =
            unsafe { VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) };
        if ok == 0 || info.is_null() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        // SAFETY: VerQueryValueW returned at least one VS_FIXEDFILEINFO at
        // `info`, inside `data`, which is still alive. The read is unaligned
        // because `data` is a byte buffer.
        let fixed = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        let (ms, ls) = (fixed.dwFileVersionMS, fixed.dwFileVersionLS);
        if ms == 0 && ls == 0 {
            return None;
        }
        Some(format!(
            "{}.{}.{}.{}",
            ms >> 16,
            ms & 0xffff,
            ls >> 16,
            ls & 0xffff
        ))
    }

    pub fn open_url(url: &str) -> bool {
        // Only ever a link to the project's own issue form.
        if !url.starts_with("https://") {
            return false;
        }
        let verb = wide(std::ffi::OsStr::new("open"));
        let url = wide(std::ffi::OsStr::new(url));
        // SAFETY: both strings are NUL-terminated and outlive the call; the
        // other pointers may be null.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW reports success as a value above 32.
        result as usize > 32
    }

    pub fn owns_console() -> bool {
        let mut ids = [0u32; 2];
        // SAFETY: `ids` has room for the two entries asked for.
        unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::{Path, PathBuf};

    pub fn running(_paths: &[PathBuf]) -> Vec<String> {
        Vec::new()
    }

    pub fn file_version(_path: &Path) -> Option<String> {
        None
    }

    pub fn open_url(_url: &str) -> bool {
        false
    }

    pub fn owns_console() -> bool {
        false
    }
}
