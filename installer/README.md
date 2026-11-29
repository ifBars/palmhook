# Palmhook setup

Download `palmhook-setup.exe` from the [Palmhook releases page](https://github.com/ifBars/palmhook/releases) when a release is available. Close the runtime and run setup from its folder, or drop the original runtime executable onto setup.

Setup matches the original executable's name and SHA-256 against `runtimes.json`. It verifies each asset before installing it. For an adapter build, it installs a separate executable beside the original. A runtime that already includes the Palmhook host gets just the mods and launcher.

Start with `Play with Palmhook.cmd` or follow the instructions printed by setup. The original executable, game files and runtime cache stay in place.

```powershell
.\palmhook-setup.exe --status "<runtime folder>"
.\palmhook-setup.exe --uninstall "<runtime folder>"
.\palmhook-setup.exe --request "<original runtime exe>"
```

Run setup again to update or repair. If it has to replace a file it did not install, or a file you edited, it keeps a backup. Uninstall removes unchanged files recorded in `palmhook-install.json` and preserves your own mods and edited files.

If your exact runtime build is missing, setup prints a support request link. You can also generate a link without downloading a release. See [Request a runtime](../docs/install/request-a-runtime.md).

## Install from a release folder

If `runtimes.json` and its assets are next to `palmhook-setup.exe`, setup uses them offline. Use `--from` to point it at a different release folder. `--dry-run` shows what setup would change.

```powershell
.\palmhook-setup.exe --from "<release folder>" --dry-run "<runtime folder>"
.\palmhook-setup.exe --from "<release folder>" "<runtime folder>"
```

## Assemble release assets

Build `palmhook-setup`, `palmhook-menu` and `palmhook-lua-mod` in release mode, then package them with the enabled runtime executables. Keep the output folder outside Git.

```powershell
python -I tools/make_release_folder.py --out "<release folder>" `
  --runtime scarlettport "enabled=<adapted scarlett.exe>" `
  --runtime victory-nvidia "enabled=<adapted victory.exe>" `
  --mod target/release/palmhook_menu.dll `
  --mod target/release/palmhook_lua.dll `
  --setup target/release/palmhook-setup.exe
```

[Runtime presets](runtime-presets.json) pin upstream releases, their original executable hashes and adapter commits. Use the pinned hash only when the enabled build comes from the corresponding upstream source plus the adapter. For a different original executable, supply `original=<path>` or `original-sha256=<hash>` and set the matching executable name, version and upstream commit. See [make_release_folder.py](../tools/make_release_folder.py) for custom runtimes and builds that already include the host.

## Manifest fields

| Field | Meaning |
| --- | --- |
| `schema`, `palmhook` | Manifest format version and Palmhook release version |
| `runtimes[].runtime`, `version` | Runtime name and version shown in setup |
| `upstream`, `upstream_commit`, `adapter` | Source and patch for an enabled build |
| `executable`, `original_sha256` | Original runtime executable name and SHA-256 |
| `asset`, `asset_sha256`, `install_as` | Enabled executable asset, hash and destination name. Omit all three when the original already includes Palmhook |
| `status`, `notes` | Runtime validation status and launch instructions shown in setup |
| `mods[]` | DLL assets to install. Each lists `name`, `version`, `asset`, `asset_sha256` and `install_as`. The destination is `mods/<filename>.dll` |

Setup checks the runtime executable. At startup the Palmhook host separately checks the game executable's BLAKE3 against the supported Xbox build.
