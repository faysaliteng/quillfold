// Accessibility: the check with its fixes, descriptions of pictures, tags and the reading order.
import { call, pickSave } from '../host.js';
import { S, addDecorator, hint, redecorate, refreshBar, setTool, tools } from '../tools.js';
import { ask, askForm, button, dialog, fileName, h, on, plural, popupMenu, progress, report, safely, toast } from '../ui.js';
import { paint, picture } from '../view.js';
import { describer } from './ai.js';
import { asideIs, closeAside, openAside, setRect } from './forms-kit.js';
import { allTips } from './forms-data.js';
import { startOrder } from './forms-design.js';
import { showScripts } from './forms-actions.js';
import { startSetup } from './forms-setup.js';

const NOTHING = { pages: [] };
const query = (cmd, args = {}) => call(cmd, { doc: S.doc.id, ...args });
/** Runs one command for every page. Returns null if the person stopped it. */
export async function everyPage(title, cmd) {
  const { doc } = S;
  const out = [];
  let stop = false;
  await progress(title, async (step, stopped) => {
    for (let page = 0; page < doc.pages.length; page++) {
      if ((stop = stopped())) return;
      step(page, doc.pages.length, `Page ${page + 1} of ${doc.pages.length}`);
      out.push(await call(cmd, { doc: doc.id, page }));
    }
  });
  return stop || doc !== S.doc ? null : out;
}

// ---- The check

const pagesText = (list) => { const p = list.map((i) => i + 1); return p.length === 1 ? `page ${p[0]}` : `pages ${p.slice(0, 8).join(', ')}${p.length > 8 ? ' and more' : ''}`; };
const askLang = (now) => ask({ title: 'Language of the document', label: 'Short code, for example en, de or bn-BD', value: now || navigator.language, ok: 'Set', note: 'Screen readers choose their voice by it.' });

async function findings() {
  const pages = await everyPage('Checking accessibility', 'access_page');
  if (!pages) return null;
  const a = await query('access');
  const { doc } = S;
  const at = (test) => pages.flatMap((p, i) => (test(p) ? [i] : []));
  const sum = (key) => pages.reduce((n, p) => n + p[key], 0);
  const go = (list) => (list.length ? { text: 'Show', run: () => doc.view.goTo(list[0]) } : null);
  const out = [];
  // state: bad, look (a person has to look), or good
  const say = (state, title, text = '', ...fixes) => out.push({ state, title, text, fixes: fixes.filter(Boolean) });

  const scans = at((p) => p.scanned);
  const strange = at((p) => p.unreadable > 0);
  if (!a.readable) say('bad', 'Reading aloud is not allowed', 'The author’s settings keep programs from reading the text out. Whoever has the owner’s password can change this with the security tools.');
  if (scans.length) say('bad', 'Pages that are only pictures', `There is no text on ${pagesText(scans)}, so nothing can be read out. Recognise the text first (OCR).`, go(scans));
  if (strange.length) say('bad', 'Text that cannot be read out', `${plural(sum('unreadable'), 'letter')} on ${pagesText(strange)} have no meaning in the file, only a shape. The best way is to make the PDF again from its source.`, go(strange));
  if (a.readable && !scans.length && !strange.length) say('good', 'The text can be read out');

  if (a.tagged) {
    const loose = at((p) => p.loose > 0);
    if (loose.length) say('bad', 'Text outside of the tags', `${plural(sum('loose'), 'letter')} on ${pagesText(loose)} are not part of the structure, so screen readers may skip them. The program that made the document should mark them.`, go(loose));
    else say('good', 'The document has tags');
    say('look', 'Reading order', 'Tags can be there and still be in the wrong order. Look through the order of each page.', { text: 'Look at it', run: readingOrder });
  } else say('bad', 'No tags', 'Tags tell screen readers what is a heading, a paragraph, a list or a table, and what comes after what.', { text: 'Tag document…', run: tagDocument });

  if (!a.title) say('bad', 'No title', 'The title tells people what the document is.', { text: 'Set title…', run: () => giveTitle(a) });
  else if (!a.shows_title) say('bad', 'The title is not shown', `Programs show the file name instead of “${a.title}”.`, { text: 'Show the title', run: () => doc.run('set_access', { show: true }, NOTHING) }, { text: 'Change title…', run: () => giveTitle(a) });
  else say('good', `The title is “${a.title}”`, '', { text: 'Change…', run: () => giveTitle(a) });
  if (!a.lang) say('bad', 'No language', 'Without it a screen reader may use the wrong voice.', { text: 'Set language…', run: () => giveLang(a) });
  else say('good', `The language is ${langName(a.lang)}`, '', { text: 'Change…', run: () => giveLang(a) });

  if (a.tagged) {
    const jump = a.headings.findIndex((l, i) => l > (a.headings[i - 1] ?? 0) + 1);
    if (!a.headings.length) { if (a.pages > 1) say('look', 'No headings', 'Headings help people find their way in longer documents. You can turn paragraphs into headings in the reading order.', { text: 'Look at it', run: readingOrder }); } else if (jump >= 0) say('bad', 'Headings skip a level', `Heading ${jump + 1} in the document is of level ${a.headings[jump]}, but the one before it is of level ${a.headings[jump - 1] ?? 0}. Change the kind of the heading in the reading order.`, { text: 'Look at it', run: readingOrder });
    else say('good', 'The headings follow each other');
    if (a.tables_without_head) say('bad', 'Tables without headings', `${a.tables_without_head} of ${plural(a.tables, 'table')} do not say which cells are headings.`, { text: 'Table headings…', run: checkTables });
    else if (a.tables) say('good', 'The tables have headings', '', { text: 'Look at them…', run: checkTables });
  }
  const dark = at((p) => p.pictures > 0);
  if (dark.length) say('bad', 'Pictures without a description', `${plural(sum('pictures'), 'picture')} on ${pagesText(dark)}. ${a.tagged ? 'Say what each one shows, or mark it as decoration.' : 'Tag the document first, then describe them.'}`, a.tagged ? { text: 'Describe…', run: describePictures } : go(dark));
  else say('good', 'No picture lacks a description');
  if (a.fields) {
    if (a.fields_without_tip) say('bad', 'Form fields without a tooltip', `${a.fields_without_tip} of ${plural(a.fields, 'field')}. Screen readers read it out to say what belongs in the field.`, { text: 'Tooltips…', run: allTips });
    else say('good', 'All form fields have a tooltip');
    if (a.tagged && a.fields_untagged) say('bad', 'Form fields outside of the tags', `${plural(a.fields_untagged, 'field')} are not part of the structure. They can be filled in, but are not read out at their place in the text.`);
  }
  if (a.tab_pages.length) say('bad', 'Tab order not set', `On ${pagesText(a.tab_pages)} the Tab key may jump around.`, { text: 'Fix', run: () => doc.run('mend_tabs', {}, NOTHING) }, a.fields ? { text: 'Look at it', run: startOrder } : null);
  const f = a.faults;
  if (a.tagged) {
    if (f.misplaced) say('bad', 'Tables or lists that are put together wrongly', `${plural(f.misplaced, 'part')} of tables or lists are not inside of one, such as a cell outside of a row. The program that made the document should mend this.`);
    else say('good', 'Tables and lists are put together well');
    if (f.uneven) say('bad', 'Tables with uneven rows', `In ${plural(f.uneven, 'table')} the rows do not have the same number of cells, so screen readers may name the wrong heading for a cell.`, { text: 'Look at them…', run: checkTables });
    if (f.alt_inside) say('bad', 'Descriptions that are never read', `${plural(f.alt_inside, 'description')} are inside of something that has a description itself. Only the outer one is read out.`);
    if (f.alt_empty) say('bad', 'Descriptions of nothing', `${plural(f.alt_empty, 'description')} belong to a part of the structure without any content on a page.`);
    if (f.notes) say('bad', 'Links or comments outside of the tags', `${plural(f.notes, 'link or comment', 'links or comments')} on the pages are not part of the structure, so they are not read out at their place in the text.`);
    else say('good', 'Links and comments are part of the structure');
  }
  if (f.media.length) say('look', 'Sound, video or 3D', `On ${pagesText(f.media)}. Does the sound have a written version, and does nothing flash or start by itself?`, go(f.media));
  if (a.scripts) say('look', 'Scripts', `The document has ${plural(a.scripts, 'script')} that may change it in other programs without a word to people who cannot see it.`, { text: 'Show them', run: showScripts });
  if (a.pages > 20 && !a.bookmarks) say('bad', 'No bookmarks', `With ${a.pages} pages, bookmarks help everybody to find their way.`);
  else if (a.bookmarks) say('good', 'There are bookmarks');

  const pale = pages.flatMap((p, i) => p.pale.map((x) => ({ ...x, page: i })));
  if (pale.length) out.push({ state: 'bad', title: 'Text that is hard to see', text: `${plural(pale.length, 'line')} with too little contrast to what is behind. The numbers say how much there is and how much is needed.`, fixes: [], pale });
  else say('good', 'No text with too little contrast was found');
  if (sum('unmeasured')) say('look', 'Text on pictures', `The contrast of ${plural(sum('unmeasured'), 'line')} on ${pagesText(at((p) => p.unmeasured > 0))} cannot be measured. Look whether it is easy to read.`, go(at((p) => p.unmeasured > 0)));
  say('look', 'For you to judge', 'No program can tell whether the descriptions of pictures fit, whether colour alone carries a meaning, or whether links say where they lead.');
  return out;
}
export const langName = (code) => { try { const n = new Intl.DisplayNames(['en'], { type: 'language' }).of(code); return n === code ? code : `${n} (${code})`; } catch { return code; } };
export async function giveTitle(a) {
  const title = await ask({ title: 'Title of the document', label: 'Title', value: a.title || S.doc.info.name.replace(/\.pdf$/i, ''), ok: 'Set', note: 'It is shown at the top of the window instead of the file name.' });
  await S.doc.run('set_access', { title, show: true }, NOTHING);
}
export async function giveLang(a) {
  // The way the title is shown stays as it is.
  await S.doc.run('set_access', { lang: await askLang(a.lang), show: a.shows_title }, NOTHING);
}

let seen = null;
const HEADS = { bad: 'To fix', look: 'To look at yourself', good: 'In order' };
function drawFindings() {
  const old = seen.rev !== S.doc.info.rev;
  const count = (s) => seen.list.filter((f) => f.state === s).length;
  const item = (f) => h('li', { class: `finding ${f.state}` }, h('b', {}, f.title), f.text && h('p', {}, f.text),
    f.pale && h('div', { class: 'goals' }, f.pale.slice(0, 40).map((x) => h('button', { type: 'button', onclick: () => S.doc.view.goTo(x.page, x.rect) }, h('b', {}, x.text.trim().slice(0, 60)), h('small', {}, `Page ${x.page + 1}, ${x.ratio.toFixed(1)} of ${x.need}`))), f.pale.length > 40 && h('p', {}, `and ${f.pale.length - 40} more`)),
    f.fixes.length > 0 && h('div', { class: 'row' }, f.fixes.map((x) => button({ text: x.text, onclick: safely(async () => { const { rev } = S.doc.info; await x.run(); if (asideIs('access') && S.tool !== 'reading' && S.doc.info.rev !== rev) await checkAccess(); }) }))));
  const body = h('div', { class: 'props report' },
    h('p', { class: count('bad') ? 'small' : 'fine' }, count('bad') ? `${plural(count('bad'), 'thing')} to fix, ${count('look')} to look at yourself.` : 'Nothing to fix was found.'),
    old && h('div', { class: 'stale' }, h('span', {}, 'The document has changed since this check.'), button({ text: 'Check again', onclick: safely(() => checkAccess()) })),
    ['bad', 'look', 'good'].map((s) => count(s) > 0 && h('section', {}, h('h3', {}, HEADS[s]), h('ul', { class: 'findings' }, seen.list.filter((f) => f.state === s).map(item)))),
    h('p', { class: 'small' }, 'This check covers the basics. It is not a certificate for PDF/UA or any law: for that, a person has to test the document with a screen reader and a full checker.'));
  openAside('access', 'Accessibility check', body, undefined, [button({ text: 'Save report…', onclick: safely(saveReport) }), button({ text: 'Set up step by step', onclick: safely(startSetup) })]);
}
/** Saves what the check found, for others or to keep. */
async function saveReport() {
  const { doc, list } = seen;
  if (seen.rev !== doc.info.rev) return toast('The document has changed since this check. Check again first.', 'error');
  const { format } = await askForm({ title: 'Save the report', ok: 'Continue…', fields: [{ id: 'format', label: 'Save as', type: 'select', value: 'pdf', options: [['pdf', 'PDF'], ['text', 'Text'], ['markdown', 'Markdown'], ['csv', 'Table for spreadsheets (CSV)']] }] });
  const path = await pickSave(format, doc.info.name.replace(/\.pdf$/i, '') + { pdf: ' accessibility.pdf', text: ' accessibility.txt', markdown: ' accessibility.md', csv: ' accessibility.csv' }[format]);
  if (!path) return;
  const n = (s) => list.filter((f) => f.state === s).length;
  const words = (f) => [f.text, ...(f.pale ?? []).slice(0, 200).map((x) => `Page ${x.page + 1}: “${x.text.trim()}”, ${x.ratio.toFixed(1)} of ${x.need}`)].filter(Boolean).join('\n');
  await call('save_access', { doc: doc.id, path, format, sum: `Checked on ${new Date().toLocaleDateString()} with Quillfold: ${n('bad')} to fix, ${n('look')} for a person to look at, ${n('good')} in order. This is not a certificate for PDF/UA or any law.`,
    groups: ['bad', 'look', 'good'].map((s) => [HEADS[s], list.filter((f) => f.state === s).map((f) => [f.title, words(f)])]) });
  toast(`Saved as ${fileName(path)}.`);
}
/** `more` holds findings of other checks. */
export async function checkAccess(more = []) {
  const { doc } = S;
  const { rev } = doc.info;
  const list = await findings();
  list?.push(...more);
  if (!list || doc !== S.doc) return;
  seen = { doc, rev, list };
  drawFindings();
}
on('changed', (doc) => { if (doc === S.doc && asideIs('access') && seen?.doc === doc && seen.rev !== doc.info.rev) drawFindings(); });

// ---- Tags

export async function tagDocument() {
  const { doc } = S;
  const a = await query('access');
  if (a.tagged) return toast('This document already has tags. You can look at them with the Reading order tool.');
  const { lang } = await askForm({
    title: 'Tag this document', ok: 'Tag',
    note: h('div', {}, h('p', {}, 'Headings are found by their size, tables by their ruled lines, lists by their signs. The pages look the same afterwards.'), h('p', {}, 'This works well for plain letters and reports. Pages with many columns, boxes or tables without lines need a look afterwards: open Reading order and check each page.')),
    fields: [{ id: 'lang', label: 'Language of the document', value: a.lang || navigator.language, note: 'A short code, for example en, de or bn-BD.' }],
    check: (v) => (/^[a-z]{2,3}(-[a-z0-9]{1,8})*$/i.test(v.lang.trim()) ? null : 'Give the language as a short code, for example en.'),
  });
  const plans = await everyPage('Reading the pages', 'tag_plan');
  if (!plans) return;
  const { tagged: t } = await doc.run('tag_document', { plans, lang: lang.trim() }, { pages: [...doc.pages.keys()] });
  const parts = [['heading', t.headings], ['paragraph', t.paragraphs], ['list', t.lists], ['table', t.tables], ['picture', t.pictures]].filter(([, n]) => n).map(([w, n]) => plural(n, w));
  const next = await dialog({
    title: 'The document has tags now', wide: true,
    body: [h('p', {}, `Found: ${parts.join(', ') || 'no text'}.`), t.repeated > 0 && h('p', {}, `${plural(t.repeated, 'line')} that repeat at the top or bottom of the pages are marked as page decoration. A repeated heading is read out once, the others are not.`), t.lumps > 0 && h('p', {}, `${plural(t.lumps, 'piece')} of text could only be tagged as a whole, because of the way they are drawn. Look at their order.`), h('p', {}, 'Nobody has looked at the result yet. Check the reading order, and describe the pictures.')].filter(Boolean),
    actions: [{ text: 'Close', value: '' }, ...(t.pictures ? [{ text: 'Describe Pictures', value: 'pictures' }] : []), { text: 'Look at the Order', value: 'order', primary: true }],
  });
  if (next === 'order') await readingOrder();
  else if (next === 'pictures') await describePictures();
}
/** Pictures and the reading order need tags. Offers to add them. */
async function needTags(what) {
  if ((await query('access')).tagged) return true;
  const ok = await dialog({ title: 'This document has no tags', body: `${what} are part of the tags. Tag the document first?`, actions: [{ text: 'Cancel', value: '' }, { text: 'Tag Document…', value: 'ok', primary: true }] });
  if (ok) await tagDocument();
  return false;
}

// ---- Descriptions of pictures

export async function describePictures() {
  if (!(await needTags('Descriptions of pictures'))) return;
  const { doc } = S;
  let list = (await everyPage('Looking for pictures', 'figures'))?.flat();
  if (!list) return;
  if (!list.length) return toast('No pictures were found.');
  let i = Math.max(0, list.findIndex((f) => !f.alt));
  let note = '';
  const { lang } = await query('access');
  while (i < list.length) {
    const f = list[i];
    const canvas = h('canvas', { class: 'figure', role: 'img', 'aria-label': `Picture ${i + 1}` });
    const scale = Math.min(3, 560 / f.rect.w, 300 / f.rect.h);
    paint(canvas, await picture(doc, f.page, scale, [f.rect.x, f.rect.y, f.rect.w, f.rect.h].map((v, k) => (k < 2 ? Math.floor(v * scale) : Math.max(1, Math.round(v * scale))))));
    const words = h('textarea', { rows: 3, value: f.alt, 'aria-label': 'Description', placeholder: 'For example: Bar chart, sales grow from 10 in May to 25 in June', autofocus: true });
    const missing = list.filter((x) => !x.alt).length;
    const what = await dialog({
      title: `Picture ${i + 1} of ${list.length}, page ${f.page + 1}`, wide: true,
      body: [h('div', { class: 'preview-box' }, canvas), h('label', { class: 'field' }, h('span', {}, 'What does the picture show?'), words), await describer(doc, f, lang, words), h('p', { class: 'small' }, note || (missing ? `${missing} without a description. If a picture only decorates the page, screen readers can skip it.` : 'All pictures have a description.'))],
      actions: [{ text: 'Only Decoration', value: 'skip', apart: true }, { text: 'Close', value: '' }, ...(i ? [{ text: 'Back', value: 'back' }] : []), { text: i + 1 < list.length ? 'Next' : 'Done', value: 'next', primary: true }],
    });
    note = '';
    const alt = words.value.trim();
    // Closing keeps what was typed, too.
    const edited = what !== 'skip' && alt !== f.alt;
    if (what === 'skip' || edited) {
      try {
        await doc.run(what === 'skip' ? 'decorate' : 'describe', { page: f.page, id: f.id, picture: f.picture, ...(edited && { alt }) }, NOTHING);
      } catch (e) { note = e.message; continue; }
      const fresh = await call('figures', { doc: doc.id, page: f.page });
      list = [...list.filter((x) => x.page < f.page), ...fresh, ...list.filter((x) => x.page > f.page)];
      if (what === 'skip') { if (!list.length) return toast('All pictures are marked as decoration.'); i = Math.min(i, list.length - 1); continue; }
    }
    if (!what) return;
    i += what === 'back' ? -1 : 1;
  }
}

// ---- Headings of tables

export async function checkTables() {
  if (!(await needTags('Tables'))) return;
  const { doc } = S;
  const list = (await everyPage('Looking for tables', 'tables'))?.flat();
  if (!list) return;
  if (!list.length) return toast('The tags of this document know of no tables.');
  let i = Math.max(0, list.findIndex((t) => !t.top && !t.side));
  while (i < list.length) {
    const t = list[i];
    const [top, side] = [t.top, t.side].map((v, k) => h('input', { type: 'checkbox', id: k ? 'f-side' : 'f-top', checked: v }));
    const table = h('table', {}, h('tbody', {}, t.rows.slice(0, 12).map((r) => h('tr', {}, r.map((c) => h(c.head ? 'th' : 'td', { colSpan: c.wide }, c.text))))));
    // Shows what the choice means before it is saved.
    const show = () => { for (const [y, r] of [...table.rows].entries()) for (const [x, c] of [...r.cells].entries()) c.classList.toggle('head', (top.checked && !y) || (side.checked && !x)); };
    show();
    doc.view.goTo(t.page, t.rect ?? undefined);
    const what = await dialog({
      title: `Table ${i + 1} of ${list.length}, page ${t.page + 1}`, wide: 'table-box',
      body: [h('p', { class: 'small' }, 'Screen readers say the heading of a column or row together with each cell.'), h('div', { class: 'headbox' }, table), t.rows.length > 12 && h('p', { class: 'small' }, `and ${t.rows.length - 12} more rows`),
        h('div', { onchange: show }, h('label', { class: 'field tick' }, top, h('span', {}, 'The first row holds headings')), h('label', { class: 'field tick' }, side, h('span', {}, 'The first column holds headings')))].filter(Boolean),
      actions: [{ text: 'Close', value: 'close' }, ...(i ? [{ text: 'Back', value: 'back' }] : []), { text: i + 1 < list.length ? 'Next' : 'Done', value: 'next', primary: true }],
    });
    if (!what) return;
    if (top.checked !== t.top || side.checked !== t.side) {
      await doc.run('set_table_heads', { id: t.id, top: top.checked, side: side.checked }, NOTHING);
      const fresh = await call('tables', { doc: doc.id, page: t.page });
      list.splice(list.findIndex((x) => x.page === t.page), list.filter((x) => x.page === t.page).length, ...fresh);
    }
    if (what === 'close') return;
    i += what === 'back' ? -1 : 1;
  }
}

// ---- The reading order

/** The parts of the page that is shown, and the ones clicked so far when a new order is given. */
const R = { page: 0, units: [], set: null, on: null };
const KINDS = { P: 'Paragraph', H1: 'Heading 1', H2: 'Heading 2', H3: 'Heading 3', H4: 'Heading 4', H5: 'Heading 5', H6: 'Heading 6', L: 'List', Table: 'Table', Figure: 'Picture', Form: 'Form field', Link: 'Link', Caption: 'Caption', TOC: 'Contents', Note: 'Note', Quote: 'Quote', BlockQuote: 'Quote', H: 'Heading', Formula: 'Formula', Code: 'Code' };
export async function readingOrder() {
  if (!(await needTags('The reading order and the kinds of text'))) return;
  if (S.tool === 'reading') return;
  await setTool('reading');
}
let loading = 0;
async function loadOrder(page = S.view.current ?? 0) {
  const { doc } = S;
  const run = ++loading;
  const units = await call('reading_order', { doc: doc.id, page });
  if (run !== loading || doc !== S.doc || S.tool !== 'reading') return;
  if (page !== R.page) R.set = null;
  Object.assign(R, { page, units, on: units.some((u) => u.id === R.on) ? R.on : null });
  drawOrder();
}
function drawOrder() {
  const body = h('div', { class: 'props' });
  const top = document.querySelector('.inspector .props')?.scrollTop ?? 0;
  body.append(h('p', { class: 'small' }, R.units.length ? 'Page ' + (R.page + 1) + ' is read out in this order.' : `Nothing on page ${R.page + 1} is read out.`),
    h('ol', { class: 'units' }, R.units.map((u, i) => h('li', { class: u.id === R.on ? 'on' : '', onclick: () => pick(u.id) },
      h('span', { class: 'number-badge' }, String(i + 1)),
      h('div', {}, h('small', {}, KINDS[u.kind] ?? u.kind), h('span', {}, u.text.trim().slice(0, 90) || (u.kind === 'Figure' ? 'No description' : u.kind === 'Form' ? 'No tooltip' : 'No text'))),
      h('span', { class: 'group' }, button({ icon: 'up', label: 'Earlier', disabled: !i, onclick: safely((e) => { e.stopPropagation(); return shift(i, -1); }) }), button({ icon: 'down', label: 'Later', disabled: i + 1 === R.units.length, onclick: safely((e) => { e.stopPropagation(); return shift(i, 1); }) }))))));
  openAside('reading', 'Reading order', body, () => { if (S.tool === 'reading') setTool('select'); }, orderButtons());
  body.scrollTop = top;
  refreshBar();
  redecorate();
}
function pick(id) {
  R.on = id;
  drawOrder();
  const u = R.units.find((x) => x.id === id);
  if (u?.rect) S.doc.view.goTo(R.page, u.rect);
  document.querySelector('.units .on')?.scrollIntoView({ block: 'nearest' });
}
const saveUnits = (ids) => S.doc.run('set_reading_order', { page: R.page, ids }, NOTHING);
function shift(i, by) {
  const ids = R.units.map((u) => u.id);
  R.on = ids[i];
  ids.splice(i + by, 0, ...ids.splice(i, 1));
  return saveUnits(ids);
}
addDecorator((pv) => {
  if (S.tool !== 'reading') return;
  if (pv.i !== R.page) return pv.over.replaceChildren();
  const rest = R.units.filter((u) => !R.set?.includes(u.id));
  pv.over.replaceChildren(...R.units.map((u, i) => {
    if (!u.rect) return null;
    const at = R.set?.indexOf(u.id) ?? -1;
    const n = !R.set ? i + 1 : at >= 0 ? at + 1 : R.set.length + rest.indexOf(u) + 1;
    const el = h('button', { type: 'button', class: `box readbox${u.id === R.on ? ' on' : ''}${at >= 0 ? ' set' : ''}`, 'aria-label': `${n}: ${KINDS[u.kind] ?? u.kind}`, title: KINDS[u.kind] ?? u.kind, onclick: () => {
      if (!R.set) return pick(u.id);
      if (at >= 0) R.set.splice(at, 1); else R.set.push(u.id);
      drawOrder();
    } }, h('span', { class: 'number-badge' }, String(n)));
    setRect(el, u.rect);
    return el;
  }).filter(Boolean));
});
const turn = (kind) => S.doc.run('set_reading_kind', { id: R.on, kind }, NOTHING);
function orderButtons() {
  if (R.set) {
    return [button({ text: 'Save order', class: 'primary', disabled: !R.set.length, onclick: safely(async () => { const ids = [...R.set, ...R.units.map((u) => u.id).filter((id) => !R.set.includes(id))]; R.set = null; await saveUnits(ids); drawOrder(); }) }), button({ text: 'Cancel', onclick: () => { R.set = null; drawOrder(); } })];
  }
  const u = R.units.find((x) => x.id === R.on);
  const text = u && (u.kind === 'P' || /^H[1-6]$/.test(u.kind));
  return [button({ text: 'Set a new order', disabled: R.units.length < 2, onclick: () => { R.set = []; R.on = null; drawOrder(); } }),
    button({ text: text ? `Kind: ${KINDS[u.kind]}` : 'Kind', class: 'more', disabled: !text, title: 'Paragraphs can be turned into headings, and back', onclick: (e) => popupMenu(e.currentTarget, ['P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6'].map((k) => ({ text: KINDS[k], disabled: k === u.kind, run: safely(() => turn(k)) }))) }),
    button({ text: 'Describe pictures…', onclick: safely(describePictures) })];
}
tools.reading = {
  label: 'Reading order', icon: 'accessOrder', title: 'Show and change the order in which a page is read out', quiet: true,
  bar: () => [hint(R.set ? 'Click the parts in the order in which they should be read. The others follow.' : 'Click a part to choose it. Paragraphs can be turned into headings, and back.')],
  enter() { Object.assign(R, { units: [], set: null, on: null }); loadOrder().catch(report); },
  leave() { loading++; closeAside('reading'); },
};
on('page', () => { if (S.tool === 'reading' && S.view.current !== R.page && S.doc) loadOrder().catch(report); });
on('active', () => { if (S.tool === 'reading' && S.doc) setTool('select'); });
on('changed', (doc) => { if (doc === S.doc && S.tool === 'reading') loadOrder(Math.min(R.page, doc.pages.length - 1)).catch(report); });
