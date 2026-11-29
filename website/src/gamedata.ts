// Game data browser: the SDK's named hashes by category, searchable, with
// the code to give, spawn or set each one.
import { highlight } from "../highlight";
import { constName, type GameData, type GameRow } from "../game-data";
// Written by build-site.ts just before bundling; inlined into gamedata.js.
import generated from "../local/game-data.generated.json";

const data = generated as unknown as GameData;
const $ = <T extends HTMLElement>(selector: string) => document.querySelector(selector) as T;

const tabs = $<HTMLDivElement>("#gd-tabs");
const listBox = $<HTMLDivElement>("#gd-list");
const detail = $<HTMLElement>("#gd-detail");
const query = $<HTMLInputElement>("#gd-query");
const count = $<HTMLElement>("#gd-count");
const chips = [...document.querySelectorAll<HTMLButtonElement>("[data-gd-filter]")];

const categories = new Map(data.categories.map((c) => [c.id, c]));
const key = (row: GameRow) => `${row.c}/${row.h}`;
const byKey = new Map(data.rows.map((row) => [key(row), row]));
// Name -> rows with that name, for links between categories.
const byName = new Map<string, GameRow[]>();
for (const row of data.rows) for (const n of [row.n, ...(row.a ?? [])]) if (n) byName.set(n.toLowerCase(), [...(byName.get(n.toLowerCase()) ?? []), row]);

let category = data.categories[0]?.id ?? "";
let selected: string | null = null;
const filters = new Set<string>();
const tests: Record<string, (row: GameRow) => boolean> = {
  named: (row) => !!row.n,
  used: (row) => !!row.u,
};

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const fmt = (n: number) => n.toLocaleString("en-US");

/** "WEAPONPRESET_SHOTGUN_PUMPACTION_STANDARD" -> "Shotgun pumpaction". */
function friendly(row: GameRow): string {
  if (!row.n) return "";
  if (row.c !== "weapon_loadouts" && row.c !== "weapon_presets") return "";
  const core = row.n.replace(/^WEAPONPRESET_|^WEAPONSPEC_/, "").replace(/_STANDARD$|_DEFAULT$/, "").replace(/_/g, " ").toLowerCase();
  return core.charAt(0).toUpperCase() + core.slice(1);
}

/** The weapon family a name belongs to: PISTOL_POLYMER, MELEE_BAT, ... */
function family(name: string): string | null {
  const m = /^(?:WEAPONPRESET|WEAPONSPEC|WEAPONRECIPE)_([A-Z]+_[A-Z0-9]+)/i.exec(name);
  return m ? m[1].toUpperCase() : null;
}

function matches(row: GameRow, terms: string[]): boolean {
  const hay = `${row.n} ${(row.a ?? []).join(" ")} ${friendly(row)} ${row.h} ${row.l ?? ""}`.toLowerCase();
  return terms.every((t) => hay.includes(t) || hay.includes(t.replace(/^0x0*/, "0x")));
}

let shown: GameRow[] = [];

/** Character, mission and ambient variants of a weapon, listed after the standard ones. */
const VARIANT = /CHARACTER|MISSION|AMBIENT|ARCADE|_IE_|SHOP|EXCON|BRAND|HAMMERLADY|_0[0-9]/;
const standardFirst = (a: GameRow, b: GameRow) => Number(VARIANT.test(a.n)) - Number(VARIANT.test(b.n));

function refilter() {
  const text = query.value.trim().toLowerCase();
  const terms = text ? text.split(/\s+/) : [];
  // A search looks in every category; browsing shows the chosen one.
  shown = data.rows.filter(
    (row) => (terms.length ? true : row.c === category) && [...filters].every((f) => tests[f](row)) && (!terms.length || matches(row, terms)),
  );
  if (!terms.length && (category === "weapon_loadouts" || category === "weapon_presets")) shown.sort(standardFirst);
  for (const b of tabs.querySelectorAll<HTMLButtonElement>("button")) {
    const id = b.dataset.category!;
    b.setAttribute("aria-selected", String(!terms.length && id === category));
    const n = terms.length ? shown.filter((r) => r.c === id).length : categories.get(id)!.total;
    b.querySelector("small")!.textContent = fmt(n);
  }
  count.textContent = `${fmt(shown.length)} ${terms.length ? "matches" : "entries"}`;
  paint();
}

function rowHtml(row: GameRow): string {
  const label = row.n
    ? friendly(row)
      ? `<span class="gd-name" title="${escape(row.n)}">${escape(friendly(row))}</span>`
      : `<code class="gd-code">${escape(row.n)}</code>`
    : `<span class="nx-unnamed">unknown name</span>`;
  const where = query.value.trim() ? `<span class="nx-badge">${escape(categories.get(row.c)!.title)}</span>` : "";
  const uses = row.u ? `<span class="gd-uses" title="Calls in the story scripts">${fmt(row.u)}×</span>` : "";
  return `<a class="gd-row${key(row) === selected ? " is-selected" : ""}" href="#${key(row)}" data-key="${key(row)}" role="option" aria-selected="${key(row) === selected}">${label}${where}${uses}<code class="gd-hash">${row.h}</code></a>`;
}

function paint() {
  // At most a few thousand rows: plain DOM, painted in one go.
  listBox.innerHTML = shown.length
    ? shown.map(rowHtml).join("")
    : `<p class="nx-empty-list">Nothing matches. Try part of a name, or a hash such as <code>0xAFEF2A99</code>.</p>`;
}

function link(name: string, label = name): string {
  const target = byName.get(name.toLowerCase())?.[0];
  return target ? `<a href="#${key(target)}" data-key="${key(target)}"><code>${escape(label)}</code></a>` : `<code>${escape(label)}</code>`;
}

/** The constant, or the bare hash when the name is unknown. */
function constant(row: GameRow): string {
  const module = categories.get(row.c)!.module;
  return row.n ? `hashes::${module}::${constName(row.n)}` : row.h;
}

function code(row: GameRow): string {
  const c = constant(row);
  const ped = "let ped = natives.player_ped_id()?;\n";
  switch (row.c) {
    case "weapon_loadouts":
      return `${ped}// Gives ${friendly(row) || row.n} through the loadout ${row.l}.\nnatives.give_loadout(ped, ${c})?;`;
    case "loadouts":
      return `${ped}natives.give_loadout(ped, ${c})?;`;
    case "characters":
      return `let ped = natives.spawn_character(${c})?;\nif ped.is_none() {\n    // The game has no such character here (yet).\n}`;
    case "weather":
      return `natives.set_weather_type(${c})?;`;
    case "weapon_specs":
      return `${ped}if natives.has_ped_got_weapon(ped, ${c})? {\n    natives.set_current_ped_weapon(ped, ${c}, true)?;\n}`;
    case "ammo_types":
      return `${ped}natives.set_ped_ammo_by_type(ped, ${c}, 250)?;\nlet left = natives.get_ped_ammo_by_type(ped, ${c})?;`;
    case "relationship_groups":
      return `${ped}natives.set_ped_relationship_group_hash(ped, ${c})?;`;
    default:
      return `// No native takes this directly: loadouts give it.\nlet hash = ${c};`;
  }
}

function contents(row: GameRow): string {
  if (!row.w && !row.i) return row.c === "loadouts" || row.c === "loadout_items" ? `<section class="nx-section"><h3>Contents</h3><p class="nx-note">Gives nothing: the default, empty loadout.</p></section>` : "";
  const weapons = (row.w ?? [])
    .map((w) => {
      const marks = [w.eq ? "equipped" : "", w.inf ? "infinite ammo" : "", w.cond ? "only at some story points" : ""].filter(Boolean).join(", ");
      return `<li>${link(w.n)}${marks ? `<small>${marks}</small>` : ""}</li>`;
    })
    .join("");
  const includes = (row.i ?? []).map((i) => `<li>${link(i)}<small>included item</small></li>`).join("");
  return `<section class="nx-section"><h3>Contents${row.r ? " (one picked at random)" : ""}</h3><ul class="gd-contents">${weapons}${includes}</ul></section>`;
}

function related(row: GameRow): string {
  const out: string[] = [];
  if (row.c === "weapon_loadouts" && row.l) out.push(`<li>Given by ${link(row.l)}</li>`);
  // A preset or recipe: the loadout that gives it alone.
  const giver = data.rows.find((r) => r.c === "weapon_loadouts" && r.n === row.n && row.c !== "weapon_loadouts");
  if (giver) out.push(`<li>Give it alone: ${link(giver.n, "Weapons › " + (friendly(giver) || giver.n))}</li>`);
  // Loadouts that give this weapon or include this item.
  if (row.n && ["weapon_presets", "weapon_recipes", "weapon_loadouts", "loadout_items"].includes(row.c)) {
    const users = data.rows.filter((r) => r.c === "loadouts" && ((r.w ?? []).some((w) => w.n === row.n) || (r.i ?? []).includes(row.n)));
    if (users.length) out.push(`<li>In ${users.length} loadout${users.length > 1 ? "s" : ""}: ${users.slice(0, 8).map((u) => link(u.n)).join(" ")}${users.length > 8 ? " …" : ""}</li>`);
  }
  // Same weapon family across specs, presets and the give table.
  const fam = row.n ? family(row.n) : null;
  if (fam) {
    const kin = data.rows.filter((r) => r !== row && r.n && family(r.n) === fam && (r.c === "weapon_specs" || r.c === "weapon_loadouts")).slice(0, 8);
    if (kin.length) out.push(`<li>Same weapon: ${kin.map((k) => link(k.n, `${categories.get(k.c)!.title} › ${k.n}`)).join(" ")}</li>`);
  }
  return out.length ? `<section class="nx-section"><h3>Related</h3><ul class="gd-related">${out.join("")}</ul></section>` : "";
}

function show(k: string | null) {
  selected = k;
  const row = k ? byKey.get(k) : undefined;
  for (const a of listBox.querySelectorAll<HTMLElement>(".gd-row")) {
    const on = a.dataset.key === k;
    a.classList.toggle("is-selected", on);
    a.setAttribute("aria-selected", String(on));
  }
  if (!row) {
    const c = categories.get(category)!;
    detail.innerHTML = `<div class="nx-empty"><h2>${escape(c.title)}</h2><p>${escape(c.about)}</p>
      <p>${fmt(c.named)} named of ${fmt(c.total)}${c.scriptTotal ? `; ${fmt(c.scriptNamed)} of the ${fmt(c.scriptTotal)} hashes the story scripts use are named` : ""}. Pick an entry for its hash and the code that uses it.</p>
      <p class="nx-note">Search looks in every category. Press <kbd>/</kbd> to search.</p>
      <p class="nx-note">Not here yet: ped, vehicle and object model names. They are in binary game resources the tools cannot read yet (<a href="docs/reference-data.html#not-named-yet">what is missing</a>).</p></div>`;
    return;
  }
  const c = categories.get(row.c)!;
  const snippet = code(row);
  detail.innerHTML = `
    <p class="nx-meta"><span>${escape(c.title)}</span>${row.u ? `<span>${fmt(row.u)} calls in the story scripts</span>` : ""}</p>
    <h2 class="nx-name">${escape(friendly(row) || row.n || "Unknown name")}</h2>
    ${friendly(row) ? `<p class="gd-sub"><code>${escape(row.n)}</code></p>` : ""}
    ${row.a?.length ? `<p class="gd-sub">Also named ${row.a.map((a) => `<code>${escape(a)}</code>`).join(", ")}</p>` : ""}
    <p class="nx-ids"><button type="button" class="nx-copy" data-copy="${row.h}" title="Copy hash"><code>${row.h}</code></button>${row.n ? `<button type="button" class="nx-copy" data-copy="${constant(row)}" title="Copy the Rust constant"><code>${escape(constant(row))}</code></button>` : ""}<a href="#${key(row)}" class="nx-link" data-copy-link>Copy link</a></p>
    ${row.n ? "" : `<p class="nx-note">The story scripts use this hash, but its name has not been found. Use the hash itself.</p>`}
    <section class="nx-section"><h3>Use it</h3>
      <div class="code-bar"><span>Rust · palmhook</span><span class="lang">rust</span><button type="button" class="copy-code" data-copy="${escape(snippet)}">Copy</button></div>
      <pre class="code"><code>${highlight(snippet, "rust")}</code></pre>
      ${["weapon_loadouts", "loadouts", "characters", "weather", "ammo_types", "relationship_groups"].includes(row.c) ? `<p class="nx-note warn">Changes the game: needs mutation enabled (<code>VI_COMPANION_MUTATION=1</code>).</p>` : ""}
    </section>
    ${contents(row)}
    ${related(row)}`;
}

/** Selection lives in the URL hash: a category id ("#weather") or an entry key ("#weather/0x..."). */
function fromHash() {
  const k = decodeURIComponent(location.hash.slice(1));
  const tab = categories.has(k) ? k : !k && !query.value.trim() ? data.categories[0]?.id : null;
  if (tab) {
    if (tab !== category) {
      category = tab;
      query.value = "";
      refilter();
    }
    show(null);
    return;
  }
  const row = byKey.get(k);
  if (row && !query.value.trim() && row.c !== category) {
    category = row.c;
    refilter();
  }
  show(row ? k : null);
}

tabs.innerHTML = data.categories
  .map((c) => `<button type="button" role="tab" data-category="${c.id}" aria-selected="false">${escape(c.title)}<small></small></button>`)
  .join("");
tabs.addEventListener("click", (event) => {
  const b = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-category]");
  if (!b) return;
  go(b.dataset.category!);
});
for (const chip of chips) {
  chip.addEventListener("click", () => {
    const f = chip.dataset.gdFilter!;
    if (filters.has(f)) filters.delete(f);
    else filters.add(f);
    chip.setAttribute("aria-pressed", String(filters.has(f)));
    refilter();
  });
}
query.addEventListener("input", refilter);
addEventListener("keydown", (event) => {
  if (event.key === "/" && document.activeElement !== query) {
    event.preventDefault();
    query.focus();
  }
});
document.addEventListener("click", async (event) => {
  const target = event.target as HTMLElement;
  const copy = target.closest<HTMLElement>("[data-copy], [data-copy-link]");
  if (copy) {
    event.preventDefault();
    await navigator.clipboard?.writeText(copy.dataset.copy ?? location.href).catch(() => {});
    copy.classList.add("copied");
    setTimeout(() => copy.classList.remove("copied"), 900);
    return;
  }
  const to = target.closest<HTMLAnchorElement>("a[data-key]");
  if (to) {
    event.preventDefault();
    go(to.dataset.key!);
    if (matchMedia("(max-width: 860px)").matches) detail.scrollIntoView({ behavior: "smooth" });
  }
});
/** Open an entry or category as a new history entry, so Back returns to the previous one. */
function go(k: string) {
  if (decodeURIComponent(location.hash.slice(1)) !== k) history.pushState(null, "", `${location.search}#${k}`);
  fromHash();
}
// Back and Forward (and hand-edited hashes) restore the entry or category.
addEventListener("hashchange", fromHash);

const initial = new URLSearchParams(location.search).get("q");
if (initial) query.value = initial;
refilter();
fromHash();
