// Guards what the built site (dist/) may publish: no game files or media,
// no paths from the machine it was built on, and game data that is names and
// hashes only. See docs/legal.md. Run after `bun build-site.ts`.
import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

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
    expect(manifest).toMatchObject({ schema: 1, id: "hello", language: "lua", kind: "script", entry: "mod.lua" });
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
