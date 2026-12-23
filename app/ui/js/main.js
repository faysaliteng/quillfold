// Puts the window together: toolbar, tabs, commands, keyboard, opening, saving and closing.
import './forms.js';
import { addPicture } from './edit.js';
import { call, connect, fileList, inApp, menuKeys, pickFiles, pickSave, quit, setTitle } from './host.js';
import { Doc, needsPassword, withPassword } from './doc.js';
import { allTools, runFeature } from './features.js';
import './features/pages.js';
import './features/edit.js';
import './features/outside.js';
import './features/marks.js';
import './features/forms.js';
import './features/models/index.js';
import { filesToPdf } from './features/convert.js';
import './features/output.js';
import './features/portfolio.js';
import './features/archive.js';
import './features/ofd.js';
import './features/secure.js';
import './features/ai.js';
import './features/places.js';
import { saveBack } from './features/cloud.js';
import './features/signing.js';
import './features/layers.js';
import './features/panels.js';
import './features/contents.js';
import './features/findfiles.js';
import { openAsAsked } from './features/viewing.js';
import { settings } from './features/settings.js';
import { offer } from './features/recovery.js';
import { freeze, lastTime, putBack, reopens } from './features/session.js';
import { addCommands, checkIds, everything, find, refreshRibbon, show as showTab } from './ribbon.js';
import { drawQuick } from './quick.js';
import { kindButtons } from './comment.js';
import { VIEW_COMMANDS, layoutButtons } from './viewtools.js';
import { findText, step } from './find.js';
import { grid, pageButtons } from './pages.js';
import './redact.js';
import './sign.js';
import { commandFor, extra, forMenu, keysOf, nameOf, show as showKeys } from './keys.js';
import { showSide, toggleSide } from './side.js';
import { back, can, forward } from './history.js';
import { textHistory } from './rich.js';
import { S, redecorate, refreshBar, separator, setTool, settle, tools } from './tools.js';
import { $, APP, CANCELLED, ask, button, clamp, dialog, emit, fileName, h, icon, isMac, mod, on, popupMenu, prefs, report, safely, toast } from './ui.js';
import { FULL_SIZE, View, addSource } from './view.js';

const docs = S.docs;
/** How many files the start page lists. */
const recentCount = () => prefs.get('recent-count', 8);

// ---- Opening, saving, closing

function show(info) {
  const doc = new Doc(info);
  doc.view = new View(doc);
  docs.push(doc);
  if (info.path) remember(info.path);
  return doc;
}
function remember(path) {
  prefs.set('recent', [path, ...prefs.get('recent', []).filter((p) => p !== path)].slice(0, recentCount()));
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
  if (last?.info.has_form && !last.info.signed && prefs.get('form-hello', true)) toast('This PDF has a form. Click a field to fill it in.');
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
  if (doc && !doc.view.ready && !putBack()) openAsAsked(doc);
}
on('scrolled', () => { if (S.view) S.view.at = [S.view.el.scrollLeft, S.view.el.scrollTop]; });

async function save(as) {
  if (!S.doc || !(await settle())) return false;
  const { doc } = S;
  await doc.last;
  // What came from the cloud goes back there, as long as it was not saved on this computer.
  if (!as && !doc.info.path && doc.cloud) return saveBack(doc);
  const path = as || !doc.info.path ? await pickSave('pdf', doc.info.path ?? doc.info.name) : null;
  if (!path && (as || !doc.info.path)) return false;
  await doc.save(path);
  return true;
}

/** Closes a document, after asking about changes. Returns false if it stays open. */
async function close(doc) {
  if (!doc) return true;
  if (doc === S.doc && !(await settle())) return false;
  await doc.last; // A change that is still being made counts too.
  await doc.saving?.catch(() => {});
  await doc.last;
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
  emit('closed');
  await call('close', { doc: doc.id });
  return true;
}

/** Lets the person put files in order. Returns their paths. */
async function arrangeFiles(kind, title, ok) {
  const files = await pickFiles(kind, true);
  if (!files.length) throw CANCELLED;
  if ((await dialog({ title, wide: true, body: fileList(files, kind), actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: true }] })) !== 'ok') throw CANCELLED;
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
  // Another program has put the real document into this one, locked.
  if (S.doc?.folio?.cover != null) {
    $('notice').hidden = false;
    return void $('notice').replaceChildren(icon('lock'), h('span', {}, S.doc.folio.cover === 'MicrosoftIRMServices' ? 'This is only a cover. The real document inside is protected by Microsoft’s rights service, and Quillfold cannot open it. Microsoft Edge can, if you were given the right to read it.' : 'This is only a cover. The real document inside is protected in a way that Quillfold cannot open.'));
  }
  $('notice').hidden = !S.doc?.info.restricted;
  $('notice').replaceChildren(icon('lock'), h('span', {}, 'The author of this PDF does not allow changes.'), button({ text: 'Enter owner’s password…', onclick: safely(unlock) }));
}

// ---- Commands, shared by the menu bar, the buttons and the keyboard

/** Whether it lies somewhere as it is now. */
const saved = (doc) => !doc.info.dirty && !!(doc.info.path || doc.cloud);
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
  tools: allTools, shortcuts, about, settings: () => settings(),
  open: async () => openPaths(await pickFiles('pdf', true)),
  combine, pictures,
  quit: async () => {
    freeze(true);
    let ends = false;
    try {
      for (const d of [...docs]) if (!(await close(d))) return;
      ends = true;
      await quit();
    // The window lives a moment longer. It must not note then that nothing was open.
    } finally { if (!ends) freeze(false); }
  },
};
/** These need an open document. */
const DOC_COMMANDS = {
  save: () => save(false),
  'save-as': () => save(true),
  close: () => close(S.doc),
  'export-png': () => exportAs('png', 'export_png', ` page ${(S.view.current ?? 0) + 1}.png`),
  'export-text': () => runFeature('to-text'),
  password,
  print: () => runFeature('print'),
  undo: history('undo'), redo: history('redo'),
  find: () => showSide('find'),
  'find-next': () => step(1), 'find-prev': () => step(-1),
  'zoom-in': zoom((s) => s * 1.25), 'zoom-out': zoom((s) => s / 1.25), 'zoom-100': zoom(() => FULL_SIZE),
  'fit-width': () => S.view.applyFit('width'), 'fit-page': () => S.view.applyFit('page'),
  'view-back': back, 'view-forward': forward,
  sidebar: toggleSide,
  picture: addPicture,
  ...VIEW_COMMANDS,
  'next-tab': turnTab(1), 'prev-tab': turnTab(-1),
};
const command = safely(async (name) => {
  if (document.querySelector('dialog[open]')) return;
  if (COMMANDS[name]) await COMMANDS[name]();
  else if (DOC_COMMANDS[name]) { if (S.doc) await DOC_COMMANDS[name](); }
  // Any other tool that somebody has given keys to.
  else { const c = find(name); if (c && !c.off) await c.run(); }
});
on('command', command);
on('open-files', safely(async (paths) => {
  const pdfs = paths.filter((p) => /\.pdf$/i.test(p));
  if (pdfs.length) await openPaths(pdfs);
  else if (paths.length) await filesToPdf(paths);
}));
// Documents that a tool has made.
on('new-doc', safely((info) => activate(show(info))));
on('show-doc', safely(activate));
on('cover', notice);
// A place in a file. `done` gets the document, or null if it did not open.
on('open-at', async ({ path, info, doc, done }) => {
  await safely(async () => { if (path) await openPaths([path]); else await activate(doc ?? show(info)); })();
  done(S.doc && (path ? S.doc.info.path === path : S.doc.id === (doc ?? info).id) ? S.doc : null);
});
on('find-text', (text) => { showSide('find'); findText(text); });

document.addEventListener('keydown', (e) => {
  const name = commandFor(e);
  // In the Mac app the menu bar owns the shortcuts of what it lists. Keys without Command or Ctrl may be meant for writing.
  if (name && !(inApp && isMac && inMenu.has(name)) && (mod(e) || e.ctrlKey || /^F\d/.test(e.key) || !editable())) { e.preventDefault(); command(name); return; }
  if (e.key === 'Escape' && S.doc && !editable() && !e.defaultPrevented && !document.querySelector(':popover-open, dialog[open]')) setTool('select');
});

// What a browser does by itself has no place here. Its menu and its keys could load the window anew, and the work would be lost.
document.addEventListener('contextmenu', (e) => {
  const marked = e.target.closest?.('.page') && String(getSelection()).trim();
  if (!marked && !e.target.closest?.('input, textarea, [contenteditable]')) e.preventDefault();
});
document.addEventListener('keydown', (e) => { if ((e.ctrlKey || e.metaKey) && (e.code === 'KeyR' || /^(r|F5)$/i.test(e.key))) e.preventDefault(); });
// With nothing to copy, WebKit empties the clipboard. What was copied elsewhere is to stay. Windows leaves it alone by itself.
if (isMac) for (const type of ['copy', 'cut']) document.addEventListener(type, (e) => {
  const { selectionStart: a, selectionEnd: b } = e.target;
  // A field for numbers does not say what is marked in it.
  if (a == null ? !e.target.matches?.('[type=number], [type=email]') && getSelection().isCollapsed : a === b) e.preventDefault();
});

// ---- Quick buttons, ribbon, tabs and status bar

addCommands({
  open: { icon: 'open', label: 'Open', title: 'Open a PDF', off: () => false },
  save: { icon: 'save', label: 'Save', off: () => !S.doc || saved(S.doc) },
  'save-as': { icon: 'copy', label: 'Save as', title: 'Save under another name' },
  close: { icon: 'close', label: 'Close', title: 'Close this document' },
  undo: { icon: 'undo', label: 'Undo', title: () => (S.doc?.info.undo ? `Undo ${S.doc.info.undo}` : 'Nothing to undo'), off: () => !S.doc?.info.undo },
  redo: { icon: 'redo', label: 'Redo', title: () => (S.doc?.info.redo ? `Redo ${S.doc.info.redo}` : 'Nothing to redo'), off: () => !S.doc?.info.redo },
  combine: { icon: 'combine', label: 'Combine PDFs', title: 'Make one PDF from several', off: () => false },
  pictures: { icon: 'pictures2pdf', label: 'Pictures to PDF', off: () => false },
  'export-png': { icon: 'pages2picture', label: 'Page as picture', title: 'Save this page as a PNG picture' },
  password: { icon: 'lock', label: 'Password', title: 'Protect the file with a password' },
  picture: { icon: 'picture', label: 'Picture', title: 'Add a PNG or JPEG picture' },
  find: { icon: 'find', label: 'Find', title: 'Find and replace' },
  'fit-width': { icon: 'fitwidth', label: 'Fit width', on: () => S.view?.fit === 'width' },
  'fit-page': { icon: 'fitpage', label: 'Fit page', on: () => S.view?.fit === 'page' },
  'zoom-100': { icon: 'find', label: 'Actual size' }, 'zoom-in': { icon: 'plus', label: 'Zoom in' }, 'zoom-out': { icon: 'minus', label: 'Zoom out' },
  zoom: { icon: 'loupe', label: 'Zoom', title: 'Choose how large the page is shown', menu: (el) => zoomMenu(el) },
  'view-back': { icon: 'viewback', label: 'Back', title: 'Back to the place before the last jump', off: () => !can('past') },
  'view-forward': { icon: 'viewforward', label: 'Forward', title: 'Forward again', off: () => !can('next') },
  tools: { icon: 'tools', label: 'All tools', title: 'A list of everything this editor can do', off: () => false },
  shortcuts: { icon: 'keyboard', label: 'Shortcuts', title: 'Keyboard shortcuts', off: () => false },
  settings: { icon: 'settings', label: 'Settings', title: 'How the app looks and behaves', off: () => false },
  about: { icon: 'info', label: `About ${APP}`, off: () => false },
  format: { icon: 'sidebar', label: 'Format panel', title: 'Show or hide the Format panel', off: () => !S.doc || !!tools[S.tool].quiet, run: () => $('props-handle').click() },
  ...kindButtons, ...pageButtons,
  sidebar: { icon: 'sidebar', label: 'Sidebar', title: 'Show or hide the sidebar' },
});

const pageBox = h('input', { type: 'text', class: 'page-number', 'aria-label': 'Page number', onfocus: (e) => e.target.select(), onchange: safely(async (e) => {
  const to = S.doc.meant(e.target.value, S.view.current ?? 0);
  if (to != null && (await settle())) S.view.goTo(to);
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
const goBack = button({ icon: 'viewback', label: 'Back to the place before', onclick: () => command('view-back') });
const goForward = button({ icon: 'viewforward', label: 'Forward again', onclick: () => command('view-forward') });
const layouts = h('div', { class: 'group', role: 'group', 'aria-label': 'Page layout' });
$('status').append(
  button({ icon: 'first', label: 'First page', onclick: turn((v) => v.goTo(0)) }), button({ icon: 'back', label: 'Previous page', onclick: turn((v) => v.turn(-1)) }),
  pageBox, pageCount,
  button({ icon: 'forward', label: 'Next page', onclick: turn((v) => v.turn(1)) }), button({ icon: 'last', label: 'Last page', onclick: turn((v) => v.goTo(S.doc.pages.length - 1)) }),
  goBack, goForward,
  h('span', { id: 'hint' }), layouts, separator(),
  button({ icon: 'minus', label: 'Zoom out', onclick: () => command('zoom-out') }), slider, button({ icon: 'plus', label: 'Zoom in', onclick: () => command('zoom-in') }), zoomBox);
function showPage() {
  if (!S.doc) return;
  const [at, n] = [S.view.current ?? 0, S.doc.pages.length];
  const own = S.doc.info.labels.length > 0;
  pageBox.value = S.doc.called(at);
  pageBox.style.width = own ? `${clamp(pageBox.value.length + 3, 7, 22)}ch` : '';
  pageCount.textContent = own ? `(${at + 1} of ${n})` : `of ${n}`;
  const zoomed = S.view.scale / FULL_SIZE;
  zoomBox.firstChild.textContent = `${Math.round(zoomed * 100)}%`;
  slider.value = Math.log(zoomed / 0.1) / Math.log(100) * 100;
  layouts.replaceChildren(...layoutButtons());
  [goBack.disabled, goForward.disabled] = [!can('past'), !can('next')];
}
for (const name of ['page', 'zoom', 'active', 'changed', 'view']) on(name, showPage);
on('zoom', refreshRibbon);

function toolbar() {
  const doc = S.doc?.info;
  drawQuick();
  $('name').textContent = doc ? doc.name : '';
  refreshRibbon();
}
$('ends').append(
  button({ icon: 'settings', label: 'Settings', onclick: () => command('settings') }),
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
  else if (e.key === 'Escape') { seek.value = ''; seek.blur(); }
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
  // Names count more than descriptions: first that very name, then what begins like it, then a word in it that does.
  const all = words.join(' ');
  const rank = (c) => { const n = c.label.toLowerCase(); return n === all ? 4 : n.startsWith(all) ? 3 : ` ${n}`.includes(` ${all}`) ? 2 : +has(c.label); };
  const found = everything(true).filter((c) => has(`${c.label} ${c.title ?? ''} ${c.tab}`)).sort((a, b) => rank(b) - rank(a)).slice(0, 9);
  const row = (face, run, off, tab) => h('button', { type: 'button', role: 'option', 'aria-selected': 'false', disabled: off, onclick: () => { seekList.hidePopover(); seek.value = ''; seek.blur(); run(); } }, icon(face[0]), h('span', {}, face[1]), tab && h('small', {}, tab));
  seekList.replaceChildren(
    ...found.map((c) => row([c.icon, c.label], () => c.run($('seek')), c.off, c.tab)),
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
  const rows = [...new Set([...everything().map((c) => c.id), ...extra])].filter((id) => keysOf(id).length).map((id) => [nameOf(id), showKeys(keysOf(id)[0])]);
  rows.push(['Move the page', 'Hold the space bar'], ['Stop using a tool', 'Esc']);
  const r = await dialog({ title: 'Keyboard shortcuts', body: h('dl', { class: 'keys' }, rows.map(([what, k]) => [h('dt', {}, what), h('dd', {}, k)])), actions: [{ text: 'Change…', value: 'change', apart: true }, { text: 'Close', value: '', primary: true }] });
  if (r) await settings('keyboard');
}
async function about() {
  await dialog({ title: `About ${APP}`, body: [h('img', { src: 'icon.svg', alt: '', class: 'logo' }), h('p', {}, 'A free, open-source PDF editor. Your documents stay on your computer: no account, no subscription. Something of them only leaves it when you ask for it, for example by saving to a cloud drive or by asking the assistant that you set up.')], actions: [{ text: 'Close', value: '', primary: true }] });
}

function tabs() {
  $('tabs').replaceChildren(h('div', { class: 'tab start', dataset: { active: !S.doc } }, h('button', { type: 'button', role: 'tab', 'aria-selected': String(!S.doc), onclick: safely(() => activate(null)) }, 'Start')), ...docs.map((d) => h('div', { class: 'tab', dataset: { active: d === S.doc } },
    h('button', { type: 'button', role: 'tab', 'aria-selected': String(d === S.doc), title: d.info.path ?? (d.cloud ? `In ${d.cloud.where}` : 'Not saved yet'), onclick: safely(() => activate(d)) }, d.info.dirty && h('i', { class: 'dirty', title: 'Not saved' }), d.info.password && h('span', { class: 'locked-file', role: 'img', 'aria-label': 'Protected with a password', title: 'Protected with a password' }, icon('lock')), d.info.name),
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
    // What is chosen and moved may sit on a guide. What is drawn may begin on one.
    S.view.el.dataset.draws = !['select', 'edit', 'hand'].includes(S.tool);
    S.view.el.style.setProperty('--cursor', tools[S.tool].cursor ?? '');
  }
}
on('tool', refresh);
on('changed', (doc) => { refresh(); if (doc.view.tops) doc.view.layout(); });
on('active', refreshBar);
/** The commands of the menu bar of the app. */
let inMenu = new Set();
const tellMenu = async () => { inMenu = new Set(await menuKeys(forMenu())); };
on('settings', safely(async (what) => { if (what === 'keys') await tellMenu(); if (!S.doc) welcome(); refreshBar(); refresh(); }));

/** Opens a file, and goes on with a tool and its tab of the ribbon. */
const openFor = (tab, tool) => async () => {
  await COMMANDS.open();
  if (!S.doc) return;
  showTab(tab);
  if (tool) await command(tool);
};
const STARTS = [
  ['Edit a PDF…', 'edit', openFor('edit', 'edit-all')], ['Organise pages…', 'pages', openFor('pages', 'pages')], ['Convert a PDF…', 'toword', openFor('convert')],
  ['Sign a PDF…', 'sign', openFor('protect', 'sign')], ['Combine PDFs…', 'combine', () => command('combine')], ['Pictures to PDF…', 'pictures2pdf', () => command('pictures')],
];
function welcome() {
  const recent = prefs.get('recent', []).slice(0, recentCount());
  $('views').replaceChildren(h('div', { class: 'welcome' },
    h('img', { src: 'icon.svg', alt: '', class: 'logo' }),
    h('h1', {}, APP),
    h('p', {}, inApp ? 'Drop a PDF here, or open one.' : 'Open a PDF to start.'),
    h('div', { class: 'row' }, button({ class: 'primary', text: 'Open PDF…', onclick: () => command('open') })),
    h('div', { class: 'starts', role: 'group', 'aria-label': 'Start with' }, STARTS.map(([text, ic, run]) => button({ text, icon: ic, onclick: safely(run) }))),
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
/** What the window begins with: files that were asked for, work that a crash left behind, or the documents of last time. */
async function begin() {
  const last = lastTime();
  await tellMenu();
  const asked = await connect();
  await offer(async (info) => {
    const same = docs.find((d) => d.info.path && d.info.path === info.path && !d.info.dirty);
    if (same) await close(same);
    await activate(show(info));
  });
  if (asked || !reopens()) return;
  const front = S.doc;
  const missing = [];
  for (const path of last.open) {
    if (docs.some((d) => d.info.path === path)) continue;
    try { show(await call('open', { path })); } catch { missing.push(fileName(path)); }
  }
  await activate(front ?? docs.find((d) => d.info.path === last.active) ?? docs.at(-1) ?? null);
  if (missing.length) toast(`Not opened again, because it is protected or no longer there: ${missing.join(', ')}.`);
}
begin().catch(report);
