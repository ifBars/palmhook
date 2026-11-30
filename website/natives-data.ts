// Builds the native explorer's data from four sources:
//  1. the SDK catalog (`native_demo --catalog-json`): typed signatures,
//     write flags and ScarlettPort cell layouts;
//  2. the public native names, namespaces and hashes;
//  3. optionally, the local static index of every native wrapper found in
//     the Xbox 1.0.2.1 scripts (hash, wrapper RVA, cell counts, call sites);
//  4. optionally, the newest wrapper-emulation receipt.
// The local index and receipt are private evidence.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

export type Field = { offset: number; size: number; argument?: number; kind?: string; constant?: string; reference?: true; scratch?: [slot: number, cells: number] };
export type SdkNative = {
  namespace: string;
  name: string;
  operation: string;
  hash: string;
  arguments: string[];
  result: string;
  outputs: string[];
  mutates: boolean;
  scarlett: null | { rva: string; argCells: number; resultCells: number; fields: Field[] };
};
type IndexEntry = { cls: string; hash: string; rva: string; ret: number; cells: number; uses: number; files: number };
type Emulated = { native: string; status: string; arg_reads: string[]; result_writes: string[]; notes?: string[] };
export type NativeIdentifiers = Record<string, [namespace: string, name: string] | null>;

/** One explorer row. Short keys keep the shipped file small. */
export type Row = {
  h: string; // hash
  n: string; // name
  ns: string; // namespace
  r?: string; // wrapper RVA
  a?: number; // argument cells
  o?: number; // result cells
  u?: number; // script call sites
  f?: number; // scripts calling it
  dc?: string; // decompiler class when it differs from `ns`
  un?: 1; // no name in the scripts
  dn?: string; // display name for an unnamed native
  dns?: string; // where `dn` comes from
  np?: string; // proven start of the real name for an unnamed native, e.g. "GET_PED_"
  alt?: [name: string, source: string][]; // other proposed names that also fit the wrapper order
  lb?: string; // community label describing an unnamed native (not a Rockstar name)
  lbs?: string; // where `lb` comes from
  win?: [before: string, after: string]; // nearest officially named wrappers: the real name sorts between them
  nsi?: 1; // namespace inferred from neighbouring wrappers
  s?: {
    op: string;
    args: string[];
    ret: string;
    out?: string[];
    w: boolean; // writes game state
    lay?: Field[];
    e?: { reads: string[]; writes: string[]; notes: string[]; ok: boolean };
  };
};

export type Explorer = {
  executable: string;
  generated: string;
  sources: { sdk: number; index: number; emulated: number };
  rows: Row[];
};

export function sdkCatalog(sdkDir: string): SdkNative[] {
  const run = Bun.spawnSync({
    cmd: ["cargo", "run", "--quiet", "--locked", "-p", "palmhook", "--example", "native_demo", "--", "--catalog-json"],
    cwd: sdkDir,
    stderr: "inherit",
  });
  if (run.exitCode !== 0) throw new Error("Could not export the SDK native catalog.");
  const natives = JSON.parse(run.stdout.toString()) as SdkNative[];
  for (const native of natives) {
    if (!/^0x[0-9A-F]{16}$/.test(native.hash) || !/^[A-Z_][A-Za-z0-9_]*$/.test(native.name)) {
      throw new Error(`Unexpected native catalog entry: ${JSON.stringify(native)}`);
    }
  }
  return natives;
}

function newestEmulation(dir: string): Map<string, Emulated> {
  const out = new Map<string, Emulated>();
  if (!existsSync(dir)) return out;
  const files = readdirSync(dir).filter((f) => /^wrappers-.*\.json$/.test(f)).sort();
  if (!files.length) return out;
  // Prefer the receipt covering the most wrappers, then the newest.
  const parsed = files.map((f) => JSON.parse(readFileSync(join(dir, f), "utf8")) as { wrappers: Emulated[] });
  const best = parsed.reduce((a, b) => (b.wrappers.length >= a.wrappers.length ? b : a));
  for (const w of best.wrappers) out.set(w.native, w);
  return out;
}

/** `GetPlayerCharacterNameHash` -> `GET_PLAYER_CHARACTER_NAME_HASH`. */
const screaming = (op: string) => op.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toUpperCase();

/**
 * Wrappers sit in the executable grouped by namespace. When the nearest
 * named wrappers on both sides share a namespace, an unnamed wrapper between
 * them very likely belongs to it (91% leave-one-out on named wrappers).
 */
function inferNamespaces(rows: Map<string, Row>) {
  const named = [...rows.values()]
    .filter((r) => !r.un && r.r)
    .map((r) => [Number.parseInt(r.r!, 16), r.ns] as const)
    .sort((a, b) => a[0] - b[0]);
  for (const row of rows.values()) {
    if (!row.un || !row.r || row.ns !== "UNNAMED") continue;
    const at = Number.parseInt(row.r, 16);
    let lo = 0;
    let hi = named.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (named[mid][0] < at) lo = mid + 1;
      else hi = mid;
    }
    const before = named[lo - 1]?.[1];
    const after = named[lo]?.[1];
    if (before && before === after) {
      row.ns = before;
      row.nsi = 1;
    }
  }
}

export function buildExplorer(
  sdk: SdkNative[],
  identifiers: NativeIdentifiers,
  indexPath: string | null,
  emulationDir: string | null,
  namesPath: string | null = null,
): Explorer {
  const index: Record<string, IndexEntry> =
    indexPath && existsSync(indexPath) ? JSON.parse(readFileSync(indexPath, "utf8")) : {};
  const emulated = emulationDir ? newestEmulation(emulationDir) : new Map<string, Emulated>();
  const rows = new Map<string, Row>();
  for (const [name, entry] of Object.entries(index)) {
    const hash = entry.hash.toUpperCase().replace(/^0X/, "0x");
    const unnamed = name.startsWith("_0x");
    rows.set(hash, {
      h: hash,
      n: name,
      ns: unnamed ? "UNNAMED" : entry.cls,
      r: entry.rva.toUpperCase().replace(/^0X/, "0x"),
      a: entry.cells,
      o: entry.ret,
      u: entry.uses,
      f: entry.files,
      ...(unnamed ? { dc: entry.cls, un: 1 as const } : {}),
    });
  }
  for (const native of sdk) {
    const row = rows.get(native.hash) ?? { h: native.hash, n: native.name, ns: native.namespace };
    // A named native keeps the scripts' namespace. Unnamed ones take the
    // SDK's reviewed namespace instead of the decompiler's default.
    if (row.ns === "UNNAMED") row.ns = native.namespace;
    if (row.n.startsWith("_0x")) {
      row.un = 1;
      row.dn = screaming(native.operation);
      row.dns = "Palmhook SDK";
    }
    const e = emulated.get(native.operation);
    row.s = {
      op: native.operation,
      args: native.arguments,
      ret: native.result,
      ...(native.outputs.length ? { out: native.outputs } : {}),
      w: native.mutates,
      ...(native.scarlett ? { lay: native.scarlett.fields } : {}),
      ...(e
        ? { e: { reads: e.arg_reads, writes: e.result_writes, notes: e.notes ?? [], ok: e.status === "ok" } }
        : {}),
    };
    if (native.scarlett) {
      row.r ??= native.scarlett.rva;
      row.a ??= native.scarlett.argCells;
      row.o ??= native.scarlett.resultCells;
    }
    rows.set(native.hash, row);
  }
  for (const [hash, identity] of Object.entries(identifiers)) {
    if (rows.has(hash)) continue;
    rows.set(hash, identity
      ? { h: hash, n: identity[1], ns: identity[0] }
      : { h: hash, n: `_${hash}`, ns: "UNNAMED", un: 1 });
  }
  if (namesPath && existsSync(namesPath)) {
    type Proposal = { name: string; source: string; agrees?: string[]; alternatives?: Proposal[] };
    const file = JSON.parse(readFileSync(namesPath, "utf8")) as {
      names: Record<string, Proposal>;
      prefixes?: Record<string, { prefix: string; source: string }>;
      labels?: Record<string, { label: string; source: string }>;
      windows?: Record<string, [string, string]>;
    };
    for (const [hash, window] of Object.entries(file.windows ?? {})) {
      const row = rows.get(hash.toUpperCase().replace(/^0X/, "0x"));
      if (row?.un && window.length === 2) row.win = [window[0], window[1]];
    }
    for (const [hash, entry] of Object.entries(file.labels ?? {})) {
      const row = rows.get(hash.toUpperCase().replace(/^0X/, "0x"));
      if (row?.un && entry.label && entry.source) {
        row.lb = entry.label;
        row.lbs = entry.source;
      }
    }
    for (const [hash, entry] of Object.entries(file.prefixes ?? {})) {
      const row = rows.get(hash.toUpperCase().replace(/^0X/, "0x"));
      if (row?.un && entry.prefix) row.np = entry.prefix;
    }
    for (const [hash, entry] of Object.entries(file.names ?? {})) {
      const row = rows.get(hash.toUpperCase().replace(/^0X/, "0x"));
      if (row?.un && entry.name && entry.source) {
        row.dn = entry.name;
        row.dns = entry.agrees?.length ? `${entry.source}. Also proposed by ${entry.agrees.join(" and ")}` : entry.source;
        if (entry.alternatives?.length) row.alt = entry.alternatives.map((a) => [a.name, a.source]);
      }
    }
  }
  inferNamespaces(rows);
  const label = (r: Row) => (r.un && !r.dn ? "~" : "") + (r.dn ?? r.lb ?? r.n);
  const sorted = [...rows.values()].sort((x, y) => x.ns.localeCompare(y.ns) || label(x).localeCompare(label(y)));
  return {
    executable: "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993",
    generated: new Date().toISOString().slice(0, 10),
    sources: { sdk: sdk.length, index: Object.keys(index).length, emulated: emulated.size },
    rows: sorted,
  };
}
