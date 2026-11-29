# Runtime adapters

Palmhook's two adapters link the same mod host and D3D12 overlay into upstream runtime source. Windows players can use the [installer](../installer/README.md) with an assembled release folder. Runtime maintainers can also use the [integration guide](../docs/install/other-forks.md).

| Adapter | Upstream release | Source commit | Original executable |
| --- | --- | --- | --- |
| [ScarlettPort](scarlettport/README.md) | [v0.5.7](https://github.com/ZigZagBoi1/ScarlettPort/releases/tag/v0.5.7) | `e47f23f` | `runtime/ScarlettPort-Runtime.exe` |
| [VIctory-NVIDIA](victory-nvidia/README.md) | [v2026.11.28.01](https://github.com/trustno1-coder/VIctory-NVIDIA/releases/tag/v2026.11.28.01) | `63b902f` | `victory.exe` |

The patches add the script hook, present-time overlay, input capture and adapter crate. Clean local builds of both pinned releases loaded the menu and passed the 21-check Lua self-test in Story with changes disabled. The installer presets default new builds to experimental. Record the executable and companion hashes when verifying an installer package.

## Build

Use PowerShell 7 on Windows x64 with Git, Rust through rustup, and Visual Studio Build Tools with the Desktop development with C++ workload and a Windows SDK. Each runtime selects its pinned Rust toolchain. The commands in the adapter readmes clone the matching upstream commit and use [build-runtime.ps1](build-runtime.ps1) from this Palmhook checkout.

The build script checks the pinned commit, applies the patch to a clean disposable runtime checkout, points Cargo at this checkout's shared host crates, and builds with the locked dependencies. It writes the executable, SHA-256 and a build receipt identifying the two source commits, lockfile, adapter patch and compiler. Use `-CheckOnly` in place of `-OutputDirectory` to apply the patch and check locked dependency resolution without compiling. Use `-Offline` when the toolchain and dependencies are already cached.

The standalone enabled executables are installed beside their matching upstream executables. Keep the upstream runtime's D3D12 Agility SDK and optional graphics libraries available in the locations required by that runtime. No proprietary game files are needed to compile either adapter.

The [Runtime builds workflow](../.github/workflows/runtime-builds.yml) runs both pinned builds, then uses [make_release_folder.py](../tools/make_release_folder.py) to assemble the installer test folder with the enabled executables, menu, Lua companion and installer. The original executable hashes in [the presets](../installer/runtime-presets.json) come from the upstream releases linked above. The workflow uploads artifacts for review.

## Test the mapped title image

Build the test companion in the Palmhook checkout with `cargo build --locked --release -p palmhook-lua-mod`. This produces `target/release/palmhook_lua.dll`. Set the variables below to absolute paths to your Xbox 1.0.2.1 executable and that DLL, then run the command from the patched runtime workspace. You can also choose a scratch directory for the prepared image. The test skips if the executable or companion variable is unset.

| Runtime workspace | Title executable | Companion | Scratch directory | Command |
| --- | --- | --- | --- | --- |
| ScarlettPort `engine/` | `SCARLETT_TEST_TITLE_EXE` | `SCARLETT_TEST_COMPANION` | `SCARLETT_TEST_IMAGES` | `cargo test --locked -p scarlett-mods --test real_image -- --nocapture` |
| VIctory-NVIDIA root | `VICTORY_TEST_TITLE_EXE` | `VICTORY_TEST_COMPANION` | `VICTORY_TEST_IMAGES` | `cargo test --locked -p victory-mods --test real_image -- --nocapture` |

Both pinned adapters passed with the packaged Lua DLL. The test maps the title image without binding its imports or starting it. It checks the tick detour and the unchanged timer wrapper, then captures the SDK's ABI v3 host identification and verifies that all 1,191 profiled wrappers passed with zero failures. An in-process probe verifies that no tick was delivered.

## Regenerate a patch

Check out a disposable worktree at the preset's upstream commit and apply the adapter patch. Update the integration and check it against this Palmhook checkout. Before exporting, remove the local `[patch]` override from the runtime manifest and stage new adapter files. Export the complete diff against the pinned commit with `git diff <base>` using Git's `--output` option so the patch retains its encoding. Run `git apply --check` in a second clean checkout.

The patches use GPL-3.0-or-later, consistent with the runtime code they modify. The corresponding source is the pinned upstream checkout, its adapter patch and the Palmhook source commit recorded in the build receipt. See [NOTICE.md](../NOTICE.md) for credits.
