# Mod manager GPUI prototype

A Windows x64 prototype that opens a Palmhook Lua bundle and runs its enabled Lua packages with demo data, in a native window built with [GPUI](https://docs.rs/gpui/0.2.2) 0.2.2. It links the Lua host (`crates/palmhook-lua`).

It is kept for reference and is not part of the workspace or CI. The planned player tool is the installer ([installer/README.md](../../installer/README.md)).

```powershell
cargo build --release
.\target\release\palmhook-manager-gpui-prototype.exe --preview <bundle.zip>
```

It needs the x64 MSVC toolchain and the Windows SDK. Bundles are described in [examples/inspector-menu](../../examples/inspector-menu/README.md).
