// Tools for whole pages and whole files: marks on every page, cropping, sizes, order, splitting, saving as pictures,
// smaller files, properties, hidden information, and all of that for many files at once.
import { makeBox } from '../box.js';
import { PDFA, archiveJob, askLevel as askArchive, levelField } from './archive.js';
import { feature } from '../features.js';
import { call, pickFiles, pickFolder } from '../host.js';
import { pagesToUse } from '../pages.js';
import { selection } from '../text.js';
import { S, addDecorator, hint, numberBox, redecorate, refreshBar, setTool, tools } from '../tools.js';
import { datePattern } from './forms-kit.js';
import { CANCELLED, ask, askForm, button, clamp, dialog, fileName, h, icon, plural, prefs, progress, safely, size, toast } from '../ui.js';

const tell = (cmd, args) => call(cmd, { doc: S.doc.id, ...args });
const all = (n) => Array.from({ length: n }, (_, i) => i);
const bare = (name) => fileName(name).replace(/\.pdf$/i, '');
const rgb = (s) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));
const hex = (c) => '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');
const cancel = { text: 'Cancel', value: '' };

// Lengths are typed in the unit of the country, and kept in points. Many people elsewhere use American English,
// so the time zone has a say too.
export const INCH = /-(US|CA)\b/i.test(navigator.language) && /^(America|US|Canada)\/|Honolulu/.test(Intl.DateTimeFormat().resolvedOptions().timeZone ?? '');
export const UNIT = INCH ? 'inches' : 'mm';
const PER = INCH ? 72 : 72 / 25.4;
export const toUnit = (pt) => +(pt / PER).toFixed(INCH ? 2 : 1);
export const toPt = (v) => (v ?? 0) * PER;
const STEP = INCH ? 0.05 : 1;


// ---- Choosing pages

/** Reads pages as people write them, such as `1-3, 5, 8-`. Returns indexes in order. */
export function readPages(text, n, strict = true) {
  const out = new Set();
  const parts = text.replace(/\s*[-–—]\s*/g, '-').split(/[,;\s]+/).filter(Boolean);
  if (!parts.length) throw new Error('Type the pages, for example 1-3, 5, 8-');
  for (const p of parts) {
    const m = /^(\d*)-(\d*)$/.exec(p) ?? (/^\d+$/.test(p) ? [p, p, p] : null);
    if (!m || (!m[1] && !m[2])) throw new Error(`“${p}” is not a page. Type for example 1-3, 5, 8-`);
    let [a, b] = [m[1] ? +m[1] : 1, m[2] ? +m[2] : n];
    if (m[1] && m[2] && a > b) [a, b] = [b, a];
    if (strict && (a < 1 || a > n || b > n)) throw new Error(`This document has ${plural(n, 'page')}, so “${p}” does not fit.`);
    for (let i = Math.max(a, 1); i <= Math.min(b, n); i++) out.add(i - 1);
  }
  return [...out].sort((a, b) => a - b);
}
/** The other way round: 1-3, 5. */
export function writePages(list) {
  const runs = [];
  for (const i of list) if (runs.length && runs.at(-1)[1] === i - 1) runs.at(-1)[1] = i; else runs.push([i, i]);
  return runs.map(([a, b]) => (a === b ? `${a + 1}` : `${a + 1}-${b + 1}`)).join(', ');
}
/** What the form for a choice of pages needs to know about the document. `many` is for several files. */
export const place = () => ({ n: S.doc.pages.length, now: S.view.current ?? 0, chosen: S.tool === 'pages' ? pagesToUse() : [] });
export function pageFields(at, first) {
  const which = [['all', at?.n > 1 ? `All ${plural(at.n, 'page')}` : 'All pages']];
  if (at?.chosen.length) which.push(['chosen', `The chosen ${plural(at.chosen.length, 'page')}`]);
  if (at) which.push(['now', `This page (${at.now + 1})`]);
  else which.push(['first', 'The first page'], ['rest', 'All but the first page']);
  which.push(['some', 'Some pages…']);
  return [
    { id: 'which', label: 'Pages', type: 'select', options: which, value: first?.which ?? (at?.chosen.length ? 'chosen' : 'all') },
    { id: 'parity', label: 'Of these', type: 'select', options: [['', 'Every page'], ['odd', 'Only odd pages'], ['even', 'Only even pages']], value: first?.parity ?? '', when: (v) => !['now', 'first'].includes(v.which) },
    { id: 'some', label: 'Which pages', placeholder: '1-3, 5, 8-', value: first?.some ?? '', when: (v) => v.which === 'some' },
  ];
}
export function pagesOf(v, { n, now, chosen, loose }) {
  let out = { all: () => all(n), chosen: () => chosen, now: () => [now], first: () => [0], rest: () => all(n).slice(1), some: () => readPages(v.some, n, !loose) }[v.which]();
  if (v.parity && !['now', 'first'].includes(v.which)) out = out.filter((i) => i % 2 === (v.parity === 'odd' ? 0 : 1));
  if (!out.length && !loose) throw new Error('No page fits this choice.');
  return out;
}
const sayPages = (v) => ({ all: 'all pages', now: 'one page', first: 'first page', rest: 'all but the first page', some: `pages ${v.some}` })[v.which] + (v.parity && v.which !== 'first' ? `, only ${v.parity}` : '');
/** Turns something that throws into a complaint for a form. */
export const complaint = (fn) => (v) => { try { fn(v); } catch (e) { return e.message; } };

// ---- Marks on pages: watermark, header and footer, Bates numbers, background

const PLACES = [['tl', 'Top left'], ['tc', 'Top centre'], ['tr', 'Top right'], ['ml', 'Middle left'], ['mc', 'Middle'], ['mr', 'Middle right'], ['bl', 'Bottom left'], ['bc', 'Bottom centre'], ['br', 'Bottom right']];
let families;
const fontField = async (value) => {
  families ??= await call('fonts');
  return { id: 'family', label: 'Font', type: 'select', options: [...new Set([value || 'Helvetica', 'Helvetica', ...families])].map((f) => [f, f]), value: value || 'Helvetica' };
};
const dates = () => {
  const d = new Date();
  const say = (o) => d.toLocaleDateString(undefined, o);
  const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  return { short: say({ dateStyle: 'short' }), medium: say({ dateStyle: 'medium' }), long: say({ dateStyle: 'long' }), iso };
};
const LAYOUTS = {
  '': ['My own', null],
  page: ['Page number at the bottom', { bc: '{page}' }],
  of: ['“Page 1 of 9” at the bottom', { bc: 'Page {page} of {pages}' }],
  file: ['File name and page number', { tl: '{file}', br: '{page}' }],
  date: ['Date and page number', { bl: '{date}', br: 'Page {page} of {pages}' }],
};
const CELLS = ['tl', 'tc', 'tr', 'bl', 'bc', 'br'];
const edges = (v, side, edge) => [
  { id: 'side', label: `From the sides (${UNIT})`, type: 'number', min: 0, max: toUnit(400), step: 'any', value: v?.side ?? toUnit(side) },
  { id: 'edge', label: `From the edge (${UNIT})`, type: 'number', min: 0, max: toUnit(400), step: 'any', value: v?.edge ?? toUnit(edge) },
];
const letter = (v, points) => [
  { id: 'size', label: 'Size (points)', type: 'number', min: 4, max: 144, step: 'any', value: v?.size ?? points },
  { id: 'color', label: 'Colour', type: 'color', value: v?.color ?? '#000000' },
];

/**
 * Each kind: title, button, fields(v), sure(v), stamp(v, {file}) for the engine, back(settings) for a mark that is
 * there already, and say(v) for the list of steps. `v` holds the values of the form.
 */
const MARKS = {
  watermark: {
    title: 'Watermark', ok: 'Add Watermark', picture: (v) => v.what === 'picture',
    fields: async (v) => [
      { id: 'what', label: 'Watermark', type: 'select', options: [['text', 'Text'], ['picture', 'Picture']], value: v?.what },
      { id: 'place', label: 'Place', type: 'select', options: PLACES, value: v?.place ?? 'mc' },
      { id: 'text', label: 'Text', type: 'area', rows: 2, value: v?.text ?? 'DRAFT', when: (x) => x.what === 'text' },
      { ...(await fontField(v?.family)), when: (x) => x.what === 'text' },
      { id: 'size', label: 'Size (points)', type: 'number', min: 4, max: 1000, step: 'any', placeholder: 'As large as fits', value: v?.size, when: (x) => x.what === 'text' },
      { id: 'bold', label: 'Bold', type: 'check', value: v?.bold ?? true, when: (x) => x.what === 'text' },
      { id: 'italic', label: 'Italic', type: 'check', value: v?.italic, when: (x) => x.what === 'text' },
      { id: 'color', label: 'Colour', type: 'color', value: v?.color ?? '#b3261e', when: (x) => x.what === 'text' },
      { id: 'wide', label: 'Width (% of the page)', type: 'number', min: 1, max: 200, step: 'any', placeholder: 'As large as fits', value: v?.wide, when: (x) => x.what === 'picture' },
      { id: 'opacity', label: 'Strength', type: 'range', min: 5, max: 100, step: 5, value: v?.opacity ?? 25 },
      { id: 'angle', label: 'Angle (degrees)', type: 'number', min: -180, max: 180, step: 'any', value: v?.angle ?? 45 },
      { id: 'below', label: 'Layer', type: 'select', options: [['', 'In front of the page'], ['yes', 'Behind the page']], value: v?.below ?? '' },
    ],
    sure: (v) => { if (v.what === 'text' && !v.text.trim()) throw new Error('Type the text of the watermark.'); if (v.what === 'picture' && !v.picture) throw new Error('Choose a picture first.'); },
    stamp: (v) => ({ text: v.what === 'text' ? v.text : '', family: v.family, bold: v.bold, italic: v.italic, size: v.what === 'text' ? v.size : v.wide, color: rgb(v.color), opacity: v.opacity / 100, angle: v.angle ?? 0, place: v.place, below: !!v.below }),
    back: (s) => ({ what: s.text ? 'text' : 'picture', text: s.text || 'DRAFT', family: s.family, bold: s.bold, italic: s.italic, size: s.text ? s.size : null, wide: s.text ? null : s.size, color: hex(s.color), opacity: Math.round(s.opacity * 100), angle: s.angle, place: s.place, below: s.below ? 'yes' : '' }),
    say: (v) => (v.what === 'text' ? `“${v.text.trim().split('\n')[0]}”` : fileName(v.picture)),
  },
  header: {
    title: 'Header and footer', ok: 'Add', class: 'thirds',
    fields: async (v) => [
      { id: 'layout', label: 'Start with', type: 'select', options: Object.entries(LAYOUTS).map(([k, [t]]) => [k, t]), value: v ? '' : 'of' },
      { id: 'date', label: 'Date', type: 'select', options: Object.entries(dates()), value: v?.date ?? 'medium' },
      { id: 'first', label: 'First number', type: 'number', min: 0, max: 1e6, step: 1, value: v?.first ?? 1 },
      ...CELLS.map((id, i) => ({ id, label: ['Top left', 'Top centre', 'Top right', 'Bottom left', 'Bottom centre', 'Bottom right'][i], value: v ? v[id] : LAYOUTS.of[1][id] ?? '' })),
      await fontField(v?.family), ...letter(v, 10), ...edges(v, 36, 28),
    ],
    sure: (v) => { if (CELLS.every((c) => !v[c].trim())) throw new Error('Type a text in at least one of the six places.'); },
    stamp: (v, { file }) => ({ top: [v.tl, v.tc, v.tr], bottom: [v.bl, v.bc, v.br], date: dates()[v.date], file, family: v.family, size: v.size ?? 10, color: rgb(v.color), side: toPt(v.side), edge: toPt(v.edge), first: v.first ?? 1 }),
    back: (s) => ({ ...Object.fromEntries(CELLS.map((c, i) => [c, [...s.top, ...s.bottom][i]])), family: s.family, size: s.size, color: hex(s.color), side: toUnit(s.side), edge: toUnit(s.edge), first: s.first }),
    say: (v) => CELLS.map((c) => v[c].trim()).filter(Boolean).join(' · '),
  },
  bates: {
    title: 'Bates numbers', ok: 'Add Numbers', note: 'A number on every page that goes on from page to page, as used for legal papers.',
    fields: async (v) => [
      { id: 'prefix', label: 'Before the number', value: v?.prefix ?? '' }, { id: 'suffix', label: 'After the number', value: v?.suffix ?? '' },
      { id: 'start', label: 'First number', type: 'number', min: 0, max: 1e12, step: 1, value: v?.start ?? 1 },
      { id: 'digits', label: 'Digits', type: 'number', min: 1, max: 15, step: 1, value: v?.digits ?? 6 },
      { id: 'place', label: 'Place', type: 'select', options: PLACES.filter(([p]) => p[0] !== 'm'), value: v?.place ?? 'br' },
      await fontField(v?.family), ...letter(v, 10), ...edges(v, 36, 28),
    ],
    sure: (v) => { if (v.start == null) throw new Error('Type the first number.'); },
    stamp: (v) => ({ prefix: v.prefix, digits: v.digits ?? 6, start: v.start, suffix: v.suffix, place: v.place, family: v.family, size: v.size ?? 10, color: rgb(v.color), side: toPt(v.side), edge: toPt(v.edge) }),
    back: (s) => ({ ...s, color: hex(s.color), side: toUnit(s.side), edge: toUnit(s.edge) }),
    say: (v) => `from ${bates(v, v.start)}`,
  },
  background: {
    title: 'Page background', ok: 'Set Background', picture: (v) => v.what === 'picture',
    note: 'The background lies behind everything. A scanned page is one large picture and hides it.',
    fields: async (v) => [
      { id: 'what', label: 'Background', type: 'select', options: [['colour', 'Colour'], ['picture', 'Picture']], value: v?.what },
      { id: 'color', label: 'Colour', type: 'color', value: v?.color ?? '#fff8e1' },
      { id: 'fit', label: 'The picture', type: 'select', options: [['cover', 'Fills the page'], ['whole', 'Is shown as a whole'], ['stretch', 'Is stretched to the page']], value: v?.fit ?? 'cover', when: (x) => x.what === 'picture' },
      { id: 'opacity', label: 'Strength of the picture', type: 'range', min: 5, max: 100, step: 5, value: v?.opacity ?? 100, when: (x) => x.what === 'picture' },
    ],
    sure: (v) => { if (v.what === 'picture' && !v.picture) throw new Error('Choose a picture first.'); },
    stamp: (v) => ({ color: rgb(v.color), fit: v.fit, opacity: v.opacity / 100 }),
    back: (s) => ({ what: 'colour', color: hex(s.color), fit: s.fit || 'cover', opacity: Math.round((s.opacity ?? 1) * 100) }),
    say: (v) => (v.what === 'picture' ? fileName(v.picture) : v.color),
  },
};
const bates = (v, n) => `${v.prefix}${String(n).padStart(v.digits ?? 6, '0')}${v.suffix}`;
const stampArgs = (kind, v, about) => ({ stamp: { kind, ...MARKS[kind].stamp(v, about) }, picture: MARKS[kind].picture?.(v) ? v.picture : null });

/** Shows pages with a mark while its settings are changed. `make(v)` returns {pages, args}, or throws what is wrong. */
function previewer(make, start) {
  const img = h('img', { alt: 'Preview of the page' });
  const say = h('p', { class: 'preview-say', role: 'status' });
  const name = h('span');
  let [page, last, timer, busy, again] = [start, null, 0, false, false];
  const step = (by) => { try { const { pages } = make(last); page = pages.at((Math.max(0, pages.indexOf(page)) + by) % pages.length); draw(); } catch { /* Said below the picture already. */ } };
  const arrows = [button({ icon: 'back', label: 'Page before', onclick: () => step(-1) }), button({ icon: 'forward', label: 'Page after', onclick: () => step(1) })];
  async function draw() {
    if (busy) { again = true; return; }
    busy = true;
    try {
      const { pages, args } = make(last);
      if (!pages.includes(page)) [page] = pages;
      name.textContent = `Page ${page + 1}`;
      arrows.forEach((a) => { a.disabled = pages.length < 2; });
      const src = await tell('preview_stamp', { page, width: Math.round(300 * (window.devicePixelRatio || 1)), place: [pages.indexOf(page), pages.length], ...args });
      img.src = src;
      say.textContent = '';
    } catch (e) { say.textContent = e.message; } finally {
      busy = false;
      if (again) { again = false; draw(); }
    }
  }
  return {
    el: h('div', { class: 'preview' }, h('div', { class: 'preview-paper' }, img), h('div', { class: 'row' }, arrows[0], name, arrows[1]), say),
    update(v) { last = v; clearTimeout(timer); timer = setTimeout(draw, 180); },
  };
}

/** Asks for the settings of a mark. With `at`, for the open document with a preview; without, for a step in a batch. */
async function askMark(kind, first, at) {
  const m = MARKS[kind];
  let picture = first?.picture ?? null;
  const full = (v) => ({ ...v, picture });
  const test = (v) => { m.sure(full(v)); return pagesOf(v, at ?? { n: 1e6, loose: true }); };
  const extra = [];
  let picked;
  if (m.picture) {
    const name = h('span', { class: 'hint' });
    const show = () => { name.textContent = picture ? fileName(picture) : 'No picture chosen yet'; };
    picked = h('div', { class: 'row picked' }, button({ icon: 'picture', text: 'Choose picture…', class: 'plain', onclick: safely(async (e) => {
      const [path] = await pickFiles('picture');
      if (!path) return;
      picture = path;
      show();
      e.target.closest('form').querySelector('.fields').dispatchEvent(new Event('change'));
    }) }), name);
    show();
    extra.push(picked);
  }
  let layout;
  if (kind === 'header') {
    let into = 'bc';
    const add = (text, what) => button({ text, class: 'plain', onclick: (e) => {
      const el = e.target.closest('form').querySelector(`#f-${into}`);
      el.setRangeText(what, el.selectionStart, el.selectionEnd, 'end');
      el.focus();
      el.dispatchEvent(new Event('input', { bubbles: true }));
    } });
    extra.push(h('div', { class: 'row insert' }, h('span', { class: 'small' }, 'Insert at the cursor:'), add('Page number', '{page}'), add('Last number', '{pages}'), add('Date', '{date}'), add('File name', '{file}')));
    layout = (box) => box.addEventListener('focusin', (e) => { const id = e.target.id?.slice(2); if (CELLS.includes(id)) into = id; });
  }
  const view = at && previewer((v) => ({ pages: test(v), args: { ...stampArgs(kind, full(v), { file: bare(S.doc.info.name) }), replace: v.replace !== 'add' } }), at.now);
  if (view) extra.unshift(view.el);
  const fields = [...(await m.fields(first)), ...pageFields(at, first)];
  if (at?.there) fields.push({ id: 'replace', label: `There is one already on ${plural(at.there, 'page')}`, type: 'select', options: [['', 'Replace it'], ['add', 'Keep it and add this one']], value: '' });
  let was = first ? '' : 'of';
  const v = await askForm({
    title: m.title, note: m.note, fields, extra, ok: at ? m.ok : 'OK', wide: `${view ? 'previewed' : 'wide'} ${m.class ?? ''}`, check: complaint(test),
    change(v, box) {
      if (picked) picked.hidden = !m.picture(v);
      layout?.(box);
      layout = null;
      if (kind === 'header' && v.layout !== was) {
        was = v.layout;
        const cells = LAYOUTS[was][1];
        if (cells) for (const c of CELLS) box.querySelector(`#f-${c}`).value = v[c] = cells[c] ?? '';
      }
      view?.update(v);
    },
  });
  return full(v);
}
/** What of a kind is on the pages already, and which pages have it. */
const markThere = async (kind) => (await tell('stamps')).find((s) => s.kind === kind);

async function addMark(kind) {
  const there = await markThere(kind);
  const last = prefs.get(`mark-${kind}`, null);
  const at = { ...place(), there: there?.pages.length };
  // What is on the pages is the best start. A number goes on where the last document ended.
  const v = await askMark(kind, there?.settings ? MARKS[kind].back(there.settings) : last && { ...last, which: undefined, parity: '', some: '' }, at);
  const pages = pagesOf(v, at);
  const replace = v.replace !== 'add';
  const info = await S.doc.run('stamp', { pages, replace, ...stampArgs(kind, v, { file: bare(S.doc.info.name) }) }, { pages: [...new Set([...pages, ...(replace && there ? there.pages : [])])] });
  prefs.set(`mark-${kind}`, { ...v, ...(kind === 'bates' && { start: info.next }) });
  if (info.tight.length) toast(`The text runs over the edge or into itself on ${info.tight.length === 1 ? `page ${info.tight[0] + 1}` : plural(info.tight.length, 'page')}. Make it smaller or shorter.`, 'error');
  else if (kind === 'bates') toast(`${plural(pages.length, 'page')} numbered. The next number is ${bates(v, info.next)}.`);
  else toast(`${m1(kind)} set on ${plural(pages.length, 'page')}.`);
}
const m1 = (kind) => MARKS[kind].title;

async function removeMarks() {
  const there = await tell('stamps');
  if (!there.length) { toast('There are no watermarks, headers, numbers or backgrounds from Quillfold in this document. Those of other programs can only be removed one by one, with Edit.', 'error'); return; }
  const v = await askForm({
    title: 'Remove page marks', note: 'Only what was added with Quillfold can be found.', ok: 'Remove',
    fields: there.map((s) => ({ id: s.kind, label: `${m1(s.kind)} on ${plural(s.pages.length, 'page')}`, type: 'check', value: there.length === 1 })),
    check: (x) => (Object.values(x).some(Boolean) ? null : 'Tick what to remove.'),
  });
  const kinds = there.filter((s) => v[s.kind]);
  await S.doc.run('unstamp', { kinds: kinds.map((s) => s.kind) }, { pages: [...new Set(kinds.flatMap((s) => s.pages))] });
  toast('Removed.');
}

// ---- Cropping: a frame on the page, or its distances from the edges

/** The frame that is being made: its page, its place, and the pages it is meant for. */
let frame = null;
let cropFor = { which: 'now', parity: '', some: '' };
const framed = () => (frame && S.doc.pages[frame.i] === frame.page && frame.ver === frame.page.ver ? frame : null);
function setFrame(i, r) {
  const page = S.doc.pages[i];
  const x = clamp(r.x, 0, page.w - 10);
  const y = clamp(r.y, 0, page.h - 10);
  frame = { i, page, ver: page.ver, r: { x, y, w: clamp(r.w, 10, page.w - x), h: clamp(r.h, 10, page.h - y) } };
  redecorate();
  refreshBar();
}
const cutOf = ({ page, r }) => [r.x, r.y, page.w - r.x - r.w, page.h - r.y - r.h].map((v) => Math.max(0, +v.toFixed(2)));
const cropPages = () => pagesOf(cropFor, { ...place(), now: framed()?.i ?? S.view.current ?? 0 });
const crop = safely(async () => {
  const f = framed();
  const pages = cropPages();
  await S.doc.run('crop_pages', { pages, cut: cutOf(f) }, { pages });
  frame = null;
  refreshBar();
  toast(`${plural(pages.length, 'page')} cropped. What was cut off is hidden, not deleted.`);
});
const uncrop = safely(async () => {
  const pages = cropPages();
  const info = await S.doc.run('uncrop_pages', { pages }, { pages });
  frame = null;
  refreshBar();
  toast(`${plural(info.count, 'page')} shown in full again.`);
});
const labelled = (text, el) => h('label', { class: 'field' }, h('span', {}, text), el);
function choice(options, value, label, change) {
  return h('select', { 'aria-label': label, onchange: (e) => change(e.target.value) }, options.map(([v, t]) => h('option', { value: v, selected: v === value }, t)));
}
tools.crop = {
  label: 'Crop', icon: 'crop', title: 'Cut the edges off pages', cursor: 'crosshair',
  // Pages chosen for another document or an earlier crop must not be cut by surprise.
  enter: () => { cropFor = { which: pagesToUse().length > 1 ? 'chosen' : 'now', parity: '', some: '' }; },
  leave: () => { frame = null; },
  panel() {
    const f = framed();
    const i = f?.i ?? S.view.current ?? 0;
    const page = S.doc.pages[i];
    const cut = f ? cutOf(f) : [0, 0, 0, 0];
    const box = (name, k) => labelled(name, numberBox(`${name} (${UNIT})`, toUnit(cut[k]), { min: 0, max: toUnit(k % 2 ? page.h : page.w), step: STEP }, (v) => {
      const c = cut.with(k, toPt(v));
      setFrame(i, { x: c[0], y: c[1], w: page.w - c[0] - c[2], h: page.h - c[1] - c[3] });
    }));
    const fields = pageFields({ ...place(), now: i }, cropFor).filter((x) => !x.when || x.when(cropFor));
    const set = (id) => (v) => { cropFor = { ...cropFor, [id]: v }; refreshBar(); };
    return [
      [`Cut off (${UNIT})`, [h('div', { class: 'fields' }, box('Left', 0), box('Right', 2), box('Top', 1), box('Bottom', 3))]],
      ['Pages', fields.map((x) => labelled(x.label, x.options ? choice(x.options, cropFor[x.id], x.label, set(x.id)) : h('input', { type: 'text', 'aria-label': x.label, placeholder: x.placeholder, value: cropFor.some, onchange: (e) => set('some')(e.target.value) })))],
      ['Crop', [
        button({ text: 'Crop', class: 'primary', disabled: !f || !cut.some(Boolean), onclick: crop }),
        button({ text: 'Clear frame', class: 'plain', disabled: !f, onclick: () => { frame = null; redecorate(); refreshBar(); } }),
        button({ text: 'Show full pages', class: 'plain', title: 'Takes the crop off the pages chosen above', onclick: uncrop }),
        hint(f ? 'Drag the frame or its corners, then choose Crop. What is cut off is hidden, not deleted.' : 'Drag over what should stay, or type how much to cut off.'),
      ]],
    ];
  },
  press(pv, e, a) {
    e.preventDefault();
    const el = h('div', { class: 'frame' });
    pv.live.append(el);
    let r = null;
    const move = (m) => {
      const b = pv.toPoint(m.clientX, m.clientY);
      const [x, y] = [clamp(Math.min(a.x, b.x), 0, pv.page.w), clamp(Math.min(a.y, b.y), 0, pv.page.h)];
      r = { x, y, w: clamp(Math.max(a.x, b.x), 0, pv.page.w) - x, h: clamp(Math.max(a.y, b.y), 0, pv.page.h) - y };
      Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', () => {
      removeEventListener('pointermove', move);
      el.remove();
      if (r && r.w > 10 && r.h > 10) setFrame(pv.i, r);
    }, { once: true });
  },
};
addDecorator((pv) => {
  if (S.tool !== 'crop') return;
  const f = framed();
  if (f?.i !== pv.i) { pv.over.replaceChildren(); return; }
  const { x, y, w, h: tall } = f.r;
  const [r, b] = [x + w, y + tall];
  const shade = h('div', { class: 'crop-shade', style: { clipPath: `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${x}px ${y}px, ${r}px ${y}px, ${r}px ${b}px, ${x}px ${b}px, ${x}px ${y}px)` } });
  pv.over.replaceChildren(shade, makeBox(pv, f.r, { class: 'crop-frame', label: 'What stays of the page. Arrow keys move it, Delete removes the frame.', resize: true, free: true, move: async (to) => setFrame(pv.i, to), remove: () => { frame = null; redecorate(); refreshBar(); } }));
});

// ---- Sizes and order of pages

const SIZES = { a3: ['A3', 841.89, 1190.55], a4: ['A4', 595.28, 841.89], a5: ['A5', 419.53, 595.28], letter: ['Letter', 612, 792], legal: ['Legal', 612, 1008], tabloid: ['Tabloid', 792, 1224] };
const sizeFields = (at, v) => [
  { id: 'paper', label: 'Size', type: 'select', options: [...Object.entries(SIZES).map(([k, [name, w, hh]]) => [k, `${name} (${toUnit(w)} × ${toUnit(hh)} ${UNIT})`]), ['own', 'My own size…']], value: v?.paper ?? (INCH ? 'letter' : 'a4') },
  { id: 'turn', label: 'Wide pages', type: 'select', options: [['yes', 'Stay wide'], ['', 'Become upright']], value: v?.turn ?? 'yes', when: (x) => x.paper !== 'own' },
  { id: 'w', label: `Width (${UNIT})`, type: 'number', min: 0, step: 'any', value: v?.w ?? toUnit(595.28), when: (x) => x.paper === 'own' },
  { id: 'h', label: `Height (${UNIT})`, type: 'number', min: 0, step: 'any', value: v?.h ?? toUnit(841.89), when: (x) => x.paper === 'own' },
  { id: 'scale', label: 'Content', type: 'select', options: [['yes', 'Grows or shrinks to fit'], ['', 'Keeps its size, in the middle']], value: v?.scale ?? 'yes' },
  ...pageFields(at, v),
];
const sizeArgs = (v) => ({ size: v.paper === 'own' ? [toPt(v.w), toPt(v.h)] : SIZES[v.paper].slice(1), turn: v.paper !== 'own' && !!v.turn, scale: !!v.scale });
async function resizePages() {
  const at = place();
  const v = await askForm({ title: 'Resize pages', fields: sizeFields(at), ok: 'Resize', check: complaint((x) => pagesOf(x, at)) });
  const pages = pagesOf(v, at);
  await S.doc.run('resize_pages', { pages, ...sizeArgs(v) }, { pages });
  toast(`${plural(pages.length, 'page')} resized.`);
}
const inOrder = (order) => S.doc.run('order_pages', { order }, { order });
async function duplicate() {
  const at = place();
  const v = await askForm({
    title: 'Duplicate pages', ok: 'Duplicate', check: complaint((x) => pagesOf(x, at)),
    fields: [...pageFields(at, at.chosen.length ? null : { which: 'now' }), { id: 'to', label: 'Put the copies', type: 'select', options: [['after', 'After these pages'], ['end', 'At the end'], ['start', 'At the start']] }],
  });
  const pages = pagesOf(v, at);
  const to = { after: pages.at(-1) + 1, end: at.n, start: 0 }[v.to];
  const order = all(at.n);
  order.splice(to, 0, ...pages.map(() => null));
  await S.doc.run('duplicate_pages', { pages, at: to }, { order });
  toast(`${plural(pages.length, 'page')} copied.`);
}
/** The kinds of numbers that pages can have, and how they are written. */
const NUMERALS = {
  digits: ['1, 2, 3', String],
  romanSmall: ['i, ii, iii', (n) => roman(n).toLowerCase()], romanLarge: ['I, II, III', (n) => roman(n)],
  lettersSmall: ['a, b, c', (n) => letters(n).toLowerCase()], lettersLarge: ['A, B, C', (n) => letters(n)],
  nothing: ['No number, only the text in front', () => ''],
};
function roman(n) {
  let out = '';
  for (const [v, s] of [[1000, 'M'], [900, 'CM'], [500, 'D'], [400, 'CD'], [100, 'C'], [90, 'XC'], [50, 'L'], [40, 'XL'], [10, 'X'], [9, 'IX'], [5, 'V'], [4, 'IV'], [1, 'I']]) for (; n >= v; n -= v) out += s;
  return out;
}
/** After Z comes AA, then BB, as PDF files count. */
const letters = (n) => String.fromCharCode(65 + ((n - 1) % 26)).repeat(Math.ceil(n / 26));
async function numberPages() {
  const at = place();
  const say = h('p', { class: 'note', role: 'status' });
  const wrong = complaint((x) => {
    pagesOf(x, at);
    if (x.style === 'nothing' && !x.prefix.trim()) throw new Error('Type what stands in front, or choose a kind of number.');
    if (x.style !== 'nothing' && !x.start) throw new Error('Type the number to begin with.');
  });
  const v = await askForm({
    title: 'Number pages', ok: 'Number', extra: say, check: wrong,
    note: 'Gives pages numbers of their own, such as i, ii, iii or A-1, as they are printed in a book. They stand under the small pictures and in the box below, where you can type them to go to a page. Nothing is printed on the pages. To take them away, number all pages 1, 2, 3 from 1.',
    fields: [
      ...pageFields(at),
      { id: 'style', label: 'Kind of number', type: 'select', options: Object.entries(NUMERALS).map(([k, [t]]) => [k, t]), value: 'digits' },
      { id: 'prefix', label: 'Text in front', value: '', placeholder: 'A-' },
      { id: 'start', label: 'Begin with number', type: 'number', min: 1, max: 1000000, step: 1, value: 1, when: (x) => x.style !== 'nothing' },
    ],
    change: (x) => {
      if (wrong(x)) { say.textContent = ''; return; }
      const n = pagesOf(x, at).length;
      const one = (k) => `${x.prefix}${NUMERALS[x.style][1](x.start + k)}`;
      say.textContent = `The ${plural(n, 'page')} will be called ${[...new Set(n > 4 ? [one(0), one(1), '…', one(n - 1)] : all(n).map(one))].join(', ')}.`;
    },
  });
  const pages = pagesOf(v, at);
  await S.doc.run('number_pages', { pages, style: v.style, prefix: v.prefix, start: v.start || 1 }, { pages: [] });
  toast(`${plural(pages.length, 'page')} numbered.`);
}
async function reverse() {
  const at = place();
  if (at.n < 2) { toast('There is only one page.', 'error'); return; }
  const v = await askForm({ title: 'Reverse pages', note: 'Puts the last page first, for example after scanning from back to front.', ok: 'Reverse', fields: pageFields(at, at.chosen.length > 1 ? { which: 'chosen' } : { which: 'all' }), check: complaint((x) => { if (pagesOf(x, at).length < 2) throw new Error('Choose at least two pages.'); }) });
  const pages = pagesOf(v, at);
  const order = all(at.n);
  pages.forEach((p, k) => { order[p] = pages[pages.length - 1 - k]; });
  await inOrder(order);
}
async function swap() {
  const at = place();
  if (at.n < 2) { toast('There is only one page.', 'error'); return; }
  const [a, b] = at.chosen.length === 2 ? at.chosen : [at.now, at.now + 1 < at.n ? at.now + 1 : at.now - 1];
  const field = (id, label, value) => ({ id, label, type: 'number', min: 1, max: at.n, step: 1, value: value + 1 });
  const v = await askForm({ title: 'Swap two pages', ok: 'Swap', fields: [field('a', 'Page', a), field('b', 'Changes places with page', b)], check: (x) => (!x.a || !x.b ? 'Type two page numbers.' : x.a === x.b ? 'Those are the same page.' : null) });
  const order = all(at.n);
  [order[v.a - 1], order[v.b - 1]] = [v.b - 1, v.a - 1];
  await inOrder(order);
}
async function replacePages() {
  const at = place();
  const [path] = await pickFiles('pdf');
  if (!path) return;
  const v = await askForm({
    title: `Replace with pages of “${fileName(path)}”`, ok: 'Replace', check: complaint((x) => pagesOf(x, at)),
    note: 'Links and bookmarks that led to the old pages lead to the new ones. Comments and form fields on the old pages go with them.',
    fields: [...pageFields(at, at.chosen.length ? null : { which: 'now' }), { id: 'from', label: 'With the pages from number', type: 'number', min: 1, step: 1, value: 1 }],
  });
  const pages = pagesOf(v, at);
  await S.doc.run('replace_pages', { pages, path, from: (v.from ?? 1) - 1 }, { pages });
  toast(`${plural(pages.length, 'page')} replaced.`);
}
async function interleave() {
  const [path] = await pickFiles('pdf');
  if (!path) return;
  const v = await askForm({
    title: `Interleave with “${fileName(path)}”`, ok: 'Interleave', note: 'Takes one page from this document and one from the other in turn. For sheets whose fronts and backs were scanned one after the other.',
    fields: [{ id: 'backwards', label: 'The other file', type: 'select', options: [['', 'Starts with its first page'], ['yes', 'Starts with its last page (stack turned over)']] }],
  });
  const n = S.doc.pages.length;
  await S.doc.run('interleave', { path, backwards: !!v.backwards }, (info) => {
    const more = info.pages.length - n;
    return { order: all(Math.max(n, more)).flatMap((i) => [...(i < n ? [i] : []), ...(i < more ? [null] : [])]) };
  });
}

// ---- Writing many files

/** Asks for a folder, then makes files with a progress bar. `make(k)` writes one. Returns how many were written. */
async function writeAll(title, n, make) {
  const folder = await pickFolder();
  if (!folder) throw CANCELLED;
  let done = 0;
  await progress(title, async (step, stopped) => {
    for (; done < n && !stopped(); done++) {
      step(done, n, `File ${done + 1} of ${n}`);
      await make(done, folder);
    }
  });
  toast(done < n ? `Stopped. ${plural(done, 'file')} saved in ${fileName(folder)}.` : `${plural(done, 'file')} saved in ${fileName(folder)}.`);
  return done;
}
const span = (a, b) => (a === b ? `page ${a + 1}` : `pages ${a + 1}-${b + 1}`);

async function split() {
  const { n } = place();
  if (n < 2) { toast('There is only one page.', 'error'); return; }
  const chapters = await tell('chapters');
  const starts = [...new Map(chapters.map((c) => [c.page, c]).reverse()).values()].reverse();
  if (starts.length && starts[0].page > 0) starts.unshift({ page: 0, title: 'Beginning' });
  /** The first page of each part. */
  const parts = (v) => {
    if (v.how === 'every') { if (!v.every) throw new Error('Type a number of pages.'); return all(Math.ceil(n / v.every)).map((k) => k * v.every); }
    if (v.how === 'at') return [...new Set([0, ...readPages(v.at, n)])];
    if (v.how === 'marks') return starts.map((s) => s.page);
    if (!v.mb) throw new Error('Type a size.');
    return null;
  };
  const say = h('p', { class: 'small', role: 'status' });
  const v = await askForm({
    title: 'Split into several files', ok: 'Split…', extra: say, note: 'The open document stays as it is.',
    fields: [
      { id: 'how', label: 'Start a new file', type: 'select', options: [['every', 'After a number of pages'], ['at', 'At certain pages'], ...(starts.length > 1 ? [['marks', 'At each main bookmark']] : []), ['size', 'When a file gets too large']] },
      { id: 'every', label: 'Pages in each file', type: 'number', min: 1, max: n - 1, step: 1, value: 1, when: (x) => x.how === 'every' },
      { id: 'at', label: 'First pages of the new files', placeholder: '5, 12, 20', when: (x) => x.how === 'at' },
      { id: 'mb', label: 'Largest size (MB)', type: 'number', min: 0.05, step: 'any', value: 10, when: (x) => x.how === 'size' },
    ],
    check: complaint(parts),
    change: (x) => { try { const p = parts(x); say.textContent = p ? `This makes ${plural(p.length, 'file')}.` : 'A single page that is larger gets a file of its own.'; } catch { say.textContent = ''; } },
  });
  const name = bare(S.doc.info.name);
  const at = parts(v);
  if (at) {
    await writeAll('Splitting', at.length, (k, folder) => {
      const to = (at[k + 1] ?? n) - 1;
      const title = v.how === 'marks' ? `${String(k + 1).padStart(2, '0')} ${starts[k].title}` : `${name} ${span(at[k], to)}`;
      return tell('save_piece', { pages: all(n).slice(at[k], to + 1), folder, name: title });
    });
    return;
  }
  const folder = await pickFolder();
  if (!folder) return;
  let [from, files] = [0, 0];
  await progress('Splitting', async (step, stopped) => {
    while (from < n && !stopped()) {
      step(from, n, `Page ${from + 1} of ${n}`);
      const many = await tell('piece_that_fits', { from, limit: Math.round(v.mb * 1e6) });
      await tell('save_piece', { pages: all(n).slice(from, from + many), folder, name: `${name} ${span(from, from + many - 1)}` });
      from += many;
      files++;
    }
  });
  toast(`${from < n ? 'Stopped. ' : ''}${plural(files, 'file')} saved in ${fileName(folder)}.`);
}

const pictureFields = (v) => [
  { id: 'type', label: 'Kind of picture', type: 'select', options: [['png', 'PNG, exact'], ['jpeg', 'JPEG, smaller'], ['tiff', 'TIFF, exact, can hold many pages'], ['jp2', 'JPEG 2000, for archives'], ['bmp', 'BMP, exact and very large']], value: v?.type },
  { id: 'one', label: 'All pages in one file', type: 'check', value: v?.one ?? true, when: (x) => x.type === 'tiff' },
  { id: 'dpi', label: 'Dots per inch', type: 'number', min: 10, max: 1200, step: 1, value: v?.dpi ?? 150 },
  { id: 'exact', label: 'Keep every dot exactly', type: 'check', value: v?.exact ?? true, when: (x) => x.type === 'jp2' },
  { id: 'quality', label: 'Quality', type: 'range', min: 30, max: 100, step: 5, value: v?.quality ?? 85, when: (x) => x.type === 'jpeg' || (x.type === 'jp2' && !x.exact) },
];
const pictureArgs = (v) => ({ dpi: v.dpi ?? 150, quality: v.type === 'jpeg' ? v.quality : null });
const numbered = (i, n) => String(i + 1).padStart(String(n).length, '0');
/** Writes one page as a picture into a folder. */
async function savePage(doc, page, v, folder, name) {
  if (v.type === 'tiff') return saveTiff(doc, [page], v, folder, name);
  if (v.type === 'jp2') return call('save_page_jp2', { doc, page, dpi: v.dpi, quality: v.exact ? null : v.quality, folder, name });
  if (v.type === 'bmp') return call('save_page_bitmap', { doc, page, dpi: v.dpi, folder, name });
  return call('save_page_picture', { doc, page, ...pictureArgs(v), folder, name });
}
/** Writes pages into one TIFF. If it fails or is stopped, no half file stays behind. */
async function saveTiff(doc, pages, v, folder, name, step = () => {}, stopped = () => false) {
  await call('tiff_start', { folder, name: `${name}.tif` });
  let done = false;
  try {
    for (const [k, page] of pages.entries()) {
      if (stopped()) throw CANCELLED;
      step(k, pages.length, `Page ${k + 1} of ${pages.length}`);
      await call('tiff_add', { doc, page, dpi: v.dpi });
    }
    done = true;
  } finally { if (!done) await call('tiff_end', { keep: false }); }
  return call('tiff_end', { keep: true });
}
async function exportPages() {
  const at = place();
  const say = h('p', { class: 'small', role: 'status' });
  const v = await askForm({
    title: 'Save pages as pictures', ok: 'Save…', extra: say, fields: [...pictureFields(prefs.get('page-pictures')), ...pageFields(at)], check: complaint((x) => { if (!x.dpi) throw new Error('Type the dots per inch.'); pagesOf(x, at); }),
    change: (x) => { const p = S.doc.pages[at.now]; say.textContent = x.dpi ? `This page becomes ${Math.round((p.w / 72) * x.dpi)} × ${Math.round((p.h / 72) * x.dpi)} dots. 150 is good for screens, 300 for print.` : ''; },
  });
  const { type, dpi, quality, one, exact } = v;
  prefs.set('page-pictures', { type, dpi, quality, one, exact });
  const pages = pagesOf(v, at);
  const name = bare(S.doc.info.name);
  if (type === 'tiff' && one && pages.length > 1) {
    const folder = await pickFolder();
    if (!folder) return;
    const path = await progress('Saving pages as pictures', (step, stopped) => saveTiff(S.doc.id, pages, v, folder, name, step, stopped));
    toast(`Saved as ${fileName(path)}.`);
    return;
  }
  await writeAll('Saving pages as pictures', pages.length, (k, folder) => savePage(S.doc.id, pages[k], v, folder, `${name} page ${numbered(pages[k], at.n)}`));
}
const LEAST = { id: 'least', label: 'Leave out small ones', type: 'select', options: [['32', 'Below 32 dots, such as lines and icons'], ['100', 'Below 100 dots'], ['1', 'None, save everything']] };
async function exportPictures() {
  const v = await askForm({ title: 'Save all pictures', ok: 'Save…', note: 'Saves the pictures in this document in their own size, each once. Drawings made of lines and shapes are not pictures.', fields: [LEAST] });
  const found = await tell('all_pictures', { least: +v.least });
  if (!found.length) { toast('There are no such pictures in this document.', 'error'); return; }
  const name = bare(S.doc.info.name);
  await writeAll('Saving pictures', found.length, (k, folder) => tell('save_picture', { k, folder, name: `${name} picture ${numbered(k, found.length)} (page ${found[k].page + 1})` }));
}

// ---- Smaller files

const LEVELS = {
  lossless: ['Leave the pictures alone', 'Only packs the file better and stores equal parts once. Nothing looks different.'],
  print: ['Good for printing', 'Large pictures keep 220 dots per inch. Hardly any difference, also on paper.'],
  screen: ['Good for reading on a screen', 'Large pictures keep 150 dots per inch. Text in scans stays easy to read.'],
  email: ['As small as possible', 'Large pictures keep 100 dots per inch and lose detail. Small print in scans can become hard to read, so look at the result.'],
  own: ['My own numbers', 'Pictures with more dots than this are made coarser. Those with fewer keep their dots. Pictures in pure black and white, and those in printing inks, stay as they are.'],
};
const ownKind = (id, title, v) => [
  { id: `${id}On`, label: `Make ${title} smaller`, type: 'check', value: v?.[`${id}On`] ?? true, when: (x) => x.level === 'own' },
  { id: `${id}Dpi`, label: `Dots per inch of ${title}`, type: 'number', min: 20, max: 2400, step: 1, value: v?.[`${id}Dpi`] ?? 150, when: (x) => x.level === 'own' && x[`${id}On`] },
  { id: `${id}Quality`, label: `Quality of ${title}`, type: 'range', min: 10, max: 100, step: 5, value: v?.[`${id}Quality`] ?? 75, when: (x) => x.level === 'own' && x[`${id}On`] },
];
const levelFields = (v) => [
  { id: 'level', label: 'Pictures', type: 'select', options: Object.entries(LEVELS).map(([k, [t]]) => [k, t]), value: v?.level ?? 'screen' },
  ...ownKind('color', 'colour pictures', v), ...ownKind('gray', 'grey pictures', v),
  { id: 'fonts', label: 'Take unused letters out of fonts', type: 'check', value: v?.fonts ?? false },
];
const levelCheck = (v) => (v.level === 'own' && ['color', 'gray'].some((k) => v[`${k}On`] && !v[`${k}Dpi`]) ? 'Type the dots per inch.' : null);
/** What the engine is told: a level, or numbers for each kind of picture. */
const levelArgs = (v) => {
  const kind = (k) => (v[`${k}On`] ? { dpi: v[`${k}Dpi`], quality: v[`${k}Quality`] } : null);
  return { fonts: !!v.fonts, ...(v.level === 'own' ? { own: { color: kind('color'), gray: kind('gray') } } : { level: v.level }) };
};
async function askLevel(first, ok, note) {
  const say = h('p', { class: 'small level', role: 'status' });
  return askForm({ title: 'Make the file smaller', ok, note, fields: levelFields(first), extra: say, check: levelCheck, change: (x) => { say.textContent = `${LEVELS[x.level][1]}${x.fonts ? ' Every page is drawn to make sure that it looks the same without the unused letters. If you add other letters to such text later, they come from a similar font.' : ''}`; } });
}
/** Does the work up to the last step, which changes the document. Returns false if it was stopped. */
async function shrinkWork(doc, v, step, stopped) {
  const n = await call('shrink_start', { doc, ...levelArgs(v) });
  for (let k = 0; k < n;) {
    if (stopped()) { await call('shrink_stop', { doc }); return false; }
    k = await call('shrink_step', { doc });
    step(k, n);
  }
  return true;
}
async function smaller() {
  const { doc } = S;
  const v = await askLevel({ ...prefs.get('smaller', {}), level: null }, 'Make Smaller', 'Text and drawings stay exactly as they are. You see the result before you save.');
  // The numbers are remembered, but not the choice, as some choices cost quality.
  if (v.level === 'own') { const { fonts, ...numbers } = v; prefs.set('smaller', numbers); }
  const info = await progress('Making the file smaller', async (step, stopped) => {
    if (!(await shrinkWork(doc.id, v, (k, n) => step(k, n, `${Math.round((100 * k) / n)}% done`), stopped))) throw CANCELLED;
    step(1, 1, 'Putting it together…');
    return doc.run('shrink_end');
  });
  if (info.after >= info.before) { await dialog({ title: 'It is as small as it gets', body: `The file has ${size(info.before)}. This choice would not make it smaller, so nothing was changed.`, actions: [{ text: 'OK', value: 'ok', primary: true }] }); return; }
  const bar = (label, bytes) => h('div', { class: 'measure' }, h('span', {}, label), h('i', { style: { width: `${Math.max(1, (100 * bytes) / info.before)}%` } }), h('b', {}, size(bytes)));
  const keep = await dialog({
    title: `${Math.round(100 - (100 * info.after) / info.before)}% smaller`,
    body: [h('div', { class: 'measures' }, bar('Before', info.before), bar('Now', info.after)), info.pictures ? `${plural(info.pictures, 'picture')} stored in a smaller way. Look through the pages before you save. Undo brings the old ones back.` : 'No picture was changed.', info.fonts ? `${plural(info.fonts, 'font')} without unused letters now. The pages look the same.` : v.fonts ? 'No font could be made smaller safely.' : ''].filter(Boolean),
    actions: [{ text: 'Undo', value: 'undo', apart: true }, { text: 'Keep', value: 'keep', primary: true }],
  });
  if (keep === 'undo') await doc.run('undo');
}

/** What takes the space, so that somebody knows where it is worth saving. */
const KINDS = { pictures: 'Pictures', fonts: 'Fonts', pages: 'Text and drawings', comments: 'Looks of comments and fields', files: 'Attached files', other: 'Descriptions and other data', structure: 'How the file is put together' };
async function spaceReport() {
  const r = await tell('space');
  const share = (n) => (100 * n) / r.total;
  const bar = (label, bytes) => h('div', { class: 'measure' }, h('span', {}, label), h('i', { style: { width: `${Math.max(1, share(bytes))}%` } }), h('b', {}, `${size(bytes)}, ${share(bytes) < 1 ? 'below 1' : Math.round(share(bytes))}%`));
  const what = (l) => (l.kind === 'fonts' ? `Font ${l.name || 'without a name'}` : `Picture, ${l.size[0]} × ${l.size[1]} dots${l.page == null ? '' : `, page ${l.page + 1}`}`);
  const go = await dialog({
    title: 'What takes the space', wide: true,
    body: [
      `The file has ${size(r.total)}${S.doc.info.dirty ? ', as it would be saved now' : ''}.`,
      h('div', { class: 'measures space' }, r.parts.map((p) => bar(`${KINDS[p.kind]}${p.count > 1 ? ` (${p.count})` : ''}`, p.bytes))),
      r.large.length ? h('h3', {}, 'The largest pictures and fonts') : '',
      r.large.length ? h('ol', { class: 'largest' }, r.large.map((l) => h('li', {}, `${what(l)}: ${size(l.bytes)}`))) : '',
    ],
    actions: [{ text: 'Close', value: '' }, { text: 'Make Smaller…', value: 'ok', primary: true }],
  });
  if (go) await smaller();
}

// ---- Properties and word count

/** Rows for facts under names of one's own: [name, value]. Returns the element and a function that reads them. */
function ownFacts(list) {
  const rows = h('div', { class: 'own-facts' });
  const add = ([name, value] = ['', '']) => {
    const row = h('div', { class: 'row' }, h('input', { type: 'text', value: name, placeholder: 'Name', 'aria-label': 'Name of the fact' }), h('input', { type: 'text', value, placeholder: 'What it says', 'aria-label': `What ${name || 'the fact'} says` }), button({ icon: 'close', label: `Remove ${name || 'this fact'}`, onclick: () => row.remove() }));
    rows.append(row);
    return row;
  };
  list.forEach(add);
  const el = h('section', {}, h('h3', {}, 'Facts of your own'), rows, button({ icon: 'plus', text: 'Add a fact', onclick: () => add().querySelector('input').focus() }));
  const read = () => [...rows.children].map((r) => [...r.querySelectorAll('input')].map((i) => i.value.trim())).filter(([a, b]) => a || b);
  return [el, read];
}
const facts = (rows) => h('dl', { class: 'facts' }, rows.filter(([, v]) => v).flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, v)]));
async function properties() {
  const f = await tell('facts');
  const paper = ([w, hh, n]) => {
    const name = Object.values(SIZES).find(([, a, b]) => Math.abs(Math.min(w, hh) - a) < 2 && Math.abs(Math.max(w, hh) - b) < 2)?.[0];
    return `${toUnit(w)} × ${toUnit(hh)} ${UNIT}${name ? ` (${name}${w > hh ? ', wide' : ''})` : ''}${f.sizes.length > 1 ? `: ${plural(n, 'page')}` : ''}`;
  };
  const more = (list, n) => [...list.slice(0, n), ...(list.length > n ? [`and ${list.length - n} more`] : [])];
  const lines = (list) => list.map((t) => h('div', {}, t));
  // The entries of sensitivity labels are not facts of one's own. They stay in the file as they are.
  const [others, own] = [f.custom.filter(([k]) => /^MSIP_Label_/.test(k)), f.custom.filter(([k]) => !/^MSIP_Label_/.test(k))];
  f.custom = [...own, ...others];
  const [mine, readMine] = ownFacts(own);
  const label = (l) => [l.name || 'A label without a name', [l.since && `set on ${new Date(`${l.since}T12:00`).toLocaleDateString(undefined, { dateStyle: 'medium' })}`, { hand: 'by a person', rule: 'by a rule' }[l.by], l.marks.length && `with a ${l.marks.join(', ')}`, l.protected && 'protects the file'].filter(Boolean).join(', ')].filter(Boolean).join(': ');
  const asked = (x) => (x.print_pages.trim() ? readPages(x.print_pages, S.doc.pages.length) : []);
  const v = await askForm({
    title: 'Properties', ok: 'Save Changes', wide: 'wide properties',
    fields: [
      { id: 'title', label: 'Title', value: f.title }, { id: 'author', label: 'Author', value: f.author },
      { id: 'subject', label: 'Subject', value: f.subject }, { id: 'keywords', label: 'Keywords', value: f.keywords },
      { id: 'language', label: 'Language', value: f.language, placeholder: 'en-GB, bn, de…' },
      { id: 'title_bar', label: 'Title bar shows', type: 'select', options: [['', 'The name of the file'], ['yes', 'The title']], value: f.show_title ? 'yes' : '' },
      { id: 'panel', label: 'Opens with', type: 'select', options: [['none', 'Only the page'], ['bookmarks', 'Bookmarks'], ['thumbnails', 'Page thumbnails'], ['layers', 'Layers'], ['files', 'Attached files']], value: f.panel },
      { id: 'layout', label: 'Pages are shown', type: 'select', options: [['', 'As the viewer likes'], ['single', 'One at a time'], ['column', 'In one column'], ['facing', 'Two side by side'], ['book', 'Two, first page alone']], value: f.layout },
      { id: 'page', label: 'Opens at page', type: 'number', min: 1, max: S.doc.pages.length, step: 1, value: f.page + 1 },
      { id: 'zoom', label: 'Zoom', type: 'select', options: [['', 'As the viewer likes'], ['page', 'Whole page'], ['width', 'Page width'], ...[...new Set(['50', '75', '100', '125', '150', '200', ...(parseInt(f.zoom, 10) ? [f.zoom] : [])])].map((z) => [z, `${z}%`])], value: f.zoom },
      { id: 'full_screen', label: 'Opens in full screen', type: 'check', value: f.full_screen },
      { id: 'fit_window', label: 'Window as large as the page', type: 'check', value: f.fit_window },
      { id: 'center_window', label: 'Window in the middle of the screen', type: 'check', value: f.center_window },
      { id: 'hide_tools', label: 'Without the tools of the viewer', type: 'check', value: f.hide_tools },
      { id: 'hide_menu', label: 'Without its menus', type: 'check', value: f.hide_menu },
      { id: 'hide_window', label: 'Without its panels and bars', type: 'check', value: f.hide_window },
      { id: 'right_to_left', label: 'Read from right to left', type: 'check', value: f.right_to_left },
      { id: 'print_size', label: 'Asks to be printed', type: 'select', options: [['', 'In any size'], ['actual', 'In actual size']], value: f.print.actual ? 'actual' : '' },
      { id: 'print_sides', label: 'On', type: 'select', options: [['', 'One or both sides'], ['one', 'One side'], ['book', 'Both sides, turned like a book'], ['pad', 'Both sides, turned like a notepad']], value: f.print.sides },
      { id: 'print_copies', label: 'Copies (0: any number)', type: 'number', min: 0, max: 999, step: 1, value: f.print.copies },
      { id: 'print_pages', label: 'Pages to print', value: writePages(f.print.pages), placeholder: 'All, or for example 1-3, 5' },
    ],
    check: (x) => { try { asked(x); } catch (e) { return e.message; } const names = readMine().map(([k]) => k); return names.includes('') ? 'Each fact of your own needs a name.' : new Set(names).size < names.length && 'Two facts of your own have the same name.'; },
    extra: h('div', { class: 'about-file' }, mine, facts([
      ['Sensitivity label', f.sensitivity.length > 0 && lines(f.sensitivity.map(label))],
      ['File', S.doc.info.path ?? 'Not saved yet'], ['Size on disk', f.bytes != null && `${size(f.bytes)} (${f.bytes.toLocaleString()} bytes)`],
      ['Pages', String(S.doc.pages.length)], ['Page size', lines(more(f.sizes.map(paper), 5))],
      ['Created', f.created], ['Changed', f.modified], ['Written with', f.creator], ['Made by', f.producer], ['PDF version', f.version],
      ['For screen readers', f.tagged ? 'Marked up' : 'Not marked up'],
      ['Fonts', f.fonts.length ? lines(f.fonts.map((x) => `${x.name} (${x.kind}${x.embedded ? ', in the file' : ', not in the file'})`)) : 'None'],
    ])),
  });
  const props = { ...Object.fromEntries(['title', 'author', 'subject', 'keywords', 'language', 'panel', 'layout', 'zoom'].map((k) => [k, v[k]])), page: (v.page ?? 1) - 1, show_title: !!v.title_bar, ...Object.fromEntries(['full_screen', 'fit_window', 'center_window', 'hide_tools', 'hide_menu', 'hide_window', 'right_to_left'].map((k) => [k, !!v[k]])), custom: [...readMine(), ...others], print: { ...f.print, actual: !!v.print_size, sides: v.print_sides, copies: v.print_copies ?? 0, pages: asked(v) } };
  if (Object.entries(props).every(([k, x]) => JSON.stringify(x) === JSON.stringify(f[k]))) return;
  await S.doc.run('set_props', { props }, { pages: [] });
  toast('Properties changed.');
}
async function countWords() {
  const picked = selection().map((p) => p.text).join('\n');
  const chosen = S.tool === 'pages' ? pagesToUse() : [];
  const sum = (list) => list.reduce((a, b) => ({ words: a.words + b.words, characters: a.characters + b.characters, letters: a.letters + b.letters }), { words: 0, characters: 0, letters: 0 });
  const each = await progress('Counting words', async (step, stopped) => {
    const out = [];
    for (const page of all(S.doc.pages.length)) {
      if (stopped()) throw CANCELLED;
      step(page, S.doc.pages.length, `Page ${page + 1} of ${S.doc.pages.length}`);
      out.push(await tell('count', { page }));
    }
    return out;
  });
  const now = S.view.current ?? 0;
  const cols = [
    ...(picked.trim() ? [['Selected text', await tell('count_text', { text: picked }), null]] : []),
    chosen.length ? ['Chosen pages', sum(chosen.map((i) => each[i])), chosen.length] : ['This page', each[now], 1],
    ['Document', sum(each), each.length],
  ];
  const row = (name, get) => h('tr', {}, h('th', { scope: 'row' }, name), cols.map((c) => h('td', {}, get(c)?.toLocaleString() ?? '')));
  await dialog({
    title: 'Word count',
    body: [h('table', { class: 'counts' }, h('tr', {}, h('td'), cols.map((c) => h('th', { scope: 'col' }, c[0]))), row('Words', (c) => c[1].words), row('Characters', (c) => c[1].characters), row('Without blanks', (c) => c[1].letters), row('Pages', (c) => c[2])),
      each.every((c) => !c.words) ? 'There is no text to count. If this is a scan, recognise its text first.' : 'Headers, footers and page numbers count too. Text in scanned pictures does not.'],
    actions: [{ text: 'Close', value: 'ok', primary: true }],
  });
}

// ---- Hidden information, and flattening

const HIDDEN = {
  properties: ['Title, author and dates', 'The properties of the file, with the names of the programs that made it.'],
  metadata: ['Second description', 'Details for other programs, often the same facts and the history of the file (XMP).'],
  files: ['Attached files', 'Files that are packed into this one.'],
  scripts: ['Scripts and actions', 'What runs or sends something by itself. Forms may stop calculating. Links to pages and web sites stay.'],
  comments: ['Comments and drawings', 'Notes, highlights, stamps and drawings that lie on the pages. You can see these.'],
  layers: ['Hidden layers', 'Content that is switched off and can be switched on again.'],
  thumbnails: ['Small page pictures', 'They can show pages as they were before a change.'],
  programs: ['Data of other programs', 'What the program that made the file stored for itself.'],
  versions: ['Earlier versions', 'The file was changed by adding to its end, so what was there before can still be read. Saving here removes it.'],
};
const NOT_HERE = 'Not checked: white text, text behind pictures, and what was hidden by cropping.';
async function cleanUp() {
  const found = await tell('hidden');
  if (!found.length) { await dialog({ title: 'No hidden information found', body: [`There are no properties, attached files, scripts, comments, hidden layers or earlier versions in this file.`, NOT_HERE], actions: [{ text: 'OK', value: 'ok', primary: true }] }); return; }
  const row = ({ id, count, details }) => {
    const box = h('input', { type: 'checkbox', value: id, checked: id !== 'comments' });
    const [name, text] = HIDDEN[id];
    return h('div', { class: 'found' }, h('label', { class: 'field tick' }, box, h('b', {}, `${name}${count > 1 ? ` (${count})` : ''}`), h('small', {}, text)), details.length > 0 && h('details', {}, h('summary', {}, 'Show what is there'), h('ul', {}, details.map((d) => h('li', {}, d)))));
  };
  const list = h('div', { class: 'found-list' }, found.map(row));
  const ok = await dialog({
    title: 'Hidden information in this file', wide: true,
    body: [list, h('p', { class: 'small' }, `${NOT_HERE} To remove text or pictures for good, use Redact.`)],
    actions: [cancel, { text: 'Remove Ticked', value: 'ok', danger: true }],
  });
  const kinds = [...list.querySelectorAll('input:checked')].map((i) => i.value);
  if (!ok || !kinds.length) return;
  await S.doc.run('clean', { kinds });
  toast('Removed. Save the document to make it final. Copies you saved earlier still have it.');
}
const flattenFields = (v) => [
  { id: 'comments', label: 'Comments, highlights, stamps and drawings', type: 'check', value: v?.comments ?? true, note: 'The words inside notes are lost. Only what you see on the page stays.' },
  { id: 'fields', label: 'Form fields with their answers', type: 'check', value: v?.fields ?? true, note: 'Nobody can fill in the form any more.' },
];
const flattenCheck = (v) => (v.comments || v.fields ? null : 'Tick at least one.');
async function flatten() {
  const v = await askForm({ title: 'Flatten', note: 'Makes these part of the page, so that they always show and cannot be changed any more.', ok: 'Flatten', fields: flattenFields(), check: flattenCheck });
  const info = await S.doc.run('flatten', v);
  toast(`${info.count} flattened into the ${info.pages.length === 1 ? 'page' : 'pages'}.`);
}

// ---- Many files at once

const CLEAN = Object.keys(HIDDEN);
const TURNS = { 1: 'Right', 2: 'Upside down', '-1': 'Left' };
const loose = (d) => ({ n: d.pages, loose: true });
const markStep = (kind) => ({
  title: MARKS[kind].title, ask: (v) => askMark(kind, v), say: (v) => `${MARKS[kind].say(v)}, ${sayPages(v)}`,
  async run(d, v) {
    const pages = pagesOf(v, loose(d));
    if (!pages.length) return;
    const from = kind === 'bates' ? { ...v, start: d.run.next ?? v.start } : v;
    const r = await call('stamp', { doc: d.id, pages, replace: true, ...stampArgs(kind, from, { file: d.name }) });
    if (kind === 'bates') { d.run.next = r.next; d.notes.push(r.next - from.start > 1 ? `${bates(v, from.start)} to ${bates(v, r.next - 1)}` : bates(v, from.start)); }
    if (r.tight.length) d.notes.push(`${m1(kind)} does not fit on every page`);
  },
});
const wordsOf = (v) => v.words.split('\n').map((t) => t.trim()).filter(Boolean);
/** Places for a stamp: across and down, from 0 to 1. */
const CORNERS = { tr: ['Top right', [1, 0]], tl: ['Top left', [0, 0]], br: ['Bottom right', [1, 1]], bl: ['Bottom left', [0, 1]], mid: ['In the middle', [0.5, 0.5]] };
/** Steps: title, ask(v) for settings, say(v), run(d, v). `d` is the file at work: {id, name, pages, notes, run}. `extra` steps only write other files. */
const STEPS = {
  watermark: markStep('watermark'), header: markStep('header'), bates: markStep('bates'), background: markStep('background'),
  rotate: {
    title: 'Rotate', say: (v) => `${TURNS[v.turns].toLowerCase()}, ${sayPages(v)}`,
    ask: (v) => askForm({ title: 'Rotate', fields: [{ id: 'turns', label: 'Turn', type: 'select', options: [['1', 'Right'], ['-1', 'Left'], ['2', 'Upside down']], value: v?.turns }, ...pageFields(null, v)], check: complaint((x) => pagesOf(x, { n: 1e6, loose: true })) }),
    async run(d, v) { const pages = pagesOf(v, loose(d)); if (pages.length) await call('rotate_pages', { doc: d.id, pages, turns: +v.turns }); },
  },
  resize: {
    title: 'Resize pages', say: (v) => `${v.paper === 'own' ? `${v.w} × ${v.h} ${UNIT}` : SIZES[v.paper][0]}, ${sayPages(v)}`,
    ask: (v) => askForm({ title: 'Resize pages', fields: sizeFields(null, v), check: complaint((x) => pagesOf(x, { n: 1e6, loose: true })) }),
    async run(d, v) { const pages = pagesOf(v, loose(d)); if (pages.length) await call('resize_pages', { doc: d.id, pages, ...sizeArgs(v) }); },
  },
  flatten: {
    title: 'Flatten', say: (v) => [v.comments && 'comments', v.fields && 'form fields'].filter(Boolean).join(' and '),
    ask: (v) => askForm({ title: 'Flatten', fields: flattenFields(v), check: flattenCheck }),
    async run(d, v) { try { await call('flatten', { doc: d.id, ...v }); } catch (e) { if (!/nothing to flatten/.test(e.message)) throw e; } },
  },
  clean: {
    title: 'Remove hidden information', say: (v) => CLEAN.filter((k) => v[k]).map((k) => HIDDEN[k][0].toLowerCase()).join(', '),
    ask: (v) => askForm({ title: 'Remove hidden information', note: NOT_HERE, fields: CLEAN.map((id) => ({ id, label: HIDDEN[id][0], type: 'check', value: v ? v[id] : id !== 'comments' })), check: (x) => (Object.values(x).some(Boolean) ? null : 'Tick at least one.') }),
    async run(d, v) { await call('clean', { doc: d.id, kinds: CLEAN.filter((k) => v[k]) }); },
  },
  shrink: {
    title: 'Make smaller', say: (v) => LEVELS[v.level][0].toLowerCase() + (v.fonts ? ', without unused letters' : ''), ask: (v) => askLevel(v, 'OK'),
    async run(d, v, step, stopped) {
      if (!(await shrinkWork(d.id, v, () => {}, stopped))) throw CANCELLED;
      const r = await call('shrink_end', { doc: d.id });
      d.notes.push(r.after < r.before ? `${size(r.before)} to ${size(r.after)}` : 'was as small as it gets');
    },
  },
  recognise: {
    title: 'Recognise text', say: (v) => `${v.straighten ? 'straightened, ' : ''}only pages without text`,
    async ask(v) {
      const tags = await call('ocr_languages');
      if (!tags.length) throw new Error('No language for recognising text is installed on this computer.');
      const names = new Intl.DisplayNames(undefined, { type: 'language' });
      const list = tags.map((t) => { try { return [t, names.of(t)]; } catch { return [t, t]; } }).sort((a, b) => a[1].localeCompare(b[1]));
      return askForm({ title: 'Recognise text', note: 'Puts text that can be searched over pages that are only pictures. Pages that have text already are left out.', fields: [{ id: 'main', label: 'Language', type: 'select', options: [['', 'Find out by itself'], ...list], value: v?.main }, { id: 'straighten', label: 'Straighten pages', type: 'check', value: v?.straighten ?? true }] });
    },
    async run(d, v, step, stopped) {
      let words = 0;
      for (const page of all(d.pages)) {
        if (stopped()) throw CANCELLED;
        if ((await call('page_kind', { doc: d.id, page })) !== 'scan') continue;
        words += (await call('ocr_read', { doc: d.id, page, languages: v.main ? [v.main] : [] })).words;
      }
      if (words) await call('ocr_add', { doc: d.id, straighten: v.straighten });
      d.notes.push(words ? `${plural(words, 'word')} recognised` : 'nothing to recognise');
    },
  },
  findFields: {
    title: 'Find form fields', say: () => 'lines and boxes to fill in',
    ask: () => askForm({ title: 'Find form fields', note: 'Looks for lines and boxes to fill in, and turns them into fields. Names, kinds and places are only good guesses, so look over the new files.', fields: [] }),
    async run(d, v, step, stopped) {
      const fields = [];
      for (const page of all(d.pages)) {
        if (stopped()) throw CANCELLED;
        fields.push(...(await call('guess_fields', { doc: d.id, page, date: datePattern() })));
      }
      if (fields.length) await call('add_fields', { doc: d.id, fields: fields.map((f) => ({ ...f, border: null })) });
      d.notes.push(fields.length ? `${plural(fields.length, 'field')} added` : 'no places to fill in');
    },
  },
  tag: {
    title: 'Tag for screen readers', say: (v) => `language ${v.lang}, only files without tags`,
    ask: (v) => askForm({
      title: 'Tag for screen readers', note: 'Marks headings, paragraphs, lists, tables and pictures, so that screen readers can follow. Files that have tags are left as they are. Descriptions of pictures are not written, and pages with many columns or tables without lines need a look afterwards.',
      fields: [{ id: 'lang', label: 'Language, where a file does not say it', value: v?.lang ?? navigator.language, note: 'A short code, for example en, de or bn-BD.' }],
      check: (x) => (/^[a-z]{2,3}(-[a-z0-9]{1,8})*$/i.test(x.lang.trim()) ? null : 'Give the language as a short code, for example en.'),
    }),
    async run(d, v, step, stopped) {
      const { tagged, lang } = await call('access', { doc: d.id });
      if (tagged) { d.notes.push('has tags already'); return; }
      const plans = [];
      for (const page of all(d.pages)) {
        if (stopped()) throw CANCELLED;
        plans.push(await call('tag_plan', { doc: d.id, page }));
      }
      const { tagged: t } = await call('tag_document', { doc: d.id, plans, lang: lang || v.lang.trim() });
      d.notes.push(`tagged: ${plural(t.headings, 'heading')}, ${plural(t.paragraphs, 'paragraph')}`);
    },
  },
  redactWords: {
    title: 'Remove words for good', say: (v) => plural(wordsOf(v).length, 'word or phrase', 'words or phrases'),
    ask: (v) => askForm({
      title: 'Remove words for good', note: 'Every place where these stand in the text of the pages is taken out and covered by a black box, large and small letters alike, also inside of longer words. Pictures of words, bookmarks and attached files are not searched.',
      fields: [{ id: 'words', label: 'Words or phrases, one on each line', type: 'area', value: v?.words }], check: (x) => (wordsOf(x).length ? null : 'Type at least one word.'),
    }),
    async run(d, v, step, stopped) {
      const find = async () => {
        const marks = {};
        let n = 0;
        for (const text of wordsOf(v)) {
          for (let from = 0; from < d.pages; from += 10) {
            if (stopped()) throw CANCELLED;
            for (const hit of await call('search', { doc: d.id, from, to: Math.min(from + 10, d.pages), text })) { (marks[hit.page] ??= []).push(...hit.rects); n++; }
          }
        }
        return [marks, n];
      };
      const [marks, n] = await find();
      if (n) {
        await call('redact', { doc: d.id, marks });
        // Nobody should have to trust that it worked.
        const [, left] = await find();
        if (left) throw new Error(`${plural(left, 'place')} could not be removed, so no new file was written.`);
      }
      d.notes.push(n ? `${plural(n, 'place')} removed` : 'none of the words is in it');
    },
  },
  seal: {
    title: 'Stamp', say: (v) => `${v.title}, ${CORNERS[v.place][0].toLowerCase()}, ${sayPages(v)}`,
    ask: (v) => askForm({
      title: 'Stamp', check: complaint((x) => { if (!x.title.trim()) throw new Error('Type the words of the stamp.'); pagesOf(x, { n: 1e6, loose: true }); }),
      fields: [
        { id: 'title', label: 'Words', value: v?.title ?? 'APPROVED' }, { id: 'look', label: 'Look', type: 'select', options: [['frame', 'Frame'], ['double', 'Double frame'], ['solid', 'Filled']], value: v?.look },
        { id: 'color', label: 'Colour', type: 'color', value: v?.color ?? '#22783c' }, { id: 'dated', label: 'Today’s date', type: 'check', value: v?.dated ?? true },
        { id: 'place', label: 'Place', type: 'select', options: Object.entries(CORNERS).map(([k, [t]]) => [k, t]), value: v?.place }, ...pageFields(null, v ?? { which: 'first' }),
      ],
    }),
    async run(d, v) {
      const pages = pagesOf(v, loose(d));
      if (pages.length) await call('stamp_pages', { doc: d.id, pages, place: CORNERS[v.place][1], stamp: { title: v.title.trim(), line: v.dated ? new Date().toLocaleDateString(undefined, { dateStyle: 'medium' }) : '', color: rgb(v.color), look: v.look } });
    },
  },
  archive: {
    title: 'Save a copy for archiving', extra: true, say: (v) => `${PDFA[v.level][0]}${v.pictures ? ', difficult pages as pictures' : ''}`,
    ask: (v) => askArchive({ title: 'Save a copy for archiving', note: 'Files that cannot follow the standard are named at the end, and get no copy.', fields: [levelField(v?.level), { id: 'pictures', label: 'Pages that cannot be kept as they are become pictures', type: 'check', value: v?.pictures ?? true }] }),
    async run(d, v, step, stopped) {
      const [name] = PDFA[v.level];
      const copy = await archiveJob(d.id, d.pages, v.level, () => v.pictures, () => {}, stopped);
      if (!copy.good) { await call('archive_stop', { doc: d.id }); d.notes.push(`no copy for archiving: ${(copy.faults[0]?.text ?? 'a page would look different').replace(/\.$/, '')}`); return; }
      d.notes.push(`saved as ${fileName(await call('archive_into', { doc: d.id, folder: d.run.folder, name: `${d.name} ${name.replace('/', '')}` }))}`);
    },
  },
  password: {
    title: 'Set a password', say: (v) => (v.one ? 'needed to open the files' : 'you are asked when it runs'), secret: ['one', 'two'],
    ask: () => askForm({ title: 'Set a password', note: 'The password is needed to open the new files. It is not kept with the saved steps.', fields: [{ id: 'one', label: 'New password', type: 'password' }, { id: 'two', label: 'The same password again', type: 'password' }], check: (v) => (!v.one ? 'Type a password.' : v.one !== v.two ? 'The two passwords are not the same.' : null) }),
    run: (d, v) => call('set_password', { doc: d.id, password: v.one }),
  },
  pagePictures: {
    title: 'Save pages as pictures', extra: true, say: (v) => `${v.type === 'jp2' ? 'JPEG 2000' : v.type.toUpperCase()}, ${v.dpi} dots per inch, ${sayPages(v)}`,
    ask: (v) => askForm({ title: 'Save pages as pictures', fields: [...pictureFields(v), ...pageFields(null, v)], check: complaint((x) => { if (!x.dpi) throw new Error('Type the dots per inch.'); pagesOf(x, { n: 1e6, loose: true }); }) }),
    async run(d, v, step, stopped) {
      const pages = pagesOf(v, loose(d));
      if (v.type === 'tiff' && v.one && pages.length > 1) await saveTiff(d.id, pages, v, d.run.folder, d.name, () => {}, stopped);
      else {
        for (const page of pages) {
          if (stopped()) throw CANCELLED;
          await savePage(d.id, page, v, d.run.folder, `${d.name} page ${numbered(page, d.pages)}`);
        }
      }
      d.notes.push(plural(pages.length, 'page picture'));
    },
  },
  pictures: {
    title: 'Save all pictures', extra: true, say: (v) => (v.least === '1' ? 'all of them' : `from ${v.least} dots`), ask: (v) => askForm({ title: 'Save all pictures', fields: [{ ...LEAST, value: v?.least }] }),
    async run(d, v, step, stopped) {
      const found = await call('all_pictures', { doc: d.id, least: +v.least });
      for (const [k, p] of found.entries()) {
        if (stopped()) throw CANCELLED;
        await call('save_picture', { doc: d.id, k, folder: d.run.folder, name: `${d.name} picture ${numbered(k, found.length)} (page ${p.page + 1})` });
      }
      d.notes.push(plural(found.length, 'picture'));
    },
  },
};
const withoutSecrets = (steps) => steps.map(({ id, v }) => ({ id, v: Object.fromEntries(Object.entries(v).filter(([k]) => !STEPS[id].secret?.includes(k))) }));

/** Does all steps on one file and writes the result. */
async function workOn(path, { steps, password, ending }, run, step, stopped) {
  const info = await call('open', { path, password: password || null, untitled: true });
  const d = { id: info.id, name: bare(path), pages: info.pages.length, notes: [], run };
  try {
    for (const s of steps) {
      if (stopped()) throw CANCELLED;
      await STEPS[s.id].run(d, s.v, step, stopped);
    }
    if (steps.some((s) => !STEPS[s.id].extra)) {
      if (info.signed) d.notes.push('its digital signature is no longer valid');
      d.notes.unshift(`saved as ${fileName(await call('save_copy', { doc: d.id, folder: run.folder, name: d.name + ending }))}`);
    }
    return d.notes.join(', ');
  } finally { await call('close', { doc: d.id }); }
}

/** What was put together last time in this window. */
const plan = { files: [], steps: [], password: '', ending: '' };
async function batch() {
  if (!plan.files.length && S.doc?.info.path) plan.files.push(S.doc.info.path);
  const files = h('ol', { class: 'files', 'aria-label': 'Files' });
  const steps = h('ol', { class: 'files steps', 'aria-label': 'Steps' });
  const say = h('p', { class: 'complaint', role: 'alert', hidden: true });
  const saved = h('div', { class: 'row' });
  const sets = () => prefs.get('batch-sets', {});
  const act = (name, label, run, disabled) => button({ icon: name, label, disabled, onclick: safely(async () => { await run(); fill(); }) });
  const move = (list, i, by) => () => { [list[i], list[i + by]] = [list[i + by], list[i]]; };
  function fill() {
    say.hidden = true;
    files.replaceChildren(...(plan.files.length ? plan.files.map((f, i) => h('li', { title: f }, h('span', {}, fileName(f)), act('up', 'Move up', move(plan.files, i, -1), !i), act('down', 'Move down', move(plan.files, i, 1), i === plan.files.length - 1), act('close', 'Leave out', () => plan.files.splice(i, 1)))) : [h('li', { class: 'none' }, 'No files yet')]));
    steps.replaceChildren(...(plan.steps.length ? plan.steps.map((s, i) => h('li', {}, h('span', {}, h('b', {}, STEPS[s.id].title), h('small', {}, STEPS[s.id].say(s.v))), act('edit', 'Change', async () => { s.v = await STEPS[s.id].ask(s.v); }), act('up', 'Move up', move(plan.steps, i, -1), !i), act('down', 'Move down', move(plan.steps, i, 1), i === plan.steps.length - 1), act('close', 'Leave out', () => plan.steps.splice(i, 1)))) : [h('li', { class: 'none' }, 'No steps yet')]));
    const names = Object.keys(sets()).sort((a, b) => a.localeCompare(b));
    saved.replaceChildren(
      h('select', { 'aria-label': 'Saved steps', disabled: !names.length, onchange: (e) => { plan.steps = structuredClone(sets()[e.target.value] ?? []); plan.set = e.target.value; fill(); } }, h('option', { value: '' }, names.length ? 'Use saved steps…' : 'No saved steps'), names.map((n) => h('option', { value: n, selected: n === plan.set }, n))),
      button({ text: 'Save steps…', class: 'plain', disabled: !plan.steps.length, onclick: safely(async () => {
        const name = (await ask({ title: 'Save these steps', label: 'Name', value: plan.set ?? '', ok: 'Save', note: 'You can choose them again next time. Passwords are not kept.' })).trim();
        if (!name) return;
        prefs.set('batch-sets', { ...sets(), [name]: withoutSecrets(plan.steps) });
        plan.set = name;
        fill();
      }) }),
      plan.set && sets()[plan.set] && button({ icon: 'trash', label: `Forget “${plan.set}”`, onclick: () => { const { [plan.set]: _, ...rest } = sets(); prefs.set('batch-sets', rest); plan.set = null; fill(); } }) || '');
  }
  const adder = h('select', { 'aria-label': 'Add a step', onchange: safely(async (e) => {
    const id = e.target.value;
    e.target.value = '';
    if (!id) return;
    plan.steps.push({ id, v: await STEPS[id].ask() });
    plan.set = null;
    fill();
  }) }, h('option', { value: '' }, 'Add a step…'), Object.entries(STEPS).map(([id, s]) => h('option', { value: id }, s.title)));
  const password = h('input', { type: 'password', autocomplete: 'off', value: plan.password, 'aria-label': 'Password of protected files', oninput: (e) => { plan.password = e.target.value; } });
  const ending = h('input', { type: 'text', value: plan.ending, placeholder: 'for example: small', 'aria-label': 'Add to the names', oninput: (e) => { plan.ending = e.target.value; } });
  fill();
  const ok = await dialog({
    title: 'Batch: the same steps for many files', wide: 'batch',
    body: [
      h('div', { class: 'two' },
        h('section', {}, h('h3', {}, 'Files'), files, button({ icon: 'plus', text: 'Add files…', class: 'plain', onclick: safely(async () => { for (const f of await pickFiles('pdf', true)) if (!plan.files.includes(f)) plan.files.push(f); fill(); }) })),
        h('section', {}, h('h3', {}, 'Steps, from top to bottom'), steps, adder, saved)),
      h('div', { class: 'fields' }, labelled('Password of protected files', password), labelled('Add to the names of the new files', ending)),
      h('p', { class: 'small' }, 'Your files stay as they are. The results go into a folder that you choose, and nothing there is written over.'), say,
    ],
    actions: [cancel, { text: 'Choose Folder and Start…', value: 'ok', primary: true }],
    setup: (d) => d.querySelector('footer button[value=ok]').addEventListener('click', (e) => {
      const why = !plan.files.length ? 'Add files first.' : !plan.steps.length ? 'Add at least one step.' : null;
      if (!why) return;
      e.preventDefault();
      say.textContent = why;
      say.hidden = false;
    }),
  });
  if (!ok) return;
  for (const s of plan.steps) if (STEPS[s.id].secret && !s.v[STEPS[s.id].secret[0]]) s.v = await STEPS[s.id].ask(s.v);
  const folder = await pickFolder();
  if (!folder) return;
  const run = { folder };
  const results = [];
  const settings = { steps: plan.steps, password: plan.password, ending: plan.ending.trim() ? ` ${plan.ending.trim()}` : '' };
  await progress('Working on the files', async (step, stopped) => {
    for (const [k, path] of plan.files.entries()) {
      if (stopped()) break;
      step(k, plan.files.length, `${k + 1} of ${plan.files.length}: ${fileName(path)}`);
      const before = run.next;
      try { results.push({ path, ok: true, text: await workOn(path, settings, run, step, stopped) }); } catch (e) {
        // A file that failed uses up no numbers.
        run.next = before;
        if (e === CANCELLED) break;
        results.push({ path, text: e.message.endsWith('PASSWORD_REQUIRED') ? 'It is protected, and the password is missing or wrong.' : e.message });
      }
    }
  });
  for (const path of plan.files.slice(results.length)) results.push({ path, text: 'Not done, because you stopped.' });
  const good = results.filter((r) => r.ok).length;
  await dialog({
    title: good === results.length ? `${plural(good, 'file')} done` : `${good} of ${plural(results.length, 'file')} done`, wide: true,
    body: [h('ul', { class: 'files results' }, results.map((r) => h('li', { class: r.ok ? 'good' : 'bad' }, icon(r.ok ? 'check' : 'close'), h('span', { title: r.path }, h('b', {}, fileName(r.path)), h('small', {}, r.text))))), h('p', { class: 'small' }, `The results are in ${folder}`)],
    actions: [{ text: 'Close', value: 'ok', primary: true }],
  });
}

// ---- The list of tools

const tool = (group, id, title, icon_, text, run, always) => feature({ group, id, title, icon: icon_, text, run, always });
tool('Pages', 'watermark', 'Watermark', 'watermark', 'A text or picture across the pages, in front or behind.', () => addMark('watermark'));
tool('Pages', 'header-footer', 'Header, footer', 'header', 'Page numbers, date, file name or your own text at the top and bottom.', () => addMark('header'));
tool('Pages', 'bates', 'Bates numbers', 'bates', 'Numbers that go on from page to page and from file to file.', () => addMark('bates'));
tool('Pages', 'background', 'Background', 'background', 'A colour or picture behind the pages.', () => addMark('background'));
tool('Pages', 'crop', 'Crop', 'crop', 'Cut the edges off one page, some or all.', () => setTool('crop'));
tool('Pages', 'resize', 'Resize', 'resize', 'Change pages to A4, Letter or your own size.', resizePages);
tool('Pages', 'split', 'Split', 'split', 'Make several files, by pages, bookmarks or size.', split);
tool('Pages', 'number-pages', 'Number pages', 'numbers', 'Give pages their own numbers, such as i, ii, iii or A-1.', numberPages);
tool('Pages', 'duplicate', 'Duplicate', 'duplicate', 'Copy pages within the document.', duplicate);
tool('Pages', 'replace-pages', 'Replace', 'swapfile', 'Exchange pages for those of another PDF.', replacePages);
tool('Pages', 'swap', 'Swap', 'swap', 'Let two pages change places.', swap);
tool('Pages', 'reverse', 'Reverse', 'reverse', 'Put the last page first.', reverse);
tool('Pages', 'interleave', 'Interleave', 'interleave', 'Mix the pages of two files, such as fronts and backs of a scan.', interleave);
tool('Pages', 'flatten', 'Flatten', 'flatten', 'Make comments and form fields part of the page.', flatten);
tool('Pages', 'unmark', 'Remove marks', 'unmark', 'Take off watermarks, headers, numbers and backgrounds added here.', removeMarks);
tool('Convert', 'page-pictures', 'Pages as pictures', 'pagepictures', 'Save some or all pages as PNG, JPEG, JPEG 2000, TIFF or BMP.', exportPages);
tool('Convert', 'all-pictures', 'All pictures', 'allpictures', 'Save every picture in the document as a file.', exportPictures);
tool('Convert', 'smaller', 'Make smaller', 'smaller', 'Shrink the file for sending or storing, and see how much it saves.', smaller);
tool('Check', 'space', 'Space', 'space', 'See what makes the file large: pictures, fonts, attached files and more.', spaceReport);
tool('Convert', 'batch', 'Batch', 'batch', 'Do the same steps with many files.', batch, true);
tool('Protect and sign', 'clean-up', 'Hidden data', 'cleanup', 'See and remove names, scripts, attachments, layers and more.', cleanUp);
tool('Check', 'properties', 'Properties', 'info', 'Title, author, fonts, page sizes and how the file opens.', properties);
tool('Check', 'word-count', 'Word count', 'count', 'Count words and characters of the text, a page or a selection.', countWords);
