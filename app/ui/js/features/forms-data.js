// The data of forms: import, export, tables, reset, required fields, tooltips, and what a click on a button does.
import { call, pickFiles, pickSave } from '../host.js';
import { S, redecorate, setTool } from '../tools.js';
import { askForm, button, dialog, fileName, h, on, plural, progress, report, safely, toast } from '../ui.js';
import { KIND_LABELS, asideIs, fieldsOf, formPages, openAside } from './forms-kit.js';

const hasForm = async () => {
  if ((await fieldsOf(S.doc)).length) return true;
  toast('This document has no form fields.');
  return false;
};
const stem = () => S.doc.info.name.replace(/\.pdf$/i, '');
const bullets = (list) => h('ul', { class: 'names-list' }, list.slice(0, 30).map((t) => h('li', {}, t)), list.length > 30 && h('li', {}, `and ${list.length - 30} more`));

export async function exportData() {
  if (!(await hasForm())) return;
  const { kind } = await askForm({
    title: 'Export form data', ok: 'Export…',
    fields: [{ id: 'kind', label: 'Kind of file', type: 'select', value: 'fdf', options: [['fdf', 'FDF, for other PDF programs'], ['xfdf', 'XFDF, the same as XML'], ['csv', 'CSV, a table for spreadsheets'], ['json', 'JSON, for scripts and web tools']], note: 'The file holds the names of the fields and what is filled in. Passwords are left out.' }],
  });
  const path = await pickSave(kind, `${stem()}.${kind}`);
  if (!path) return;
  await call('export_form', { doc: S.doc.id, kind, path });
  toast(`Saved ${fileName(path)}.`);
}

export async function importData() {
  if (!(await hasForm())) return;
  const [path] = await pickFiles('formdata');
  if (!path) return;
  const rows = await call('read_form_data', { doc: S.doc.id, path });
  let row = rows[0];
  if (rows.length > 1) {
    const name = (r) => r.map(([, v]) => v.join(', ')).filter(Boolean).slice(0, 3).join(' · ').slice(0, 80) || 'Empty';
    const { which } = await askForm({ title: 'Choose a line', ok: 'Import', fields: [{ id: 'which', label: `${fileName(path)} holds ${rows.length} filled forms`, type: 'select', value: '0', options: rows.map((r, i) => [String(i), `${i + 1}: ${name(r)}`]) }] });
    row = rows[+which];
  }
  const { report: r } = await S.doc.run('import_form', { row }, await formPages(S.doc));
  if (!r.unknown.length && !r.refused.length) return toast(`${plural(r.set, 'field')} filled in.`);
  await dialog({
    title: `${plural(r.set, 'field')} filled in`, wide: true,
    body: [r.refused.length ? h('p', {}, 'These values do not fit their fields and were left out:') : '', r.refused.length ? bullets(r.refused.map(([n, why]) => `${n}: ${why}`)) : '',
      r.unknown.length ? h('p', {}, 'The form has no fields with these names:') : '', r.unknown.length ? bullets(r.unknown) : ''].filter(Boolean),
    actions: [{ text: 'Close', value: '', primary: true }],
  });
}

export async function mergeForms() {
  const paths = await pickFiles('pdf', true);
  if (!paths.length) return;
  const rows = [];
  const bad = [];
  let stopped = false;
  await progress('Reading the forms', async (step, stop) => {
    for (const [i, path] of paths.entries()) {
      if ((stopped = stop())) return;
      step(i, paths.length, fileName(path));
      try {
        const row = await call('form_row_of', { doc: S.doc.id, path });
        if (row.length) rows.push([fileName(path), row]); else bad.push(`${fileName(path)}: has no form fields`);
      } catch (e) { bad.push(`${fileName(path)}: ${/password/i.test(e.message) ? 'is protected with a password' : e.message}`); }
    }
  });
  if (stopped) return;
  if (bad.length) {
    const go = await dialog({ title: rows.length ? `${plural(bad.length, 'file')} cannot be used` : 'None of these files can be used', body: [bullets(bad)], wide: true, actions: rows.length ? [{ text: 'Cancel', value: '' }, { text: 'Go On Without', value: 'ok', primary: true }] : [{ text: 'Close', value: '' }] });
    if (!go) return;
  }
  const path = await pickSave('csv', 'Forms.csv');
  if (!path) return;
  await call('form_table', { doc: S.doc.id, rows, path });
  toast(`${plural(rows.length, 'form')} put into ${fileName(path)}, one line each.`);
}

export async function resetForm() {
  if (!(await hasForm())) return;
  const ok = await dialog({ title: 'Reset the form?', body: 'All fields go back to their value at the start, or become empty. You can undo this.', actions: [{ text: 'Cancel', value: '' }, { text: 'Reset', value: 'ok', primary: true }] });
  if (ok) await S.doc.run('reset_form', {}, await formPages(S.doc));
}

// ---- Required fields

/** Goes to a field and puts the cursor in it. */
async function visit(f) {
  const { doc } = S;
  if (S.tool !== 'select' && !(await setTool('select'))) return;
  doc.view.goTo(f.page, f.rect);
  // The page may have to be drawn first.
  for (let i = 0; i < 40; i++) {
    const pv = doc.view.mounted.get(doc.pages[f.page]);
    const el = [...(pv?.form.children ?? [])].find((x) => x.field?.id === f.id);
    if (el) return el.focus({ preventScroll: true });
    await new Promise((r) => setTimeout(r, 50));
  }
}
async function drawRequired() {
  const { doc } = S;
  const all = (await call('form_data', { doc: doc.id })).filter((f) => f.required);
  if (doc !== S.doc) return;
  const open = all.filter((f) => f.empty);
  const body = h('div', { class: 'props' });
  if (!all.length) body.append(h('p', { class: 'small' }, 'No field of this form is marked as required. You can mark fields with the Form fields tool.'));
  else if (!open.length) body.append(h('p', { class: 'fine' }, 'Every required field is filled in.'));
  else {
    body.append(h('p', { class: 'small' }, `${open.length} of ${plural(all.length, 'required field')} ${open.length === 1 ? 'is' : 'are'} still empty. Click one to go there.`),
      h('div', { class: 'goals' }, open.map((f) => h('button', { type: 'button', disabled: f.page == null, onclick: safely(() => visit(f)) }, h('b', {}, f.tip || f.name), h('small', {}, f.page == null ? 'Not on any page' : `Page ${f.page + 1}`)))));
  }
  openAside('required', 'Required fields', body, redecorate);
  redecorate();
}
export async function requiredFields() {
  if (await hasForm()) await drawRequired();
}
on('changed', (doc) => { if (doc === S.doc && asideIs('required')) drawRequired().catch(report); });

// ---- Tooltips

export async function allTips() {
  const tips = await call('tips', { doc: S.doc.id });
  if (!tips.length) return toast('This document has no form fields.');
  const rows = tips.map((t) => ({ t, el: h('input', { type: 'text', value: t.tip, placeholder: t.idea, 'aria-label': `Tooltip of ${t.name}` }) }));
  const left = h('p', { class: 'small' });
  const count = () => { const n = rows.filter((r) => !r.el.value.trim()).length; left.textContent = n ? `${plural(n, 'field')} without a tooltip. The grey words are suggestions from the text next to the field.` : 'Every field has a tooltip.'; };
  const table = h('div', { class: 'tablebox', oninput: count }, h('table', {}, h('thead', {}, h('tr', {}, ['Page', 'Field', 'Tooltip'].map((x) => h('th', {}, x)))),
    h('tbody', {}, rows.map(({ t, el }) => h('tr', {}, h('td', {}, String(t.page + 1)), h('td', {}, h('b', {}, t.name), h('small', {}, KIND_LABELS[t.kind] ?? t.kind)), h('td', {}, el))))));
  // Return moves on to the next line instead of closing the window.
  table.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    e.stopPropagation();
    rows[rows.findIndex((r) => r.el === e.target) + 1]?.el.focus();
  });
  const fill = button({ text: 'Use the suggestions for empty ones', disabled: !tips.some((t) => t.idea && !t.tip), onclick: () => { for (const r of rows) if (!r.el.value.trim()) r.el.value = r.t.idea; count(); } });
  count();
  const ok = await dialog({ title: 'Tooltips', wide: 'table-box', body: [h('p', { class: 'small' }, 'A tooltip says what belongs in a field. It shows when the mouse rests on it, and screen readers read it out.'), table, h('div', { class: 'below-table' }, left, fill)], actions: [{ text: 'Cancel', value: '' }, { text: 'Save', value: 'ok', primary: true }] });
  if (!ok) return;
  const changed = rows.filter((r) => r.el.value.trim() !== r.t.tip);
  if (!changed.length) return;
  await S.doc.run('set_tips', { tips: changed.map((r) => [r.t.page, r.t.id, r.el.value.trim()]) }, { pages: [...new Set(changed.map((r) => r.t.page))] });
  toast(`${plural(changed.length, 'tooltip')} saved.`);
}

// ---- Repeated pages

export async function repeatPage() {
  const { doc } = S;
  const count = doc.pages.length;
  const v = await askForm({
    title: 'Repeat a form page', ok: 'Add', note: h('p', { class: 'small' }, 'Adds copies of the page right behind it. Their fields are empty and get new names, so every copy can be filled in by itself.'),
    fields: [{ id: 'page', label: 'Page', type: 'number', value: (doc.view.current ?? 0) + 1, min: 1, max: count, step: 1 }, { id: 'times', label: 'Copies', type: 'number', value: 1, min: 1, max: 100, step: 1 }],
    check: (x) => (x.page && x.times ? null : 'Give the page and the number of copies.'),
  });
  const page = v.page - 1;
  await doc.run('repeat_page', { page, times: v.times }, { order: [...Array(count).keys()].flatMap((i) => (i === page ? [i, ...Array(v.times).fill(null)] : [i])) });
  doc.view.goTo(page + 1);
  toast(`${plural(v.times, 'page')} added.`);
}

// ---- Clicks on buttons and pictures while a form is filled in

on('push', safely(async ({ page, id }) => {
  const f = (await fieldsOf(S.doc)).find((x) => x.page === page && x.id === id);
  if (f?.kind === 'picture') {
    const [path] = await pickFiles('picture');
    if (path) await S.doc.run('set_picture', { page, id, path }, await formPages(S.doc));
  } else if (f?.action?.kind === 'reset') await resetForm();
  else if (f?.action?.kind === 'web') {
    const ok = await dialog({ title: 'Open this address?', body: [h('p', {}, 'The button opens this in your web browser:'), h('p', { class: 'address' }, f.action.url)], actions: [{ text: 'Cancel', value: '' }, { text: 'Open', value: 'ok', primary: true }] });
    if (ok) await call('open_web', { doc: S.doc.id, url: f.action.url });
  } else toast(f?.action?.kind === 'other' ? 'Quillfold cannot do what this button asks for. It does not run scripts from documents.' : 'Nothing happens when this button is clicked. You can set that with the Form fields tool.');
}));
