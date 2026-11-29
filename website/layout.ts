// Shared page chrome for the generated pages.

export type Page = "home" | "docs" | "natives" | "gamedata";

/** Applied before first paint so themed pages do not flash. */
export const themeScript = `<script>try{const t=localStorage.getItem('vi-theme');if(t)document.documentElement.dataset.theme=t}catch{}</script>`;

// Dark is the default theme; the toggle switches to light and back.
const toggle = `<button type="button" class="theme-toggle" aria-label="Switch between light and dark theme" onclick="const d=document.documentElement;d.dataset.theme=d.dataset.theme==='light'?'dark':'light';try{localStorage.setItem('vi-theme',d.dataset.theme)}catch{}"><span class="sun" aria-hidden="true">☀</span><span class="moon" aria-hidden="true">☾</span></button>`;

/** The Palmhook mark: a hook whose shank grows palm fronds. */
export const mark = `<svg class="mark" viewBox="0 0 32 32" aria-hidden="true" focusable="false"><path d="M17 13v8.5a5 5 0 0 1-10 0V19" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/><path d="M7 19l-2.2 2.4" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/><path d="M17 13c-1.4-4.2-5.6-6.4-11-5.2 3.4.6 6.2 2.2 8 5M17 13c1.4-4.2 5.6-6.4 11-5.2-3.4.6-6.2 2.2-8 5M17 13c.2-3.6 1.8-6.8 5-9" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

export function header(active: Page, root: string) {
  const link = (page: Page, href: string, label: string) =>
    `<a href="${root}${href}"${page === active ? ' aria-current="page"' : ""}>${label}</a>`;
  return `<a class="skip" href="#main">Skip to content</a>
  <header class="header" id="top">
    <div class="wrap header-inner">
      <a class="brand" href="${root}index.html" aria-label="Palmhook home">${mark}<span>Palmhook</span></a>
      <nav aria-label="Main navigation">
        ${link("docs", "docs/index.html", "Docs")}
        ${link("natives", "natives.html", "Natives")}
        ${link("gamedata", "gamedata.html", "Game data")}
        ${toggle}
      </nav>
    </div>
  </header>`;
}

export function footer(root: string) {
  return `<footer class="footer"><div class="wrap footer-inner">
    <a class="brand" href="${root}index.html">${mark}<span>Palmhook</span></a>
    <nav aria-label="Footer"><a href="${root}docs/index.html">Docs</a><a href="${root}natives.html">Natives</a><a href="${root}gamedata.html">Game data</a><a href="${root}docs/legal.html">Legal</a><a href="#top">Top ↑</a></nav>
    <p>Unofficial, non-commercial fan project for offline single-player modding. Not affiliated with or endorsed by Rockstar Games or Take-Two Interactive. Grand Theft Auto and its logos are trademarks of Take-Two Interactive. This site hosts no game files, images, audio or code from the game. <a href="${root}docs/legal.html">Legal</a></p>
  </div></footer>`;
}

export function page(opts: { title: string; description: string; root: string; active: Page; body: string; head?: string; scripts?: string }) {
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="description" content="${opts.description}">
  <meta name="theme-color" content="#071318">
  <title>${opts.title}</title>
  ${themeScript}
  <link rel="stylesheet" href="${opts.root}style.css">
  ${opts.head ?? ""}
</head>
<body class="page-${opts.active}">
  ${header(opts.active, opts.root)}
  <main id="main">${opts.body}</main>
  ${footer(opts.root)}
  ${opts.scripts ?? ""}
</body>
</html>
`;
}
