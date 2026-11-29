# hello-mod

The smallest useful Palmhook mod. It reads the player's position and health four times a second, shows them in a small overlay panel when the runtime draws overlays, and heals the player when you press F6 (with `VI_COMPANION_MUTATION=1`).

The walkthrough is [docs/first-mod.md](../../docs/first-mod.md).

```powershell
cargo build --release -p hello-mod     # inside the Palmhook repository
cargo test -p hello-mod
```

Copy `target\release\hello_mod.dll` into the runtime's `mods` folder.

To start your own mod from this one, copy this folder out of the repository and change the `palmhook` dependency in `Cargo.toml` to the git form shown there. Add `panic = "abort"` to `[profile.release]`.
