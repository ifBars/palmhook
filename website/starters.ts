import { join } from 'node:path';
import { strToU8, zipSync } from 'fflate';

const root = import.meta.dir;

export const starters = [
  { id: 'rust', name: 'Rust', tool: 'Rust and Cargo', install: 'https://rust-lang.org/tools/install/', entry: 'src/lib.rs', command: 'cargo build --release', files: {
    'Cargo.toml': 'starters/rust/Cargo.toml', 'src/lib.rs': '../templates/hello-mod/src/lib.rs',
  } },
  { id: 'lua', name: 'Lua', files: {
    'mod.json': '../templates/lua-mod/my-lua-mod/mod.json', 'mod.lua': '../templates/lua-mod/my-lua-mod/mod.lua',
    'lib/distance.lua': '../templates/lua-mod/my-lua-mod/lib/distance.lua',
  } },
] as const;

export async function writeStarterBundles(dist: string) {
  return Promise.all(starters.map(async (starter) => {
    const id = `${starter.id}-starter`;
    const files: Record<string, Uint8Array> = {};
    if (starter.id === 'rust') {
      const manifest = { schema: 1, id, name: 'Rust Starter', version: '0.1.0', language: starter.id, kind: 'starter', entry: starter.entry };
      files['mod.json'] = strToU8(JSON.stringify(manifest, null, 2) + '\n');
      files['README.md'] = strToU8(`# Rust Starter\n\nInstall [${starter.tool}](${starter.install}). Extract this ZIP into a folder beside your Palmhook source checkout (named \`palmhook\`). Run \`${starter.command}\` in the extracted folder. Copy \`target/release/hello_mod.dll\` into your runtime's \`mods\` folder.\n`);
    } else {
      files['README.md'] = strToU8('# Lua Starter\n\nExtract this ZIP into a folder named `my-lua-mod` under `mods/lua`. With `palmhook_lua.dll` installed in `mods`, press F5 to save your position; the script then shows your distance from it. For editor completion of every native, use `templates/lua-mod` from the Palmhook repository: https://github.com/ifBars/palmhook/tree/main/templates/lua-mod. The API is in `docs/lua.md` there.\n');
    }
    for (const [destination, source] of Object.entries(starter.files)) {
      files[destination] = new Uint8Array(await Bun.file(join(root, source)).arrayBuffer());
    }
    const path = `downloads/${id}.zip`;
    await Bun.write(join(dist, path), zipSync(files, { level: 6 }));
    return path;
  }));
}

export async function writeInspectorMenu(dist: string) {
  const files: Record<string, Uint8Array> = {};
  for (const name of ['mod.json', 'mod.lua', 'README.md']) {
    files[name] = new Uint8Array(await Bun.file(join(root, '../examples/inspector-menu', name)).arrayBuffer());
  }
  const path = 'downloads/inspector-menu.zip';
  await Bun.write(join(dist, path), zipSync(files, { level: 6, mtime: new Date(1980, 0, 1) }));
  return path;
}
