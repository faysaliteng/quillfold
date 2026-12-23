// Text recognition, saving in other forms, making PDFs of other things, and a check of the file.
import { feature, runFeature } from '../features.js';
import { call, fileList, pickFiles, pickSave, WRITTEN } from '../host.js';
import { withPassword } from '../doc.js';
import { S, setTool } from '../tools.js';
import { CANCELLED, askForm, button, clamp, dialog, emit, fileName, h, icon, isMac, plural, prefs, progress, safely, svg, toast } from '../ui.js';
import { paint, picture } from '../view.js';
import { INCH, UNIT, complaint, pageFields, pagesOf, place, toPt, toUnit } from './pages.js';

const tell = (cmd, args) => call(cmd, { doc: S.doc.id, ...args });
const bare = (path) => fileName(path).replace(/\.[^.]+$/, '');
const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });
const cancel = { text: 'Cancel', value: '' };
/** A long job that leaves nothing behind when it is stopped or fails. */
async function job(title, work) {
  await call('work_drop');
  try { return await progress(title, work); } catch (e) { await call('work_drop'); throw e; }
}

// ---- Recognising text

const NO_READER = isMac ? 'This Mac cannot recognise text.' : 'No language for recognising text is installed. Add one in the settings of Windows, under Time & language.';
let known;
const languages = async () => {
  known ??= await call('ocr_languages');
  if (!known.length) throw new Error(NO_READER);
  return known;
};
const NAMES = new Intl.DisplayNames(undefined, { type: 'language' });
/** The name of a language. The country is only said where it makes a difference. */
const say = (tag) => {
  const [base] = tag.split('-');
  if (base === 'ars') return 'Arabic (Najdi)';
  const alone = known.filter((t) => t.split('-')[0] === base).length === 1;
  try { return NAMES.of(alone ? base : tag); } catch { return tag; }
};

/** Reads pages, one at a time. What was read stays, even if the rest is stopped. */
async function recognise(pages, { tags, straighten, skip }) {
  const sum = { pages: [], words: 0, doubtful: 0, left: 0, empty: 0, unread: [], stopped: false };
  await job('Recognise text', async (step, stopped) => {
    for (const [n, page] of pages.entries()) {
      if (stopped()) { sum.stopped = true; break; }
      step(n, pages.length, `Page ${page + 1}, ${n + 1} of ${pages.length}`);
      const kind = await tell('page_kind', { page });
      if (kind === 'blank' || (skip && kind !== 'scan')) { sum.left++; continue; }
      const slow = setTimeout(() => step(n, pages.length, 'The system is getting ready to read. The first time, this can take a minute.'), 6000);
      const r = await tell('ocr_read', { page, languages: tags }).finally(() => clearTimeout(slow));
      if (r.unread) sum.unread.push(page + 1);
      if (!r.words) { sum.empty++; continue; }
      sum.pages.push(page);
      sum.words += r.words;
      sum.doubtful += r.doubtful;
    }
    if (sum.pages.length) { step(1, 1, 'Writing the text…'); await S.doc.run('ocr_add', { straighten }, { pages: sum.pages }); }
  });
  const gaps = sum.unread.length ? ` Something on page ${sum.unread.join(', ')} looks like text, but nothing could be read there. Please compare.` : '';
  if (!sum.pages.length) {
    if (sum.stopped) return;
    toast(sum.empty ? `No text was found in the pictures on these pages.${gaps}` : 'These pages have text already, or are empty. Nothing was changed.');
    return;
  }
  const said = `${plural(sum.words, 'word')} on ${plural(sum.pages.length, 'page')} recognised.${sum.stopped ? ' The other pages were left out.' : ''}${gaps}`;
  if (!sum.doubtful) return void toast(said);
  const r = await dialog({ title: 'Text recognised', body: [said, `${plural(sum.doubtful, 'word was', 'words were')} hard to read. You can go through them now, or later with “Check words”.`], actions: [{ text: 'Later', value: '' }, { text: 'Check Words', value: 'ok', primary: true }] });
  if (r) await checkWords();
}
async function askRecognise() {
  const tags = await languages();
  const at = place();
  const list = tags.map((t) => [t, say(t)]).sort((a, b) => a[1].localeCompare(b[1]));
  const last = prefs.get('ocr', {});
  const had = (t) => (tags.includes(t) ? t : '');
  const v = await askForm({
    title: 'Recognise text',
    note: 'Puts text that can be selected and searched over pages that are only pictures. They look the same as before. Nothing leaves this computer.',
    fields: [
      ...pageFields(at),
      { id: 'main', label: 'Language', type: 'select', options: [['', isMac ? 'Find out by itself' : 'The language of Windows'], ...list], value: had(last.main) },
      ...(isMac ? [{ id: 'second', label: 'Second language', type: 'select', options: [['', 'None'], ...list], value: had(last.second), when: (x) => x.main }] : []),
      { id: 'skip', label: 'Only pages that need it', note: 'Leaves out pages that have text already.', type: 'check', value: last.skip ?? true },
      { id: 'straighten', label: 'Straighten pages', note: 'Turns pages that lie on their side, and levels pages that were scanned a little crooked.', type: 'check', value: last.straighten ?? true },
    ],
    ok: 'Recognise', check: complaint((x) => pagesOf(x, at)),
  });
  prefs.set('ocr', { main: v.main, second: v.second, skip: v.skip, straighten: v.straighten });
  await recognise(pagesOf(v, at), { tags: [...new Set([v.main, v.main && v.second])].filter(Boolean), straighten: v.straighten, skip: v.skip });
}
async function quick() {
  await languages();
  const { main, second } = prefs.get('ocr', {});
  await recognise(S.doc.pages.map((_, i) => i), { tags: [main, main && second].filter((t) => known.includes(t)), straighten: true, skip: true });
}

/** Goes through the words that were hard to read, each with its picture. */
async function checkWords() {
  const all = [];
  let read = 0;
  const { doc } = S;
  await progress('Check words', async (step, stopped) => {
    for (let page = 0; page < doc.pages.length && !stopped(); page++) {
      step(page, doc.pages.length, `Page ${page + 1} of ${doc.pages.length}`);
      const words = await tell('ocr_doubts', { page });
      if (words.length) all.push(...words.map((w) => ({ page, ...w, now: w.text })));
      else if (!read && (await tell('page_kind', { page })) === 'read') read++;
    }
  });
  if (!all.length) return void toast(read ? 'No word is marked as hard to read.' : 'This document has no recognised text. Use “Recognise text” first.');
  let at = 0;
  const canvas = h('canvas', { role: 'img' });
  const field = h('input', { type: 'text', 'aria-label': 'This word says', autocomplete: 'off', spellcheck: true });
  const count = h('p', { class: 'soft' });
  const [back, next, drop] = [button({ icon: 'back', text: 'Back', onclick: () => go(-1) }), button({ text: 'Next', onclick: () => go(1) }), button({ icon: 'trash', text: 'No word here', title: 'Take this word out of the text', onclick: () => { field.value = ''; go(1); } })];
  const show = async () => {
    const w = all[at];
    w.seen = true;
    field.value = w.now;
    count.textContent = `Word ${at + 1} of ${all.length}, on page ${w.page + 1}`;
    back.disabled = at === 0;
    next.disabled = at === all.length - 1;
    field.select();
    const { w: pw, h: ph } = doc.pages[w.page];
    // Some of the line around the word helps to understand it.
    const high = Math.max(w.rect.h, 6);
    const wide = clamp(w.rect.w * 2.2, high * 16, high * 30);
    const x = clamp(w.rect.x + w.rect.w / 2 - wide / 2, 0, Math.max(pw - wide, 0));
    const y = clamp(w.rect.y - high * 1.3, 0, Math.max(ph - high * 3.6, 0));
    const clip = { x, y, w: Math.min(wide, pw), h: Math.min(high * 3.6, ph) };
    const scale = (520 * devicePixelRatio) / clip.w;
    const img = await picture(doc, w.page, scale, [clip.x, clip.y, clip.w, clip.h].map((v) => Math.round(v * scale)));
    if (all[at] !== w) return;
    paint(canvas, img);
    canvas.setAttribute('aria-label', 'The word in the picture of the page');
    const c = canvas.getContext('2d');
    c.strokeStyle = '#d9632a';
    c.lineWidth = 2.5 * devicePixelRatio;
    c.strokeRect((w.rect.x - x) * scale - 4, (w.rect.y - y) * scale - 4, w.rect.w * scale + 8, w.rect.h * scale + 8);
  };
  const keep = () => { all[at].now = field.value.trim(); };
  const go = safely(async (by) => { keep(); at = clamp(at + by, 0, all.length - 1); await show(); });
  // Enter goes on to the next word, and at the end it is done.
  field.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter' || at === all.length - 1) return;
    e.preventDefault();
    e.stopPropagation();
    go(1);
  });
  const r = await dialog({
    title: 'Check words', wide: true,
    body: [count, h('div', { class: 'word-picture' }, canvas), h('label', { class: 'field' }, 'This word says', field), h('div', { class: 'row' }, back, next, drop)],
    actions: [cancel, { text: 'Done', value: 'ok', primary: true }], setup: () => safely(show)(),
  });
  if (!r) return;
  keep();
  const words = {};
  for (const w of all.filter((x) => x.seen)) (words[w.page] ??= {})[w.id] = w.now;
  const changed = all.filter((w) => w.seen && w.now !== w.text).length;
  await doc.run('ocr_fix', { words }, { pages: Object.keys(words).map(Number) });
  toast(`${plural(all.filter((w) => w.seen).length, 'word')} checked, ${changed || 'none'} changed.`);
}

feature({ id: 'ocr', group: 'Convert', title: 'Recognise text', text: 'Makes the text on scanned pages searchable.', icon: 'recognise', run: askRecognise });
feature({ id: 'ocr-quick', group: 'Convert', title: 'Quick recognise', text: 'Reads all scanned pages with one click.', icon: 'quickread', run: quick });
feature({ id: 'ocr-check', group: 'Convert', title: 'Check words', text: 'Shows words that were hard to read, to correct them.', icon: 'words', run: checkWords });

// ---- Saving in other forms

const TARGETS = {
  word: ['To Word', 'docx', 'toword', 'Writes real paragraphs, lists, tables and pictures.', 'Long documents can break into pages at other places than in the PDF.'],
  excel: ['To Excel', 'xlsx', 'toexcel', 'Puts every table on a sheet of its own.', 'Only tables are written, with numbers as numbers. Other text is left out.'],
  slides: ['To PowerPoint', 'pptx', 'toslides', 'Turns every page into a slide with text you can edit.', 'Each page becomes a slide. Drawings become part of the background.'],
  html: ['To web page', 'html', 'tohtml', 'Writes one file that every browser shows.', 'The text flows with the size of the window. Pictures are kept inside the file.'],
  markdown: ['To Markdown', 'md', 'tomarkdown', 'Writes headings, lists and tables as plain text.', 'Pictures go to a folder next to the file.'],
  rtf: ['To rich text', 'rtf', 'tortf', 'Writes a file that most text programs open.', 'Long documents can break into pages at other places than in the PDF.'],
  xml: ['To XML', 'xml', 'toxml', 'Writes headings, lists, tables, links and fields so that programs can read them.', 'Follows the tags of the file, with its bookmarks and properties. In a file without tags, headings, lists and tables are found by their look, so look the result over. Pictures are only named, not written.'],
  text: ['To plain text', 'txt', 'txt', 'Writes only the text, with words where they stand on the page.', 'Columns and tables keep their places with blanks, so use a font with letters of equal width.'],
};
async function saveAs(kind) {
  const [title, ending, , , note] = TARGETS[kind];
  const at = place();
  const { doc } = S;
  const v = await askForm({ title, note, fields: pageFields(at), ok: 'Convert', check: complaint((x) => pagesOf(x, at)) });
  const pages = pagesOf(v, at);
  // Pages without text would end up as pictures or as nothing.
  const scans = [];
  await progress(title, async (step, stopped) => {
    for (const [n, page] of pages.entries()) {
      if (stopped()) throw CANCELLED;
      step(n, pages.length, 'Looking at the pages…');
      if ((await tell('page_kind', { page })) === 'scan') scans.push(page);
    }
  });
  if (scans.length && (await call('ocr_languages')).length) {
    const r = await dialog({ title: `${plural(scans.length, 'page')} without text`, body: `${scans.length === 1 ? 'One page is' : 'These pages are'} only a picture. Recognise the text first, so that it can be written too?`, actions: [cancel, { text: 'Go On Without', value: 'no' }, { text: 'Recognise First', value: 'yes', primary: true }] });
    if (!r) return;
    if (r === 'yes') {
      const { main, second } = prefs.get('ocr', {});
      await languages();
      await recognise(scans, { tags: [main, main && second].filter((t) => known.includes(t)), straighten: true, skip: true });
    }
  }
  const path = await pickSave(kind, `${bare(doc.info.path ?? doc.info.name)}.${ending}`);
  if (!path) return;
  const done = await job(title, async (step, stopped) => {
    if (kind === 'xml') {
      await tell('xml_start', { pages });
      for (let at = 0, all = 1; at < all;) {
        if (stopped()) throw CANCELLED;
        [at, all] = await tell('xml_step');
        step(at, all, `${Math.round((100 * at) / all)}% done`);
      }
      return tell('xml_write', { path });
    }
    for (const [n, page] of pages.entries()) {
      if (stopped()) throw CANCELLED;
      step(n, pages.length, `Page ${n + 1} of ${pages.length}`);
      await tell('convert_page', { page, to: ending });
    }
    step(pages.length, pages.length, 'Writing the file…');
    return tell('convert_write', { path, to: ending });
  });
  toast(`Saved as ${fileName(path)}.${kind === 'excel' ? ` It has ${plural(done.tables, 'table')}.` : ''}${done.folder ? ` The pictures are in the folder ${done.folder}.` : ''}`);
}
for (const [kind, [title, , ic, text]] of Object.entries(TARGETS)) feature({ id: `to-${kind}`, group: 'Convert', title, text, icon: ic, run: () => saveAs(kind) });

// ---- PDFs of other things

const SIZES = { a4: ['A4', 595.28, 841.89], a3: ['A3', 841.89, 1190.55], a5: ['A5', 419.53, 595.28], letter: ['Letter', 612, 792], legal: ['Legal', 612, 1008], own: ['Another size…'] };
/** Fields for the size of the pages. `when` hides all of them. */
const sizeFields = (v = {}, when = () => true) => [
  { id: 'size', label: 'Page size', type: 'select', options: Object.entries(SIZES).map(([k, [t]]) => [k, t]), value: v.size ?? (INCH ? 'letter' : 'a4'), when },
  { id: 'turned', label: 'Direction', type: 'select', options: [['', 'Upright'], ['yes', 'Sideways']], value: v.turned ?? '', when: (x) => when(x) && x.size !== 'own' },
  { id: 'w', label: `Width (${UNIT})`, type: 'number', min: toUnit(36), max: toUnit(14400), step: 'any', value: v.w ?? toUnit(420), when: (x) => when(x) && x.size === 'own' },
  { id: 'h', label: `Height (${UNIT})`, type: 'number', min: toUnit(36), max: toUnit(14400), step: 'any', value: v.h ?? toUnit(595), when: (x) => when(x) && x.size === 'own' },
];
/** Text needs some room, empty pages and pictures do not. */
const sizeCheck = (v, text) => {
  if (v.size !== 'own') return null;
  if (!v.w || !v.h) return 'Type the width and the height of the page.';
  return text && Math.min(toPt(v.w), toPt(v.h)) < 143.9 ? `Pages with text have to be at least ${toUnit(144)} ${UNIT} wide and high.` : null;
};
function sizeOf(v) {
  if (v.size === 'own') return { w: clamp(toPt(v.w), 36, 14400), h: clamp(toPt(v.h), 36, 14400) };
  const [, w, hh] = SIZES[v.size];
  return v.turned ? { w: hh, h: w } : { w, h: hh };
}
const TEXT_SIZE = { id: 'points', label: 'Text size (points)', type: 'number', min: 6, max: 36, step: 'any' };

/** Makes one PDF of files of any kind. Asks for their order and the look of the pages. */
export async function filesToPdf(files, name = `${bare(files[0])}.pdf`, more = '') {
  const ending = (f) => f.split('.').pop().toLowerCase();
  const drawn = () => files.some((f) => WRITTEN.includes(ending(f)));
  const shaped = () => drawn() || files.some((f) => /^(png|jpe?g|jfif|gif|bmp|webp|tiff?|hei[cf])$/.test(ending(f)));
  const last = prefs.get('paper', {});
  let box;
  const v = await askForm({
    title: 'Files to PDF', ok: 'Make PDF',
    note: 'All files become one PDF, in this order. Word, Excel and PowerPoint files are read by LibreOffice if it is installed. Web pages are drawn simply, without their colours and columns.',
    fields: [
      ...sizeFields(last, shaped),
      { ...TEXT_SIZE, value: last.points ?? 11, when: drawn },
      { id: 'edge', label: `Margin around pictures (${UNIT})`, type: 'number', min: 0, max: toUnit(144), step: 'any', value: last.edge ?? 0, when: () => files.some((f) => !WRITTEN.includes(ending(f)) && shaped()) },
      { id: 'numbers', label: 'Page numbers', note: 'On pages with text, if there is more than one.', type: 'check', value: last.numbers ?? true, when: drawn },
    ],
    extra: h('div', { class: 'to-pdf' }, fileList(files, 'mixed', () => box.querySelector('.fields').dispatchEvent(new Event('change')))),
    change: (_, d) => { box = d; }, check: (x) => (shaped() ? sizeCheck(x, drawn()) : null) ?? (drawn() && !x.points ? 'Type the size of the text.' : null),
  });
  prefs.set('paper', { size: v.size, turned: v.turned, w: v.w, h: v.h, points: v.points, edge: v.edge, numbers: v.numbers });
  const paper = { ...sizeOf(v), size: v.points ?? 11, numbers: v.numbers, edge: toPt(v.edge) };
  let simple = false;
  const info = await job('Files to PDF', async (step, stopped) => {
    const on = () => { if (stopped()) throw CANCELLED; };
    for (const [n, path] of files.entries()) {
      on();
      step(n, files.length, `Reading ${fileName(path)}…`);
      try {
        const r = await call('file_start', { path });
        simple ||= r.simple;
        while (!(await call('file_wait'))) { await sleep(150); on(); }
        await withPassword('file_add', { path, paper });
      } catch (e) {
        throw e === CANCELLED || files.length === 1 ? e : new Error(`${fileName(path)}: ${e.message}`);
      }
    }
    step(files.length, files.length, 'Putting it together…');
    return call('file_done', { name });
  });
  emit('new-doc', info);
  toast(simple ? 'LibreOffice is not installed, so only the text and simple tables were taken over, without pictures and exact places.' : `The new PDF has ${plural(info.pages.length, 'page')}. It is not saved yet.${more && ` ${more}`}`);
}

async function blank() {
  const last = prefs.get('blank', {});
  const v = await askForm({ title: 'Blank document', fields: [...sizeFields(last), { id: 'pages', label: 'Pages', type: 'number', min: 1, max: 1000, step: 1, value: 1 }], ok: 'Create', check: (x) => sizeCheck(x) ?? (x.pages ? null : 'Type how many pages it should have.') });
  prefs.set('blank', { size: v.size, turned: v.turned, w: v.w, h: v.h });
  emit('new-doc', await call('new_doc', { ...sizeOf(v), pages: v.pages, pattern: 'empty', name: 'New document.pdf' }));
}

const rows = (from, to, step, line) => { let d = ''; for (let y = from; y <= to; y += step) d += line(y); return d; };
const TEMPLATES = {
  lined: ['Lined paper', rows(18, 74, 7, (y) => `M4 ${y}h52`) + 'M14 4v72'],
  grid: ['Squared paper', rows(8, 72, 6.4, (y) => `M6 ${y}h48`) + rows(6, 54, 6, (x) => `M${x} 8v64`)],
  dots: ['Dotted paper', rows(10, 70, 7.5, (y) => rows(9, 51, 7, (x) => `M${x} ${y}h.1`))],
  letter: ['Letter', 'M8 10h16M8 14h28M8 26h18M8 30h14M38 38h14M8 46h20M8 52h44M8 56h44M8 60h30M8 68h14'],
  invoice: ['Invoice', 'M8 10h16M8 18h22M8 26h44v8H8zM8 40h44v24H8zM8 46h44M8 52h44M8 58h44M38 40v24M8 70h26'],
};
async function template() {
  let kind = 'lined';
  const cards = Object.entries(TEMPLATES).map(([id, [title, d]]) => {
    const el = h('button', { type: 'button', role: 'radio', onclick: () => { kind = id; fill(); el.dispatchEvent(new Event('change', { bubbles: true })); } }, svg('svg', { viewBox: '0 0 60 80', 'aria-hidden': 'true' }, svg('path', { d })), h('span', {}, title));
    el.id = `template-${id}`;
    return el;
  });
  const fill = () => cards.forEach((c) => c.setAttribute('aria-checked', String(c.id === `template-${kind}`)));
  fill();
  const last = prefs.get('blank', {});
  const paper = () => !['letter', 'invoice'].includes(kind);
  let form;
  const v = await askForm({
    title: 'From template', ok: 'Create',
    note: 'Letters and invoices are in English. Change their text with “Edit text”.',
    fields: [...sizeFields(last), { id: 'pages', label: 'Pages', type: 'number', min: 1, max: 1000, step: 1, value: 1, when: paper }],
    extra: h('div', { class: 'templates', role: 'radiogroup', 'aria-label': 'Template', onchange: () => form.querySelector('.fields').dispatchEvent(new Event('change')) }, cards),
    change: (_, d) => { form = d; }, check: (x) => sizeCheck(x, !paper()) ?? (!paper() || x.pages ? null : 'Type how many pages it should have.'),
  });
  prefs.set('blank', { size: v.size, turned: v.turned, w: v.w, h: v.h });
  emit('new-doc', await call('new_doc', { ...sizeOf(v), pages: v.pages ?? 1, pattern: kind, name: `${TEMPLATES[kind][0]}.pdf` }));
}

// ---- The clipboard

const base64 = (blob) => new Promise((done, fail) => {
  const r = new FileReader();
  r.onload = () => done(r.result.slice(r.result.indexOf(',') + 1));
  r.onerror = () => fail(new Error('The picture could not be read.'));
  r.readAsDataURL(blob);
});
/** What a paste brings: {picture} or {text, html}, or null. */
async function taken(data) {
  const file = [...data.files].find((f) => /^image\/(png|jpeg|gif|bmp|webp|tiff)$/.test(f.type));
  if (file) {
    const url = await base64(file);
    const i = h('img', { alt: 'The copied picture', src: `data:${file.type};base64,${url}` });
    await i.decode().catch(() => { throw new Error('The copied picture could not be read.'); });
    return { picture: url, el: i, size: [i.naturalWidth, i.naturalHeight] };
  }
  const text = data.getData('text/plain').replace(/\r\n?/g, '\n');
  return text.trim() ? { text, html: data.getData('text/html') } : null;
}
async function clipboard(got = null) {
  const drop = h('div', { class: 'paste-box', tabIndex: 0, role: 'textbox', 'aria-label': 'Paste here' });
  const rich = h('input', { type: 'checkbox', checked: true });
  const keep = h('label', { class: 'field tick' }, rich, h('span', {}, 'Keep headings, lists and tables in a new document'));
  let box;
  const fill = () => {
    drop.replaceChildren(got?.el ?? (got ? h('pre', {}, got.text.length > 2000 ? `${got.text.slice(0, 2000)}…` : got.text) : h('p', {}, icon('clipboard'), `Press ${isMac ? '⌘V' : 'Ctrl+V'} to paste a picture or text.`)));
    keep.hidden = !got?.html;
    box.querySelectorAll('footer button[value]:not([value=""])').forEach((b) => { b.disabled = !got; });
  };
  const paste = safely(async (e) => {
    e.preventDefault();
    e.stopPropagation();
    const more = await taken(e.clipboardData);
    if (!more) throw new Error('There is no picture or text on the clipboard.');
    got = more;
    fill();
  });
  const r = await dialog({
    title: 'From clipboard', wide: true, body: [drop, keep],
    actions: [cancel, ...(S.doc ? [{ text: 'Put on This Page', value: 'page' }] : []), { text: 'New Document', value: 'doc', primary: true }],
    setup: (d) => { box = d; d.addEventListener('paste', paste); drop.setAttribute('autofocus', ''); fill(); },
  });
  if (!r) return;
  const paper = { ...sizeOf({ size: INCH ? 'letter' : 'a4' }) };
  if (r === 'doc') {
    const html = !!got.html && rich.checked;
    return emit('new-doc', await (got.picture ? call('new_from_picture', { data: got.picture, paper }) : call('new_from_text', { text: html ? got.html : got.text, html, paper })));
  }
  await setTool('edit');
  const { pv, x, y } = S.view.middle();
  const { w: pw, h: ph } = pv.page;
  if (got.picture) {
    const k = Math.min(0.75, (pw * 0.6) / got.size[0], (ph * 0.6) / got.size[1]);
    const [w, hh] = got.size.map((n) => n * k);
    await S.doc.run('add_image', { page: pv.i, data: got.picture, at: { x: clamp(x - w / 2, 0, pw - w), y: clamp(y - hh / 2, 0, ph - hh), w, h: hh } }, { pages: [pv.i] });
  } else {
    const width = pw * 0.7;
    await S.doc.run('paste_text', { page: pv.i, x: (pw - width) / 2, y: clamp(y - 20, 0, ph - 20), width, text: got.text.trimEnd().replace(/\t/g, '    '), style: { family: 'Helvetica', size: 12, color: [0, 0, 0] } }, { pages: [pv.i] });
  }
  toast(got.picture ? 'Drag the picture to its place.' : 'The text was added in the middle of the page. Drag it to its place.');
}
// A paste that nothing else takes asks what to do with it.
document.addEventListener('paste', safely(async (e) => {
  if (e.defaultPrevented || document.querySelector('dialog[open]') || e.target.closest?.('input, textarea, [contenteditable]')) return;
  const got = await taken(e.clipboardData);
  if (got) await clipboard(got);
}));

feature({ id: 'from-files', group: 'Convert', always: true, title: 'Files to PDF', text: 'Makes one PDF of text, pictures, tables and office files.', icon: 'fromfiles', run: async () => { const files = await pickFiles('mixed', true); if (files.length) await filesToPdf(files); } });
feature({ id: 'from-clipboard', group: 'Convert', always: true, title: 'From clipboard', text: 'Turns a copied picture or text into a document, or puts it on a page.', icon: 'clipboard', run: () => clipboard() });
feature({ id: 'new-blank', group: 'Convert', always: true, title: 'Blank document', text: 'Starts a new document with empty pages.', icon: 'blank', run: blank });
feature({ id: 'new-template', group: 'Convert', always: true, title: 'From template', text: 'Lined, squared or dotted paper, a letter or an invoice.', icon: 'template', run: template });

// ---- Checking a file

const LOW = 150;
async function checkFile() {
  const { doc } = S;
  const found = await tell('check_file');
  const [coarse, scans, empty] = [[], [], []];
  let done = 0;
  await progress('Check file', async (step, stopped) => {
    for (; done < doc.pages.length && !stopped(); done++) {
      step(done, doc.pages.length, `Page ${done + 1} of ${doc.pages.length}`);
      const f = await tell('check_page', { page: done });
      if (f.dots && f.dots < LOW) coarse.push(done);
      if (f.scan) scans.push(done);
      if (f.blank) empty.push(done);
    }
  });
  const add = (grade, text, pages) => found.push({ grade, text, pages });
  if (coarse.length) add('problem', `Pictures have fewer than ${LOW} dots per inch. They look coarse in print.`, coarse);
  else if (done) add('good', `All larger pictures have at least ${LOW} dots per inch.`, []);
  if (scans.length) add('problem', 'Pages are only pictures. Their text cannot be searched, copied or read aloud.', scans);
  if (empty.length) add('note', 'Pages are empty.', empty);
  if (done < doc.pages.length) add('note', `Only the first ${plural(done, 'page')} were looked at closely, because you stopped the check.`, []);
  const ORDER = ['problem', 'note', 'good'];
  found.sort((a, b) => ORDER.indexOf(a.grade) - ORDER.indexOf(b.grade));
  let box;
  let then = null;
  const link = (p) => button({ text: String(p + 1), label: `Go to page ${p + 1}`, class: 'to-page', onclick: () => { box.close(); S.view.goTo(p); } });
  const bad = found.filter((f) => f.grade === 'problem').length;
  await dialog({
    title: 'Check file', wide: true,
    body: [
      bad ? `${plural(bad, 'thing')} may cause trouble when this file is printed or sent.` : 'Nothing here is likely to cause trouble.',
      h('ul', { class: 'faults' }, found.map((f) => h('li', { class: f.grade }, icon({ problem: 'warn', note: 'info', good: 'check' }[f.grade]), h('div', {},
        h('span', { class: 'sr' }, { problem: 'Problem: ', note: 'Note: ', good: 'Good: ' }[f.grade]), f.text,
        f.pages.length > 0 && h('div', { class: 'on-pages' }, f.pages.length > 1 ? 'Pages' : 'Page', f.pages.slice(0, 24).map(link), f.pages.length > 24 && `and ${f.pages.length - 24} more`)),
      f.pages === scans && button({ text: 'Recognise Text', onclick: () => { then = 'ocr'; box.close(); } })))),
      h('p', { class: 'soft' }, 'This looks at common problems. It does not prove that a file follows a standard such as PDF/A.'),
    ],
    actions: [{ text: 'Close', value: '', primary: true }], setup: (d) => { box = d; },
  });
  if (then) await runFeature(then);
}
feature({ id: 'check-file', group: 'Check', title: 'Check file', text: 'Looks for things that cause trouble in print or when sending.', icon: 'checkfile', run: checkFile });
