// Finds words in the attached documents, or in all PDFs of a folder. The files are only read, one after the other.
import { needsPassword } from '../doc.js';
import { call, pickFolder } from '../host.js';
import { feature } from '../features.js';
import { addPanel, showSide } from '../side.js';
import { S, addDecorator, redecorate } from '../tools.js';
import { CANCELLED, button, emit, fileName, h, on, plural, prefs, safely } from '../ui.js';

/** How many places are listed for each file, and in all. */
const [EACH, MOST] = [50, 2000];
const opts = { where: 'folder', deep: true, case: false, words: false, accents: true, ...prefs.get('find-files', {}) };
const keep = (k, v) => { opts[k] = v; prefs.set('find-files', opts); };

const input = h('input', { type: 'search', placeholder: 'Find in several files', 'aria-label': 'Find in several files', onkeydown: (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); safely(start)(); } } });
const where = h('select', { 'aria-label': 'Where to look', onchange: () => { keep('where', where.value); shown(); } }, h('option', { value: 'folder' }, 'In a folder'), h('option', { value: 'attached' }, 'In attached documents'));
const folderName = h('span', { class: 'name' });
const folder = h('div', { class: 'row' }, folderName, button({ text: 'Choose…', label: 'Choose the folder', onclick: safely(async () => { const p = await pickFolder(); if (p) { keep('folder', p); shown(); } }) }));
const tick = (k, text) => h('label', { class: 'tick-row' }, h('input', { type: 'checkbox', checked: opts[k], onchange: (e) => keep(k, e.target.checked) }), text);
const deep = tick('deep', 'Folders inside it, too');
const go = button({ text: 'Search', class: 'primary', onclick: () => (running ? halt() : safely(start)()) });
const said = h('p', { class: 'small', role: 'status' });
const list = h('div', { class: 'list', 'aria-label': 'Found in files' });
const panel = h('div', { class: 'panel' },
  h('div', { class: 'find' }, input, where, folder, deep, tick('case', 'Capital and small letters are different'), tick('words', 'Only whole words'), tick('accents', 'Ignore accents'), h('div', { class: 'row' }, go), said),
  list);
function shown() {
  where.value = opts.where;
  folder.hidden = deep.hidden = opts.where !== 'folder';
  folderName.textContent = opts.folder ? fileName(opts.folder) : 'No folder chosen';
  folderName.title = opts.folder ?? '';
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
    for (const [n, f] of files.entries()) {
      if (mine !== turn) { end = 'Stopped. '; break; }
      said.textContent = `Looking into ${n + 1} of ${files.length}: ${f.name}`;
      try {
        const hits = await look(f, query, () => mine !== turn);
        looked++;
        if (hits.length) { withHits++; total += hits.length; list.append(group(f, hits, query)); }
      } catch (e) { failed.push([f, needsPassword(e) || /encrypted for chosen people/.test(e.message) ? 'It is protected.' : e.message]); }
      if (total >= MOST) { end = `Stopped after ${total} places. `; break; }
    }
    said.textContent = `${end}${total ? `${plural(total, 'place')} in ${plural(withHits, 'file')}` : 'Nothing found'}, ${plural(looked, 'file')} searched.${more ? ' The folder holds more than 5000 PDFs. Only a part was searched.' : ''}`;
    if (failed.length) list.append(h('section', {}, h('h3', {}, `Not searched (${failed.length})`), failed.map(([f, why]) => h('p', { class: 'small', title: f.path ?? f.name }, `${f.name}: ${why}`))));
  } catch (e) {
    said.textContent = '';
    throw e;
  } finally { running = false; go.textContent = 'Search'; }
}
/** The matches in one file. A file that is open already is searched as it is now, with its changes. */
async function look(f, query, stop) {
  const open = f.path && S.docs.find((d) => d.info.path === f.path);
  const info = open ? open.info : await call(...f.cmd);
  const hits = [];
  try {
    for (let from = 0; from < info.pages.length && hits.length < MOST && !stop(); from += 40) hits.push(...await call('find', { doc: info.id, from, to: from + 40, query }));
  } finally { if (!open) await call('close', { doc: info.id }); }
  return hits.filter((x) => x.rects.length);
}
function group(f, hits, query) {
  return h('details', { open: true }, h('summary', { title: f.path ?? f.name }, h('span', { class: 'name' }, f.name), h('small', {}, hits.length)),
    hits.slice(0, EACH).map((x) => h('button', { type: 'button', class: 'item', onclick: (e) => { list.querySelector('[aria-selected=true]')?.removeAttribute('aria-selected'); e.currentTarget.setAttribute('aria-selected', 'true'); safely(visit)(f, x); } }, h('small', { class: 'said' }, `Page ${x.page + 1}`), x.before, h('b', {}, x.hit), x.after)),
    hits.length > EACH && h('p', { class: 'small' }, `The first ${EACH} of ${hits.length} are listed. `, button({ text: 'Find all in this file', onclick: safely(async () => { await visit(f, hits[0]); emit('find-text', query.text); }) })));
}

/** The place that was chosen last. */
let spot = null;
async function visit(f, x) {
  // An attached document that was opened from here before is still that one.
  const same = f.doc && S.docs.includes(f.doc) ? f.doc : null;
  const info = !f.path && !same ? await call(...f.cmd) : null;
  const doc = await new Promise((done) => emit('open-at', { path: f.path, info, doc: same, done }));
  if (!doc) return;
  if (!f.path) f.doc = doc;
  if (x.page >= doc.pages.length) return;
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
feature({ id: 'find-files', group: 'View', title: 'Find in files', text: 'Finds words in attached documents, or in all PDFs of a folder.', icon: 'findfiles', run: () => showSide('findfiles') });
