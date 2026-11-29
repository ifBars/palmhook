# palmhook-host

The runtime-neutral Palmhook mod host. A runtime links it (with `palmhook-overlay-d3d12`) through a thin adapter and calls it at four points: install before title code runs, shutdown when the title exits, the overlay at present, and its input layer. See [Other runtimes](../../docs/install/other-forks.md).

- `install_from_env`: reads `PALMHOOK_<NAME>`, then `<runtime prefix><NAME>` (`MODS_DIR`, `COMPANION`, `SCRIPT_HOOK`, `SCRIPT_HOOK_LOG`), finds the build's hook sites by the executable's BLAKE3, checks their bytes, loads the mod DLLs and installs the hook.
- `abi`: the companion ABI, versions 1 to 3 ([docs](../../docs/companion-abi.md)).
- `overlay`, `capture`: the shared state the overlay and the input layer read, with an atomic load per check.
- `sites`: the recorded hook sites per game build.

The crate takes no workspace inheritance, so it builds inside a runtime's own workspace as a git dependency. Its version (0.3.0) follows the companion ABI generation, separately from the repository tag.

```powershell
cargo test -p palmhook-host -p palmhook-overlay-d3d12
```

The overlay test draws on Windows' WARP device and reads the pixels back, so it needs no GPU.
