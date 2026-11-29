# Palmhook adapter for VIctory-NVIDIA

> Players will not need this: the Palmhook installer (coming with the first release) downloads a ready-built runtime. This patch is for CI, runtime maintainers and developers; see [the adapters overview](../README.md).

This patch adds the Palmhook mod host to VIctory-NVIDIA. With no `mods` folder and no `VICTORY_SCRIPT_HOOK`, the runtime behaves as before.

- Upstream: https://github.com/trustno1-coder/VIctory-NVIDIA
- Base commit: `63b902fe1720a5188ee79d94a88c8de0470f6349` ("Series S picture row in F1 down to 540p, memory stack on by default")
- Patch: `palmhook-adapter.patch` (plain `git diff` against the base, 12 files)

## Apply

```sh
git clone https://github.com/trustno1-coder/VIctory-NVIDIA.git
cd VIctory-NVIDIA
git checkout 63b902fe1720a5188ee79d94a88c8de0470f6349
git apply --check path/to/palmhook-adapter.patch
git apply path/to/palmhook-adapter.patch
cargo build --release
```

## The Palmhook dependency

The patch takes the shared host as a git dependency in the root `Cargo.toml`:

```toml
palmhook-host = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
palmhook-overlay-d3d12 = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
```

This resolves only once the Palmhook repository is public and has the tag `v0.1.0`.

The patched `Cargo.lock` lists the two Palmhook crates without a source line, because the tagged commit is not known yet. Cargo locks them on the first build. A build with `--locked` fails until the lock file is updated once.

To build against a local copy of Palmhook, add this to the root `Cargo.toml` and adjust the paths:

```toml
[patch."https://github.com/ifBars/palmhook"]
palmhook-host = { path = "../palmhook/crates/palmhook-host" }
palmhook-overlay-d3d12 = { path = "../palmhook/crates/palmhook-overlay-d3d12" }
```

With the `[patch]` section, Cargo does not fetch the git repository, so it also works offline. You can instead replace the two `git = ..., tag = ...` entries with `path = ...` entries.

## Integration points

1. `apps/victory/src/run.rs`: `victory_mods::install_from_env` runs after the write-site patches and before the frame rate patches and `spawn_main`, so no title code has run yet. `victory_mods::shutdown` runs after the title's main thread exits.
2. `crates/victory-gpu/src/host/modlayer.rs` (new) and `crates/victory-gpu/src/host.rs`: implements `palmhook_overlay_d3d12::OverlayTarget` over the GPU host. Mod pictures are drawn onto the back buffer at present, after the F3 panel and under the frame generation notice and the F1 menu. The buffer stays in the copy-destination state.
3. `crates/victory-hle/src/modules/gameinput.rs`: XInput buttons, keyboard keys and mouse buttons that a mod has captured are removed before the title sees them.
4. `crates/victory-mods` (new): the adapter crate. It names the runtime for version 3 companions (`VIctory-NVIDIA`, settings prefix `VICTORY_`, capabilities overlay, input capture and display size) and wraps `palmhook_host::install_from_env`.

The patch also adds the workspace and lock file entries.

## Settings

The host reads each of these as `PALMHOOK_<NAME>` first, then as `VICTORY_<NAME>`. An empty value counts as unset.

| Variable | Meaning |
| --- | --- |
| `VICTORY_SCRIPT_HOOK` | Unset: tick when there is a mod, otherwise leave the title alone. `0`: never hook. `observe`: record counters only. `tick`: require at least one mod. Any other value stops the launch with an error. |
| `VICTORY_MODS_DIR` | Mods folder. Default: `mods` beside `victory.exe`. |
| `VICTORY_COMPANION` | More companion DLLs, separated by `;`, loaded after the folder's. |
| `VICTORY_SCRIPT_HOOK_LOG` | JSON receipt path, rewritten every 2 seconds and at exit. |

The opt-in test reads `VICTORY_TEST_TITLE_EXE`, `VICTORY_TEST_COMPANION` and, optionally, `VICTORY_TEST_IMAGES`.

## What was verified

- `git apply --check` passes on a fresh checkout of the base commit. Applying the patch gives the same tree that was compiled.
- With the Palmhook crates as local path dependencies, `cargo check --workspace --all-targets` passes with no warnings.
- `cargo check -p victory-gpu --tests --features diagnostics` passes. This covers the overlay readback test in `modlayer.rs`.
- `cargo test -p victory-mods` passes. The unit test checks that nothing is installed without mods and that a bad `VICTORY_SCRIPT_HOOK` value is an error. `tests/real_image.rs` skips cleanly when its variables are unset.
- `cargo test -p victory-hle --lib gameinput` passes (26 tests, 1 ignored).
- The git dependency form resolves and checks when the URL points at a local repository with the tag `v0.1.0`.

In-game status: see the support table in the [Palmhook README](../../README.md).

## Licence

VIctory-NVIDIA is licensed GPL-3.0-or-later (see `LICENSE` and the README's licence section in that repository). This patch modifies it and is offered under the same licence, GPL-3.0-or-later.
