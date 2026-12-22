// Puts the window together: toolbar, tabs, commands, keyboard, opening, saving and closing.
import './forms.js';
import { addPicture } from './edit.js';
import { call, connect, inApp, pickFiles, pickSave, quit, setTitle } from './host.js';
import { Doc, needsPassword, withPassword } from './doc.js';
import { allTools } from './features.js';
import './features/pages.js';
import './features/edit.js';
import './features/outside.js';
import './features/marks.js';
import './features/forms.js';
import './features/convert.js';
import './features/secure.js';
import { addCommands, checkIds, everything, find, refreshRibbon } from './ribbon.js';
import { kindButtons } from './comment.js';
import { VIEW_COMMANDS, layoutButtons } from './viewtools.js';
import { findText, step } from './find.js';
import { grid, pageButtons } from './pages.js';
import './redact.js';
import './sign.js';
import { showSide, toggleSide } from './side.js';
import { textHistory } from './rich.js';
import { S, redecorate, refreshBar, separator, setTool, settle, tools } from './tools.js';
import { $, APP, CANCELLED, ask, button, clamp, dialog, emit, fileName, h, icon, isMac, mod, on, popupMenu, prefs, report, safely, toast } from './ui.js';
import { FULL_SIZE, View, addSource } from './view.js';

const docs = S.docs;
const RECENT = 8;

// ---- Opening, saving, closing

function show(info) {
  const doc = new Doc(info);
  doc.view = new View(doc);
  docs.push(doc);
  if (info.path) remember(info.path);
  return doc;
}
function remember(path) {
  prefs.set('recent', [path, ...prefs.get('recent', []).filter((p) => p !== path)].slice(0, RECENT));
}
on('saved-as', remember);
async function openPaths(paths) {
  let last;
  for (const path of paths) {
    const same = docs.find((d) => d.info.path === path);
    try {
      last = same ?? show(await withPassword('open', { path }));
    } catch (e) {
      report(e);
      if (e !== CANCELLED) { prefs.set('recent', prefs.get('recent', []).filter((p) => p !== path)); if (!S.doc) welcome(); }
    }
  }
  if (last) await activate(last);
  if (last?.info.has_form && !last.info.signed) toast('This PDF has a form. Click a field to fill it in.');
}

async function activate(doc) {
  if (doc === S.doc || !(await settle())) return;
  if (S.tool === 'pages') await setTool('select');
  S.view?.el.remove();
  S.doc = doc;
  S.view = doc?.view ?? null;
  if (doc) {
    $('views').replaceChildren(doc.view.el, grid.el);
    if (doc.view.at) [doc.view.el.scrollLeft, doc.view.el.scrollTop] = doc.view.at;
    doc.view.queue();
  } else {
    S.tool = 'select';
    welcome();
  }
  emit('active');
  emit('tool');
  redecorate();
}
on('scrolled', () => { if (S.view) S.view.at = [S.view.el.scrollLeft, S.view.el.scrollTop]; });

async function save(as) {
  if (!S.doc || !(await settle())) return false;
  const { doc } = S;
  await doc.last;
  const path = as || !doc.info.path ? await pickSave('pdf', doc.info.path ?? doc.info.name) : null;
  if (!path && (as || !doc.info.path)) return false;
  await doc.save(path);
  remember(doc.info.path);
  return true;
}

/** Closes a document, after asking about changes. Returns false if it stays open. */
async function close(doc) {
  if (!doc) return true;
  if (doc === S.doc && !(await settle())) return false;
  await doc.last; // A change that is still being made counts too.
  if (doc.info.dirty) {
    await activate(doc);
    const r = await dialog({
      title: `Save the changes to “${doc.info.name}”?`, body: 'Your changes are lost if you don’t save them.',
      actions: [{ text: 'Don’t Save', value: 'drop', apart: true }, { text: 'Cancel', value: '' }, { text: 'Save', value: 'save', primary: true }],
    });
    if (!r || (r === 'save' && !(await save()))) return false;
  }
  const i = docs.indexOf(doc);
  docs.splice(i, 1);
  if (doc === S.doc) await activate(docs[Math.min(i, docs.length - 1)] ?? null);
  else emit('tool');
  await call('close', { doc: doc.id });
  return true;
}

/** Lets the person put files in order. Returns their paths. */
async function arrangeFiles(kind, title, ok) {
  let files = await pickFiles(kind, true);
  if (!files.length) throw CANCELLED;
  const list = h('ol', { class: 'files' });
  const fill = () => {
    const act = (name, label, run, disabled) => button({ icon: name, label, disabled, onclick: () => { run(); fill(); } });
    list.replaceChildren(...files.map((f, i) => h('li', {}, h('span', {}, fileName(f)),
      act('up', 'Move up', () => files.splice(i - 1, 2, f, files[i - 1]), i === 0),
      act('down', 'Move down', () => files.splice(i, 2, files[i + 1], f), i === files.length - 1),
      act('close', 'Leave out', () => files.splice(i, 1), files.length === 1))));
  };
  fill();
  const more = button({ icon: 'plus', text: 'Add more…', onclick: safely(async () => { files = files.concat(await pickFiles(kind, true)); fill(); }) });
  if ((await dialog({ title, wide: true, body: [list, more], actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: true }] })) !== 'ok') throw CANCELLED;
  return files;
}
async function combine() {
  const [first, ...rest] = await arrangeFiles('pdf', 'Combine PDFs', 'Combine');
  const doc = show(await withPassword('open', { path: first, untitled: true }));
  doc.warned = true; // The result is a new file, so no signature is broken.
  try {
    for (const path of rest) await doc.run('insert_doc', { path, at: doc.info.pages.length });
  } finally { await activate(doc); }
}
async function pictures() {
  const paths = await arrangeFiles('picture', 'Pictures to PDF', 'Make PDF');
  await activate(show(await call('from_images', { paths })));
}
async function exportAs(kind, cmd, ending) {
  const name = S.doc.info.name.replace(/\.pdf$/i, '');
  const path = await pickSave(kind, name + ending);
  if (!path) return;
  await call(cmd, { doc: S.doc.id, page: S.view.current ?? 0, path });
  toast(`Saved as ${fileName(path)}.`);
}

// ---- Passwords

async function password() {
  const { doc } = S;
  const field = (label) => h('input', { type: 'password', autocomplete: 'new-password', 'aria-label': label });
  for (let note = ''; ;) {
    const [one, two] = [field('New password'), field('The same password again')];
    const r = await dialog({
      title: doc.info.password ? 'Change or remove the password' : 'Protect with a password',
      body: [note || 'The password is needed to open the saved file. If it is lost, the file cannot be opened any more.', h('label', { class: 'field' }, 'New password', one), h('label', { class: 'field' }, 'The same password again', two)],
      actions: [doc.info.password && { text: 'Remove Password', value: 'remove', apart: true }, { text: 'Cancel', value: '' }, { text: 'Set Password', value: 'set', primary: true }].filter(Boolean),
    });
    if (!r) return;
    if (r === 'set' && !one.value) { note = 'Type a password first.'; continue; }
    if (r === 'set' && one.value !== two.value) { note = 'The two passwords were not the same. Type them again.'; continue; }
    if (!(await settle())) return;
    await doc.run('set_password', { password: r === 'set' ? one.value : null }, { pages: [] });
    toast(r === 'set' ? 'Password set. Save the document to protect the file.' : 'Password removed. Save the document to update the file.');
    return;
  }
}
/** Opens a restricted document again with the password of its author. */
async function unlock() {
  const old = S.doc;
  const { path } = old.info;
  for (let note = 'The author’s password allows changes to this PDF.'; ; note = 'That is not the owner’s password. Try again.') {
    const typed = await ask({ title: 'Owner’s password', type: 'password', label: 'Password', ok: 'Unlock', note });
    let info;
    try { info = await call('open', { path, password: typed }); } catch (e) {
      if (!needsPassword(e)) throw e;
      continue;
    }
    if (info.restricted) { await call('close', { doc: info.id }); continue; }
    const page = old.view.current ?? 0;
    const doc = show(info);
    docs.splice(docs.indexOf(old), 1, docs.pop());
    await activate(doc);
    doc.view.applyFit();
    doc.view.goTo(page);
    await call('close', { doc: old.id });
    return;
  }
}
function notice() {
  $('notice').hidden = !S.doc?.info.restricted;
  $('notice').replaceChildren(icon('lock'), h('span', {}, 'The author of this PDF does not allow changes.'), button({ text: 'Enter owner’s password…', onclick: safely(unlock) }));
}

// ---- Commands, shared by the menu bar, the buttons and the keyboard

const editable = () => document.activeElement?.closest('input:not([type=color]), textarea, [contenteditable]');
/** Undo inside a text field belongs to the field, everywhere else to the document. */
const history = (cmd) => async () => {
  if (textHistory(cmd)) return;
  if (editable()) return void document.execCommand(cmd);
  if (!S.doc || !(await settle())) return;
  await S.doc.last;
  if (S.doc?.info[cmd]) await S.doc.run(cmd);
};
const zoom = (to) => () => S.view.zoomTo(to(S.view.scale));
const turnTab = (by) => () => activate(docs[(docs.indexOf(S.doc) + by + docs.length) % docs.length]);

const COMMANDS = {
  tools: allTools, shortcuts, about,
  open: async () => openPaths(await pickFiles('pdf', true)),
  combine, pictures,
  quit: async () => {
    for (const d of [...docs]) if (!(await close(d))) return;
    await quit();
  },
};
/** These need an open document. */
const DOC_COMMANDS = {
  save: () => save(false),
  'save-as': () => save(true),
  close: () => close(S.doc),
  'export-png': () => exportAs('png', 'export_png', ` page ${(S.view.current ?? 0) + 1}.png`),
  'export-text': () => exportAs('text', 'export_text', '.txt'),
  password,
  print: async () => { if (!(await settle())) return; await call('print', { doc: S.doc.id }); toast(`A copy opens in ${isMac ? 'Preview' : 'Microsoft Edge'}. Print it from there.`); },
  undo: history('undo'), redo: history('redo'),
  find: () => showSide('find'),
  'find-next': () => step(1), 'find-prev': () => step(-1),
  'zoom-in': zoom((s) => s * 1.25), 'zoom-out': zoom((s) => s / 1.25), 'zoom-100': zoom(() => FULL_SIZE),
  'fit-width': () => S.view.applyFit('width'), 'fit-page': () => S.view.applyFit('page'),
  sidebar: toggleSide,
  picture: addPicture,
  ...VIEW_COMMANDS,
  'next-tab': turnTab(1), 'prev-tab': turnTab(-1),
};
const command = safely(async (name) => {
  if (document.querySelector('dialog[open]')) return;
  if (COMMANDS[name]) await COMMANDS[name]();
  else if (S.doc) await DOC_COMMANDS[name]();
});
on('command', command);
on('open-files', safely(async (paths) => {
  const pdfs = paths.filter((p) => /\.pdf$/i.test(p));
  if (pdfs.length) await openPaths(pdfs);
  else if (paths.length) toast('Only PDF files can be opened here. Use “Pictures to PDF” for pictures.', 'error');
}));

const KEYS = {
  o: 'open', s: 'save', 'shift s': 'save-as', w: 'close', p: 'print', q: 'quit', z: 'undo', 'shift z': 'redo', y: 'redo',
  f: 'find', g: 'find-next', 'shift g': 'find-prev', '=': 'zoom-in', '+': 'zoom-in', 'shift +': 'zoom-in', '-': 'zoom-out',
  0: 'zoom-100', 1: 'fit-width', 2: 'fit-page', b: 'sidebar', 'shift a': 'tools', 'shift p': 'present', tab: 'next-tab', 'shift tab': 'prev-tab',
};
document.addEventListener('keydown', (e) => {
  // In the Mac app the menu bar owns the shortcuts.
  const name = !(inApp && isMac) && mod(e) && !e.altKey && KEYS[(e.shiftKey ? 'shift ' : '') + e.key.toLowerCase()];
  if (name) { e.preventDefault(); command(name); return; }
  if (e.key === 'F5') { e.preventDefault(); command('present'); return; }
  if (e.key === 'Escape' && S.doc && !editable() && !e.defaultPrevented && !document.querySelector(':popover-open, dialog[open]')) setTool('select');
});

// ---- Quick buttons, ribbon, tabs and status bar

addCommands({
  open: { icon: 'open', label: 'Open', title: 'Open a PDF', off: () => false },
  save: { icon: 'save', label: 'Save', off: () => !S.doc || (!S.doc.info.dirty && !!S.doc.info.path) },
  'save-as': { icon: 'copy', label: 'Save as', title: 'Save under another name' },
  close: { icon: 'close', label: 'Close', title: 'Close this document' },
  print: { icon: 'print', label: 'Print', title: `Opens a copy in ${isMac ? 'Preview' : 'Microsoft Edge'} to print it` },
  combine: { icon: 'combine', label: 'Combine PDFs', title: 'Make one PDF from several', off: () => false },
  pictures: { icon: 'pictures2pdf', label: 'Pictures to PDF', off: () => false },
  'export-png': { icon: 'pages2picture', label: 'Page as picture', title: 'Save this page as a PNG picture' },
  'export-text': { icon: 'txt', label: 'Text', title: 'Save the text of the document' },
  password: { icon: 'lock', label: 'Password', title: 'Protect the file with a password' },
  picture: { icon: 'picture', label: 'Picture', title: 'Add a PNG or JPEG picture' },
  find: { icon: 'find', label: 'Find', title: 'Find and replace' },
  'fit-width': { icon: 'fitwidth', label: 'Fit width', on: () => S.view?.fit === 'width' },
  'fit-page': { icon: 'fitpage', label: 'Fit page', on: () => S.view?.fit === 'page' },
  'zoom-100': { icon: 'find', label: 'Actual size' }, 'zoom-in': { icon: 'plus', label: 'Zoom in' }, 'zoom-out': { icon: 'minus', label: 'Zoom out' },
  zoom: { icon: 'loupe', label: 'Zoom', title: 'Choose how large the page is shown', menu: (el) => zoomMenu(el) },
  tools: { icon: 'tools', label: 'All tools', title: 'A list of everything this editor can do', off: () => false },
  shortcuts: { icon: 'keyboard', label: 'Shortcuts', title: 'Keyboard shortcuts', off: () => false },
  about: { icon: 'info', label: `About ${APP}`, off: () => false },
  format: { icon: 'sidebar', label: 'Format panel', title: 'Show or hide the Format panel', off: () => !S.doc || !!tools[S.tool].quiet, run: () => $('props-handle').click() },
  ...kindButtons, ...pageButtons,
  sidebar: { icon: 'sidebar', label: 'Sidebar', title: 'Show or hide the sidebar' },
});

const pageBox = h('input', { type: 'text', inputMode: 'numeric', class: 'page-number', 'aria-label': 'Page number', onfocus: (e) => e.target.select(), onchange: safely(async (e) => {
  const n = parseInt(e.target.value, 10);
  if (n && (await settle())) S.view.goTo(clamp(n, 1, S.doc.pages.length) - 1);
  showPage();
}) });
const pageCount = h('span');
const turn = (to) => safely(async () => { if (await settle()) to(S.view); });
const zoomMenu = (el) => popupMenu(el, [
  { text: 'Fit width', run: () => command('fit-width') }, { text: 'Fit page', run: () => command('fit-page') }, null,
  ...[50, 75, 100, 125, 150, 200, 400, 800].map((p) => ({ text: `${p}%`, run: () => S.view.zoomTo((p / 100) * FULL_SIZE) })),
]);
const zoomBox = button({ text: '100%', title: 'Zoom', class: 'zoom', onclick: (e) => zoomMenu(e.currentTarget) });
// The slider goes from 10% to 1000%, each step the same factor.
const slider = h('input', { type: 'range', class: 'zoom-slider', min: 0, max: 100, step: 0.5, 'aria-label': 'Zoom', oninput: (e) => S.view.zoomTo(0.1 * FULL_SIZE * 100 ** (e.target.value / 100)) });
const layouts = h('div', { class: 'group', role: 'group', 'aria-label': 'Page layout' });
$('status').append(
  button({ icon: 'first', label: 'First page', onclick: turn((v) => v.goTo(0)) }), button({ icon: 'back', label: 'Previous page', onclick: turn((v) => v.turn(-1)) }),
  pageBox, pageCount,
  button({ icon: 'forward', label: 'Next page', onclick: turn((v) => v.turn(1)) }), button({ icon: 'last', label: 'Last page', onclick: turn((v) => v.goTo(S.doc.pages.length - 1)) }),
  h('span', { id: 'hint' }), layouts, separator(),
  button({ icon: 'minus', label: 'Zoom out', onclick: () => command('zoom-out') }), slider, button({ icon: 'plus', label: 'Zoom in', onclick: () => command('zoom-in') }), zoomBox);
function showPage() {
  if (!S.doc) return;
  pageBox.value = (S.view.current ?? 0) + 1;
  pageCount.textContent = `of ${S.doc.pages.length}`;
  const zoomed = S.view.scale / FULL_SIZE;
  zoomBox.firstChild.textContent = `${Math.round(zoomed * 100)}%`;
  slider.value = Math.log(zoomed / 0.1) / Math.log(100) * 100;
  layouts.replaceChildren(...layoutButtons());
}
for (const name of ['page', 'zoom', 'active', 'changed', 'view']) on(name, showPage);
on('zoom', refreshRibbon);

function toolbar() {
  const doc = S.doc?.info;
  const cmd = (name, ic, label, disabled, title = label) => button({ icon: ic, label, title, disabled, onclick: () => command(name) });
  $('quick').replaceChildren(
    cmd('open', 'open', 'Open', false), cmd('save', 'save', 'Save', !doc || (!doc.dirty && !!doc.path)),
    cmd('print', 'print', 'Print', !doc),
    cmd('undo', 'undo', 'Undo', !doc?.undo, doc?.undo ? `Undo ${doc.undo}` : 'Nothing to undo'), cmd('redo', 'redo', 'Redo', !doc?.redo, doc?.redo ? `Redo ${doc.redo}` : 'Nothing to redo'),
  );
  $('name').textContent = doc ? doc.name : '';
  refreshRibbon();
}
$('ends').append(
  button({ icon: 'theme', label: 'Light or dark', onclick: (e) => find('theme').menu(e.currentTarget) }),
);

// ---- The search field in the top row: finds tools by name, or words in the document

const seekList = h('div', { class: 'menu seek-list', popover: 'manual', role: 'listbox', id: 'seek-list' });
const seek = h('input', { type: 'search', placeholder: 'Search tools or the document', 'aria-label': 'Search tools or the document', autocomplete: 'off', oninput: seekNow, onfocus: seekNow, onblur: () => setTimeout(() => seekList.hidePopover(), 150), onkeydown: (e) => {
  const rows = [...seekList.querySelectorAll('button:enabled')];
  const at = rows.findIndex((r) => r.getAttribute('aria-selected') === 'true');
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (step && rows.length) rows.forEach((r, i) => r.setAttribute('aria-selected', String(i === (at + step + rows.length) % rows.length)));
  else if (e.key === 'Enter') (rows[at] ?? rows[0])?.click();
  else if (e.key === 'Escape') seek.blur();
  else return;
  e.preventDefault();
  e.stopPropagation();
} });
$('seek').append(icon('find'), seek, seekList);
function seekNow() {
  const text = seek.value.trim();
  if (!text) return seekList.hidePopover();
  const words = text.toLowerCase().split(/\s+/);
  const has = (t) => words.every((w) => t.toLowerCase().includes(w));
  // Names count more than descriptions.
  const found = everything().filter((c) => has(`${c.label} ${c.title ?? ''} ${c.tab}`)).sort((a, b) => has(b.label) - has(a.label)).slice(0, 9);
  const row = (face, run, off, tab) => h('button', { type: 'button', role: 'option', 'aria-selected': 'false', disabled: off, onclick: () => { seekList.hidePopover(); seek.value = ''; seek.blur(); run(); } }, icon(face[0]), h('span', {}, face[1]), tab && h('small', {}, tab));
  seekList.replaceChildren(
    ...found.map((c) => row([c.icon, c.label], c.run, c.off, c.tab)),
    ...(S.doc ? [row(['find', `Find “${text}” in the document`], () => { showSide('find'); findText(text); })] : []),
  );
  if (!seekList.childElementCount) seekList.append(h('p', { class: 'small' }, 'No tool has that name.'));
  seekList.querySelector('button:enabled')?.setAttribute('aria-selected', 'true');
  seekList.showPopover();
  const r = $('seek').getBoundingClientRect();
  Object.assign(seekList.style, { left: `${r.left}px`, top: `${r.bottom + 4}px`, width: `${Math.max(r.width, 280)}px` });
}

// ---- Help

async function shortcuts() {
  const key = isMac ? '⌘' : 'Ctrl+';
  const list = [['Open', 'O'], ['Save', 'S'], ['Print', 'P'], ['Undo', 'Z'], ['Redo', isMac ? '⇧⌘Z' : 'Ctrl+Y'], ['Find', 'F'], ['Next match', 'G'], ['All tools', isMac ? '⇧⌘A' : 'Ctrl+Shift+A'], ['Zoom in and out', `${key}+  ${key}−`], ['Actual size', '0'], ['Fit width', '1'], ['Fit page', '2'], ['Full screen', isMac ? '⇧⌘P' : 'F5'], ['Move the page', 'Hold the space bar'], ['Stop using a tool', 'Esc'], ['Close', 'W']];
  await dialog({ title: 'Keyboard shortcuts', body: h('dl', { class: 'keys' }, list.map(([what, k]) => [h('dt', {}, what), h('dd', {}, k.length === 1 ? key + k : k)])), actions: [{ text: 'Close', value: '', primary: true }] });
}
async function about() {
  await dialog({ title: `About ${APP}`, body: [h('img', { src: 'icon.svg', alt: '', class: 'logo' }), h('p', {}, 'A free, open-source PDF editor. Everything stays on your computer: no account, no upload, no subscription.')], actions: [{ text: 'Close', value: '', primary: true }] });
}

function tabs() {
  $('tabs').replaceChildren(h('div', { class: 'tab start', dataset: { active: !S.doc } }, h('button', { type: 'button', role: 'tab', 'aria-selected': String(!S.doc), onclick: safely(() => activate(null)) }, 'Start')), ...docs.map((d) => h('div', { class: 'tab', dataset: { active: d === S.doc } },
    h('button', { type: 'button', role: 'tab', 'aria-selected': String(d === S.doc), title: d.info.path ?? 'Not saved yet', onclick: safely(() => activate(d)) }, d.info.dirty && h('i', { class: 'dirty', title: 'Not saved' }), d.info.password && h('span', { class: 'locked-file', role: 'img', 'aria-label': 'Protected with a password', title: 'Protected with a password' }, icon('lock')), d.info.name),
    button({ icon: 'close', label: `Close ${d.info.name}`, onclick: safely(() => close(d)) }))));
}
function refresh() {
  toolbar();
  tabs();
  notice();
  document.body.classList.toggle('empty', !S.doc);
  setTitle(S.doc ? `${S.doc.info.name} – ${APP}` : APP);
  if (S.view) {
    S.view.el.dataset.tool = S.tool;
    S.view.el.style.setProperty('--cursor', tools[S.tool].cursor ?? '');
  }
}
on('tool', refresh);
on('changed', (doc) => { refresh(); if (doc.view.tops) doc.view.layout(); });
on('active', refreshBar);

function welcome() {
  const recent = prefs.get('recent', []);
  $('views').replaceChildren(h('div', { class: 'welcome' },
    h('img', { src: 'icon.svg', alt: '', class: 'logo' }),
    h('h1', {}, APP),
    h('p', {}, inApp ? 'Drop a PDF here, or open one.' : 'Open a PDF to start.'),
    h('div', { class: 'row' }, button({ class: 'primary', text: 'Open PDF…', onclick: () => command('open') }), button({ text: 'Combine PDFs…', onclick: () => command('combine') }), button({ text: 'Pictures to PDF…', onclick: () => command('pictures') })),
    recent.length > 0 && h('div', { class: 'recent' }, h('h2', {}, 'Recent'), recent.map((p) => h('button', { type: 'button', title: p, onclick: safely(() => openPaths([p])) }, icon('file'), h('span', {}, fileName(p)), h('small', {}, p.slice(0, -fileName(p).length - 1)))))));
}

// Pages show that they have the focus only to people who use the keyboard.
document.addEventListener('mousedown', () => document.body.classList.add('by-mouse'), true);
document.addEventListener('keydown', (e) => { if (e.key === 'Tab') document.body.classList.remove('by-mouse'); }, true);

// ---- The page view hands presses to the active tool

document.addEventListener('pointerdown', (e) => {
  const page = e.target.closest?.('.page');
  if (!page || e.button || !S.view) return;
  const pv = [...S.view.mounted.values()].find((p) => p.el === page);
  // A number that was just typed counts before the page is used, and the next key is meant for the page.
  if (document.activeElement?.closest('#props')) document.activeElement.blur();
  if (pv && !e.target.closest('.box, .field-input')) tools[S.tool].press?.(pv, e, pv.toPoint(e.clientX, e.clientY));
});

addSource(() => (S.view && S.tool !== 'pages' ? S.view.nextPicture() : null));
checkIds();
welcome();
emit('tool');
connect().catch(report);
