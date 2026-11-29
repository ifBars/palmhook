# Palmhook website

The project site: a home page with a live lookup, the native explorer, the game data browser, and the documentation rendered from the repository's `docs/` folder.

```powershell
bun install --frozen-lockfile
bun run build          # writes dist/
bun test               # the publishing check on dist/
bun run dev            # build, then serve on http://127.0.0.1:4173
```

The build needs Bun and Cargo: it runs the SDK's `native_demo` example to read the catalog.

## Pages

- **Home** (`src/index.html`): what is in the kit, a lookup over names, hashes and natives, examples, starters and project status.
- **Native explorer** (`natives.html`, `src/natives.ts`): each native's hash, wrapper RVA, declaration, verification, argument-cell layout and examples. `natives.json` is the same data as a download.
- **Game data** (`gamedata.html`, `src/gamedata.ts`): named hashes from `crates/palmhook/reference/reference.json`.
- **Docs** (`../docs/*.md` to `dist/docs/<slug>.html`): the page order is `DOC_PAGES` in `docs.ts`. Links between docs pages become site links; links to other repository files go to GitHub.

The Rust examples in `examples/` are compiled by the SDK's `tests/website_examples.rs`, so they cannot drift from the API.

## Native data and publishing

GitHub Pages deploys the site from `main` through the [website workflow](../.github/workflows/pages.yml). The workflow builds without local evidence, runs the publish checks, and deploys `website/dist`.

By default the explorer is built from the SDK catalog only. Two optional inputs add rows and evidence: `VI_NATIVE_INDEX` (an index of every wrapper the scripts call, from `tools/build_native_index.py`) and `VI_EMULATION_DIR` (emulator receipts). Both are derived from the game, so a build that used them is for your own use only. Never publish it.

`publish-check.test.ts` guards `dist/`: only the site's own file types, no images or game media, no paths from the build machine, fonts with their licences, and game data that is names and hashes only. CI runs it after every build. See [docs/legal.md](../docs/legal.md).

## Theme

`src/style.css` holds the whole design: a dark sea-ink background, a sodium amber accent, and Overpass and Overpass Mono. Fonts are self-hosted, each with its OFL licence file in `src/assets/`.
