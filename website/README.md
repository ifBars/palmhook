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

GitHub Pages deploys the site from `main` through the [website workflow](../.github/workflows/pages.yml). The explorer combines the SDK catalog with `native-identifiers.json`. This file contains hashes and, where known, names and namespaces. A `null` value marks a hash with no recorded name.

To refresh the identifiers from a local Xbox 1.0.2.1 native index, run this from the repository root and review the diff:

```powershell
python -I tools/export_native_identifiers.py <local-index.json> website/native-identifiers.json
```

For a local build with wrapper addresses, cell counts, script usage and emulation evidence, set `VI_NATIVE_INDEX` to your private index from `tools/build_native_index.py` and `VI_EMULATION_DIR` to your receipt directory. Keep those inputs and the resulting build private. The Pages workflow clears both variables and runs the publish checks before deployment.

`publish-check.test.ts` guards `dist/`: only the site's own file types, no images or game media, no paths from the build machine, fonts with their licences, and game data that is names and hashes only. CI runs it after every build. See [docs/legal.md](../docs/legal.md).

## Theme

`src/style.css` holds the whole design: a dark sea-ink background, a sodium amber accent, and Overpass and Overpass Mono. Fonts are self-hosted, each with its OFL licence file in `src/assets/`.
