// Renders the repository's docs/*.md into docs/<slug>.html with a page list,
// an "on this page" outline, and highlighted, native-linked code. The same
// Markdown reads on GitHub: links between docs pages (`natives.md`) become
// site pages, and links to other repository files go to GitHub.
import { join, posix } from "node:path";
import { Marked, type Tokens } from "marked";
import { highlight, type Linker } from "./highlight";
import { page } from "./layout";

export type Doc = { slug: string; title: string; markdown: string; path: string };

/** The site's page order: paths under docs/. The first is the docs index. */
export const DOC_PAGES = [
  "README.md",
  "install/scarlettport.md",
  "install/victory-nvidia.md",
  "install/other-forks.md",
  "install/request-a-runtime.md",
  "first-mod.md",
  "natives.md",
  "in-game-notes.md",
  "mod-menu.md",
  "companion-abi.md",
  "lua.md",
  "reference-data.md",
  "hash-reference.md",
  "reporting-native-issues.md",
  "faq.md",
  "legal.md",
];

const REPO_URL = "https://github.com/ifBars/palmhook/blob/main/";

/** `install/scarlettport.md` -> `install-scarlettport`; `README.md` -> `index`. */
export function slugOf(path: string) {
  return path === "README.md" ? "index" : path.replace(/\.md$/, "").replace(/\//g, "-");
}

export async function loadDocs(dir: string, pages: string[]): Promise<Doc[]> {
  return Promise.all(
    pages.map(async (path) => {
      const markdown = await Bun.file(join(dir, path)).text();
      const title = markdown.match(/^# (.+)$/m)?.[1];
      if (!title) throw new Error(`${path} needs a "# Title" line`);
      return { slug: slugOf(path), title, markdown, path };
    }),
  );
}

/** Where a relative Markdown link in `from` (a docs path) points on the site. */
export function siteHref(href: string, from: string, docs: Doc[]) {
  if (/^([a-z]+:|#|\/)/i.test(href)) return href;
  const [target, anchor] = href.split("#");
  const resolved = posix.normalize(posix.join(posix.dirname(from), target));
  const doc = docs.find((d) => d.path === resolved);
  if (doc) return `${doc.slug}.html${anchor ? `#${anchor}` : ""}`;
  if (resolved.startsWith("../")) return REPO_URL + resolved.slice(3) + (anchor ? `#${anchor}` : "");
  return REPO_URL + "docs/" + resolved + (anchor ? `#${anchor}` : "");
}

const slugify = (text: string) =>
  text
    .toLowerCase()
    .replace(/<[^>]+>/g, "")
    .replace(/&[a-z]+;/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

export function renderDoc(doc: Doc, docs: Doc[], linker: Linker) {
  const outline: { depth: number; id: string; text: string }[] = [];
  const seen = new Map<string, number>();
  const marked = new Marked({
    gfm: true,
    renderer: {
      heading({ tokens, depth }: Tokens.Heading) {
        const html = this.parser.parseInline(tokens);
        if (depth === 1) return `<h1>${html}</h1>\n`;
        let id = slugify(html);
        const n = seen.get(id) ?? 0;
        seen.set(id, n + 1);
        if (n) id = `${id}-${n}`;
        if (depth <= 3) outline.push({ depth, id, text: html.replace(/<[^>]+>/g, "") });
        return `<h${depth} id="${id}"><a class="anchor" href="#${id}" aria-hidden="true">#</a>${html}</h${depth}>\n`;
      },
      code({ text, lang }: Tokens.Code) {
        const language = (lang ?? "").trim().split(/\s/)[0] || "text";
        return `<div class="code-block"><div class="code-bar"><span>${language}</span><button type="button" class="copy-code">Copy</button></div><pre class="code"><code>${highlight(text, language, linker)}</code></pre></div>\n`;
      },
      link({ href, title, tokens }: Tokens.Link) {
        const text = this.parser.parseInline(tokens);
        const target = siteHref(href, doc.path, docs);
        const external = /^https?:/.test(target) && !target.startsWith(REPO_URL);
        return `<a href="${target}"${title ? ` title="${title}"` : ""}${external ? ' rel="noopener"' : ""}>${text}</a>`;
      },
      table(token: Tokens.Table) {
        const cell = (c: Tokens.TableCell) => this.parser.parseInline(c.tokens);
        const head = token.header.map((c) => `<th>${cell(c)}</th>`).join("");
        const body = token.rows.map((r) => `<tr>${r.map((c) => `<td>${cell(c)}</td>`).join("")}</tr>`).join("");
        return `<div class="table-scroll"><table><thead><tr>${head}</tr></thead><tbody>${body}</tbody></table></div>\n`;
      },
    },
  });
  const article = marked.parse(doc.markdown) as string;
  const index = docs.findIndex((d) => d.slug === doc.slug);
  const prev = docs[index - 1];
  const next = docs[index + 1];
  const pager = `<nav class="doc-pager" aria-label="Previous and next">${prev ? `<a href="${prev.slug}.html"><small>Previous</small>${prev.title}</a>` : "<span></span>"}${next ? `<a class="next" href="${next.slug}.html"><small>Next</small>${next.title}</a>` : ""}</nav>`;
  const sidebar = `<nav class="doc-nav" aria-label="Documentation"><p>Documentation</p><ul>${docs
    .map((d) => `<li><a href="${d.slug}.html"${d.slug === doc.slug ? ' aria-current="page"' : ""}>${d.title}</a></li>`)
    .join("")}</ul><p>Reference</p><ul><li><a href="../natives.html">Native explorer</a></li></ul></nav>`;
  const toc = outline.length
    ? `<nav class="doc-toc" aria-label="On this page"><p>On this page</p><ul>${outline
        .map((h) => `<li class="d${h.depth}"><a href="#${h.id}">${h.text}</a></li>`)
        .join("")}</ul></nav>`
    : "<div></div>";
  return page({
    title: `${doc.title} · Palmhook docs`,
    description: `${doc.title}: Palmhook documentation for VIctory and compatible runtimes.`,
    root: "../",
    active: "docs",
    body: `<div class="wrap docs-layout">${sidebar}<article class="doc">${article}${pager}</article>${toc}</div>`,
    scripts: `<script>
document.addEventListener('click', async (e) => {
  const b = e.target.closest('.copy-code'); if (!b) return;
  await navigator.clipboard?.writeText(b.closest('.code-block').querySelector('code').innerText).catch(() => {});
  b.textContent = 'Copied'; setTimeout(() => (b.textContent = 'Copy'), 900);
});
const links = [...document.querySelectorAll('.doc-toc a')];
const spy = new IntersectionObserver((entries) => {
  for (const entry of entries) if (entry.isIntersecting) for (const a of links) a.toggleAttribute('aria-current', a.getAttribute('href') === '#' + entry.target.id);
}, { rootMargin: '0px 0px -70% 0px' });
for (const h of document.querySelectorAll('.doc h2[id], .doc h3[id]')) spy.observe(h);
</script>`,
  });
}
