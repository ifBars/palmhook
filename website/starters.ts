import { join } from 'node:path';
import { strToU8, zipSync } from 'fflate';

const root = import.meta.dir;

export const starters = [
  { id: 'rust', name: 'Rust', tool: 'Rust and Cargo', install: 'https://rust-lang.org/tools/install/', entry: 'src/lib.rs', command: 'cargo build --release', files: {
    'Cargo.toml': 'starters/rust/Cargo.toml', 'src/lib.rs': '../templates/hello-mod/src/lib.rs',
  } },
  { id: 'lua', name: 'Lua', tool: 'Lua 5.3+', install: 'https://www.lua.org/download.html', entry: 'mod.lua', command: 'lua main.lua', files: {
    'main.lua': 'starters/lua/main.lua', 'natives.lua': 'starters/lua/natives.lua', 'mod.lua': 'starters/lua/mod.lua',
  } },
  { id: 'csharp', name: 'C#', tool: '.NET 8 SDK', install: 'https://dotnet.microsoft.com/download/dotnet/8.0', entry: 'Program.cs', command: 'dotnet run --project Starter.csproj', files: {
    'Starter.csproj': 'starters/csharp/Starter.csproj', 'Program.cs': 'starters/csharp/Program.cs',
    'Natives.cs': 'starters/csharp/Natives.cs',
  } },
] as const;

export async function writeStarterBundles(dist: string) {
  return Promise.all(starters.map(async (starter) => {
    const id = `${starter.id}-starter`;
    const manifest = { schema: 1, id, name: `${starter.name} Starter`, version: '0.1.0', language: starter.id, kind: 'starter', entry: starter.entry };
    const files: Record<string, Uint8Array> = {
      'mod.json': strToU8(JSON.stringify(manifest, null, 2) + '\n'),
      'README.md': strToU8(`# ${manifest.name}\n\nInstall [${starter.tool}](${starter.install}), extract this ZIP, then run from the extracted folder:\n\n\`\`\`text\n${starter.command}\n\`\`\`\n\n${starter.id === 'rust' ? 'This is hello-mod. Copy target/release/hello_mod.dll into the mods folder of a runtime with the Palmhook adapter; see docs/first-mod.md in the Palmhook repository.' : 'The example changes an outfit and reads a model ID using an in-memory backend. It does not run in game.'}\n`),
    };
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
