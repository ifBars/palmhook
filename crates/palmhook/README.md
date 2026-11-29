# palmhook

The Palmhook SDK provides typed native calls for mods on VIctory and compatible runtimes.

- `NativeContext`: typed helpers for the hand-written natives, and `invoke` / `invoke_native` for every catalogued one, with argument checks.
- `NATIVES`, `Native`, `xbox_1_0_2_1`: the catalog and the hash table.
- `scarlett`: the backend for this build. Each `WrapperSpec` records a native's hash, wrapper RVA and cell layout; `ScarlettBackend` encodes arguments, decodes results, maps game handles to opaque `EntityRef` tokens, refuses state changes unless allowed, and can trace every call (`NativeTrace`, `PALMHOOK_TRACE_NATIVES`).
- `companion`: write a mod without unsafe code: the `Mod` trait, `export_mod!`, overlay pictures and input capture.
- `hashes`: named hashes from the game data (loadouts, weapons, weather, characters, ...).

```powershell
cargo test -p palmhook
cargo run -p palmhook --example native_demo              # the catalog against a demo backend
cargo run -p palmhook --example native_demo -- --catalog-json
```

Docs: [Your first mod](../../docs/first-mod.md), [Natives](../../docs/natives.md), [Reference data](../../docs/reference-data.md).
