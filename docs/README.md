# Documentation

Palmhook is a modding kit for VIctory and compatible runtimes. It provides Lua scripting, a Rust SDK, and an in-game mod menu for offline single-player play.

## Players


- [Install on ScarlettPort](install/scarlettport.md): the mod menu runs in game here.
- [Install on VIctory-NVIDIA](install/victory-nvidia.md): the mod menu runs in game.
- [Mod menu](mod-menu.md): controls, settings, and what each item does.
- [FAQ](faq.md): the menu does not show, black textures, slow games, controls.

Not using VIctory? [Open a request for your runtime](install/request-a-runtime.md).

## Mod authors

- [Your first mod](first-mod.md): build `hello-mod`, which shows your position and health and heals on F6.
- [Natives](natives.md): how natives are named, typed, verified and generated, and their limits.
- [In-game notes](in-game-notes.md): what natives did in play, and the natives that crash or misbehave.
- [Reference data](reference-data.md) and the [hash reference](hash-reference.md): named hashes for weapons, loadouts, weather and characters.
- [Companion ABI](companion-abi.md): the C interface, for other languages.
- [Lua](lua.md): install a script, read player data and draw an overlay.

## Runtime maintainers

- [Add Palmhook to a runtime](install/other-forks.md) covers shared-host integration, implementing the companion ABI and packaging for private testers.

## Everyone

- [Reporting native issues](reporting-native-issues.md): capture a native trace and receipts.
- [Legal](legal.md): what the project publishes and never publishes.
