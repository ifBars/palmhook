// A small highlighter for the languages the site shows (Lua, Rust, shell,
// JSON). It escapes everything it emits and links SDK calls to the native
// explorer.

export type Linker = (token: string, previous: string) => string | null;

const keywords: Record<string, Set<string>> = {
  lua: new Set("and break do else elseif end false for function goto if in local nil not or repeat return then true until while".split(" ")),
  rust: new Set("as async await break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while dyn".split(" ")),
  powershell: new Set("if else foreach function param return".split(" ")),
  json: new Set(["true", "false", "null"]),
};

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const patterns: Record<string, RegExp> = {
  lua: /(--[^\n]*)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(\b0x[0-9A-Fa-f_]+\b|\b\d[\d_.]*\b)|([A-Za-z_][A-Za-z0-9_]*)|([\s\S])/g,
  rust: /(\/\/[^\n]*)|("(?:\\.|[^"\\])*")|(\b0x[0-9A-Fa-f_]+\b|\b\d[\d_.]*(?:_?[iuf](?:8|16|32|64|size))?\b)|([A-Za-z_][A-Za-z0-9_]*!?)|([\s\S])/g,
  powershell: /(#[^\n]*)|("(?:`.|[^"`])*"|'[^']*')|(\b\d[\d.]*\b)|(\$?[A-Za-z_][A-Za-z0-9_:\-]*)|([\s\S])/g,
  json: /()("(?:\\.|[^"\\])*")|(-?\b\d[\d.eE+-]*\b)|([A-Za-z_]+)|([\s\S])/g,
};

export function highlight(code: string, language: string, linker?: Linker): string {
  const lang = patterns[language] ? language : "text";
  if (lang === "text") return escape(code);
  const words = keywords[lang];
  let out = "";
  let previous = "";
  for (const m of code.matchAll(patterns[lang])) {
    const [token, comment, string, number, word] = m;
    if (comment) out += `<span class="tok-comment">${escape(comment)}</span>`;
    else if (string) out += `<span class="tok-string">${escape(string)}</span>`;
    else if (number) out += `<span class="tok-number">${escape(number)}</span>`;
    else if (word) {
      const href = linker?.(word, previous);
      if (href) out += `<a class="tok-native" href="${escape(href)}">${escape(word)}</a>`;
      else if (words.has(word)) out += `<span class="tok-keyword">${escape(word)}</span>`;
      else if (lang === "rust" && /^[A-Z]/.test(word)) out += `<span class="tok-type">${escape(word)}</span>`;
      else if (word.endsWith("!")) out += `<span class="tok-macro">${escape(word)}</span>`;
      else out += escape(word);
    } else out += escape(token);
    if (!/^\s+$/.test(token)) previous = token;
  }
  return out;
}

/** Link `vi.name`, `.rust_method(` and `Native::Operation` to the explorer. */
export function nativeLinker(
  byLua: Record<string, string>,
  byRust: Record<string, string>,
  byOperation: Record<string, string>,
  base = "natives.html",
): Linker {
  return (token, previous) => {
    let hash: string | undefined;
    if (previous === "." && byLua[token]) hash = byLua[token];
    if (!hash && previous === "." && byRust[token]) hash = byRust[token];
    if (!hash && previous === ":" && byOperation[token]) hash = byOperation[token];
    return hash ? `${base}#${hash}` : null;
  };
}
