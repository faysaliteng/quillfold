// Portfolios: a PDF that holds other files. In place of its pages the window shows a list of them, with a preview.
import { dateOf } from '../comment.js';
import { feature } from '../features.js';
import { call, pickFiles, pickFolder, pickSave } from '../host.js';
import { withPassword } from '../doc.js';
import { S, settle } from '../tools.js';
import { $, ask, askForm, button, dialog, emit, fileName, h, icon, on, plural, safely, toast } from '../ui.js';
import { paint, picture } from '../view.js';
import { filesToPdf } from './convert.js';
import { sizeOf } from './marks/parts.js';

const tell = (cmd, args) => call(cmd, { doc: S.doc.id, ...args });
const kindOf = (name) => (/\.pdf$/i.test(name) ? 'pdf' : /\.(png|jpe?g|jfif|gif|bmp|webp)$/i.test(name) ? 'picture' : /\.(txt|text|log|md|markdown|csv|tsv)$/i.test(name) ? 'text' : null);
/** The most of a text that is shown. */
const SOME = 50000;

const rows = h('tbody');
const peek = h('section', { class: 'peek', 'aria-label': 'Preview' });
const title = h('h2');
const box = h('div', { id: 'folio', hidden: true, role: 'region', 'aria-label': 'Files in this portfolio' },
  h('header', {}, title, h('div', { class: 'row' },
    button({ icon: 'plus', text: 'Add files…', onclick: () => add() }),
    button({ icon: 'save', text: 'Save all…', onclick: () => saveAll() }),
    button({ icon: 'combine', text: 'Combine into one PDF…', onclick: () => combine() }),
    button({ icon: 'pages', text: 'Show the pages', title: 'Shows the pages of the portfolio itself, often only a cover', onclick: () => { S.doc.folio.closed = true; show(); } }))),
  h('div', { class: 'folio-body' },
    h('div', { class: 'folio-files' }, h('table', {}, h('thead', {}, h('tr', {}, ['Name', 'Size', 'Changed', 'Description', ''].map((t) => h('th', { scope: 'col' }, t)))), rows)),
    peek));

const add = safely(async () => {
  if (!(await settle())) return;
  const files = await pickFiles('any', true);
  if (!files.length) return;
  await S.doc.run('add_files', { files }, { pages: [] });
  toast(`${plural(files.length, 'file')} added. Save the document to keep ${files.length === 1 ? 'it' : 'them'}.`);
});
/** Asks before a program is saved, because it can do harm. */
const sure = async (files) => {
  const bad = files.filter((f) => f.program);
  if (!bad.length) return true;
  return !!(await dialog({
    title: bad.length === 1 ? `“${bad[0].name}” is a program` : `${plural(bad.length, 'file')} are programs`, body: 'Files like this can do harm when they are opened. Save them only if you know who made them and what they do.',
    actions: [{ text: 'Cancel', value: '', primary: true }, { text: 'Save Anyway', value: 'ok', danger: true }],
  }));
};
const save = safely(async (f) => {
  if (!(await sure([f]))) return;
  const path = await pickSave('any', f.name);
  if (!path) return;
  await tell('save_attachment', { id: f.id, path });
  toast(`Saved as ${fileName(path)}.`);
});
const saveAll = safely(async () => {
  const { files } = S.doc.folio;
  if (!files.length || !(await sure(files))) return;
  const folder = await pickFolder();
  if (!folder) return;
  for (const f of files) await tell('save_attachment', { id: f.id, path: await call('free_name', { folder, name: f.name }) });
  toast(`${plural(files.length, 'file')} saved.`);
});
const remove = safely(async (f) => {
  await S.doc.run('delete_attachment', { id: f.id }, { pages: [] });
  toast(`“${f.name}” is taken out. Undo brings it back.`);
});
const describe = safely(async (f) => {
  const text = await ask({ title: 'Description', label: 'Description', value: f.note, note: f.name });
  await S.doc.run('describe_attachment', { id: f.id, text }, { pages: [] });
});
/** Opens a file as a document of its own. */
const attached = (f) => withPassword('open_attached', { doc: S.doc.id, id: f.id, path: f.name });

/** Makes pages of everything that can become pages. The portfolio stays as it is. */
const combine = safely(async () => {
  const paths = [];
  const left = [];
  for (const f of S.doc.folio.files) {
    const path = await tell('unpack_attachment', { id: f.id });
    if (path) paths.push(path); else left.push(f.name);
  }
  if (!paths.length) throw new Error('None of these files can become pages of a PDF.');
  await filesToPdf(paths, S.doc.info.name, left.length ? `Not in it, because they cannot become pages: ${left.join(', ')}.` : '');
});

// ---- The preview

/** Counts what was asked for, so that a slow answer does not take the place of a later one. */
let turn = 0;
async function look(f) {
  const mine = ++turn;
  const { doc } = S;
  doc.folio.chosen = f?.name;
  for (const r of rows.children) r.setAttribute('aria-selected', String(+r.dataset.id === f?.id));
  if (!f) { peek.replaceChildren(h('p', { class: 'small' }, 'Choose a file to see it here.')); return; }
  const kind = kindOf(f.name);
  const head = h('div', { class: 'peek-head' }, h('b', {}, f.name), kind === 'pdf' && button({ icon: 'open', text: 'Open in a tab', onclick: safely(async () => emit('new-doc', await attached(f))) }));
  const fill = (...els) => { if (mine === turn) peek.replaceChildren(head, ...els); return mine === turn; };
  fill(h('p', { class: 'small' }, kind ? 'Reading…' : 'There is no preview for files of this kind. Save the file to open it in its own program.'));
  if (!kind) return;
  try {
    if (kind === 'pdf') await lookAtPages(f, fill, () => mine === turn);
    else {
      const data = await call('attachment_data', { doc: doc.id, id: f.id });
      if (kind === 'text') {
        const text = new TextDecoder().decode(data.slice(0, SOME));
        fill(h('pre', {}, text), data.byteLength > SOME && h('p', { class: 'small' }, 'This is only the beginning.'));
      } else {
        const url = URL.createObjectURL(new Blob([data]));
        const img = h('img', { alt: f.name, src: url, onload: () => URL.revokeObjectURL(url), onerror: () => fill(h('p', { class: 'small' }, 'This picture could not be read.')) });
        fill(img);
      }
    }
  } catch (e) { fill(h('p', { class: 'small' }, e.message)); }
}
async function lookAtPages(f, fill, wanted) {
  const info = await attached(f);
  try {
    const canvas = h('canvas', { role: 'img', 'aria-label': 'Page' });
    const name = h('span');
    let at = 0;
    const draw = async () => {
      const [w, hh] = info.pages[at];
      const fit = Math.min(360 / w, 480 / hh);
      paint(canvas, await picture(info, at, fit * (window.devicePixelRatio || 1)));
      Object.assign(canvas.style, { width: `${w * fit}px`, height: `${hh * fit}px` });
      name.textContent = `Page ${at + 1} of ${info.pages.length}`;
      [back, next].forEach((b, i) => { b.disabled = at === (i ? info.pages.length - 1 : 0); });
    };
    const back = button({ icon: 'back', label: 'Page before', onclick: safely(() => { at--; return draw(); }) });
    const next = button({ icon: 'forward', label: 'Page after', onclick: safely(() => { at++; return draw(); }) });
    await draw();
    if (!fill(h('div', { class: 'peek-page' }, canvas), h('div', { class: 'row' }, back, name, next))) return;
    // The copy is needed until something else is shown.
    while (wanted() && canvas.isConnected) await new Promise((r) => { setTimeout(r, 300); });
  } finally { await call('close', { doc: info.id }); }
}

// ---- Showing the list

function show() {
  const f = S.doc?.folio;
  const open = !!f?.on && !f.closed && S.tool !== 'pages';
  box.hidden = !open;
  if (!open) { turn++; peek.replaceChildren(); return; }
  if (box.parentElement !== $('views')) $('views').append(box);
  title.textContent = plural(f.files.length, 'file');
  rows.replaceChildren(...f.files.map((a) => {
    const act = (name, label, run) => button({ icon: name, label: `${label} ${a.name}`, onclick: (e) => { e.stopPropagation(); run(a); } });
    return h('tr', { dataset: { id: a.id }, 'aria-selected': 'false', onclick: () => look(a) },
      h('td', {}, h('div', { class: 'who' }, icon(a.program ? 'warning' : 'file'), h('button', { type: 'button', class: 'name' }, a.name))), h('td', {}, sizeOf(a.size) || ''),
      h('td', {}, dateOf(a)?.toLocaleDateString(undefined, { dateStyle: 'medium' }) ?? ''), h('td', {}, a.note),
      h('td', { class: 'acts' }, act('edit', 'Describe', describe), act('save', 'Save', save), act('trash', 'Take out', remove)));
  }));
  look(f.files.find((a) => a.name === f.chosen) ?? null);
}
/** Reads the list again if the document has changed. */
const refresh = safely(async (doc = S.doc) => {
  if (!doc || doc !== S.doc) { if (!doc) show(); return; }
  if (!doc.info.files && !doc.folio) { show(); return; }
  // An ordinary PDF with attachments only becomes a portfolio by a step that says so. That spares reading large files.
  const turns = [doc.info.undo, doc.info.redo].some((t) => /^Make (portfolio|ordinary PDF)$/.test(t));
  if (!doc.folio || (doc.folio.rev !== doc.info.rev && (doc.folio.on || turns))) {
    const { rev } = doc.info;
    const { on: yes, files, cover } = await call('portfolio', { doc: doc.id });
    doc.folio = { ...doc.folio, rev, on: yes, files, cover };
    if (cover != null) emit('cover');
  }
  if (doc === S.doc) show();
});
on('active', () => refresh());
on('changed', refresh);
on('tool', () => { if (S.doc?.folio?.on) show(); });

async function make() {
  const files = await pickFiles('any', true);
  if (!files.length) return;
  const list = h('ul', { class: 'files', 'aria-label': 'Files' });
  const fill = () => list.replaceChildren(...files.map((f, i) => h('li', { title: f }, h('span', {}, fileName(f)), button({ icon: 'close', label: 'Leave out', disabled: files.length === 1, onclick: () => { files.splice(i, 1); fill(); } }))));
  fill();
  const more = button({ icon: 'plus', text: 'Add more…', onclick: safely(async () => { files.push(...await pickFiles('any', true)); fill(); }) });
  const v = await askForm({
    title: 'New portfolio', ok: 'Create', note: 'The files stay as they are and travel together inside one PDF.',
    fields: [{ id: 'title', label: 'Title', value: 'Portfolio' }], extra: h('div', {}, list, more), check: (x) => (x.title.trim() ? null : 'Type a title.'),
  });
  emit('new-doc', await call('portfolio_new', { files, title: v.title.trim() }));
}
/** The list for a document that has files attached, or an end to it. */
async function toggle() {
  const { doc } = S;
  if (doc.folio?.on && doc.folio.closed) { doc.folio.closed = false; show(); return; }
  if (!doc.info.files) throw new Error('No files are attached to this document. Attach some first, or make a new portfolio.');
  const yes = !doc.folio?.on;
  await doc.run('portfolio_set', { on: yes }, { pages: [] });
  toast(yes ? 'The document now opens as a list of its files.' : 'This is an ordinary PDF again. The files stay attached.');
}

feature({ id: 'portfolio-new', group: 'Share', title: 'Portfolio', text: 'Put files of any kind into one PDF, each as it is.', icon: 'portfolio', run: make, always: true });
feature({ id: 'portfolio-show', group: 'Share', title: 'List of files', text: 'Show the attached files as a list in place of the pages, or stop that.', icon: 'filelist', run: toggle });
