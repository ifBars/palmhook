# Add Palmhook to a runtime

Palmhook works through a Windows x64 companion ABI. A runtime built from scratch can use the same menu and Lua DLLs as ScarlettPort and VIctory-NVIDIA. The current companions verify the title executable against a supported profile before enabling native calls.

Not using VIctory? [Open a request for your runtime](request-a-runtime.md).

## Choose an integration path

- **Use the shared Rust host.** Link `palmhook-host` for the script hook, native dispatch and companion loading. If your renderer uses D3D12, link `palmhook-overlay-d3d12` for drawing. Both crates are GPL-3.0-or-later.
- **Implement the companion ABI in your runtime.** Use this path if you already have a script tick or mod loader, use another language, or want to own the integration. Any graphics backend that can composite the ABI's RGBA8 overlays can draw the menu.

## Use the shared host

Check out Palmhook beside your runtime and add path dependencies. Adjust the paths relative to your manifest and pin the Palmhook source revision in your build.

```toml
palmhook-host = { path = "../palmhook/crates/palmhook-host" }
palmhook-overlay-d3d12 = { path = "../palmhook/crates/palmhook-overlay-d3d12" }
```

The existing [adapter patches](../../adapters/README.md) show where the reference runtimes call each of the four integration points below.

### 1. Install and shut down

After the title image is mapped, imports are bound and any write-site patches are applied, but before the title's main thread starts:

```rust
// SAFETY: the image is mapped and bound, and no title code has run.
unsafe { my_mods::install_from_env(image.base(), size, original_blake3_hex.as_str())? };
```

After the title's main thread exits:

```rust
my_mods::shutdown();
```

`build_blake3` is the BLAKE3 of the **original** executable, before your loader changes anything. Both reference runtimes already compute it (`prepared.original_hash` in their loaders). `install_from_env` returns an error when the hook is asked for but cannot be honoured (unknown build, changed bytes, no mod started). Both reference runtimes stop the launch then, so a run never claims a hook it does not have.

### 2. Overlay at present

Implement `palmhook_overlay_d3d12::OverlayTarget` over your D3D12 host and call the shared `ModLayer` just before `Present`:

```rust
impl palmhook_overlay_d3d12::OverlayTarget for Target<'_> {
    fn device(&self) -> &ID3D12Device;
    fn list(&self) -> &ID3D12GraphicsCommandList;        // the present's command list
    fn keep(&self, resource: &ID3D12Resource);           // keep alive until the list completes
    fn rtv(&self, back: &ID3D12Resource) -> D3D12_CPU_DESCRIPTOR_HANDLE;
    fn upload(&self, bytes: u64) -> Option<(ID3D12Resource, *mut u8)>;
}

// In your present path, with the back buffer in the copy-destination state:
mods.draw(&Target { host, list }, &back, (width, height), format, (COPY_DEST, COPY_DEST));
```

Draw after your frame captures, so recordings keep the game's own picture. With nothing shown, `draw` does one atomic load. See `crates/scarlett-gpu/src/host/modlayer.rs` in the ScarlettPort patch.

### 3. Input capture

Where your input layer reads XInput and the keyboard, drop what mods have captured (an open mod menu):

```rust
state.Gamepad.wButtons &= !palmhook_host::capture::pad_buttons();
// keys and mouse buttons:
keys.filter(|&vk| !palmhook_host::capture::key(vk))
```

Each check is an atomic load. See `gameinput.rs` in either patch.

### 4. The adapter crate

A small crate that names your runtime and its settings prefix:

```rust
use palmhook_host::abi;

pub const HOST: palmhook_host::HostInfo = palmhook_host::HostInfo {
    name: "MyRuntime",                       // shown to mods
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "MYRUNTIME_",                // MYRUNTIME_MODS_DIR, MYRUNTIME_SCRIPT_HOOK, ...
    capabilities: abi::CAP_OVERLAY | abi::CAP_INPUT_CAPTURE | abi::CAP_DISPLAY_SIZE,
};

pub unsafe fn install_from_env(base: usize, size: usize, build_blake3: &str)
    -> anyhow::Result<Option<palmhook_host::Mode>> {
    unsafe { palmhook_host::install_from_env(&HOST, base, size, build_blake3) }
}
pub use palmhook_host::shutdown;
```

Set only the capability bits you wired up. A mod that sees no overlay bit does not draw. Settings are read as `PALMHOOK_<NAME>` first, then with your prefix.

## Implement the companion ABI yourself

Use the [ABI v3 layouts and callbacks](../companion-abi.md) as the contract. Build the host around your existing map, tick and presentation paths.

1. Map the supported game image and compute the BLAKE3 of the original executable before your loader modifies it. Pass the mapped address, size and original digest in the host record. The companions read the mapped bytes and verify the wrapper signatures before calling them. This requires an image the DLL can read directly in the same Windows process.
2. Load the companion DLLs and call `vi_companion_init_v3`. Keep each host record and its identity strings alive. Validate the returned version and size and handle a null return as a declined load.
3. Dispatch the companion's `tick` on a game script thread, at most once per change of the game timer. Implement `call_wrapper` with the ABI's argument and result cells and return its defined error codes outside a valid tick. Translate the wrapper RVA using the mapped base and validate it before dispatch.
4. Start with read-only native calls. To support the full menu, implement overlay submission, report the presented size, and filter captured keyboard and controller input. Advertise the capabilities you implemented. If you support the Lua companion without an overlay, use its log for the self-test result.
5. Call `shutdown` after ticks stop and before unloading the DLLs. Release the companion's overlays and captured inputs.

## How the game build is identified

| Hash | Value | Used by |
| --- | --- | --- |
| BLAKE3 of the original executable | `b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93` | The host, to find its hook sites (`palmhook_host::sites::for_build`), and mods, which receive it in the host record and decline any other build |
| SHA-256 of the same file | `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993` | The Python verifiers and the documentation |

Before patching, the host also compares the bytes at its two hook sites with the recorded ones and refuses to hook if they differ.

## What to test

1. `cargo check --workspace --all-targets` in your runtime, and your own test suite.
2. With no `mods` folder and no settings: the runtime behaves exactly as before.
3. If you use the shared host, check that an invalid `<PREFIX>SCRIPT_HOOK` value reports the variable in its error.
4. With your runtime's loader, map the game executable and initialize the companion. Check that it reports your runtime's name and 1,430 verified wrappers with zero failures before the first tick. The `tests/real_image.rs` files in the adapter patches show how to do this with the shared host.
5. For D3D12, use the WARP readback test in the adapter as a reference. For another renderer, verify that it composites and clears a test overlay.
6. If you use the shared host, start with `<PREFIX>SCRIPT_HOOK=observe` and check the hook receipt. For the mod checks, enable normal ticking and leave `VI_COMPANION_MUTATION` unset.

7. Install the [Lua self-test](../lua.md) and set `PALMHOOK_LUA_LOG` to a fresh file. On the supported game build with the full host, expect `SELFTEST DONE 23/23`. Confirm the text appears in the game window when the host supports overlays. Open the menu with F4 and check that captured keys stay out of the game.

## Package a private or independent runtime

Once your runtime implements the ABI, build and distribute it through your own project. For local testing or private distribution, make a mods-only package. Set `original` to the executable you already give testers with the companion host built in. The packager reads its SHA-256, and setup matches that hash and filename.

From the Palmhook checkout, build the installer and companions, then assemble a release folder. Replace the executable path, name and version with your own.

```powershell
cargo build --locked --release -p palmhook-setup -p palmhook-menu -p palmhook-lua-mod
python -I tools/make_release_folder.py --out "../my-runtime-palmhook" `
  --runtime custom "runtime=My Runtime" "version=1.2.3" `
    "executable=my-runtime.exe" "original=../my-runtime/dist/my-runtime.exe" `
  --mod target/release/palmhook_menu.dll `
  --mod target/release/palmhook_lua.dll `
  --setup target/release/palmhook-setup.exe
```

ZIP the contents of that folder. With the manifest beside setup, testers can drag their runtime executable onto setup and install offline. Setup adds the menu, Lua companion and a launcher alongside the executable. If your runtime requires specific launch arguments, pass them to `Play with Palmhook.cmd` or use your project's existing launcher. Recreate the manifest when the executable changes. See the [installer guide](../../installer/README.md) for dry runs and the option to ship a separate Palmhook-enabled executable.

Private projects can use this workflow with their own builds and distribution. If you want a publicly reproducible adapter listed by Palmhook, share the public source revision and relevant test results through the [runtime support request](request-a-runtime.md).
