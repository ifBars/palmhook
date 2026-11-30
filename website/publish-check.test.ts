// Guards what the built site (dist/) may publish: no game files or media,
// no paths from the machine it was built on, and game data that is names and
// hashes only. See docs/legal.md. Run after `bun build-site.ts`.
import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import type { Explorer, NativeIdentifiers } from "./natives-data";

const dist = join(import.meta.dir, "dist");
const built = existsSync(join(dist, "index.html"));

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

// Game archives, executables, models, textures, media: never published.
const FORBIDDEN = /\.(rpf|ttpf|xvd|exe|dll|pdb|bin|ysc|ydr|ydd|yft|ytd|ymap|ytyp|dds|png|jpe?g|gif|webp|bmp|tga|wav|ogg|mp3|awc|bik|mp4|webm|ttf|otf)$/i;
// What the site's own files may be.
const ALLOWED = /\.(html|css|js|json|woff2|txt|zip)$/i;
// Paths and folders of the machine the site is built on.
const LOCAL = /[A-Z]:\\(?:Users|GTA6)|ztrx-state|americas_scripts|tmp[\\/]extracted|\\AppData\\/i;
const IDENT = /^[A-Za-z0-9_]+$/;
// The site ships no images. Add the project's own artwork here only with its
// provenance recorded (who made it, how, and that it holds no game material).
const OWN_ART = new Set<string>([]);

describe.skipIf(!built)("published site", () => {
  const all = built ? files(dist) : [];

  test("has only the site's own file types", () => {
    const bad = all
      .map((f) => relative(dist, f).split("\\").join("/"))
      .filter((f) => !OWN_ART.has(f) && (FORBIDDEN.test(f) || !ALLOWED.test(f)));
    expect(bad).toEqual([]);
  });

  test("every font ships with its licence", () => {
    const fonts = all.filter((f) => f.endsWith(".woff2"));
    const licences = all.filter((f) => /licen[cs]e|OFL/i.test(f) && f.endsWith(".txt"));
    expect(fonts.length === 0 || licences.length > 0).toBe(true);
  });

  test("names no path on the build machine", () => {
    const leaks = all
      .filter((f) => /\.(html|css|js|json|txt)$/.test(f))
      .filter((f) => LOCAL.test(readFileSync(f, "utf8")))
      .map((f) => relative(dist, f));
    expect(leaks).toEqual([]);
  });

  test("starter downloads hold no game files", async () => {
    for (const zip of all.filter((f) => f.endsWith(".zip"))) {
      const result = Bun.spawnSync(["tar", "-tf", zip]);
      expect(result.exitCode).toBe(0);
      const list = result.stdout.toString().split(/\r?\n/).filter(Boolean);
      expect(list.filter((entry) => FORBIDDEN.test(entry))).toEqual([]);
    }
  }, 60_000);

  test("the Lua starter is an installable script bundle", () => {
    const downloads = join(dist, "downloads");
    expect(existsSync(join(downloads, "csharp-starter.zip"))).toBe(false);
    const result = Bun.spawnSync(["tar", "-xOf", join(downloads, "lua-starter.zip"), "mod.json"]);
    expect(result.exitCode).toBe(0);
    const manifest = JSON.parse(result.stdout.toString());
    expect(manifest).toMatchObject({ schema: 1, id: "my-lua-mod", language: "lua", kind: "script", entry: "mod.lua" });
  });

  test("the native explorer ships all public identifiers and keeps local evidence private", () => {
    const identifiers: NativeIdentifiers = JSON.parse(readFileSync(join(import.meta.dir, "native-identifiers.json"), "utf8"));
    const { names, prefixes = {}, labels = {}, windows = {} } = JSON.parse(readFileSync(join(import.meta.dir, "native-names.json"), "utf8"));
    const data: Explorer = JSON.parse(readFileSync(join(dist, "natives.json"), "utf8"));
    const byHash = new Map(data.rows.map((row) => [row.h, row]));
    expect(data.sources).toMatchObject({ index: 0, emulated: 0 });
    expect(byHash.size).toBe(data.rows.length);
    expect(data.rows.filter((row) => row.s).length).toBe(data.sources.sdk);
    expect(data.rows.length).toBeGreaterThan(data.sources.sdk);
    for (const [hash, identity] of Object.entries(identifiers)) {
      expect(hash).toMatch(/^0x[0-9A-F]{16}$/);
      if (identity !== null) {
        expect(identity).toHaveLength(2);
        for (const value of identity) expect(value).toMatch(IDENT);
      }
      const row = byHash.get(hash);
      expect(row).toBeDefined();
      if (!row?.s) {
        const alias = names[hash];
        expect(row).toEqual(identity
          ? { h: hash, ns: identity[0], n: identity[1] }
          : {
              h: hash, ns: "UNNAMED", n: `_${hash}`, un: 1,
              ...(alias
                ? {
                    dn: alias.name,
                    dns: alias.agrees?.length ? `${alias.source}. Also proposed by ${alias.agrees.join(" and ")}` : alias.source,
                    ...(alias.alternatives?.length
                      ? { alt: alias.alternatives.map((a: { name: string; source: string }) => [a.name, a.source]) }
                      : {}),
                  }
                : {}),
              ...(prefixes[hash] ? { np: prefixes[hash].prefix } : {}),
              ...(labels[hash] ? { lb: labels[hash].label, lbs: labels[hash].source } : {}),
              ...(windows[hash] ? { win: windows[hash] } : {}),
            });
      }
    }
    for (const row of data.rows) {
      expect(row.u).toBeUndefined();
      expect(row.f).toBeUndefined();
      expect(row.dc).toBeUndefined();
      expect(row.s?.e).toBeUndefined();
      if (!row.s) expect(Object.hasOwn(identifiers, row.h)).toBe(true);
    }
  });

  test("game data is names and hashes only", () => {
    const data = JSON.parse(readFileSync(join(dist, "game-data.json"), "utf8"));
    const allowedKeys = new Set(["c", "n", "a", "h", "u", "w", "i", "r", "l"]);
    for (const row of data.rows) {
      for (const key of Object.keys(row)) expect(allowedKeys.has(key)).toBe(true);
      // Identifiers, never free text such as dialogue.
      for (const name of [row.n, ...(row.a ?? []), ...(row.i ?? []), ...(row.w ?? []).map((w: { n: string }) => w.n), row.l ?? ""]) {
        if (name) expect(IDENT.test(name)).toBe(true);
      }
      expect(row.h).toMatch(/^0x[0-9A-F]{8}$/);
    }
  });
});
