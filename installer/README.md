# palmhook-setup (design)

> **Not built yet.** This describes the installer planned for the first release. Until it exists, players follow the manual install in [docs/install](../docs/install/scarlettport.md).

Players never apply patches. They run one program, `palmhook-setup`, which:

1. **Finds the runtime.** It looks for known runtime folders (or asks for one) and computes the SHA-256 of the runtime's executable (`scarlett.exe`, `victory.exe`).
2. **Identifies the version** by that hash in `runtimes.json`. An unknown hash is refused with a clear message: the runtime name and version if they can be read, and a link to the **Runtime or adapter request** issue form. Nothing is changed.
3. **Downloads the Palmhook-enabled build** of that exact runtime version from this repository's GitHub releases. CI builds it from the upstream tag plus the adapter patch in [`adapters/`](../adapters/README.md) (see `.github/workflows/runtime-builds.yml`), so its GPL source is the upstream source plus the patch. The download is checked against the SHA-256 in `runtimes.json` before use.
4. **Installs it beside the original**, under a new file name (for example `scarlett-palmhook.exe`), and never overwrites or edits the original executable, the game files or the runtime's cache.
5. **Creates the `mods` folder** beside it and installs the mod menu (`palmhook_menu.dll`).
6. **Adds a "Play with mods" shortcut** that starts the enabled build with the default settings.

Running it again checks every installed file against the manifest, repairs what differs, and updates to the newest release for the same runtime version. An uninstall option removes only the files it installed, which it records in `palmhook-install.json` beside them.

The installer works offline except for the manifest and release downloads from `github.com/ifBars/palmhook`. It never contacts game or Xbox services, and never downloads game files.

## Manifest: `runtimes.json`

Published as a release asset and fetched by the installer. One entry per supported runtime version:

```json
{
  "schema": 1,
  "palmhook": "0.1.0",
  "runtimes": [
    {
      "runtime": "ScarlettPort",
      "version": "0.5.7",
      "upstream": "https://github.com/ZigZagBoi1/ScarlettPort",
      "upstream_commit": "e47f23f49390fcf9741cd5af88ced88880c62659",
      "executable": "scarlett.exe",
      "original_sha256": "<SHA-256 of the released scarlett.exe>",
      "adapter": "adapters/scarlettport/palmhook-adapter.patch",
      "asset": "scarlettport-0.5.7-palmhook-0.1.0.zip",
      "asset_sha256": "<SHA-256 of the asset>",
      "install_as": "scarlett-palmhook.exe",
      "status": "verified-in-game"
    }
  ],
  "mods": [
    {
      "name": "palmhook-menu",
      "asset": "palmhook-menu-0.1.0.dll",
      "asset_sha256": "<SHA-256>",
      "install_as": "mods/palmhook_menu.dll"
    }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `runtime`, `version` | What the player sees |
| `upstream`, `upstream_commit` | The source the enabled build was made from |
| `executable` | The runtime file to hash |
| `original_sha256` | SHA-256 of the unmodified runtime executable this entry matches |
| `adapter` | The patch applied to `upstream_commit` |
| `asset`, `asset_sha256` | The release asset to download and its hash |
| `install_as` | File name beside the original |
| `status` | `verified-in-game`, `in-progress` or `experimental`; shown before install |

The game itself is identified separately: at start-up the Palmhook host checks the game executable's BLAKE3 (`b99f876b…9e93` for Xbox 1.0.2.1) and refuses mods on any other build.

## Open questions

- Which runtime versions to support first: the release executables of ScarlettPort 0.5.7, and a tagged VIctory-NVIDIA release.
- Whether a runtime's own launcher can start the enabled build directly (ScarlettPort's launcher accepts a local build), which would make the shortcut optional.
- Code signing for the installer and the enabled builds, to reduce antivirus false positives.
