# Other runtimes

This page is for maintainers of other PC runtimes for the Xbox build, such as other forks of the VIctory lineage. If you want to play on a runtime Palmhook does not support, see [Request a runtime](request-a-runtime.md).

The short version: merge the adapter into your runtime. It is four small integration points and it is off by default. With no `mods` folder and no hook setting, your runtime behaves exactly as before. After that, the Palmhook installer only adds mods; it never needs to patch your runtime.

## What you merge

Your runtime depends on two crates from this repository:

```toml
palmhook-host = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
palmhook-overlay-d3d12 = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
```

Both are GPL-3.0-or-later and take no workspace inheritance, so they build inside your workspace. Then add the four points below. The ScarlettPort and VIctory-NVIDIA patches in [`adapters/`](../../adapters/README.md) are complete examples: about 430 to 500 lines each, most of them tests.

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

## How the game build is identified

| Hash | Value | Used by |
| --- | --- | --- |
| BLAKE3 of the original executable | `b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93` | The host, to find its hook sites (`palmhook_host::sites::for_build`), and mods, which receive it in the host record and decline any other build |
| SHA-256 of the same file | `e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993` | The Python verifiers and the documentation |

Before patching, the host also compares the bytes at its two hook sites with the recorded ones and refuses to hook if they differ.

## What to test

1. `cargo check --workspace --all-targets` in your runtime, and your own test suite.
2. With no `mods` folder and no settings: the runtime behaves exactly as before.
3. With a bad `<PREFIX>SCRIPT_HOOK` value: the launch stops with an error naming the variable.
4. The real-image test (`tests/real_image.rs` in either patch): with `<PREFIX>TEST_TITLE_EXE` and `<PREFIX>TEST_COMPANION` set, it maps your executable with your loader, installs the hook without running title code, and checks that the companion verified all 1,191 wrappers and saw your runtime's name. Unset, it skips.
5. The overlay test (`modlayer.rs`, under your diagnostics feature if you have one) draws on a WARP device and reads the pixels back.
6. In game, read-only first: start with `<PREFIX>SCRIPT_HOOK=observe` and check the hook receipt, then the mod menu without `VI_COMPANION_MUTATION`, then with it.

Open a pull request here to list your runtime in the support table and the installer manifest, with the evidence from these steps.
