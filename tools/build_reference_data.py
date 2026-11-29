"""Build the SDK's reference data: named hashes for loadouts (the weapon
collections `_GIVE_WEAPON_COLLECTION_TO_PED` gives), weapon specs (what the
weapon natives take), weapon presets, weather types, relationship groups,
ammo types and story characters, for mod developers (the role ScriptHook's
and FiveM's hash lists play for GTA V).

Usage: python -I build_reference_data.py <extracted text dir> <scripts dir> <out dir>

Inputs, read only:
- the text documents `extract_rpf_text.py` decoded from the game's archives
  (names, loadout contents, weather types);
- the decompiled scripts (which hashes the game passes to which natives).

A name is kept only if its joaat hash is one the game uses: a script passes
it to the matching native argument, or a game data file defines it. Weapon
spec names are mostly not in the text data, so candidates are generated
from the weapon preset and weapon names the data does hold
(`WEAPONSPEC_<type>_<model>_<variant>`) and kept only when they match a hash
the scripts pass to a weapon native.

Output: `reference.json` (every category, with script use counts, sources
and loadout contents) and `reference_hashes.rs` (Rust constants).
"""
import collections
import json
import re
import sys
from pathlib import Path


def joaat(text: str) -> int:
    h = 0
    for c in text.lower().encode():
        h = (h + c) & 0xFFFFFFFF
        h = (h + (h << 10)) & 0xFFFFFFFF
        h ^= h >> 6
    h = (h + (h << 3)) & 0xFFFFFFFF
    h ^= h >> 11
    return (h + (h << 15)) & 0xFFFFFFFF


# (category, native, argument cell). An entity takes two cells, so the
# cell index counts them as the decompiled call writes them.
USES = [
    ("loadouts", "_GIVE_WEAPON_COLLECTION_TO_PED", 2),
    ("weapon_specs", "SET_CURRENT_PED_WEAPON", 2),
    ("weapon_specs", "HAS_PED_GOT_WEAPON", 2),
    ("weapon_specs", "GET_PED_AMMO_TYPE_FROM_WEAPON", 2),
    ("weapon_specs", "IS_WEAPON_VALID", 0),
    ("weapon_specs", "IS_WEAPON_A_GUN", 0),
    ("weapon_specs", "IS_WEAPON_MELEE_WEAPON", 0),
    ("weapon_specs", "GET_WEAPONTYPE_GROUP", 0),
    ("ammo_types", "SET_PED_AMMO_BY_TYPE", 2),
    ("ammo_types", "GET_PED_AMMO_BY_TYPE", 2),
    ("weather", "SET_WEATHER_TYPE", 0),
    ("weather", "SET_CURR_WEATHER_STATE", 0),
    ("relationship_groups", "SET_PED_RELATIONSHIP_GROUP_HASH", 2),
    ("relationship_groups", "SET_RELATIONSHIP_BETWEEN_GROUPS", 1),
    ("relationship_groups", "SET_RELATIONSHIP_BETWEEN_GROUPS", 2),
    ("characters", "_0xCFF4391AEED220A9", 0),
    ("characters", "_CREATE_PERSISTENT_CHARACTER", 0),
]

LITERAL = re.compile(r"0x[0-9A-Fa-f]+|-?\d+")
IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]{2,79}")


def split_args(text: str, start: int):
    """Top-level arguments of the call whose '(' is at `start`, or None."""
    depth, args, cur = 0, [], []
    for i in range(start + 1, min(len(text), start + 2000)):
        c = text[i]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                args.append("".join(cur).strip())
                return args
            depth -= 1
        elif c == "," and depth == 0:
            args.append("".join(cur).strip())
            cur = []
            continue
        cur.append(c)
    return None


def script_uses(scripts: Path):
    """category -> hash -> count of literal uses in the scripts."""
    natives = collections.defaultdict(list)
    for category, native, cell in USES:
        natives[native].append((category, cell))
    pattern = re.compile(r"\b(" + "|".join(re.escape(n) for n in natives) + r")\(")
    uses = collections.defaultdict(collections.Counter)
    for path in scripts.glob("*.ysc.cs"):
        text = path.read_text(encoding="utf-8", errors="ignore")
        for m in pattern.finditer(text):
            args = split_args(text, m.end() - 1)
            if not args or args[0].startswith("VmValue"):
                continue
            for category, cell in natives[m.group(1)]:
                if cell < len(args):
                    lit = args[cell].strip("()")
                    if LITERAL.fullmatch(lit):
                        value = int(lit, 16) if lit.startswith("0x") else int(lit)
                        if value not in (0, 1, -1):
                            uses[category][value & 0xFFFFFFFF] += 1
    return uses


def documents(extracted: Path):
    for path in sorted(extracted.rglob("*.txt")):
        yield f"{path.parent.name}/{path.name}", path.read_bytes().decode("utf-8", "ignore")


def section(text: str, tag: str) -> str:
    start = text.find(f"<{tag}>")
    if start < 0:
        return ""
    end = text.find(f"</{tag}>", start)
    return text[start:end if end > 0 else len(text)]


def items(block: str):
    """The top-level <Item> blocks of a list section."""
    return re.split(r"\r?\n    <Item(?=[ >])", block)[1:]


def loadout_data(docs):
    """(loadouts, named loadout items): name -> contents."""
    loadouts, named = {}, {}
    for _, text in docs:
        if "<CPedInventoryLoadOutManager>" not in text:
            continue
        for target, tag in ((loadouts, "LoadOuts"), (named, "NamedLoadoutItems")):
            for block in items(section(text, tag)):
                # Loadouts name themselves in <Name>; named items in key="...".
                name = re.match(r'[^>]*key="([^"]+)"', block) or re.search(r"<Name>([^<]+)</Name>", block)
                if not name:
                    continue
                body = block[name.end():]
                weapons = []
                for w in re.finditer(r'<Item type="CLoadOutWeapon">(.*?)</Item>', body, re.S):
                    inner = w.group(1)
                    weapon = re.search(r"<Weapon(Preset|Spec|Recipe)>([^<]+)</Weapon\1>", inner)
                    flags = re.search(r"<Flags>([^<]*)</Flags>", inner)
                    if weapon:
                        # A few names in the data carry stray spaces.
                        entry = {"weapon": weapon.group(2).strip(), "flags": flags.group(1).split() if flags else []}
                        # Ammo counts are game data values, not names or
                        # hashes, so they are not kept.
                        if "<Condition" in inner:
                            entry["conditional"] = True
                        weapons.append(entry)
                target[name.group(1)] = {
                    "weapons": weapons,
                    "includes": re.findall(r'<Item type="CLoadOutRef">\s*<Name>([^<]+)</Name>', body),
                    "random": "CLoadOutRandom" in body,
                }
    return loadouts, named


def weather_types(docs):
    out = []
    for _, text in docs:
        if "<CContentsOfWeatherXmlFile>" in text:
            out += re.findall(r"<Name>([^<]+)</Name>", section(text, "WeatherTypes"))
    return out


# Weapon spec stems the data does not spell out, checked like every other
# candidate: only kept when the scripts pass their hash to a weapon native.
EXTRA_STEMS = ["UNARMED", "THROWN_GRENADE", "THROWN_MOLOTOV", "SPECIAL_FLAREGUN", "MELEE_KNIFE"]


def generated_candidates(text_names, prefix):
    presets = {n[len("WEAPONPRESET_"):] for n in text_names if n.startswith("WEAPONPRESET_")}
    specs = {n[len("WEAPONSPEC_"):] for n in text_names if n.startswith("WEAPONSPEC_")}
    weapons = {n[len("WEAPON_"):] for n in text_names if n.startswith("WEAPON_")}
    stems, tokens = set(EXTRA_STEMS), {"DEFAULT", "01", "01A", "02", "STANDARD"}
    for name in presets | specs | weapons:
        parts = name.split("_")
        tokens |= set(parts)
        for k in range(1, len(parts) + 1):
            stems.add("_".join(parts[:k]))
    out = {}
    for stem in stems:
        out.setdefault(joaat(f"{prefix}{stem}"), f"{prefix}{stem}")
        for token in tokens:
            name = f"{prefix}{stem}_{token}"
            out.setdefault(joaat(name), name)
    return out


def main() -> None:
    extracted, scripts, out = map(Path, sys.argv[1:4])
    out.mkdir(parents=True, exist_ok=True)
    uses = script_uses(scripts)
    docs = list(documents(extracted))
    names = {}
    for where, text in docs:
        for m in IDENT.finditer(text):
            names.setdefault(m.group(), where)
    by_hash = collections.defaultdict(set)
    for name in names:
        by_hash[joaat(name)].add(name)
    loadouts, named_items = loadout_data(docs)
    weather = weather_types(docs)
    # Generated names, by category: kept only when they match a script hash.
    generated = {
        "weapon_specs": generated_candidates(names, "WEAPONSPEC_"),
        "ammo_types": generated_candidates(names, "AMMO_"),
    }

    # Names the data defines per category, beyond the scripts' literal uses.
    defined = {
        "loadouts": {n: "loadout definition" for n in loadouts},
        "loadout_items": {n: "named loadout item" for n in named_items},
        "weapon_presets": {n: "weapon preset" for n in names if n.startswith("WEAPONPRESET_")},
        "weapon_recipes": {n: "weapon recipe" for n in names if n.startswith("WEAPONRECIPE_")},
        "weapon_specs": {n: "weapon spec in the data" for n in names if n.startswith("WEAPONSPEC_")},
        "weather": {n: "weather type" for n in weather},
    }
    categories = sorted({c for c, _, _ in USES} | set(defined))
    reference = {}
    for category in categories:
        entries = {}

        def entry(h):
            return entries.setdefault(h, {"hash": f"0x{h:08X}", "names": [], "script_uses": 0, "source": None})

        for h, count in uses.get(category, {}).items():
            e = entry(h)
            e["script_uses"] = count
            found = sorted(by_hash.get(h, ()))
            if not found and h in generated.get(category, {}):
                found = [generated[category][h]]
                e["source"] = "generated name matching a script hash"
            for n in found:
                if n not in e["names"]:
                    e["names"].append(n)
            if found and e["source"] is None:
                e["source"] = names.get(found[0], e["source"])
        for name, why in defined.get(category, {}).items():
            e = entry(joaat(name))
            if name not in e["names"]:
                e["names"].append(name)
            e["source"] = e["source"] or why
        if category == "loadouts":
            for name, contents in loadouts.items():
                entries[joaat(name)]["contents"] = contents
        if category == "loadout_items":
            for name, contents in named_items.items():
                entries[joaat(name)]["contents"] = contents
        rows = sorted(entries.values(), key=lambda e: (-e["script_uses"], (e["names"] or ["~"])[0], e["hash"]))
        used = [r for r in rows if r["script_uses"]]
        reference[category] = {
            "entries": rows,
            "named": sum(1 for r in rows if r["names"]),
            "total": len(rows),
            "script_hashes": len(used),
            "script_hashes_named": sum(1 for r in used if r["names"]),
        }
        r = reference[category]
        print(f"{category:20} {r['named']:5} named of {r['total']:5}; script hashes named "
              f"{r['script_hashes_named']}/{r['script_hashes']}")
    give = weapon_loadouts(loadouts)
    reference["weapon_loadouts"] = give
    print(f"{'weapon_loadouts':20} {len(give['entries']):5} weapon presets given alone by a loadout")
    (out / "reference.json").write_text(json.dumps(reference, indent=1))
    write_rust(reference, out / "reference_hashes.rs")
    write_markdown(reference, out / "hash-reference.md")


TITLES = {
    "loadouts": ("Loadouts", "Weapon collections for `give_loadout` (`_GIVE_WEAPON_COLLECTION_TO_PED`). Contents: weapons given (`*` equips it, `∞` infinite ammo), loadouts included, and whether one is picked at random."),
    "weapon_loadouts": ("Give one weapon", "Each weapon preset with the loadout that gives it alone. Pass the loadout hash to `give_loadout`."),
    "weapon_specs": ("Weapon specs", "What the weapon natives take (`HAS_PED_GOT_WEAPON`, `SET_CURRENT_PED_WEAPON`, `IS_WEAPON_VALID`, ...)."),
    "weapon_presets": ("Weapon presets", "A weapon with its standard parts, as loadouts name them."),
    "weapon_recipes": ("Weapon recipes", "Weapon variants with attachments and finishes, as ambient loadouts name them."),
    "loadout_items": ("Named loadout items", "Pieces that loadouts include by name."),
    "ammo_types": ("Ammo types", "For `SET_PED_AMMO_BY_TYPE` and `GET_PED_AMMO_BY_TYPE`."),
    "weather": ("Weather types", "For `set_weather_type`. The base types come first among the names in capitals; the rest are seasonal and time-of-day variants."),
    "relationship_groups": ("Relationship groups", "For `SET_PED_RELATIONSHIP_GROUP_HASH` and `SET_RELATIONSHIP_BETWEEN_GROUPS`."),
    "characters": ("Story characters", "Persistent character name hashes, for `spawn_character` or `get_perschar_from_name_hash`."),
}


def write_markdown(reference, path: Path) -> None:
    lines = [
        "# Hash reference",
        "",
        "Every named hash the SDK knows, generated from the game data and scripts by `tools/build_reference_data.py`. The same data is in `reference/reference.json` and, as Rust constants, in `palmhook::hashes`. **Script uses** counts the calls in the story scripts that pass the hash; hashes the scripts use without a known name are listed too, so you can recognise them.",
        "",
    ]
    for category in TITLES:
        data = reference.get(category)
        if not data:
            continue
        title, about = TITLES[category]
        lines += [f"## {title}", "", about, "",
                  f"{data['named']} named of {data['total']}"
                  + (f"; {data['script_hashes_named']} of the {data['script_hashes']} hashes the scripts pass are named." if data["script_hashes"] else "."),
                  ""]
        if category == "loadouts":
            lines += ["| Name | Hash | Script uses | Contents |", "| --- | --- | --- | --- |"]
        elif category == "weapon_loadouts":
            lines += ["| Weapon | Loadout | Loadout hash |", "| --- | --- | --- |"]
        else:
            lines += ["| Name | Hash | Script uses |", "| --- | --- | --- |"]
        for e in data["entries"]:
            name = ", ".join(f"`{n}`" for n in e["names"]) or "*unknown*"
            if category == "loadouts":
                c = e.get("contents") or {}
                parts = []
                for w in c.get("weapons", []):
                    mark = ("*" if "EquipThisWeapon" in w["flags"] else "") + ("∞" if "InfiniteAmmo" in w["flags"] else "")
                    parts.append(f"{w['weapon']}{mark}")
                parts += [f"+{i}" for i in c.get("includes", [])]
                text = ", ".join(parts) + (" (random)" if c.get("random") else "")
                lines.append(f"| {name} | `{e['hash']}` | {e['script_uses'] or ''} | {text} |")
            elif category == "weapon_loadouts":
                lines.append(f"| {name} | `{e['loadout']}` | `{e['hash']}` |")
            else:
                lines.append(f"| {name} | `{e['hash']}` | {e['script_uses'] or ''} |")
        lines.append("")
    path.write_text("\n".join(lines), encoding="utf-8")


def weapon_loadouts(loadouts):
    """For every weapon a loadout gives on its own, unconditionally, the best
    such loadout: one that equips it and gives infinite ammo if there is one.
    This is how a mod gives one specific weapon (`GIVE_WEAPON_TO_PED` is
    only called by hash in this build)."""
    best = {}
    for name, contents in loadouts.items():
        weapons = contents["weapons"]
        if len(weapons) != 1 or contents["includes"] or contents["random"] or weapons[0].get("conditional"):
            continue
        weapon, flags = weapons[0]["weapon"], weapons[0]["flags"]
        rank = ("EquipThisWeapon" in flags, "InfiniteAmmo" in flags, name.startswith("LO_MISSION_DEFAULT_"))
        if weapon not in best or rank > best[weapon][0]:
            best[weapon] = (rank, name, flags)
    rows = [{"hash": f"0x{joaat(name):08X}", "names": [weapon], "loadout": name, "flags": flags, "script_uses": 0}
            for weapon, (_, name, flags) in sorted(best.items())]
    return {"entries": rows, "named": len(rows), "total": len(rows), "script_hashes": 0, "script_hashes_named": 0}


def const_name(name: str) -> str:
    c = re.sub(r"[^A-Za-z0-9]", "_", name).upper()
    return c if not c[0].isdigit() else "_" + c


def write_rust(reference, path: Path) -> None:
    lines = [
        "// Generated by tools/build_reference_data.py from the Xbox 1.0.2.1 game data",
        "// and scripts. Do not edit by hand. Each constant is the joaat hash of its",
        "// name; every name is defined in the game's data or passed by its scripts.",
        "",
    ]
    for category, data in reference.items():
        seen, body, table = set(), [], []
        for e in data["entries"]:
            for name in e["names"]:
                c = const_name(name)
                if c not in seen:
                    seen.add(c)
                    body.append(f"    pub const {c}: u32 = {e['hash']};")
                    table.append(f"        ({json.dumps(name)}, {e['hash']}),")
        if body and category == "weapon_loadouts":
            lines.append(f"/// Give one weapon: {len(body)} weapon presets, each set to the hash of a loadout that")
            lines.append("/// gives that weapon alone (equipped, with infinite ammo where the game has such")
            lines.append("/// a loadout). Pass it to `give_weapon_collection_to_ped`. Unlike the other")
            lines.append("/// modules, a constant here is not the hash of its own name.")
        elif body:
            lines.append(f"/// {category.replace('_', ' ').capitalize()}: {len(body)} named hashes, the")
            lines.append("/// ones the scripts use most first.")
        if body:
            lines.append(f"pub mod {category} {{")
            lines += body
            lines.append("    /// Every name with its hash, in the order above.")
            lines.append("    pub const ALL: &[(&str, u32)] = &[")
            lines += table
            lines.append("    ];")
            lines += ["}", ""]
    named = [c for c, d in reference.items() if c != "weapon_loadouts" and any(e["names"] for e in d["entries"])]
    lines += [
        "/// The category and name of a hash, if it is one of the named hashes above",
        "/// (`weapon_loadouts` is left out: its constants are loadout hashes). For logs,",
        "/// debug overlays and tools that show what a script or mod passed.",
        "pub fn name_of(hash: u32) -> Option<(&'static str, &'static str)> {",
        "    const TABLES: &[(&str, &[(&str, u32)])] = &[",
    ]
    lines += [f'        ("{c}", {c}::ALL),' for c in named]
    lines += [
        "    ];",
        "    TABLES",
        "        .iter()",
        "        .find_map(|(category, table)| table.iter().find(|e| e.1 == hash).map(|e| (*category, e.0)))",
        "}",
        "",
    ]
    path.write_text("\n".join(lines))


main()
