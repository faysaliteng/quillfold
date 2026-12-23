// Attached files: the panel, and files pinned to a place on a page.
import { cardActions, put } from '../../comment.js';
import { feature } from '../../features.js';
import { call, pickFiles, pickSave } from '../../host.js';
import { addPanel, showSide } from '../../side.js';
import { S, hint, setTool, settle, tools } from '../../tools.js';
import { ask, button, dialog, fileName, h, icon, plural, report, safely, toast } from '../../ui.js';
import { isTrusted } from '../places.js';
import { sizeOf } from './parts.js';

const list = h('div', { class: 'list', 'aria-label': 'Attached files' });
const panel = h('div', { class: 'panel' }, h('div', { class: 'panel-bar' },
  button({ icon: 'plus', text: 'Attach…', title: 'Attach files to the document', onclick: () => add() }),
  button({ icon: 'pin', text: 'On a page…', title: 'Attach a file at a place on a page', onclick: safely(() => setTool('pin')) })), list);

const add = safely(async () => {
  if (!(await settle())) return;
  const files = await pickFiles('any', true);
  if (!files.length) return;
  for (const file of files) await S.doc.run('add_attachment', { file, text: '' }, { pages: [] });
  showSide('attachments');
  toast(files.length === 1 ? `${fileName(files[0])} is attached.` : `${plural(files.length, 'file')} attached.`);
});

const save = safely(async (a) => {
  if (a.program && !(await isTrusted(S.doc))) {
    const r = await dialog({
      title: `“${a.name}” is a program`, body: 'Files like this can do harm when they are opened. Save it only if you know who made it and what it does.',
      actions: [{ text: 'Cancel', value: '', primary: true }, { text: 'Save It Anyway', value: 'ok', danger: true }],
    });
    if (!r) return;
  }
  const path = await pickSave('any', a.name);
  if (!path) return;
  await call('save_attachment', { doc: S.doc.id, id: a.id, path });
  toast(`Saved as ${fileName(path)}.`);
});
const remove = safely(async (a) => {
  if (!(await settle())) return;
  await S.doc.run('delete_attachment', { id: a.id }, { pages: a.page == null ? [] : [a.page] });
});
const all = () => call('attachments', { doc: S.doc.id });

async function load() {
  const { doc } = S;
  const files = await all();
  if (doc !== S.doc) return;
  list.replaceChildren(...(files.length ? files.map((a) => h('div', { class: 'item file' }, icon(a.program ? 'warning' : 'file'),
    h('button', { type: 'button', class: 'name', title: a.program ? 'This is a program. Be careful with it.' : 'Save a copy of this file', onclick: () => save(a) }, h('b', {}, a.name), h('small', {}, [sizeOf(a.size), a.page != null && `on page ${a.page + 1}`, a.note].filter(Boolean).join(', '))),
    button({ icon: 'save', label: `Save ${a.name}`, onclick: () => save(a) }), button({ icon: 'trash', label: `Remove ${a.name}`, onclick: () => remove(a) }))) : [h('p', { class: 'small' }, 'No files are attached. Attached files travel inside the PDF.')]));
}

tools.pin = {
  label: 'File on a page', icon: 'pin', title: 'Attaches a file at a place on a page', cursor: 'crosshair', quiet: true,
  bar: () => hint('Click where the file should be pinned.'),
  async press(pv, e, { x, y }) {
    e.preventDefault();
    try {
      const [file] = await pickFiles('any');
      if (!file) return;
      const text = await ask({ title: 'Attach a file here', label: 'Note (can stay empty)', ok: 'Attach', note: fileName(file) });
      await put(pv, 'pin_attachment', { at: [x, y], file, text });
    } catch (err) { report(err); }
  },
};
cardActions.push((pv, a) => a.kind === 'file' && { icon: 'save', text: 'Save file…', run: async () => {
  // Files on one page are listed in the order of their comments.
  const here = (await S.doc.get('annots', pv.i)).filter((b) => b.kind === 'file').findIndex((b) => b.id === a.id);
  const file = (await all()).filter((f) => f.page === pv.i)[here];
  if (!file) throw new Error('The file in this comment could not be found.');
  await save(file);
} });

addPanel('attachments', 'Attached files', panel, load, 'attach');
feature({ id: 'attach', group: 'Edit', title: 'Attach file', text: 'Puts any file into the PDF, to travel along with it.', icon: 'attach', run: add });
