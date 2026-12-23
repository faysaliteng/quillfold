// The list of comments with its filters, the name of the person, reports, and comments in files of their own.
import { STATES, byLine, dateOf, groupOf, nameOf, pick, threadOf } from '../../comment.js';
import { feature } from '../../features.js';
import { call, pickFiles, pickSave } from '../../host.js';
import { addPanel, showSide } from '../../side.js';
import { S, css, setTool, settle } from '../../tools.js';
import { ask, askForm, button, fileName, h, icon, on, plural, popupMenu, prefs, progress, safely, toast } from '../../ui.js';

// ---- Whose comments these are

const tellName = () => S.doc && call('set_author', { doc: S.doc.id, name: prefs.get('author', '') });
on('active', safely(tellName));
export const askName = safely(async () => {
  const name = await ask({ title: 'Your name', label: 'Name', value: prefs.get('author', ''), ok: 'Save', note: 'New comments, answers and stamps carry it. It is kept on this computer, and in the PDFs you comment on. Leave it empty to stay unnamed.' });
  prefs.set('author', name.trim());
  await tellName();
});

// ---- The list

const ICONS = { highlight: 'highlight', underline: 'underline', strikeout: 'strikeout', squiggly: 'squiggly', note: 'note', ink: 'pen', line: 'line', square: 'square', circle: 'circle', freetext: 'textbox', polygon: 'polygon', stamp: 'stamp', caret: 'caret', file: 'pin' };
const MORE_ICONS = { callout: 'callout', cloud: 'cloud', polyline: 'polyline', distance: 'distance', path: 'pathlength', area: 'surface', replace: 'replace', tape: 'calculator' };
let order = prefs.get('comment-order', 'page');
on('settings', (what) => { if (what === 'author') tellName(); });
let [words, person, status, sort, color] = ['', '', '', '', ''];
const rows = h('div', { class: 'list', 'aria-label': 'Comments' });
const search = h('input', { type: 'search', placeholder: 'Filter', 'aria-label': 'Only comments with these words', oninput: () => { words = search.value.toLowerCase(); draw(); } });
const people = h('select', { 'aria-label': 'Whose comments', onchange: () => { person = people.value; draw(); } });
const states = h('select', { 'aria-label': 'Status', onchange: () => { status = states.value; draw(); } }, h('option', { value: '' }, 'Any status'), Object.entries(STATES).map(([v, text]) => h('option', { value: v }, text)));
const kinds = h('select', { 'aria-label': 'Kind of comment', onchange: () => { sort = kinds.value; draw(); } });
const colors = h('select', { 'aria-label': 'Colour of the comment', onchange: () => { color = colors.value; draw(); } });
/** The name of the nearest plain colour. */
export function colorName([r, g, b]) {
  const [most, least] = [Math.max(r, g, b), Math.min(r, g, b)];
  if (most < 60) return 'Black';
  if (most - least < 28) return least > 225 ? 'White' : 'Grey';
  const d = most - least;
  const turn = (60 * (most === r ? ((g - b) / d + 6) % 6 : most === g ? (b - r) / d + 2 : (r - g) / d + 4));
  if (turn < 45 && most < 150 && turn > 12) return 'Brown';
  return [[15, 'Red'], [43, 'Orange'], [68, 'Yellow'], [170, 'Green'], [255, 'Blue'], [290, 'Violet'], [345, 'Pink'], [361, 'Red']].find(([to]) => turn < to)[1];
}
const panel = h('div', { class: 'panel' },
  h('div', { class: 'panel-bar' }, search,
    button({ icon: 'sort', label: 'Order of the list', onclick: (e) => popupMenu(e.currentTarget, [['page', 'By page'], ['date', 'Newest first'], ['author', 'By name'], ['kind', 'By kind']].map(([v, text]) => ({ text: `${v === order ? '✓ ' : '\u2003'}${text}`, run: () => { order = v; prefs.set('comment-order', v); draw(); } }))) }),
    button({ icon: 'more', label: 'Reports and files', onclick: (e) => popupMenu(e.currentTarget, [
      { text: 'Save a report…', run: report }, null, { text: 'Export comments…', run: exportAll }, { text: 'Import comments…', run: importAll }, null, { text: 'Your name…', run: askName },
    ]) })),
  h('div', { class: 'panel-bar filters' }, people, states), h('div', { class: 'panel-bar filters' }, kinds, colors), rows);

/** All comments with their answers: [{a, page, i, answers, status}]. */
let found = [];
let reading = 0;
async function load() {
  const run = ++reading;
  const { doc } = S;
  const list = [];
  for (const [i, page] of doc.pages.entries()) {
    const all = await doc.get('annots', i);
    if (run !== reading || doc !== S.doc) return;
    list.push(...all.filter((a) => a.reply_to == null && a.variant !== 'part').map((a) => ({ a, page, i, ...threadOf(a, all) })));
    if (i % 50 === 49) { found = list; draw(); }
  }
  found = list;
  draw();
}
const names = (c) => [c.a.author, ...c.answers.map((r) => r.author)];
function draw() {
  const known = [...new Set(found.flatMap(names))].filter(Boolean).sort((a, b) => a.localeCompare(b));
  if (!known.includes(person)) person = '';
  people.replaceChildren(h('option', { value: '' }, 'Everyone'), ...known.map((n) => h('option', { value: n, selected: n === person }, n)));
  const list = (el, first, all, now) => el.replaceChildren(h('option', { value: '' }, first), ...[...new Set(all)].sort((a, b) => a.localeCompare(b)).map((n) => h('option', { value: n, selected: n === now }, n)));
  const [allKinds, allColors] = [found.map((c) => nameOf(c.a)), found.map((c) => colorName(c.a.color))];
  if (!allKinds.includes(sort)) sort = '';
  if (!allColors.includes(color)) color = '';
  list(kinds, 'Any kind', allKinds, sort);
  list(colors, 'Any colour', allColors, color);
  const fits = (c) => (!sort || nameOf(c.a) === sort) && (!color || colorName(c.a.color) === color) && (!words || [nameOf(c.a), c.a.contents, ...c.answers.map((r) => r.contents), ...names(c)].join(' ').toLowerCase().includes(words)) && (!person || names(c).includes(person)) && (!status || c.status === status);
  const kept = found.filter(fits);
  const when = (c) => +(dateOf(c.a) ?? 0);
  const by = { date: (a, b) => when(b) - when(a), author: (a, b) => a.a.author.localeCompare(b.a.author), kind: (a, b) => nameOf(a.a).localeCompare(nameOf(b.a)), page: (a, b) => a.i - b.i || a.a.rect.y - b.a.rect.y };
  kept.sort(by[order]);
  const head = { page: (c) => `Page ${c.i + 1}`, author: (c) => c.a.author || 'No name', kind: (c) => nameOf(c.a), date: (c) => dateOf(c.a)?.toLocaleDateString(undefined, { dateStyle: 'medium' }) ?? 'No date' }[order];
  const out = [];
  let title;
  for (const c of kept) {
    if (head(c) !== title) out.push(h('h3', {}, title = head(c)));
    out.push(line(c));
  }
  if (!out.length) out.push(h('p', { class: 'small' }, found.length ? 'No comment fits these filters.' : 'No comments yet. The Comment tab has the tools to add them.'));
  rows.replaceChildren(...out);
}
function line({ a, page, i, answers, status: state }) {
  const color = a.color.some(Boolean) ? css(a.color) : null;
  return h('button', { type: 'button', class: 'item remark', onclick: safely(async () => {
    if (!(await setTool('select'))) return;
    S.view.goTo(S.doc.pages.indexOf(page), a.rect);
    S.view.showNotes(true);
    pick(S.view.mounted.get(page), groupOf(a, await S.doc.get('annots', S.doc.pages.indexOf(page))));
  }) }, h('span', { class: 'kind', style: { borderColor: color ?? 'transparent' } }, icon(MORE_ICONS[a.variant] ?? ICONS[a.kind])), h('span', { class: 'what' },
    h('b', {}, nameOf(a), order !== 'page' && h('small', {}, `  page ${i + 1}`)), byLine(a) && h('small', {}, byLine(a)), a.contents && h('span', { class: 'said' }, a.contents),
    state !== 'None' && h('span', { class: `state ${state.toLowerCase()}` }, STATES[state]), answers.map((r) => h('span', { class: 'reply' }, h('small', {}, r.author || 'Answer'), ' ', r.contents))));
}
addPanel('comments', 'Comments', panel, load, 'comment');

// ---- Reports and files

/** Year first, so that a list can be sorted: 2026-12-22 11:05. */
const day = (r) => dateOf(r)?.toLocaleString('sv').slice(0, 16) ?? '';
const report = safely(async () => {
  if (!(await settle())) return;
  const { doc } = S;
  const v = await askForm({ title: 'Report of the comments', note: 'A list of all comments with page, name, date, status, answers and the text they mark.', ok: 'Continue…', fields: [{ id: 'format', label: 'Save as', type: 'select', value: 'pdf', options: [['pdf', 'PDF'], ['text', 'Text'], ['markdown', 'Markdown'], ['csv', 'Table for spreadsheets (CSV)']] }] });
  const all = await progress('Reading the comments', async (step, stopped) => {
    const list = [];
    for (let i = 0; i < doc.pages.length; i++) {
      if (stopped()) return null;
      step(i, doc.pages.length, `Page ${i + 1} of ${doc.pages.length}`);
      list.push(...(await call('remarks', { doc: doc.id, page: i })).map((r) => ({ ...r, date: day(r), answers: r.answers.map((x) => ({ ...x, date: day(x) })) })));
    }
    return list;
  });
  if (!all) return;
  if (!all.length) return toast('There are no comments in this document.');
  const path = await pickSave(v.format, doc.info.name.replace(/\.pdf$/i, '') + { pdf: ' comments.pdf', text: ' comments.txt', markdown: ' comments.md', csv: ' comments.csv' }[v.format]);
  if (!path) return;
  await call('save_remarks', { doc: doc.id, all, format: v.format, path });
  toast(`Saved as ${fileName(path)}.`);
});
const exportAll = safely(async () => {
  if (!(await settle())) return;
  const { doc } = S;
  const v = await askForm({ title: 'Export comments', note: 'Puts the comments into a small file of their own. Someone with the same PDF can import it.', ok: 'Continue…', fields: [{ id: 'kind', label: 'Kind of file', type: 'select', value: 'fdf', options: [['fdf', 'FDF, keeps everything'], ['xfdf', 'XFDF, without stamps and attached files']] }] });
  const path = await pickSave(v.kind, doc.info.name.replace(/\.pdf$/i, '') + `.${v.kind}`);
  if (!path) return;
  const n = await call('export_comments', { doc: doc.id, xfdf: v.kind === 'xfdf', path });
  toast(`${plural(n.done, 'comment')} exported.${n.left_out ? ` ${n.left_out} left out, because XFDF has no place for stamps and attached files.` : ''}`);
});
const importAll = safely(async () => {
  if (!(await settle())) return;
  const [file] = await pickFiles('remarks');
  if (!file) return;
  const n = await S.doc.run('import_comments', { file });
  showSide('comments');
  toast(`${plural(n.done, 'comment')} added.${n.left_out ? ` ${n.left_out} left out, because they are here already or do not fit this document.` : ''}`);
});

const group = 'Comment and mark';
feature({ id: 'comments-report', group, title: 'Report', text: 'Saves a list of all comments as PDF, text, Markdown or a table.', icon: 'report', run: report });
feature({ id: 'comments-export', group, title: 'Export', text: 'Saves the comments in an FDF or XFDF file of their own.', icon: 'export', run: exportAll });
feature({ id: 'comments-import', group, title: 'Import', text: 'Adds comments from an FDF or XFDF file.', icon: 'import', run: importAll });
feature({ id: 'comments-name', group, title: 'Your name', text: 'Sets the name that new comments carry.', icon: 'person', run: askName, always: true });
feature({ id: 'keep-tool', group, title: 'Keep tool', text: 'Whether a comment tool stays in the hand after it was used once.', icon: 'keep', always: true, on: () => prefs.get('keep-tool', true), run: () => { const v = !prefs.get('keep-tool', true); prefs.set('keep-tool', v); toast(v ? 'Comment tools stay in the hand until you choose another.' : 'After each comment, Select comes back.'); } });
