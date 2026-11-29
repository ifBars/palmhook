import { copyFile, mkdir, readdir, rm } from "node:fs/promises";
import { existsSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { luaFunctions, parameters, rustMethods } from "./api";
import { DOC_PAGES, loadDocs, renderDoc } from "./docs";
import { highlight, nativeLinker } from "./highlight";
import { footer, header, page, themeScript } from "./layout";
import { buildExplorer, sdkCatalog, type NativeIdentifiers } from "./natives-data";
import { loadGameData } from "./game-data";
import { starters, writeInspectorMenu, writeStarterBundles } from "./starters";

const root = import.meta.dir;
const source = join(root, "src");
const dist = join(root, "dist");
const repo = join(root, "..");
const sdkDir = join(repo, "crates", "palmhook");

// Public builds combine native identifiers and the SDK catalog. Local builds
// can add private wrapper and emulation evidence.
const indexPath = Bun.env.VI_NATIVE_INDEX || null;
const emulationDir = Bun.env.VI_EMULATION_DIR || null;
if (indexPath || emulationDir) console.warn("Using local evidence: this build is for your own use, not for publishing.");
const sdk = sdkCatalog(sdkDir);
const identifiers: NativeIdentifiers = await Bun.file(join(root, "native-identifiers.json")).json();
const explorer = buildExplorer(sdk, identifiers, indexPath, emulationDir, join(root, "native-names.json"));
const sdkRows = explorer.rows.filter((row) => row.s);
const byOperation = Object.fromEntries(sdkRows.map((row) => [row.s!.op, row.h]));
const pick = (spelling: Record<string, string>) =>
  Object.fromEntries(Object.entries(spelling).filter(([op]) => byOperation[op]).map(([op, name]) => [name, byOperation[op]]));
const linker = (base: string) => nativeLinker(pick(luaFunctions), pick(rustMethods), byOperation, base);

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

// Home page.
const examples = [
  { id: "inspector", title: "Inspector menu", file: "mod.lua", lang: "lua", path: join(repo, "examples", "inspector-menu", "mod.lua"),
    note: "A three-page menu with entity and session details. Toggle it with the menu key; every native is optional." },
  { id: "coords", title: "Position logger", file: "coords.lua", lang: "lua", path: join(root, "examples", "coords.lua"),
    note: "Logs the shared entity's position and heading about once a second." },
  { id: "partner", title: "Find the partner", file: "partner.rs", lang: "rust", path: join(root, "examples", "partner.rs"),
    note: "Resolves the other protagonist the way the story scripts do. Compiled against the SDK by its tests." },
  { id: "observe", title: "Read-only sampler", file: "observe.rs", lang: "rust", path: join(root, "examples", "observe.rs"),
    note: "Samples movement each tick and pauses during switches, fades and loads." },
  { id: "hello", title: "hello-mod", file: "lib.rs", lang: "rust", path: join(repo, "templates", "hello-mod", "src", "lib.rs"),
    note: "The template mod: shows position and health in an overlay panel and heals on F6. Built and tested with the workspace." },
];
const byHash = new Map(explorer.rows.map((row) => [row.h, row]));
const exampleTabs = examples
  .map((e, i) => `<button type="button" role="tab" id="tab-example-${e.id}" aria-controls="example-${e.id}" data-example="${e.id}" aria-selected="${i === 0}"><span class="lang-dot lang-${e.lang}" aria-hidden="true"></span>${e.file}</button>`)
  .join("");
const examplePanels = (
  await Promise.all(
    examples.map(async (e, i) => {
      const code = (await Bun.file(e.path).text()).replace(/\r\n/g, "\n").trimEnd();
      const used = new Map<string, string>();
      const base = linker("natives.html");
      const collect = (token: string, previous: string) => {
        const href = base(token, previous);
        if (href) used.set(href.split("#")[1], token);
        return href;
      };
      const html = highlight(code, e.lang, collect);
      const uses = [...used.keys()]
        .map((hash) => byHash.get(hash))
        .filter((row) => row)
        .map((row) => `<li><a href="natives.html#${row!.h}"><code>${row!.n}</code><small>${row!.h}${row!.s?.w ? " · writes" : ""}</small></a></li>`)
        .join("");
      return `<div class="editor-panel" role="tabpanel" id="example-${e.id}" aria-labelledby="tab-example-${e.id}"${i === 0 ? "" : " hidden"}>
        <div class="editor-code">
          <div class="code-bar"><span>${e.title}</span><span class="lang">${e.lang}</span><button type="button" class="copy-code">Copy</button></div>
          <pre class="code"><code>${html}</code></pre>
        </div>
        <aside class="editor-side">
          <p>${e.note}</p>
          ${uses ? `<h3>Natives used</h3><ul class="uses">${uses}</ul>` : `<h3>Natives used</h3><p class="muted">None directly.</p>`}
        </aside>
      </div>`;
    }),
  )
).join("");
const examplesHtml = `<div class="editor"><div class="editor-tabs" role="tablist" aria-label="Example files">${exampleTabs}</div>${examplePanels}</div>`;

const fmt = (n: number) => n.toLocaleString("en-US");

// Game data browser: loadouts, weapons, characters, weather, ...
const gameData = loadGameData(join(sdkDir, "reference", "reference.json")) ?? { categories: [], rows: [] };

// The home page lookup: named game data plus the SDK's natives, small enough
// to load with the page.
const lookup = {
  rows: gameData.rows.filter((r) => r.n).map((r) => (r.l ? { c: r.c, n: r.n, h: r.h, l: r.l } : { c: r.c, n: r.n, h: r.h })),
  natives: sdkRows.map((r) => ({ n: r.n, h: r.h, op: r.s!.op, args: r.s!.args, m: rustMethods[r.s!.op], p: parameters[r.s!.op], w: r.s!.w ? 1 : 0 })),
};

const chrome = (html: string, active: "home") =>
  html
    .replace("<!-- THEME -->", themeScript)
    .replace("<!-- HEADER -->", () => header(active, ""))
    .replace("<!-- FOOTER -->", () => footer(""));
const index = chrome(await Bun.file(join(source, "index.html")).text(), "home")
  .replaceAll("{{NATIVE_TOTAL}}", fmt(explorer.rows.length))
  .replaceAll("{{SDK_COUNT}}", fmt(sdkRows.length))
  .replaceAll("{{GAMEDATA_TOTAL}}", fmt(gameData.rows.filter((r) => r.n).length))
  .replace("<!-- EXAMPLES -->", () => examplesHtml)
  .replace("<!-- STARTER_TABS -->", () => starters.map(({ id, name }) => `<button type="button" id="tab-${id}" aria-controls="starter-${id}">${name}</button>`).join(""))
  .replace("<!-- STARTER_PANELS -->", () => starters.map((starter) => {
    const { id, name } = starter;
    return `
        <section class="starter-panel" id="starter-${id}" aria-labelledby="label-${id}">
          <div class="terminal-bar"><h3 id="label-${id}">${name} starter</h3>${id === "rust"
            ? `<a href="${starter.install}">Install ${starter.tool} <span aria-hidden="true">↗</span></a>`
            : '<a href="docs/lua.html">Lua setup <span aria-hidden="true">↗</span></a>'}</div>
          <div class="terminal-body">
            ${id === "rust" ? `<p>Extract the ZIP into a folder beside your Palmhook source checkout (named <code>palmhook</code>). Run this command in the extracted folder.</p>
            <p class="command"><span aria-hidden="true">$</span> <code id="run-${id}">${escape(starter.command)}</code><button type="button" class="copy" data-copy="run-${id}" hidden>Copy command</button></p>`
            : "<p>Extract the ZIP into <code>mods/lua/my-lua-mod</code> with <code>palmhook_lua.dll</code> in <code>mods</code>. For editor completion, start from <a href='https://github.com/ifBars/palmhook/tree/main/templates/lua-mod'>templates/lua-mod</a>.</p>"}
            <a class="button primary" href="downloads/${id}-starter.zip" download>Download ${name} starter <span aria-hidden="true">↓</span></a>
          </div>
        </section>`;
  }).join("\n"));

// Native explorer.
const chips = [
  ["sdk", "In the SDK"],
  ["layout", "ScarlettPort layout"],
  ["reads", "Read-only"],
  ["writes", "Writes state"],
  ["unnamed", "Unnamed"],
].map(([id, label]) => `<button type="button" class="nx-chip" data-filter="${id}" aria-pressed="false">${label}</button>`).join("");
const nativesPage = page({
  title: "Native explorer · Palmhook",
  description: `Browse ${explorer.rows.length} natives in Palmhook, with hashes, wrapper addresses, cell layouts and verification status.`,
  root: "",
  active: "natives",
  body: `
  <div class="nx">
    <div class="nx-bar">
      <div class="nx-title"><h1>Native explorer</h1><p>${fmt(explorer.rows.length)} natives · ${fmt(sdkRows.length)} in the SDK</p></div>
      <div class="nx-search">
        <label for="nx-query" class="sr-only">Search natives</label>
        <input type="search" id="nx-query" placeholder="Search names, hashes or RVAs   /" autocomplete="off" spellcheck="false">
        <button type="button" id="nx-regex" class="nx-icon" aria-pressed="false" title="Regular expression">.*</button>
      </div>
      <a class="nx-icon nx-download" href="natives.json" download title="Download the data (JSON)">↓</a>
    </div>
    <div class="nx-filters">
      <label for="nx-namespace" class="sr-only">Namespace</label>
      <select id="nx-namespace"><option value="">All namespaces</option></select>
      <label for="nx-sort" class="sr-only">Sort</label>
      <select id="nx-sort"><option value="namespace">By namespace</option><option value="name">By name</option>${explorer.sources.index ? '<option value="uses">Most called</option>' : ""}</select>
      <div class="nx-chips" role="group" aria-label="Filters">${chips}</div>
      <span id="nx-count" class="nx-count" aria-live="polite"></span>
    </div>
    <div class="nx-body">
      <div id="nx-list" class="nx-list" role="listbox" aria-label="Natives" tabindex="0"><div id="nx-spacer" class="nx-spacer"></div></div>
      <section id="nx-detail" class="nx-detail" aria-live="polite"></section>
    </div>
  </div>`,
  scripts: `<script type="module" src="natives.js"></script>`,
});

const gameDataPage = page({
  title: "Game data · Palmhook",
  description: `Browse weapons, loadouts, story characters and weather by name and hash, with examples for the Palmhook SDK.`,
  root: "",
  active: "gamedata",
  body: `
  <div class="nx gd">
    <div class="nx-bar">
      <div class="nx-title"><h1>Game data</h1><p>${fmt(gameData.rows.length)} hashes from the game data, names and hashes only. <a href="docs/reference-data.html">How they were found</a></p></div>
      <div class="nx-search">
        <label for="gd-query" class="sr-only">Search game data</label>
        <input type="search" id="gd-query" placeholder="Search weapons, loadouts, characters, hashes   /" autocomplete="off" spellcheck="false">
      </div>
      <a class="nx-icon nx-download" href="game-data.json" download title="Download the data (JSON)">↓</a>
    </div>
    <div class="nx-filters">
      <div id="gd-tabs" class="gd-tabs" role="tablist" aria-label="Categories"></div>
      <div class="nx-chips" role="group" aria-label="Filters"><button type="button" class="nx-chip" data-gd-filter="named" aria-pressed="false">Named</button><button type="button" class="nx-chip" data-gd-filter="used" aria-pressed="false">Used by scripts</button></div>
      <span id="gd-count" class="nx-count" aria-live="polite"></span>
    </div>
    <div class="nx-body">
      <div id="gd-list" class="nx-list gd-list" role="listbox" aria-label="Entries" tabindex="0"></div>
      <section id="gd-detail" class="nx-detail" aria-live="polite"></section>
    </div>
  </div>`,
  scripts: `<script type="module" src="gamedata.js"></script>`,
});

// Write everything.
await mkdir(join(dist, "assets"), { recursive: true });
await mkdir(join(dist, "docs"), { recursive: true });
await Bun.write(join(dist, "index.html"), index);
await Bun.write(join(dist, "natives.html"), nativesPage);
await Bun.write(join(dist, "natives.json"), JSON.stringify(explorer));
await Bun.write(join(dist, "gamedata.html"), gameDataPage);
await Bun.write(join(dist, "game-data.json"), JSON.stringify(gameData));
await Bun.write(join(dist, "lookup.json"), JSON.stringify(lookup));
await Bun.write(join(root, "local", "game-data.generated.json"), JSON.stringify(gameData));
await Bun.write(join(root, "local", "natives.generated.json"), JSON.stringify(explorer));
const docs = await loadDocs(join(repo, "docs"), DOC_PAGES);
for (const doc of docs) await Bun.write(join(dist, "docs", `${doc.slug}.html`), renderDoc(doc, docs, linker("../natives.html")));

await rm(join(dist, "downloads", "csharp-starter.zip"), { force: true });
await writeStarterBundles(dist);
await writeInspectorMenu(dist);
for (const entry of ["natives.ts", "gamedata.ts"]) {
  const built = await Bun.build({ entrypoints: [join(source, entry)], outdir: dist, target: "browser", minify: true });
  if (!built.success) throw new Error(built.logs.map(String).join("\n"));
}
// Ship exactly the assets the stylesheet uses (fonts and the causeway art),
// each font with its licence, into a cleared folder so stale files never linger.
const css = await Bun.file(join(source, "style.css")).text();
const used = [...new Set([...css.matchAll(/url\('assets\/([^']+)'\)/g)].map((m) => m[1]))];
const licences = used.filter((a) => a.endsWith(".woff2")).map((a) => a.replace(/\.woff2$/, "-OFL.txt"));
for (const licence of licences) {
  if (!existsSync(join(source, "assets", licence))) throw new Error(`font without a licence file: ${licence}`);
}
await rm(join(dist, "assets"), { recursive: true, force: true });
await mkdir(join(dist, "assets"), { recursive: true });
const publicFiles = ["style.css", "app.js", ...[...used, ...licences].map((asset) => `assets/${asset}`)];
await Promise.all(publicFiles.map((file) => copyFile(join(source, file), join(dist, file))));
console.log(
  `Built ${fmt(explorer.rows.length)} natives (${explorer.sources.sdk} SDK, ${explorer.sources.index} indexed, ${explorer.sources.emulated} emulated) and ${docs.length} docs pages in ${dist}`,
);

if (Bun.argv.includes("--serve")) {
  const server = Bun.serve({
    // HOST=0.0.0.0 serves the local network too (a phone on the same Wi-Fi).
    hostname: Bun.env.HOST ?? "127.0.0.1",
    port: Number(Bun.env.PORT ?? 4173),
    async fetch(request) {
      let path = decodeURIComponent(new URL(request.url).pathname.slice(1)) || "index.html";
      if (path.endsWith("/")) path += "index.html";
      const file = join(dist, path);
      if (relative(dist, file).split(sep).includes("..") || !(await Bun.file(file).exists())) {
        return new Response("Page not found", { status: 404 });
      }
      return new Response(Bun.file(file));
    },
  });
  console.log(`Preview: ${server.url}`);
}
