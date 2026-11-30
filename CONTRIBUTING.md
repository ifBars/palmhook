# Contributing

Thanks for helping. Palmhook is a small project with strict rules about game content, so read the publishing policy below before your first pull request.

## Set up

- Windows 10 or 11, 64-bit. The host and menu build on other systems but only run on Windows.
- Rust through rustup. `rust-toolchain.toml` pins the version (1.98.1) and adds rustfmt and clippy.
- [Bun](https://bun.sh) for the website.
- Python 3.12 or later for the tools. The emulator also needs `pip install pefile capstone unicorn`; the static check needs `pefile`.

```powershell
git clone https://github.com/ifBars/palmhook.git
cd palmhook
cargo build --workspace
```

## Build and test

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python -I tools/check_publish_policy.py
cd website
bun install --frozen-lockfile
bun run build
bun test
```

CI runs the same steps on `windows-latest`. Tests that need something a CI machine lacks skip cleanly: the menu's app tests without Bahnschrift and Segoe UI, and the adapters' real-image tests without their `*_TEST_TITLE_EXE` and `*_TEST_COMPANION` variables. The overlay test draws on Windows' WARP software device, so it needs no GPU.

### Checks with your own game executable

These read your own copy of `game_scarlett_master.exe` (SHA-256 `e95020b2…8993`). They never write to it. Never commit the executable or anything extracted from it.

```powershell
python -I tools/check_scarlett_profile.py <exe> crates/palmhook/src/scarlett.rs
python -I tools/emulate_scarlett_wrappers.py <exe> crates/palmhook/src/scarlett.rs crates/palmhook/src/catalog.rs [receipt.json]
```

Run both after any change to `scarlett.rs` or `catalog.rs`. The real-image test lives in each runtime's adapter (`tests/real_image.rs`); see [adapters/](adapters/README.md).

## Adding a native

1. **Survey.** `python -I tools/survey_natives.py <exe> <index.json> <scripts dir> NAME` shows the cell counts, how the scripts call it (literal arguments stand out) and what the real wrapper reads and writes in the emulator. The index comes from `tools/build_native_index.py`; the scripts are your own decompiled copy.
2. **Spec.** Add the native to the catalog in `crates/palmhook/src/catalog.rs` (name, argument kinds, result, whether it changes the game) and its layout to `XBOX_1_0_2_1` in `crates/palmhook/src/scarlett.rs` (hash, RVA, cells, constants copied from the scripts' own calls). Add a typed helper in `lib.rs` if mods will use it often.
3. **Static check.** `check_scarlett_profile.py` must pass for it.
4. **Emulation.** `emulate_scarlett_wrappers.py` must show every argument byte read at the expected width and the result cells written.
5. **Real image.** Run an adapter's `real_image` test with a companion built from your branch; the verified count must include the new native.
6. **Docs.** Mention it in the relevant page (`docs/mod-menu.md`, `docs/reference-data.md`), and say whether you watched its effect in game.

Include the check output in the pull request.

### The generator

`tools/gen_named_natives.py <rdr3 natives.json> <index.json> [<gta5 natives.json>]` adds named natives in bulk. Download the databases separately. Supply both to regenerate the full catalog. The tool rewrites everything between the `// generated: gen_named_natives.py` markers. Run `cargo fmt`, the static check, the emulator and the real-image test after generating. Record rejected natives in `tools/generated-excluded.json` and rerun the generator. When the emulator cannot see an output written because the store sits behind an engine lookup, you may trace the pointer through the disassembly instead. Add the native to `tools/reviewed-pointer-stores.json` with its path and every store through the pointer, and explain the path in the pull request.

### Names for hash-only natives

`tools/infer_native_names.py <exe> <index.json> <scripts dir> <rdr3 natives.json> website/native-names.json` regenerates the explorer's probable names and name prefixes (see [Natives](docs/natives.md#natives-known-only-by-hash)). Run it with `--holdout 0.2` instead of an output path to measure its accuracy on known names, and include that line in the pull request. A name you find another way belongs in the same file with your evidence as its `source`. Then run `tools/merge_native_names.py website/native-names.json --openrage <natives-gta6-merged.json> <commit> --shvi <natives.json> <commit>` to add other projects' window-checked names and labels; it records each project's commit, so update the attribution in `NOTICE.md` if you read a newer one.

## Code style

- `cargo fmt` with the repository's `rustfmt.toml`, and `cargo clippy -- -D warnings` clean.
- `unsafe` blocks carry a `// SAFETY:` comment. The host crates deny `unsafe_op_in_unsafe_fn`.
- Companion exports catch panics from mod code before control returns to the runtime. The workspace release profile enables unwinding for Lua's error handling on Windows.
- Hot paths stay cheap: the game runs at low frame rates, and a closed menu or an idle mod should cost close to nothing. Say what your change costs per frame if it touches a tick, a present or input.
- Documentation: plain, short sentences in the present tense. Claim only what you have evidence for, and say what kind of evidence (unit test, emulator, real image, in game).

## Commits and pull requests

- One change per pull request. Keep refactors separate from behaviour changes.
- Describe what you tested, with evidence: commands and their output, and for anything in game, the GPU, driver, Windows version, runtime and version, what you did and what you observed. Attach receipts or trace excerpts as text.
- Commit messages: a short summary line in the imperative, then why.
- A `Signed-off-by:` line (`git commit -s`, the [Developer Certificate of Origin](https://developercertificate.org/)) is welcome but optional.
- By contributing you agree that your contribution is licensed GPL-3.0-or-later.

## Publishing policy

Palmhook publishes its own code and documentation, and names and hashes from the game. **It never publishes game files or anything taken from them.** That means no:

- executables, DLLs, PDBs, archives (`.rpf`), saves, scripts or decompiled scripts;
- textures, models, audio, video, fonts or text from the game, including dialogue;
- screenshots, captures or renders of the game, including in issues and pull requests;
- numeric values from the game's data (ammo counts, body shape values, tuning). Tools generate those on the user's computer instead, as `tools/gen_body_shapes.py` does;
- local evidence such as native indexes, emulator receipts or extracted text.

Wrapper addresses (RVAs), argument layouts and the short instruction patterns the hook and the wrapper check compare against are allowed: the SDK cannot work without them.

`tools/check_publish_policy.py` runs in CI and rejects binaries, media, files over 2 MB, machine paths and email addresses. The website's `publish-check.test.ts` guards the built site. Neither replaces your own judgement: if you are unsure whether something counts as game content, leave it out and ask.

Also keep personal data out: no local user names, machine paths or email addresses in code, docs or logs you attach.

## AI-assisted contributions

Contributions written with AI tools are welcome. Say so in the pull request, and name the tool. You are responsible for every line: read it, run the checks above, and include your own evidence. Do not submit claims about game behaviour that you have not observed.

## Conduct

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).
