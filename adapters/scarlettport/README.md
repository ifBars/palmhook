# Palmhook adapter for ScarlettPort

> Players will not need this: the Palmhook installer (coming with the first release) downloads a ready-built runtime. This patch is for CI, runtime maintainers and developers; see [the adapters overview](../README.md).

This patch adds the Palmhook mod host to ScarlettPort. With no `mods` folder and no `SCARLETT_SCRIPT_HOOK`, the runtime behaves as before.

- Upstream: https://github.com/ZigZagBoi1/ScarlettPort
- Base commit: `e47f23f49390fcf9741cd5af88ced88880c62659` ("Release 0.5.7: launcher version and README notes")
- Patch: `palmhook-adapter.patch` (plain `git diff` against the base, 13 files)

## Apply

```sh
git clone https://github.com/ZigZagBoi1/ScarlettPort.git
cd ScarlettPort
git checkout e47f23f49390fcf9741cd5af88ced88880c62659
git apply --check path/to/palmhook-adapter.patch
git apply path/to/palmhook-adapter.patch
cd engine
cargo build --release
```

The Rust workspace is in `engine/`. Paths below are relative to it.

## The Palmhook dependency

The patch takes the shared host as a git dependency in `engine/Cargo.toml`:

```toml
palmhook-host = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
palmhook-overlay-d3d12 = { git = "https://github.com/ifBars/palmhook", tag = "v0.1.0" }
```

This resolves only once the Palmhook repository is public and has the tag `v0.1.0`.

The patched `Cargo.lock` lists the two Palmhook crates without a source line, because the tagged commit is not known yet. Cargo locks them on the first build. A build with `--locked` fails until the lock file is updated once.

To build against a local copy of Palmhook, add this to `engine/Cargo.toml` and adjust the paths:

```toml
[patch."https://github.com/ifBars/palmhook"]
palmhook-host = { path = "../../palmhook/crates/palmhook-host" }
palmhook-overlay-d3d12 = { path = "../../palmhook/crates/palmhook-overlay-d3d12" }
```

With the `[patch]` section, Cargo does not fetch the git repository, so it also works offline. You can instead replace the two `git = ..., tag = ...` entries with `path = ...` entries.

## Integration points

1. `apps/scarlett/src/run.rs`: `scarlett_mods::install_from_env` runs after the write-site patches and before `spawn_main`, so no title code has run yet. `scarlett_mods::shutdown` runs after the title's main thread exits.
2. `crates/scarlett-gpu/src/host/modlayer.rs` (new) and `crates/scarlett-gpu/src/host.rs`: implements `palmhook_overlay_d3d12::OverlayTarget` over the GPU host. Mod pictures are drawn onto the back buffer at present, after frame captures. The buffer stays in the copy-destination state.
3. `crates/scarlett-hle/src/modules/gameinput.rs`: XInput buttons and keyboard keys that a mod has captured are removed before the title sees them. The same file adds `SCARLETT_HIDE_PADS`, which hides whole pad slots from the title.
4. `crates/scarlett-mods` (new): the adapter crate. It names the runtime for version 3 companions (`ScarlettPort`, settings prefix `SCARLETT_`, capabilities overlay, input capture and display size) and wraps `palmhook_host::install_from_env`.

The patch also adds `docs/SCRIPT-HOOK.md` and the workspace and lock file entries.

## Settings

The host reads each of these as `PALMHOOK_<NAME>` first, then as `SCARLETT_<NAME>`. An empty value counts as unset.

| Variable | Meaning |
| --- | --- |
| `SCARLETT_SCRIPT_HOOK` | Unset: tick when there is a mod, otherwise leave the title alone. `0`: never hook. `observe`: record counters only. `tick`: require at least one mod. Any other value stops the launch with an error. |
| `SCARLETT_MODS_DIR` | Mods folder. Default: `mods` beside `scarlett.exe`. |
| `SCARLETT_COMPANION` | More companion DLLs, separated by `;`, loaded after the folder's. |
| `SCARLETT_SCRIPT_HOOK_LOG` | JSON receipt path, rewritten every 2 seconds and at exit. |

The runtime itself reads `SCARLETT_HIDE_PADS` (for example `0` or `0,2`). It has no `PALMHOOK_` form.

The opt-in test reads `SCARLETT_TEST_TITLE_EXE`, `SCARLETT_TEST_COMPANION` and, optionally, `SCARLETT_TEST_IMAGES`.

## What was verified

- `git apply --check` passes on a fresh checkout of the base commit. Applying the patch gives the same tree that was compiled.
- With the Palmhook crates as local path dependencies, `cargo check --workspace --all-targets` passes in `engine/`, with no new warnings.
- `cargo check -p scarlett-gpu --tests --features diagnostics` passes. This covers the overlay readback test in `modlayer.rs`.
- `cargo test -p scarlett-mods` passes. `tests/real_image.rs` skips cleanly when its variables are unset.
- `cargo test -p scarlett-hle --lib gameinput` passes (18 tests).
- The git dependency form resolves and checks when the URL points at a local repository with the tag `v0.1.0`.

In-game status: see the support table in the [Palmhook README](../../README.md).

## Licence

ScarlettPort's runtime (`engine/`) is licensed GPL-3.0-or-later (see `LICENSE.md` and `engine/LICENSE` in that repository). This patch modifies it and is offered under the same licence, GPL-3.0-or-later.
