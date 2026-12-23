// Finds words in the attached documents, or in all PDFs of a folder. The files are only read, one after the other.
import { needsPassword } from '../doc.js';
import { call, pickFolder } from '../host.js';
import { feature } from '../features.js';
import { addPanel, showSide } from '../side.js';
import { S, addDecorator, redecorate } from '../tools.js';
import { CANCELLED, button, emit, fileName, h, on, plural, prefs, safely, size } from '../ui.js';

/** How many places are listed for each file, and in all. */
const [EACH, MOST] = [50, 2000];
const usual = { where: 'folder', folder: null, deep: true, case: false, words: false, accents: true };
const opts = { ...usual, ...prefs.get('find-files', {}) };
const keep = (k, v) => { opts[k] = v; prefs.set('find-files', opts); };

const input = h('input', { type: 'search', placeholder: 'Find in several files', 'aria-label': 'Find in several files', onkeydown: (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); safely(start)(); } } });
const where = h('select', { 'aria-label': 'Where to look', onchange: () => { keep('where', where.value); shown(); } }, h('option', { value: 'folder' }, 'In a folder'), h('option', { value: 'attached' }, 'In attached documents'));
const folderName = h('span', { class: 'name' });
const folder = h('div', { class: 'row' }, folderName, button({ text: 'Choose…', label: 'Choose the folder', onclick: safely(async () => { const p = await pickFolder(); if (p) { keep('folder', p); shown(); } }) }));
const tick = (k, text) => h('label', { class: 'tick-row' }, h('input', { type: 'checkbox', dataset: { option: k }, checked: opts[k], onchange: (e) => keep(k, e.target.checked) }), text);
const deep = tick('deep', 'Folders inside it, too');
const go = button({ text: 'Search', class: 'primary', onclick: () => (running ? halt() : safely(start)()) });
const indexed = h('div', { class: 'row index' });
const said = h('p', { class: 'small', role: 'status' });
const list = h('div', { class: 'list', 'aria-label': 'Found in files' });
const panel = h('div', { class: 'panel' },
  h('div', { class: 'find' }, input, where, folder, deep, indexed, tick('case', 'Capital and small letters are different'), tick('words', 'Only whole words'), tick('accents', 'Ignore accents'), h('div', { class: 'row' }, go), said),
  list);
function shown() {
  where.value = opts.where;
  folder.hidden = deep.hidden = opts.where !== 'folder';
  folderName.textContent = opts.folder ? fileName(opts.folder) : 'No folder chosen';
  folderName.title = opts.folder ?? '';
  safely(showIndex)();
}

// ---- The index: the words of the files of a folder, kept by the app

const askIndex = (cmd, more = {}) => call(`index_${cmd}`, { folder: opts.folder, ...more });
async function showIndex() {
  const wanted = () => (opts.where === 'folder' && opts.folder) || null;
  const mine = wanted();
  const state = mine && await askIndex('state');
  if (mine !== wanted()) return;
  indexed.hidden = !mine;
  indexed.replaceChildren(...(state
    ? [h('span', { class: 'name', title: 'It follows changed, new and deleted files at each search. The settings list every index, under Privacy.' }, `Index of ${plural(state.files, 'file')}, ${size(state.bytes)}`), button({ text: 'Remove', label: 'Remove the index', onclick: safely(async () => { if (running) return; await askIndex('remove'); await showIndex(); }) })]
    : [button({ text: 'Make an index', title: 'Keeps the words of these files on this computer, so that searching them again is fast.', onclick: safely(makeIndex) })]));
}
/** Reads the words of a file for the index. */
async function read(path, stop) {
  const info = await askIndex('open', { path });
  if (!info) return;
  try { while (!stop() && !await call('index_pages', { doc: info.id })); } finally { await call('close', { doc: info.id }); }
}
async function makeIndex() {
  if (running) return;
  const mine = ++turn;
  const stop = () => mine !== turn;
  running = true;
  go.textContent = 'Stop';
  list.replaceChildren();
  const failed = [];
  try {
    const { files } = await sources();
    await askIndex('make');
    const stale = new Set(await askIndex('stale', { paths: files.map((f) => f.path) }));
    const todo = files.filter((f) => stale.has(f.path));
    for (const [n, f] of todo.entries()) {
      if (stop()) break;
      said.textContent = `Reading ${n + 1} of ${todo.length}: ${f.name}`;
      try { await read(f.path, stop); } catch (e) { failed.push([f, e.message]); }
    }
    for (const [path, why] of (await askIndex('state')).without) failed.push([{ name: fileName(path), path }, reason(why)]);
    said.textContent = stop() ? 'Stopped. The next search reads the rest.' : 'The index is ready.';
    if (failed.length) list.append(left('Not in the index', failed));
  } finally { running = false; go.textContent = 'Search'; await showIndex(); }
}
const reason = (text) => (needsPassword({ message: text }) || /encrypted for chosen people/.test(text) ? 'It is protected.' : text);
const left = (title, failed) => h('section', {}, h('h3', {}, `${title} (${failed.length})`), failed.map(([f, why]) => h('p', { class: 'small', title: f.path ?? f.name }, `${f.name}: ${why}`)));
const isOpen = (f) => f.path && S.docs.find((d) => d.info.path === f.path);
/** Asks the index about many files at once, and about each one again that had to be read first. */
function fromIndex(files, query, stop) {
  const known = new Map();
  return async (f, n) => {
    if (!known.has(f)) {
      const next = files.slice(n, n + 25);
      (await askIndex('find', { paths: next.map((x) => x.path), query })).forEach((a, i) => known.set(next[i], a));
    }
    let a = known.get(f);
    if (!a) {
      await read(f.path, stop);
      [a] = await askIndex('find', { paths: [f.path], query });
    }
    if (a?.why) throw new Error(a.why);
    return a?.hits ?? null;
  };
}

let turn = 0;
let running = false;
const halt = () => { turn++; };

/** What to look into: {name, open(password), where to go}. */
async function sources() {
  if (opts.where === 'attached') {
    const { doc } = S;
    const all = (await call('attachments', { doc: doc.id })).filter((a) => /\.pdf$/i.test(a.name));
    if (!all.length) throw new Error('No PDF is attached to this document.');
    return { files: all.map((a) => ({ name: a.name, from: { doc, id: a.id }, cmd: ['open_attachment', { doc: doc.id, id: a.id }] })) };
  }
  if (!opts.folder) {
    const p = await pickFolder();
    if (!p) throw CANCELLED;
    keep('folder', p);
    shown();
  }
  const { files, more } = await call('pdfs_in', { folder: opts.folder, deep: opts.deep });
  if (!files.length) throw new Error('There is no PDF in this folder.');
  return { more, files: files.map((path) => ({ name: fileName(path), path, cmd: ['open', { path }] })) };
}

async function start() {
  const text = input.value.trim();
  if (!text) { input.focus(); return; }
  const query = { text, case: opts.case, words: opts.words, wild: false, pattern: false, accents: opts.accents };
  const mine = ++turn;
  running = true;
  go.textContent = 'Stop';
  list.replaceChildren();
  said.textContent = 'Looking…';
  let [total, withHits, looked] = [0, 0, 0];
  const failed = [];
  let end = '';
  try {
    const { files, more } = await sources();
    const quick = opts.where === 'folder' && await askIndex('state') ? fromIndex(files, query, () => mine !== turn) : null;
    for (const [n, f] of files.entries()) {
      if (mine !== turn) { end = 'Stopped. '; break; }
      said.textContent = `Looking into ${n + 1} of ${files.length}: ${f.name}`;
      try {
        // A file that is open is searched as it is now, with its changes.
        const hits = (quick && !isOpen(f) && await quick(f, n)) || await look(f, query, () => mine !== turn);
        looked++;
        if (hits.length) { withHits++; total += hits.length; list.append(group(f, hits, query)); }
      } catch (e) { failed.push([f, reason(e.message)]); }
      if (total >= MOST) { end = `Stopped after ${total} places. `; break; }
    }
    said.textContent = `${end}${total ? `${plural(total, 'place')} in ${plural(withHits, 'file')}` : 'Nothing found'}, ${plural(looked, 'file')} searched.${more ? ' The folder holds more than 5000 PDFs. Only a part was searched.' : ''}`;
    if (failed.length) list.append(left('Not searched', failed));
  } catch (e) {
    said.textContent = '';
    throw e;
  } finally { running = false; go.textContent = 'Search'; await showIndex(); }
}
/** The matches in one file. */
async function look(f, query, stop) {
  const open = isOpen(f);
  const info = open ? open.info : await call(...f.cmd);
  const hits = [];
  try {
    for (let from = 0; from < info.pages.length && hits.length < MOST && !stop(); from += 40) hits.push(...await call('find', { doc: info.id, from, to: from + 40, query }));
  } finally { if (!open) await call('close', { doc: info.id }); }
  return hits.filter((x) => x.rects.length);
}
function group(f, hits, query) {
  return h('details', { open: true }, h('summary', { title: f.path ?? f.name }, h('span', { class: 'name' }, f.name), h('small', {}, hits.length)),
    hits.slice(0, EACH).map((x) => h('button', { type: 'button', class: 'item', onclick: (e) => { list.querySelector('[aria-selected=true]')?.removeAttribute('aria-selected'); e.currentTarget.setAttribute('aria-selected', 'true'); safely(visit)(f, x, query); } }, h('small', { class: 'said' }, `Page ${x.page + 1}`), x.before, h('b', {}, x.hit), x.after)),
    hits.length > EACH && h('p', { class: 'small' }, `The first ${EACH} of ${hits.length} are listed. `, button({ text: 'Find all in this file', onclick: safely(async () => { await visit(f, hits[0], query); emit('find-text', query.text); }) })));
}

/** The place that was chosen last. */
let spot = null;
async function visit(f, x, query) {
  // An attached document that was opened from here before is still that one.
  const same = f.doc && S.docs.includes(f.doc) ? f.doc : null;
  const info = !f.path && !same ? await call(...f.cmd) : null;
  const doc = await new Promise((done) => emit('open-at', { path: f.path, info, doc: same, done }));
  if (!doc) return;
  if (!f.path) f.doc = doc;
  if (x.page >= doc.pages.length) return;
  // The index knows the words, but not where they stand on the page.
  if (!x.rects.length) x = (await call('find', { doc: doc.id, from: x.page, to: x.page + 1, query })).find((y) => y.block === x.block && y.nth === x.nth) ?? x;
  spot = { doc, rev: doc.info.rev, ...x };
  doc.view.goTo(x.page, x.rects[0]);
  redecorate();
}
addDecorator((pv) => {
  if (!spot || spot.doc !== S.doc || spot.rev !== S.doc.info.rev || spot.page !== pv.i || !panel.isConnected) return;
  pv.marks.append(...spot.rects.map((r) => h('i', { class: 'hit now', style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })));
});
on('closed', () => { if (spot && !S.docs.includes(spot.doc)) spot = null; });

shown();
addPanel('findfiles', 'Find in files', panel, () => { if (!panel.contains(document.activeElement)) input.focus(); }, 'findfiles');
on('settings', (key) => {
  if (key === 'index') safely(showIndex)();
  if (key) return;
  // All settings may have been put back.
  Object.assign(opts, usual, prefs.get('find-files', {}));
  for (const b of panel.querySelectorAll('[data-option]')) b.checked = opts[b.dataset.option];
  shown();
});
feature({ id: 'find-files', group: 'View', title: 'Find in files', text: 'Finds words in attached documents, or in all PDFs of a folder.', icon: 'findfiles', run: () => showSide('findfiles') });
