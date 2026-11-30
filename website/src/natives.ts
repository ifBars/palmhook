// Native explorer: a virtualized, filterable list beside a detail pane.
import { examples, luaFunctions, parameters, rustMethods } from "../api";
import { highlight, nativeLinker } from "../highlight";
import type { Explorer, Field, Row } from "../natives-data";
// Written by build-site.ts just before bundling; inlined into natives.js.
import generated from "../local/natives.generated.json";

const data = generated as unknown as Explorer;
const ROW = 34;
const $ = <T extends HTMLElement>(selector: string) => document.querySelector(selector) as T;

const listBox = $<HTMLDivElement>("#nx-list");
const spacer = $<HTMLDivElement>("#nx-spacer");
const detail = $<HTMLElement>("#nx-detail");
const query = $<HTMLInputElement>("#nx-query");
const regexToggle = $<HTMLButtonElement>("#nx-regex");
const namespaceSelect = $<HTMLSelectElement>("#nx-namespace");
const sortSelect = $<HTMLSelectElement>("#nx-sort");
const count = $<HTMLElement>("#nx-count");
const chips = [...document.querySelectorAll<HTMLButtonElement>("[data-filter]")];

const byHash = new Map(data.rows.map((row) => [row.h, row]));
const byOperation: Record<string, string> = {};
for (const row of data.rows) if (row.s) byOperation[row.s.op] = row.h;
const byLua = Object.fromEntries(Object.entries(luaFunctions).map(([op, fn]) => [fn, byOperation[op]]).filter(([, h]) => h));
const byRust = Object.fromEntries(Object.entries(rustMethods).map(([op, fn]) => [fn, byOperation[op]]).filter(([, h]) => h));
const linker = nativeLinker(byLua, byRust, byOperation, "");

type Item = { kind: "group"; ns: string; size: number } | { kind: "row"; row: Row };
let items: Item[] = [];
let selected: string | null = null;
let language = localStorage.getItem("vi-native-lang") ?? "rust";

const filters = new Set<string>();
const tests: Record<string, (row: Row) => boolean> = {
  sdk: (row) => !!row.s,
  layout: (row) => !!row.s?.lay,
  writes: (row) => !!row.s?.w,
  reads: (row) => !!row.s && !row.s.w,
  unnamed: (row) => !!row.un,
};

function matcher(): (row: Row) => boolean {
  const text = query.value.trim();
  if (!text) return () => true;
  if (regexToggle.getAttribute("aria-pressed") === "true") {
    let pattern: RegExp;
    try {
      pattern = new RegExp(text, "i");
      query.setCustomValidity("");
    } catch {
      query.setCustomValidity("Invalid regular expression");
      return () => false;
    }
    return (row) => pattern.test(row.n) || pattern.test(row.h) || (!!row.dn && pattern.test(row.dn)) || (!!row.s && pattern.test(row.s.op));
  }
  const terms = text.toLowerCase().split(/\s+/);
  return (row) => {
    const haystack = `${row.n} ${row.dn ?? ""} ${row.lb ?? ""} ${(row.alt ?? []).map((a) => a[0]).join(" ")} ${row.np ?? ""} ${row.h} ${row.r ?? ""} ${row.ns} ${row.s?.op ?? ""} ${row.un ? "unnamed" : ""}`.toLowerCase();
    return terms.every((term) => haystack.includes(term.replace(/^0x0*/, "0x")) || haystack.includes(term));
  };
}

function refilter() {
  const match = matcher();
  const ns = namespaceSelect.value;
  const rows = data.rows.filter(
    (row) => (!ns || row.ns === ns) && [...filters].every((f) => tests[f](row)) && match(row),
  );
  const sort = sortSelect.value;
  if (sort === "name") rows.sort((a, b) => listName(a).localeCompare(listName(b)));
  if (sort === "uses") rows.sort((a, b) => (b.u ?? 0) - (a.u ?? 0) || a.n.localeCompare(b.n));
  items = [];
  if (sort === "namespace") {
    let current = "";
    for (const row of rows) {
      if (row.ns !== current) {
        current = row.ns;
        items.push({ kind: "group", ns: current, size: rows.filter((r) => r.ns === current).length });
      }
      items.push({ kind: "row", row });
    }
  } else items = rows.map((row) => ({ kind: "row", row }));
  count.textContent = `${rows.length.toLocaleString()} of ${data.rows.length.toLocaleString()} natives`;
  spacer.style.height = `${items.length * ROW}px`;
  listBox.scrollTop = 0;
  paint();
  const url = new URL(location.href);
  for (const [key, value] of [["q", query.value.trim()], ["ns", ns], ["f", [...filters].join(",")], ["sort", sort === "namespace" ? "" : sort]] as const) {
    if (value) url.searchParams.set(key, value);
    else url.searchParams.delete(key);
  }
  history.replaceState(null, "", url);
}

/** Sort key: named first, then unnamed by hash. */
function listName(row: Row) {
  return row.dn ?? (row.un ? `~${row.lb ?? row.h}` : row.n);
}

function rowLabel(row: Row) {
  if (row.dn) return `<code>${row.dn}</code>`;
  if (row.un && row.lb) return `<span class="nx-unnamed" title="A community label, not the game's name">label</span><code class="nx-dim">${row.lb}</code>`;
  if (row.un) return `<span class="nx-unnamed">unnamed</span><code class="nx-dim">${row.h}</code>`;
  return `<code>${row.n}</code>`;
}

function badge(text: string, kind: string) {
  return `<span class="nx-badge nx-${kind}">${text}</span>`;
}

function paint() {
  const top = listBox.scrollTop;
  const first = Math.max(0, Math.floor(top / ROW) - 8);
  const last = Math.min(items.length, Math.ceil((top + listBox.clientHeight) / ROW) + 8);
  let html = "";
  for (let i = first; i < last; i++) {
    const item = items[i];
    const y = i * ROW;
    if (item.kind === "group") {
      html += `<div class="nx-group" style="top:${y}px">${item.ns}<span>${item.size}</span></div>`;
      continue;
    }
    const row = item.row;
    const flags = (row.s ? badge("SDK", "sdk") : "") + (row.s?.w ? badge("writes", "writes") : "") + (row.nsi ? badge("ns?", "inferred") : "");
    const cells = row.a === undefined ? "" : `${row.a}→${row.o}`;
    html += `<a class="nx-row${row.h === selected ? " is-selected" : ""}" style="top:${y}px" href="#${row.h}" data-hash="${row.h}" role="option" aria-selected="${row.h === selected}">
      ${rowLabel(row)}${flags}<span class="nx-cells" title="argument → result cells">${cells}</span></a>`;
  }
  spacer.innerHTML = html;
}

const hex = (n: number) => `0x${n.toString(16).toUpperCase()}`;

function ranges(list: string[]): [number, number][] {
  return list.map((entry) => {
    const [offset, size] = entry.slice(1).split("/");
    const start = Number.parseInt(offset, 16);
    return [start, start + Number(size)];
  });
}

function covered(field: Field, reads: [number, number][]) {
  return reads.some(([a, b]) => a < field.offset + field.size && b > field.offset);
}

const argName: Record<string, string> = {
  Entity: "entity",
  PersistentCharacter: "character",
  Vector: "vector",
  WorldPosition: "position",
  Float: "value",
  Int: "value",
  Hash: "hash",
  Boolean: "enabled",
  Outfit: "outfit",
  Unsigned: "value",
  Model: "model",
};

function declaration(row: Row) {
  if (!row.s) {
    const out = row.o ? `cells[${row.o}]` : "void";
    return `// Not in the SDK yet: raw cell counts from the scripts\n${out} ${row.dn ?? row.n}(cells[${row.a ?? "?"}]);`;
  }
  const names = new Map<string, number>();
  const known = parameters[row.s.op];
  const args = row.s.args.map((kind, i) => {
    if (known?.[i]) return `${kind} ${known[i]}`;
    const base = argName[kind] ?? "value";
    const n = (names.get(base) ?? 0) + 1;
    names.set(base, n);
    return `${kind} ${n > 1 ? base + n : base}`;
  });
  const output = row.s.out ? `\n// Pointer outputs: ${row.s.out.join(", ")}` : "";
  return `// ${row.s.op}${output}\n${row.s.ret === "Unit" ? "void" : row.s.ret} ${row.dn ?? row.n}(${args.join(", ")});`;
}

function levels(row: Row) {
  const pass = (label: string, note = "") => `<li class="is-pass"><span aria-hidden="true">✓</span>${label}${note ? `<small>${note}</small>` : ""}</li>`;
  const open = (label: string, note = "") => `<li class="is-open"><span aria-hidden="true">○</span>${label}${note ? `<small>${note}</small>` : ""}</li>`;
  const out: string[] = [];
  out.push(row.r ? pass("Wrapper check", `RVA ${row.r}: status test and embedded hash`) : open("Wrapper check", "wrapper evidence unavailable"));
  if (!row.s) {
    out.push(open("SDK signature", "add it to the catalog with a reviewed signature"));
    return out.join("");
  }
  out.push(pass("SDK signature", row.s.op));
  if (row.s.lay) {
    out.push(pass("ScarlettPort layout", `${row.a} argument cells, ${row.o} result cells`));
    out.push(
      row.s.e
        ? row.s.e.ok
          ? pass("Emulated", "every encoded argument read at the expected width")
          : open("Emulated", "mismatch: see the receipt")
        : pass("Emulated", "passed when added to the SDK; run tools/emulate_scarlett_wrappers.py to repeat it"),
    );
    out.push(pass("Real image", "verified after ScarlettPort's loader mapped the executable"));
  } else out.push(open("ScarlettPort layout", "this build has no layout yet"));
  out.push(open("In game", "effect not confirmed for every native; report what you see"));
  return out.join("");
}

function layoutTable(row: Row) {
  const fields = row.s?.lay;
  if (!fields) return "";
  const reads = row.s?.e ? ranges(row.s.e.reads) : null;
  const body = fields
    .map((f) => {
      let source;
      if (f.scratch) {
        const [slot, cells] = f.scratch;
        source = `Output pointer <small>scratch ${slot}–${slot + cells - 1}</small>`;
      } else if (f.constant !== undefined) {
        source = `<span class="nx-const">const ${f.constant}</span>`;
      } else {
        source = `${row.s!.args[f.argument!]} <small>argument ${f.argument! + 1}${f.reference ? " by reference" : ""}</small>`;
      }
      const read = reads ? (covered(f, reads) ? `<span class="is-pass">read</span>` : `<span class="is-open">ignored</span>`) : "–";
      return `<tr><td><code>${f.offset} <small>(${hex(f.offset)})</small></code></td><td>${f.size}</td><td>${source}</td><td>${read}</td></tr>`;
    })
    .join("");
  const writes = row.s?.e?.writes.length ? `<p class="nx-note">Result cells written: <code>${row.s.e.writes.join(", ")}</code></p>` : "";
  const notes = row.s?.e?.notes.length ? `<p class="nx-note">${row.s.e.notes.join(". ")}.</p>` : "";
  return `<section class="nx-section"><h3>Argument cells</h3>
    <table class="nx-table"><thead><tr><th>Offset</th><th>Bytes</th><th>Encodes</th><th>Wrapper</th></tr></thead><tbody>${body}</tbody></table>
    <p class="nx-note">Cells not listed are zero. ${reads ? "“Read” comes from running the real wrapper in an emulator." : ""}</p>${writes}${notes}</section>`;
}

function examplesBlock(row: Row) {
  if (!row.s) {
    return `<section class="nx-section"><h3>Using it</h3><p>This native has no reviewed signature yet, so the SDK does not offer it. Adding one takes a signature from the scripts' call sites, a cell layout, and the checks described in <a href="docs/natives.html">Natives and builds</a>.</p></section>`;
  }
  const code = examples(row.s.op, row.h, row.s.args, row.s.ret, row.s.out);
  const tabs = (["rust", "lua", "raw"] as const).filter((k) => code[k]);
  if (!tabs.includes(language as never)) language = tabs[0];
  const names: Record<string, string> = { rust: "Rust", lua: "Lua", raw: "By hash" };
  const panel = (k: string) => `<pre class="code" data-lang="${k}"${k === language ? "" : " hidden"}><code>${highlight(code[k], k === "lua" ? "lua" : "rust", linker)}</code></pre>`;
  return `<section class="nx-section"><h3>Examples</h3>
    <div class="nx-tabs" role="tablist">${tabs.map((k) => `<button type="button" role="tab" data-lang="${k}" aria-selected="${k === language}">${names[k]}</button>`).join("")}</div>
    ${tabs.map(panel).join("")}
    ${row.s.w ? `<p class="nx-note warn">Changes game state: the backend refuses it unless mutation is turned on.</p>` : ""}</section>`;
}

function usage(row: Row) {
  if (row.u === undefined) return "";
  const width = Math.min(100, (Math.log10(row.u + 1) / Math.log10(100_000)) * 100);
  return `<section class="nx-section"><h3>Script usage</h3><div class="nx-usage"><span style="width:${width}%"></span></div>
    <p>${row.u.toLocaleString()} call sites in ${row.f?.toLocaleString()} of the build's decompiled scripts.</p></section>`;
}

function nameNote(row: Row) {
  if (!row.un) return "";
  const named = row.dn ? `Named by ${row.dns}. ` : "";
  const others = row.alt?.length
    ? ` Other proposed names that also fit the wrapper order: ${row.alt.map((a) => `<code>${a[0]}</code> (${a[1]})`).join("; ")}.`
    : "";
  const label = !row.dn && row.lb
    ? ` Community label <code>${row.lb}</code> from ${row.lbs}: it describes what the native seems to do and is not the game's name.`
    : "";
  const between = row.win
    ? ` Its real name sorts between <code>${row.win[0]}</code> and <code>${row.win[1]}</code>, the nearest named wrappers before and after it.`
    : "";
  const start = row.np
    ? ` Its real name starts with <code>${row.np}</code>: wrappers are laid out alphabetically by name, and this one sits between two named neighbours that share that prefix.`
    : "";
  const ns = row.nsi
    ? ` Its namespace is inferred: the nearest named wrappers on both sides of its address are ${row.ns} natives.`
    : row.ns === "UNNAMED"
      ? " Its neighbouring wrappers do not agree on a namespace."
      : "";
  return `<p class="nx-note">${named}The scripts call this native only by hash, so it has no recorded name. Hashes cannot be reversed into names.${label}${between}${start}${others}${ns}</p>`;
}

/** How show() records the selection: a new history entry (clicks), the current one (arrow keys, page load), or none (Back and Forward). */
type HistoryMode = "push" | "replace" | "none";

function show(hash: string | null, scroll = false, record: HistoryMode = "push") {
  const row = hash ? byHash.get(hash.toUpperCase().replace(/^0X/, "0x")) : undefined;
  if (!row) {
    detail.innerHTML = `<div class="nx-empty"><h2>Pick a native</h2><p>Search by name, hash or wrapper address, or filter to the ${data.sources.sdk} natives the SDK covers. Press <kbd>/</kbd> to search, then <kbd>↓</kbd> to step through results.</p></div>`;
    selected = null;
    paint();
    return;
  }
  selected = row.h;
  document.title = `${row.dn ?? (row.un ? (row.lb ?? row.h) : row.n)} · Native explorer · Palmhook`;
  detail.innerHTML = `
    <p class="nx-meta"><span>${row.ns}${row.nsi ? " (inferred)" : ""}</span>${row.dc && !row.un ? `<span title="The decompiler's class for this native">decompiler: ${row.dc}</span>` : ""}</p>
    <h2 class="nx-name">${row.dn ?? (row.un ? (row.lb ? `${row.lb} <small class="nx-dim">label</small>` : "Unnamed native") : row.n)}</h2>
    ${nameNote(row)}
    <p class="nx-ids"><button type="button" class="nx-copy" data-copy="${row.h}" title="Copy hash"><code>${row.h}</code></button>${row.r ? `<span>RVA <code>${row.r}</code></span>` : ""}<a href="#${row.h}" class="nx-link" data-copy-link>Copy link</a></p>
    ${row.s || row.a !== undefined ? `<pre class="code nx-decl"><code>${highlight(declaration(row), "rust")}</code></pre>` : ""}
    <section class="nx-section"><h3>Verification</h3><ul class="nx-levels">${levels(row)}</ul></section>
    ${layoutTable(row)}${examplesBlock(row)}${usage(row)}`;
  if (record !== "none" && location.hash !== `#${row.h}`) {
    const url = `${location.search}#${row.h}`;
    if (record === "push") history.pushState(null, "", url);
    else history.replaceState(null, "", url);
  }
  paint();
  if (scroll) {
    const index = items.findIndex((item) => item.kind === "row" && item.row.h === row.h);
    if (index >= 0) {
      const y = index * ROW;
      if (y < listBox.scrollTop || y > listBox.scrollTop + listBox.clientHeight - ROW) listBox.scrollTop = y - listBox.clientHeight / 3;
      paint();
    }
  }
}

function step(delta: number) {
  const rows = items.flatMap((item, i) => (item.kind === "row" ? [[i, item.row.h] as const] : []));
  if (!rows.length) return;
  const at = rows.findIndex(([, h]) => h === selected);
  const next = rows[Math.max(0, Math.min(rows.length - 1, at < 0 ? 0 : at + delta))];
  show(next[1], true, "replace");
}

// Wire up.
for (const ns of [...new Set(data.rows.map((row) => row.ns))].sort()) {
  namespaceSelect.add(new Option(`${ns} (${data.rows.filter((r) => r.ns === ns).length})`, ns));
}
const params = new URL(location.href).searchParams;
query.value = params.get("q") ?? "";
namespaceSelect.value = params.get("ns") ?? "";
sortSelect.value = params.get("sort") ?? "namespace";
if (sortSelect.selectedIndex === -1) sortSelect.value = "namespace";
for (const f of (params.get("f") ?? "").split(",").filter((f) => tests[f])) filters.add(f);
for (const chip of chips) {
  chip.setAttribute("aria-pressed", String(filters.has(chip.dataset.filter!)));
  chip.addEventListener("click", () => {
    const f = chip.dataset.filter!;
    if (filters.has(f)) filters.delete(f);
    else filters.add(f);
    chip.setAttribute("aria-pressed", String(filters.has(f)));
    refilter();
  });
}
query.addEventListener("input", refilter);
namespaceSelect.addEventListener("change", refilter);
sortSelect.addEventListener("change", refilter);
regexToggle.addEventListener("click", () => {
  regexToggle.setAttribute("aria-pressed", String(regexToggle.getAttribute("aria-pressed") !== "true"));
  refilter();
});
listBox.addEventListener("scroll", () => requestAnimationFrame(paint), { passive: true });
listBox.addEventListener("click", (event) => {
  const link = (event.target as HTMLElement).closest<HTMLAnchorElement>("[data-hash]");
  if (!link) return;
  event.preventDefault();
  show(link.dataset.hash!);
  if (matchMedia("(max-width: 860px)").matches) detail.scrollIntoView({ behavior: "smooth" });
});
detail.addEventListener("click", async (event) => {
  const target = event.target as HTMLElement;
  const tab = target.closest<HTMLButtonElement>(".nx-tabs button");
  if (tab) {
    language = tab.dataset.lang!;
    localStorage.setItem("vi-native-lang", language);
    for (const b of detail.querySelectorAll<HTMLButtonElement>(".nx-tabs button")) b.setAttribute("aria-selected", String(b === tab));
    for (const p of detail.querySelectorAll<HTMLElement>("pre[data-lang]")) p.hidden = p.dataset.lang !== language;
    return;
  }
  const copy = target.closest<HTMLElement>("[data-copy], [data-copy-link]");
  if (copy) {
    event.preventDefault();
    const text = copy.dataset.copy ?? location.href;
    await navigator.clipboard?.writeText(text).catch(() => {});
    copy.classList.add("copied");
    setTimeout(() => copy.classList.remove("copied"), 900);
    return;
  }
  const native = target.closest<HTMLAnchorElement>("a.tok-native");
  if (native) {
    event.preventDefault();
    show(native.getAttribute("href")!.slice(1), true);
  }
});
document.addEventListener("keydown", (event) => {
  const typing = document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLSelectElement;
  if (event.key === "/" && !typing) {
    event.preventDefault();
    query.focus();
    query.select();
  } else if ((event.key === "ArrowDown" || event.key === "ArrowUp") && (!typing || document.activeElement === query)) {
    event.preventDefault();
    step(event.key === "ArrowDown" ? 1 : -1);
  } else if (event.key === "Escape" && document.activeElement === query) {
    query.value = "";
    refilter();
  }
});
// Back and Forward step through the natives opened, not just the pages.
window.addEventListener("hashchange", () => show(location.hash.slice(1) || null, true, "none"));
window.addEventListener("resize", () => paint());

refilter();
show(location.hash.slice(1) || null, true, "replace");
document.body.classList.add("nx-ready");
