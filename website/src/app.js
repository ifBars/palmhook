// Home page: the hero lookup, example tabs, starter tabs and copy buttons.

// ---- Lookup: game data and SDK natives by name, with the code to use them ----
const lookupBox = document.querySelector('.lookup');
if (lookupBox) {
  const input = document.getElementById('lookup-query');
  const list = document.getElementById('lookup-results');
  const snippet = document.getElementById('lookup-snippet');
  const count = document.getElementById('lookup-count');
  const copy = document.getElementById('lookup-copy');
  const KINDS = {
    weapon_loadouts: 'Weapon', loadouts: 'Loadout', characters: 'Character', weather: 'Weather',
    weapon_specs: 'Weapon spec', ammo_types: 'Ammo', relationship_groups: 'Relationship group',
    weapon_presets: 'Weapon preset', weapon_recipes: 'Weapon recipe', loadout_items: 'Loadout item', native: 'Native',
  };
  const ORDER = ['weapon_loadouts', 'characters', 'weather', 'native', 'loadouts', 'weapon_specs', 'ammo_types', 'relationship_groups', 'weapon_presets', 'weapon_recipes', 'loadout_items'];
  const constName = (name) => { const c = name.replace(/[^A-Za-z0-9]/g, '_').toUpperCase(); return /^[0-9]/.test(c) ? `_${c}` : c; };
  const friendly = (row) => {
    if (row.c !== 'weapon_loadouts') return row.n;
    const core = row.n.replace(/^WEAPONPRESET_/, '').replace(/_STANDARD$/, '').replace(/_/g, ' ').toLowerCase();
    return core.charAt(0).toUpperCase() + core.slice(1);
  };
  const sample = { Entity: 'ped', Boolean: 'true', Float: '1.0', Int: '0', Hash: '0x0', Vector: 'position', WorldPosition: 'position', PersistentCharacter: 'character', Model: 'model', Unsigned: '0', Outfit: 'outfit' };
  const code = (row) => {
    if (row.c === 'native') {
      const args = (row.args ?? []).map((kind, i) => row.p?.[i] ?? sample[kind] ?? '_');
      const call = row.m ? `natives.${row.m}(${args.join(', ')})?;` : `natives.invoke(Native::${row.op}, &[${args.join(', ')}])?;`;
      return `// ${row.n}${row.w ? ', changes the game' : ''}\n${call}`;
    }
    const c = `hashes::${row.c}::${constName(row.n)}`;
    switch (row.c) {
      case 'weapon_loadouts': return `// ${friendly(row)}, from the loadout ${row.l}\nnatives.give_loadout(ped, ${c})?;`;
      case 'loadouts': return `natives.give_loadout(ped, ${c})?;`;
      case 'characters': return `let npc = natives.spawn_character(${c})?;`;
      case 'weather': return `natives.set_weather_type(${c})?;`;
      case 'weapon_specs': return `natives.set_current_ped_weapon(ped, ${c}, true)?;`;
      case 'ammo_types': return `natives.set_ped_ammo_by_type(ped, ${c}, 250)?;`;
      case 'relationship_groups': return `natives.set_ped_relationship_group_hash(ped, ${c})?;`;
      default: return `// Loadouts give this; no native takes it directly.\nlet hash = ${c};`;
    }
  };
  const detailsHref = (row) => (row.c === 'native' ? `natives.html#${row.h}` : `gamedata.html#${row.c}/${row.h}`);

  let rows = [];
  let shown = [];
  let active = 0;
  const escape = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

  function search() {
    const q = input.value.trim().toLowerCase();
    if (!rows.length) return;
    if (!q) { shown = []; render(); return; }
    const terms = q.split(/\s+/);
    const scored = [];
    for (const row of rows) {
      const name = row.n.toLowerCase();
      const label = friendly(row).toLowerCase();
      const hay = `${name} ${label} ${row.h.toLowerCase()} ${(row.op ?? '').toLowerCase()}`;
      if (!terms.every((t) => hay.includes(t))) continue;
      const exact = name === q || label === q ? 0 : name.startsWith(q) || label.startsWith(q) ? 1 : 2;
      // Character, mission and ambient variants after the standard item.
      const variant = /character|mission|ambient|arcade|_ie_|_0[0-9]/.test(name) ? 1 : 0;
      scored.push([exact, variant, ORDER.indexOf(row.c), name.length, row]);
    }
    scored.sort((a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2] || a[3] - b[3]);
    shown = scored.slice(0, 6).map((s) => s[4]);
    count.textContent = scored.length ? `${scored.length.toLocaleString('en-US')} found` : '';
    active = 0;
    render();
  }

  function render() {
    list.innerHTML = shown.length
      ? shown.map((row, i) => `<li role="option" id="lookup-${i}" aria-selected="${i === active}" data-i="${i}"><span class="name">${escape(friendly(row))}</span><span class="kind">${KINDS[row.c]}</span><code>${row.h.length > 10 ? row.h.slice(0, 10) + '…' : row.h}</code></li>`).join('')
      : `<li class="empty" role="presentation">${input.value.trim() ? 'Nothing by that name. Try part of it, or a hash.' : 'Type a name or a hash.'}</li>`;
    input.setAttribute('aria-activedescendant', shown.length ? `lookup-${active}` : '');
    const row = shown[active];
    snippet.textContent = row ? code(row) : '';
    if (row) count.innerHTML = `<a href="${detailsHref(row)}">Open in ${row.c === 'native' ? 'Natives' : 'Game data'}</a>`;
  }

  input.addEventListener('input', search);
  input.addEventListener('keydown', (event) => {
    if (!shown.length) return;
    if (event.key === 'ArrowDown') active = (active + 1) % shown.length;
    else if (event.key === 'ArrowUp') active = (active + shown.length - 1) % shown.length;
    else if (event.key === 'Enter') { location.href = detailsHref(shown[active]); return; }
    else return;
    event.preventDefault();
    render();
  });
  list.addEventListener('click', (event) => {
    const li = event.target.closest('li[data-i]');
    if (!li) return;
    active = Number(li.dataset.i);
    render();
  });
  lookupBox.querySelector('.lookup-foot').addEventListener('click', (event) => {
    const b = event.target.closest('button[data-try]');
    if (!b) return;
    input.value = b.dataset.try;
    search();
    input.focus();
  });
  copy.addEventListener('click', async () => {
    await navigator.clipboard?.writeText(snippet.textContent).catch(() => {});
    copy.textContent = 'Copied';
    setTimeout(() => { copy.textContent = 'Copy'; }, 900);
  });
  fetch('lookup.json').then((r) => r.json()).then((data) => {
    rows = [...data.rows, ...data.natives.map((n) => ({ ...n, c: 'native' }))];
    search();
  }).catch(() => { count.textContent = 'Search needs the site served over HTTP.'; });
}


const editor = document.querySelector('.editor');
if (editor) {
  const tabs = [...editor.querySelectorAll('[role="tab"]')];
  const choose = (tab, focus = false) => {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute('aria-selected', String(on));
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute('aria-controls')).hidden = !on;
    }
    if (focus) tab.focus();
  };
  for (const tab of tabs) {
    tab.addEventListener('click', () => {
      choose(tab);
      history.replaceState(null, '', `#example-${tab.dataset.example}`);
    });
    tab.addEventListener('keydown', (event) => {
      const i = tabs.indexOf(tab);
      const next = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      choose(tabs[(next + tabs.length) % tabs.length], true);
    });
  }
  const linked = location.hash.match(/^#example-(.+)$/)?.[1];
  choose(tabs.find((t) => t.dataset.example === linked) ?? tabs[0]);
  for (const button of editor.querySelectorAll('.copy-code')) {
    button.addEventListener('click', async () => {
      await navigator.clipboard?.writeText(button.closest('.editor-code').querySelector('code').innerText).catch(() => {});
      button.textContent = 'Copied';
      setTimeout(() => { button.textContent = 'Copy'; }, 900);
    });
  }
}

const tabList = document.querySelector('.starter-tabs');
const tabs = [...tabList.querySelectorAll('button')];
tabList.setAttribute('role', 'tablist');

function selectStarter(active, focus = false) {
  for (const tab of tabs) {
    const selected = tab === active;
    tab.setAttribute('aria-selected', String(selected));
    tab.tabIndex = selected ? 0 : -1;
    document.getElementById(tab.getAttribute('aria-controls')).hidden = !selected;
  }
  if (focus) active.focus();
}

for (const tab of tabs) {
  const panel = document.getElementById(tab.getAttribute('aria-controls'));
  tab.setAttribute('role', 'tab');
  panel.setAttribute('role', 'tabpanel');
  panel.setAttribute('aria-labelledby', tab.id);
  tab.addEventListener('click', () => selectStarter(tab));
  tab.addEventListener('keydown', (event) => {
    const index = tabs.indexOf(tab);
    let next;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    if (event.key === 'ArrowLeft') next = (index + tabs.length - 1) % tabs.length;
    if (event.key === 'Home') next = 0;
    if (event.key === 'End') next = tabs.length - 1;
    if (next === undefined) return;
    event.preventDefault();
    selectStarter(tabs[next], true);
  });
}
selectStarter(tabs[0]);
tabList.hidden = false;

const feedback = document.querySelector('#feedback');
for (const button of document.querySelectorAll('.copy')) {
  let reset;
  button.hidden = false;
  button.addEventListener('click', async () => {
    const command = document.getElementById(button.dataset.copy).textContent;
    try {
      if (!navigator.clipboard?.writeText) throw new Error('Clipboard unavailable');
      await navigator.clipboard.writeText(command);
      button.textContent = 'Copied';
      feedback.textContent = 'Command copied.';
    } catch {
      const range = document.createRange();
      range.selectNodeContents(document.getElementById(button.dataset.copy));
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      button.textContent = 'Command selected';
      feedback.textContent = 'Command selected for copying.';
    }
    clearTimeout(reset);
    reset = setTimeout(() => { button.textContent = 'Copy command'; }, 2200);
  });
}
