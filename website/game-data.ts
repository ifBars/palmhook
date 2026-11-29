// Game data for the site's browser: the SDK's named hashes (loadouts,
// weapons, characters, weather, ...) from ../reference/reference.json, which
// tools/build_reference_data.py writes. Shaped into compact rows for the page.
import { existsSync, readFileSync } from "node:fs";

export type Category = {
  id: string;
  title: string;
  /** What a mod does with these. */
  about: string;
  /** The `palmhook::hashes` module. */
  module: string;
  named: number;
  total: number;
  scriptNamed: number;
  scriptTotal: number;
};

export type LoadoutWeapon = { n: string; eq?: 1; inf?: 1; cond?: 1 };

export type GameRow = {
  /** Category id. */
  c: string;
  /** Name, or "" when only the hash is known. */
  n: string;
  /** Other names with the same hash. */
  a?: string[];
  /** Hash, 0x-prefixed, 8 hex digits. */
  h: string;
  /** Script uses. */
  u?: number;
  /** Loadout contents: weapons, included items, random pick. */
  w?: LoadoutWeapon[];
  i?: string[];
  r?: 1;
  /** For a weapon: the loadout that gives it alone. */
  l?: string;
};

export type GameData = { categories: Category[]; rows: GameRow[] };

// Shown first: what a modder looks for to give or spawn something.
const CATEGORIES: Omit<Category, "named" | "total" | "scriptNamed" | "scriptTotal">[] = [
  { id: "weapon_loadouts", title: "Weapons", module: "weapon_loadouts", about: "Give one weapon: each weapon with the loadout that gives it alone, equipped and with infinite ammo where the game has such a loadout." },
  { id: "loadouts", title: "Loadouts", module: "loadouts", about: "The game's weapon collections, as story peds, police and gangs get them." },
  { id: "characters", title: "Characters", module: "characters", about: "Story characters and named staff by name, to spawn." },
  { id: "weather", title: "Weather", module: "weather", about: "Weather types: the base types in capitals, then seasonal and time-of-day variants." },
  { id: "weapon_specs", title: "Weapon specs", module: "weapon_specs", about: "What the weapon natives take: check for a weapon, select it, read its ammo type." },
  { id: "ammo_types", title: "Ammo", module: "ammo_types", about: "Ammunition types, to set or read ammo." },
  { id: "relationship_groups", title: "Relationship groups", module: "relationship_groups", about: "Who is friendly or hostile to whom." },
  { id: "weapon_presets", title: "Weapon presets", module: "weapon_presets", about: "Weapons with their standard parts, as loadouts name them." },
  { id: "weapon_recipes", title: "Weapon recipes", module: "weapon_recipes", about: "Weapon variants with attachments and finishes, as ambient loadouts name them." },
  { id: "loadout_items", title: "Loadout items", module: "loadout_items", about: "Pieces loadouts include by name, often a random pick." },
];

type RefEntry = {
  hash: string;
  names: string[];
  script_uses: number;
  loadout?: string;
  contents?: { weapons: { weapon: string; flags: string[]; conditional?: boolean }[]; includes: string[]; random: boolean };
};
type RefCategory = { entries: RefEntry[]; named: number; total: number; script_hashes: number; script_hashes_named: number };

export function loadGameData(path: string): GameData | null {
  if (!existsSync(path)) return null;
  const reference = JSON.parse(readFileSync(path, "utf8")) as Record<string, RefCategory>;
  const categories: Category[] = [];
  const rows: GameRow[] = [];
  for (const meta of CATEGORIES) {
    const data = reference[meta.id];
    if (!data) continue;
    categories.push({ ...meta, named: data.named, total: data.total, scriptNamed: data.script_hashes_named, scriptTotal: data.script_hashes });
    for (const e of data.entries) {
      const row: GameRow = { c: meta.id, n: e.names[0] ?? "", h: e.hash };
      if (e.names.length > 1) row.a = e.names.slice(1);
      if (e.script_uses) row.u = e.script_uses;
      if (e.loadout) row.l = e.loadout;
      if (e.contents) {
        if (e.contents.weapons.length)
          row.w = e.contents.weapons.map((w) => {
            const out: LoadoutWeapon = { n: w.weapon };
            if (w.flags.includes("EquipThisWeapon")) out.eq = 1;
            if (w.flags.includes("InfiniteAmmo")) out.inf = 1;
            if (w.conditional) out.cond = 1;
            return out;
          });
        if (e.contents.includes.length) row.i = e.contents.includes;
        if (e.contents.random) row.r = 1;
      }
      rows.push(row);
    }
  }
  return { categories, rows };
}

/** The Rust constant `tools/build_reference_data.py` writes for a name. */
export function constName(name: string): string {
  const c = name.replace(/[^A-Za-z0-9]/g, "_").toUpperCase();
  return /^[0-9]/.test(c) ? `_${c}` : c;
}
