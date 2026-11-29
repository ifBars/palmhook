//! A minimal inline detour for functions whose leading instructions are known.
//!
//! The target's first bytes must equal a recorded prologue made of whole,
//! position-independent instructions (no RIP-relative operands, no relative
//! branches). Those bytes are copied into a trampoline followed by an
//! absolute jump back, and the target starts with an absolute jump to the
//! hook. Absolute jumps (`jmp [rip+0]; dq addr`, 14 bytes) avoid any need for
//! the trampoline to sit within 2 GiB of the image. Installation happens
//! before title code runs, so no thread can be executing the patched bytes.

use std::ffi::c_void;

use anyhow::{Result, bail};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// `jmp qword [rip+0]` followed by the 8-byte destination.
pub const JUMP_LEN: usize = 14;

fn absolute_jump(to: usize) -> [u8; JUMP_LEN] {
    let mut code = [0_u8; JUMP_LEN];
    code[..6].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code[6..].copy_from_slice(&(to as u64).to_le_bytes());
    code
}

/// An installed detour. Dropping it leaves the patch in place: title threads
/// may still be inside the trampoline until the process ends.
pub struct Detour {
    target: usize,
    trampoline: usize,
    original: Vec<u8>,
}

impl Detour {
    /// Redirect `target` to `hook`.
    ///
    /// # Safety
    /// `target` must point at executable code whose first `prologue.len()`
    /// bytes are whole, position-independent instructions, no thread may be
    /// executing them, and `hook` must have the target's signature.
    pub unsafe fn install(target: usize, prologue: &[u8], hook: usize) -> Result<Self> {
        if prologue.len() < JUMP_LEN {
            bail!(
                "prologue of {} bytes cannot hold a {JUMP_LEN}-byte jump",
                prologue.len()
            );
        }
        // SAFETY: the caller guarantees `target` is mapped code at least this long.
        let current = unsafe { std::slice::from_raw_parts(target as *const u8, prologue.len()) };
        if current != prologue {
            bail!(
                "bytes at {target:#x} differ from the recorded prologue ({:02x?} != {:02x?})",
                current,
                prologue
            );
        }
        let trampoline = Trampoline::build(prologue, target + prologue.len())?;
        let mut patch = absolute_jump(hook).to_vec();
        patch.resize(prologue.len(), 0xCC); // int3 over the relocated remainder
        // SAFETY: verified bytes at `target`; nothing executes them yet.
        unsafe { write_code(target, &patch)? };
        let address = trampoline.into_raw();
        Ok(Self {
            target,
            trampoline: address,
            original: prologue.to_vec(),
        })
    }

    /// Address that runs the original function.
    pub fn trampoline(&self) -> usize {
        self.trampoline
    }

    pub fn target(&self) -> usize {
        self.target
    }

    /// Put the original bytes back. The trampoline stays allocated.
    ///
    /// # Safety
    /// No thread may be executing the patched bytes or about to call them.
    pub unsafe fn remove(self) -> Result<()> {
        // SAFETY: the caller guarantees exclusivity; these are our own bytes.
        unsafe { write_code(self.target, &self.original) }
    }
}

/// Executable copy of the prologue plus a jump back.
struct Trampoline(usize);

impl Trampoline {
    fn build(prologue: &[u8], resume: usize) -> Result<Self> {
        let size = 4096;
        // SAFETY: a fresh private allocation.
        let page = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                size,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if page.is_null() {
            bail!(
                "VirtualAlloc(trampoline) failed: {}",
                std::io::Error::last_os_error()
            );
        }
        let mut code = prologue.to_vec();
        code.extend_from_slice(&absolute_jump(resume));
        // SAFETY: the page is writable and larger than `code`.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len()) };
        let mut old = 0;
        // SAFETY: our page; it becomes read-execute only.
        let ok = unsafe { VirtualProtect(page, size, PAGE_EXECUTE_READ, &mut old) };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            // SAFETY: releasing our own allocation.
            unsafe { VirtualFree(page, 0, MEM_RELEASE) };
            bail!("VirtualProtect(trampoline) failed: {error}");
        }
        // SAFETY: flushing our own code.
        unsafe { FlushInstructionCache(GetCurrentProcess(), page, code.len()) };
        Ok(Self(page as usize))
    }

    fn into_raw(self) -> usize {
        self.0
    }
}

/// # Safety
/// `at..at+bytes.len()` is mapped code no thread is executing.
unsafe fn write_code(at: usize, bytes: &[u8]) -> Result<()> {
    let mut old = 0;
    // SAFETY: per the caller.
    if unsafe {
        VirtualProtect(
            at as *const c_void,
            bytes.len(),
            PAGE_EXECUTE_READWRITE,
            &mut old,
        )
    } == 0
    {
        bail!(
            "VirtualProtect({at:#x}) failed: {}",
            std::io::Error::last_os_error()
        );
    }
    // SAFETY: writable now.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
    // SAFETY: restoring the protection we changed and flushing what we wrote.
    unsafe {
        VirtualProtect(at as *const c_void, bytes.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const c_void, bytes.len());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A stand-in for a native wrapper with `PLAYER_PED_ID`'s exact 14-byte
    /// prologue. It returns `[rsi]` (the context's first field) when the
    /// status at `[rcx+0x10]` is non-negative and 7 otherwise, so a broken
    /// relocation or lost flags change the result.
    pub(crate) const WRAPPER: &[u8] = &[
        0x56, 0x57, 0x53, 0x48, 0x83, 0xEC,
        0x30, // push rsi; push rdi; push rbx; sub rsp,0x30
        0x83, 0x79, 0x10, 0x00, // cmp dword [rcx+0x10], 0
        0x48, 0x89, 0xCE, // mov rsi, rcx
        0x78, 0x0B, // js +11
        0x48, 0x8B, 0x06, // mov rax, [rsi]
        0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3, // add rsp,0x30; pop rbx/rdi/rsi; ret
        0xB8, 0x07, 0x00, 0x00, 0x00, // mov eax, 7
        0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3,
    ];

    #[repr(C)]
    pub(crate) struct Context {
        pub value: u64,
        pub results: u64,
        pub status: i32,
    }

    pub(crate) struct Code(pub usize);

    impl Code {
        pub fn new(bytes: &[u8]) -> Self {
            // SAFETY: fresh allocation, filled then made executable.
            unsafe {
                let page = VirtualAlloc(
                    std::ptr::null(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                );
                assert!(!page.is_null());
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), page.cast::<u8>(), bytes.len());
                FlushInstructionCache(GetCurrentProcess(), page, bytes.len());
                Self(page as usize)
            }
        }
    }

    type Wrapper = unsafe extern "win64" fn(*mut Context) -> u64;

    static TRAMPOLINE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    unsafe extern "win64" fn hook(ctx: *mut Context) -> u64 {
        // SAFETY: set before the target is called.
        let original: Wrapper =
            unsafe { std::mem::transmute(TRAMPOLINE.load(std::sync::atomic::Ordering::SeqCst)) };
        // SAFETY: same arguments as the hooked call.
        (unsafe { original(ctx) }) + 100
    }

    #[test]
    fn detour_runs_the_hook_and_the_relocated_original() {
        let code = Code::new(WRAPPER);
        // SAFETY: our own code page, not executing.
        let detour =
            unsafe { Detour::install(code.0, &WRAPPER[..14], hook as *const () as usize) }.unwrap();
        TRAMPOLINE.store(detour.trampoline(), std::sync::atomic::Ordering::SeqCst);
        // SAFETY: the target keeps the wrapper's signature.
        let call: Wrapper = unsafe { std::mem::transmute(code.0) };
        let mut ctx = Context {
            value: 5,
            results: 0,
            status: 0,
        };
        assert_eq!(unsafe { call(&mut ctx) }, 105);
        ctx.status = -1;
        assert_eq!(
            unsafe { call(&mut ctx) },
            107,
            "flags from cmp survive the jump back"
        );
        // SAFETY: no thread is inside it.
        unsafe { detour.remove() }.unwrap();
        ctx.status = 0;
        assert_eq!(unsafe { call(&mut ctx) }, 5);
    }

    #[test]
    fn mismatched_or_short_prologues_are_refused() {
        let code = Code::new(WRAPPER);
        let mut other = WRAPPER[..14].to_vec();
        other[6] = 0x40;
        // SAFETY: refused before anything is written.
        assert!(unsafe { Detour::install(code.0, &other, hook as *const () as usize) }.is_err());
        assert!(
            unsafe { Detour::install(code.0, &WRAPPER[..7], hook as *const () as usize) }.is_err()
        );
        let call: Wrapper = unsafe { std::mem::transmute(code.0) };
        let mut ctx = Context {
            value: 9,
            results: 0,
            status: 0,
        };
        assert_eq!(unsafe { call(&mut ctx) }, 9, "target untouched");
    }
}
