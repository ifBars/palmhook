# Palmhook adapter for VIctory-NVIDIA

For installer packages and build prerequisites, see the [adapters overview](../README.md).

This patch adds the Palmhook mod host to VIctory-NVIDIA. With no `mods` folder and no `VICTORY_SCRIPT_HOOK`, the runtime behaves as before.

- Upstream: https://github.com/trustno1-coder/VIctory-NVIDIA
- Base commit: `829188e969ffd2907e5867c5d9aca29bd91cb1b6` ("Controller prompts: no key or mouse window message reaches the title in gamepad mode")
- Patch: `palmhook-adapter.patch` (plain `git diff` against the base, 13 files)

## Build

Run these commands from the Palmhook repository root with PowerShell 7. The patch targets the source of [upstream v2026.11.29.01](https://github.com/trustno1-coder/VIctory-NVIDIA/releases/tag/v2026.11.29.01).

```powershell
git clone https://github.com/trustno1-coder/VIctory-NVIDIA.git ../VIctory-NVIDIA
git -C ../VIctory-NVIDIA checkout --detach 829188e969ffd2907e5867c5d9aca29bd91cb1b6
./adapters/build-runtime.ps1 -Runtime victory-nvidia -Checkout ../VIctory-NVIDIA -OutputDirectory ../victory-nvidia-build
```

The runtime workspace is the upstream repository root. The script adds a local Cargo override for the two Palmhook crates and uses the pinned runtime lockfile. If you apply the patch by hand and use the git-tag dependencies as written, Cargo needs the published Palmhook tag and must add its source entries to the lockfile before you can use a locked build.

## Integration points

1. `apps/victory/src/run.rs`: `victory_mods::install_from_env` runs after the write-site patches and before the frame rate patches and `spawn_main`, so no title code has run yet. `victory_mods::shutdown` runs after the title's main thread exits.
2. `crates/victory-gpu/src/host/modlayer.rs` (new) and `crates/victory-gpu/src/host.rs`: implements `palmhook_overlay_d3d12::OverlayTarget` over the GPU host. Mod pictures are drawn onto the back buffer at present, after the F3 panel and under the frame generation notice, the settings advisor and the F1 menu. The buffer stays in the copy-destination state.
3. `crates/victory-hle/src/modules/gameinput.rs` and `mnk.rs`: XInput buttons, keyboard keys and mouse buttons that a mod has captured are removed before the title sees them, including the keys mouse-and-keyboard mode turns into pad input.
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

The [real-image test](../README.md#test-the-mapped-title-image) uses the packaged `palmhook_lua.dll` and reads `VICTORY_TEST_TITLE_EXE`, `VICTORY_TEST_COMPANION` and, optionally, `VICTORY_TEST_IMAGES`.

## What was verified

Checked on v2026.11.29.01 (`829188e`) on 2026-11-29. The patch was rebased from `63b902f`: the presenter, input and Cargo manifest hunks were redone by hand where upstream had changed those lines, and the input filter now also covers mouse-and-keyboard mode (`mnk.rs`).

- `git apply --check` passes on a clean checkout of the base commit. The patch is `git diff` of the tree that was compiled.
- With the Palmhook crates as local path overrides, `cargo build --locked --profile diag -p victory --features diagnostics` builds. At this upstream commit the `diagnostics` feature needs two small upstream fixes that are not part of the patch (`copystat.rs` lost its `mb` helper, and a local `timing` in `host.rs` hides the function of that name). The release build that setup uses does not enable `diagnostics`.
- `cargo test -p victory-mods` passes. The real-image test mapped the real 1.0.2.1 executable, installed the hook on `PLAYER_PED_ID` and verified all 1,430 wrappers with 0 failures, using `palmhook_lua.dll`.
- `cargo test -p victory-hle --lib gameinput` passes (84 tests, 2 ignored by upstream).

## Licence

VIctory-NVIDIA is licensed GPL-3.0-or-later (see `LICENSE` and the README's licence section in that repository). This patch modifies it and is offered under the same licence, GPL-3.0-or-later.
