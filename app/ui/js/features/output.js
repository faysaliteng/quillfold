// Printing: how pages sit on the paper, a preview of the sheets, and handing them to a printer or a file.
import { feature } from '../features.js';
import { askApp, call, pickFiles, pickFolder, pickSave } from '../host.js';
import { withPassword } from '../doc.js';
import { S } from '../tools.js';
import { CANCELLED, ask, askForm, button, dialog, emit, fileName, h, icon, isMac, plural, prefs, progress, safely, toast } from '../ui.js';
import { paint } from '../view.js';
import { INCH, UNIT, complaint, pageFields, pagesOf, place, toPt, toUnit, writePages } from './pages.js';

const bare = (name) => fileName(name).replace(/\.pdf$/i, '');
const VIEWER = isMac ? 'Preview' : 'Microsoft Edge';

const PAPERS = { a4: ['A4', 595.28, 841.89], letter: ['Letter', 612, 792], legal: ['Legal', 612, 1008], a3: ['A3', 841.89, 1190.55], a5: ['A5', 419.53, 595.28], b5: ['B5', 498.9, 708.66], tabloid: ['Tabloid', 792, 1224], own: ['Other size…'] };
/** How many pages on a sheet: columns and rows of paper that stands upright. */
const GRIDS = { 2: [1, 2], 4: [2, 2], 6: [2, 3], 8: [2, 4], 9: [3, 3], 16: [4, 4] };
const FILE = '\nfile';
const WAYS = { pages: 'One page on a sheet', several: 'Several pages on a sheet', booklet: 'A booklet to fold', poster: 'One page over many sheets' };

const paperOf = (v) => (v.paper === 'own' ? [toPt(v.w), toPt(v.h)] : PAPERS[v.paper].slice(1));
/** The settings of the window, as the engine takes them. */
function planOf(v, pages) {
  const way = {
    pages: () => ({ kind: 'pages', size: v.size === 'scale' ? { scale: v.percent / 100 } : v.size === 'actual' ? { scale: 1 } : v.size }),
    several: () => {
      const [cols, rows] = v.grid === 'own' ? [v.cols, v.rows] : GRIDS[v.grid];
      return { kind: 'several', cols, rows, down: v.order.startsWith('down'), right: v.order.endsWith('left'), lines: v.lines, best: v.grid !== 'own' };
    },
    booklet: () => ({ kind: 'booklet', right: v.bound === 'right', side: v.side }),
    poster: () => ({ kind: 'poster', scale: v.larger / 100, overlap: toPt(v.overlap), marks: v.marks, names: v.marks, whole: v.whole }),
  }[v.way]();
  return {
    pages, way, paper: paperOf(v), edge: toPt(v.edge), direction: v.way === 'booklet' ? 'auto' : v.direction, centre: v.centre, reverse: v.reverse,
    sides: ['pages', 'several'].includes(v.way) ? v.sides : 'one', gray: v.gray, comments: v.content === 'all', fields: v.content !== 'page', only_fields: v.content === 'filled',
  };
}
const wrong = (v) => {
  if (v.paper === 'own' && (!v.w || !v.h)) return 'Type the width and the height of the paper.';
  if (v.way === 'pages' && v.size === 'scale' && !v.percent) return 'Type the size in percent.';
  if (v.way === 'several' && v.grid === 'own' && !(v.cols && v.rows)) return 'Type how many pages go beside and below each other.';
  if (v.way === 'poster' && !v.larger) return 'Type the size in percent.';
  if (v.printer !== FILE && !v.copies) return 'Type how many copies you need.';
  if (v.picture && !v.dpi) return 'Type how many dots per inch the pictures should have.';
  return null;
};

/** What a file asks for: the settings that follow from it, and the same in words. */
function wishOf(press) {
  const { actual, sides, copies, pages } = press.wish;
  const set = { ...(actual && { size: 'actual' }), ...(sides && { sides }), ...(press.leftwards && { bound: 'right', order: 'across-left' }) };
  const words = [actual && 'actual size', { one: 'one side', book: 'both sides', pad: 'both sides, turned over like a notepad' }[sides], copies && plural(copies, 'copy', 'copies'), pages.length && `pages ${writePages(pages)}`].filter(Boolean);
  return { set, copies, pages, say: words.length ? `This file asks for: ${words.join(', ')}. You can change that here.` : '' };
}
function fieldsOf(printers, at, wish) {
  const last = { ...prefs.get('print', {}), ...wish?.set };
  const usual = printers.find((p) => p.name === last.printer) ?? printers.find((p) => p.usual) ?? printers[0];
  const [w, hh] = usual?.paper ?? [];
  const has = w && Object.keys(PAPERS).find((k) => Math.abs(PAPERS[k][1] - w) < 2 && Math.abs(PAPERS[k][2] - hh) < 2);
  const is = (...ways) => (v) => ways.includes(v.way);
  const real = (v) => v.printer !== FILE;
  const num = (id, label, value, o = {}) => ({ id, label, type: 'number', min: 1, step: 'any', value, ...o });
  return [
    { id: 'printer', label: 'Printer', type: 'select', options: [...printers.map((p) => [p.name, p.name.replace(/_/g, ' ')]), [FILE, 'Save the sheets as a PDF']], value: last.printer === FILE || !usual ? FILE : usual.name },
    num('copies', 'Copies', wish?.copies || 1, { max: 999, step: 1, when: real }),
    ...pageFields(at, wish?.pages.length && !at.chosen.length ? { which: 'some', some: writePages(wish.pages) } : null),
    { id: 'paper', label: 'Paper', type: 'select', options: Object.entries(PAPERS).map(([k, [t]]) => [k, t]), value: last.paper ?? has ?? (INCH ? 'letter' : 'a4') },
    num('w', `Width of the paper (${UNIT})`, last.w ?? toUnit(420), { min: toUnit(72), max: toUnit(14400), when: (v) => v.paper === 'own' }),
    num('h', `Height of the paper (${UNIT})`, last.h ?? toUnit(595), { min: toUnit(72), max: toUnit(14400), when: (v) => v.paper === 'own' }),
    { id: 'way', label: 'Layout', type: 'select', options: Object.entries(WAYS), value: last.way ?? 'pages' },
    { id: 'size', label: 'Size', type: 'select', options: [['fit', 'Fit to the paper'], ['shrink', 'Only shrink pages that are too large'], ['actual', 'Actual size'], ['scale', 'Percent…']], value: last.size ?? 'fit', when: is('pages') },
    num('percent', 'Size in percent', last.percent ?? 100, { max: 1000, when: (v) => v.way === 'pages' && v.size === 'scale' }),
    { id: 'grid', label: 'Pages on each sheet', type: 'select', options: [...Object.keys(GRIDS).map((n) => [n, n]), ['own', 'Other…']], value: last.grid ?? '2', when: is('several') },
    num('cols', 'Beside each other', last.cols ?? 3, { max: 20, step: 1, when: (v) => v.way === 'several' && v.grid === 'own' }),
    num('rows', 'Below each other', last.rows ?? 5, { max: 20, step: 1, when: (v) => v.way === 'several' && v.grid === 'own' }),
    { id: 'order', label: 'Order', type: 'select', options: [['across', 'Across, then down'], ['down', 'Down, then across'], ['across-left', 'Across from the right'], ['down-left', 'Down from the right']], value: last.order ?? 'across', when: is('several') },
    { id: 'side', label: 'Sides of the sheets', type: 'select', options: [['both', 'Both sides'], ['front', 'Only the fronts'], ['back', 'Only the backs']], value: 'both', when: is('booklet') },
    { id: 'bound', label: 'Fold', type: 'select', options: [['left', 'On the left'], ['right', 'On the right']], value: last.bound ?? 'left', when: is('booklet') },
    num('larger', 'Size in percent', last.larger ?? 200, { max: 10000, when: is('poster') }),
    num('overlap', `Overlap of the sheets (${UNIT})`, last.overlap ?? toUnit(14.2), { min: 0, max: toUnit(200), when: is('poster') }),
    { id: 'direction', label: 'Turn the paper', type: 'select', options: [['auto', 'By itself, as the pages need'], ['upright', 'Always upright'], ['sideways', 'Always sideways']], value: last.direction ?? 'auto', when: is('pages', 'several', 'poster') },
    { id: 'sides', label: 'Both sides', type: 'select', options: [['one', 'Print on one side'], ['book', 'Turn over like a book'], ['pad', 'Turn over like a notepad']], value: last.sides ?? 'one', when: is('pages', 'several') },
    num('edge', `Empty edge of the paper (${UNIT})`, last.edge ?? toUnit(INCH ? 14.4 : 14.2), { min: 0, max: toUnit(200) }),
    { id: 'content', label: 'What to print', type: 'select', options: [['all', 'Pages, comments and form contents'], ['fields', 'Pages and form contents'], ['page', 'Only the pages'], ['filled', 'Only what was filled in']], value: 'all' },
    { id: 'collate', label: 'Sort the copies', type: 'check', value: last.collate ?? true, when: (v) => real(v) && v.copies > 1 },
    { id: 'reverse', label: 'Last sheet first', type: 'check', value: last.reverse },
    { id: 'centre', label: 'In the middle of the paper', type: 'check', value: last.centre ?? true, when: is('pages', 'poster') },
    { id: 'lines', label: 'Frame around each page', type: 'check', value: last.lines, when: is('several') },
    { id: 'marks', label: 'Cut marks and numbers', type: 'check', value: last.marks ?? true, when: is('poster') },
    { id: 'whole', label: 'Leave pages that fit on one sheet', type: 'check', value: last.whole ?? true, when: is('poster') },
    { id: 'gray', label: 'Black and white', type: 'check', value: last.gray },
    { id: 'picture', label: 'Print as pictures', type: 'check', value: false },
    num('dpi', 'Dots per inch', 300, { min: 50, max: 1200, step: 1, when: (v) => v.picture }),
  ];
}
/** How somebody prints, not what: the pages and copies are for this time only. */
function manner(v) {
  const { which, parity, some, copies, content, side, picture, dpi, ...rest } = v;
  return rest;
}
/** Settings with a name, to use again. They are put into the fields of the window `box()`. */
function presets(box, values) {
  const row = h('div', { class: 'row presets' });
  const sets = () => prefs.get('print-sets', {});
  let now = '';
  const use = (name) => {
    now = name;
    for (const [id, v] of Object.entries(sets()[name] ?? {})) {
      const el = box().querySelector(`#f-${id}`);
      // A printer that is gone keeps the one that is chosen.
      if (!el || (el.tagName === 'SELECT' && ![...el.options].some((o) => o.value === v))) continue;
      if (el.type === 'checkbox') el.checked = v; else el.value = v ?? '';
    }
    box().querySelector('.fields').dispatchEvent(new Event('change'));
    fill();
  };
  const fill = () => {
    const names = Object.keys(sets()).sort((a, b) => a.localeCompare(b));
    row.replaceChildren(
      h('select', { 'aria-label': 'Saved settings', disabled: !names.length, onchange: (e) => use(e.target.value) }, h('option', { value: '' }, names.length ? 'Use saved settings…' : 'No saved settings'), names.map((n) => h('option', { value: n, selected: n === now }, n))),
      button({ text: 'Save settings…', class: 'plain', onclick: safely(async () => {
        const name = (await ask({ title: 'Save these settings', label: 'Name', value: now, ok: 'Save', note: 'Printer, paper and layout are kept, but not the pages and the number of copies.' })).trim();
        if (!name) return;
        prefs.set('print-sets', { ...sets(), [name]: manner(values()) });
        now = name;
        fill();
      }) }),
      sets()[now] ? button({ icon: 'trash', label: `Forget “${now}”`, onclick: () => { const { [now]: _, ...rest } = sets(); prefs.set('print-sets', rest); now = ''; fill(); } }) : '');
  };
  fill();
  return row;
}

/** Shows the finished sheets while the settings are changed. */
function sheetView(make) {
  const canvas = h('canvas', { role: 'img', 'aria-label': 'Preview of the sheet' });
  const say = h('p', { class: 'preview-say', role: 'status' });
  const name = h('span');
  let [at, last, timer, busy, again] = [0, null, 0, false, false];
  const go = (by) => () => { at += by; draw(); };
  const arrows = [button({ icon: 'back', label: 'Sheet before', onclick: go(-1) }), button({ icon: 'forward', label: 'Sheet after', onclick: go(1) })];
  async function draw() {
    if (busy) { again = true; return; }
    busy = true;
    try {
      const plan = make(last);
      const { sheets, both } = await call('print_sheets', { doc: S.doc.id, plan });
      at = Math.max(0, Math.min(at, sheets.length - 1));
      const { sideways, pages } = sheets[at];
      name.textContent = `${both ? 'Side' : 'Sheet'} ${at + 1} of ${sheets.length}`;
      arrows[0].disabled = at === 0;
      arrows[1].disabled = at === sheets.length - 1;
      const [short, long] = [Math.min(...plan.paper), Math.max(...plan.paper)];
      const [w, hh] = sideways ? [long, short] : [short, long];
      const fit = Math.min(300 / w, 380 / hh);
      const buf = await call('print_look', { doc: S.doc.id, plan, sheet: at, scale: Math.max(fit * (window.devicePixelRatio || 1), 0.07) });
      const n = buf.byteLength - 8;
      const size = new DataView(buf, n);
      paint(canvas, new ImageData(new Uint8ClampedArray(buf, 0, n), size.getUint32(0, true), size.getUint32(4, true)));
      Object.assign(canvas.style, { width: `${w * fit}px`, height: `${hh * fit}px` });
      const papers = both ? Math.ceil(sheets.length / 2) : sheets.length;
      const here = [...pages].sort((a, b) => a - b).map((p) => p + 1);
      const which = !here.length ? 'This side stays empty.' : here.length > 8 ? `Pages ${here[0]} to ${here.at(-1)}.` : `${here.length === 1 ? 'Page' : 'Pages'} ${here.join(', ')}.`;
      say.textContent = `${which} ${plural(papers, 'sheet')} of paper${both ? ', printed on both sides' : ''}.`;
      say.classList.remove('bad');
    } catch (e) {
      say.textContent = e.message;
      say.classList.add('bad');
    } finally {
      busy = false;
      if (again) { again = false; draw(); }
    }
  }
  return {
    el: h('div', { class: 'preview' }, h('div', { class: 'preview-paper sheets' }, canvas), h('div', { class: 'row' }, arrows[0], name, arrows[1]), say),
    update(v) { last = v; clearTimeout(timer); timer = setTimeout(draw, 180); },
  };
}

/** Asks how to print. `at` tells of the open document; without it the question is for several files. */
async function askPrint(at, title, extra) {
  const [printers, press] = await Promise.all([call('printers'), at && call('print_press', { doc: S.doc.id })]);
  const make = (v) => {
    const why = wrong(v);
    if (why) throw new Error(why);
    return planOf(v, pagesOf(v, at ?? { n: 1e5, loose: true }));
  };
  const view = at && sheetView(make);
  const wish = press && wishOf(press);
  const notes = [
    wish?.say,
    !printers.length && 'No printer is set up on this computer. The sheets can be saved as a PDF.',
    press?.coarse && 'The author of this PDF only allows printing it as a coarse picture.',
  ].filter(Boolean).join(' ');
  let [box, now] = [];
  let other = false;
  const v = await askForm({
    title, ok: 'Print', wide: at ? 'previewed print' : 'wide print', fields: fieldsOf(printers, at, wish),
    extra: [view?.el, extra, presets(() => box, () => now), notes && h('p', { class: 'small' }, notes), at && h('div', { class: 'row' }, button({ class: 'plain', icon: 'print', text: `Print with ${VIEWER} instead…`, title: `Opens a copy in ${VIEWER}`, onclick: () => { other = true; box.close(); } }))].filter(Boolean),
    check: (x) => { try { make(x); } catch (e) { return e.message; } return null; },
    change(x, d) {
      [box, now] = [d, x];
      d.querySelector('footer .primary').textContent = x.printer === FILE ? 'Save…' : 'Print';
      view?.update(x);
    },
  }).catch((e) => { if (e === CANCELLED && other) return null; throw e; });
  if (v) {
    // What only this file asked for is no habit of the person.
    const [habits, had] = [manner(v), prefs.get('print', {})];
    for (const [k, x] of Object.entries(wish?.set ?? {})) if (habits[k] === x) habits[k] = had[k];
    prefs.set('print', habits);
  }
  return v;
}

/** Sends the sheets of one document. `step` shows how far it is. */
async function send(doc, v, pages, { path, title }, step, stopped) {
  const order = path ? null : { printer: v.printer, title, copies: v.copies, collate: v.collate };
  const steps = await call('print_start', { doc, plan: planOf(v, pages), order, path, dpi: v.picture ? v.dpi : null });
  for (let i = 0; i < steps; i++) {
    if (stopped()) throw CANCELLED;
    step(i, steps);
    await call('print_step', { doc });
  }
}

async function print() {
  const { doc } = S;
  const at = place();
  const v = await askPrint(at, 'Print');
  if (!v) {
    await call('print', { doc: doc.id });
    toast(`A copy opens in ${VIEWER}. Print it from there.`);
    return;
  }
  const path = v.printer === FILE ? await pickSave('pdf', `${bare(doc.info.name)} sheets.pdf`) : null;
  if (v.printer === FILE && !path) return;
  try {
    await progress('Printing', (step, stopped) => send(doc.id, v, pagesOf(v, at), { path, title: doc.info.name }, (i, n) => step(i, n, n > 1 ? `Sheet ${Math.min(i + 1, n)} of ${n}` : 'Making the sheets…'), stopped));
  } finally { await call('print_drop'); }
  toast(path ? `Saved as ${fileName(path)}.` : `Sent to ${v.printer.replace(/_/g, ' ')}.`);
}

/** Prints several files with the same settings, one job for each. */
async function printFiles() {
  const files = await pickFiles('pdf', true);
  if (!files.length) return;
  const list = h('ol', { class: 'files', 'aria-label': 'Files' });
  const fill = () => list.replaceChildren(...files.map((f, i) => h('li', { title: f }, h('span', {}, fileName(f)), button({ icon: 'close', label: 'Leave out', disabled: files.length === 1, onclick: () => { files.splice(i, 1); fill(); } }))));
  fill();
  const more = button({ icon: 'plus', text: 'Add files…', class: 'plain', onclick: safely(async () => { files.push(...await pickFiles('pdf', true)); fill(); }) });
  const v = await askPrint(null, 'Print several files', h('div', {}, list, more));
  const folder = v.printer === FILE ? await pickFolder() : null;
  if (v.printer === FILE && !folder) return;
  const results = [];
  await progress('Printing', async (step, stopped) => {
    for (const [k, path] of files.entries()) {
      if (stopped()) break;
      let id;
      try {
        step(k, files.length, `${k + 1} of ${files.length}: ${fileName(path)}`);
        const info = await withPassword('open', { path });
        id = info.id;
        const pages = pagesOf(v, { n: info.pages.length, loose: true });
        if (!pages.length) throw new Error('It has none of these pages.');
        const to = folder && await call('free_name', { folder, name: `${bare(path)} sheets.pdf` });
        await send(id, v, pages, { path: to, title: info.name }, () => {}, stopped);
        results.push({ path, ok: true, text: to ? `Saved as ${fileName(to)}` : `Sent, ${plural(pages.length, 'page')}` });
      } catch (e) {
        if (e === CANCELLED && stopped()) break;
        results.push({ path, text: e === CANCELLED ? 'Left out, because its password was not typed.' : e.message });
      } finally {
        await call('print_drop');
        if (id) await call('close', { doc: id });
      }
    }
  });
  for (const path of files.slice(results.length)) results.push({ path, text: 'Not printed, because you stopped.' });
  const good = results.filter((r) => r.ok).length;
  await dialog({
    title: `${good} of ${plural(results.length, 'file')} ${folder ? 'saved' : 'sent'}`, wide: true,
    body: h('ul', { class: 'files results' }, results.map((r) => h('li', { class: r.ok ? 'good' : 'bad' }, icon(r.ok ? 'check' : 'close'), h('span', { title: r.path }, h('b', {}, fileName(r.path)), h('small', {}, r.text))))),
    actions: [{ text: 'Close', value: 'ok', primary: true }],
  });
}

// ---- Mail

async function sendMail() {
  const at = place();
  const v = await askForm({
    title: 'Send by email', ok: 'New Message…', check: complaint((x) => pagesOf(x, at)),
    note: `“${S.doc.info.name}” is attached to a new message in your mail program, as it is now, with changes that are not saved yet. Nothing is sent before you send it there.`,
    fields: [{ id: 'subject', label: 'Subject', value: bare(S.doc.info.name) }, ...pageFields(at)],
  });
  const all = v.which === 'all' && !v.parity;
  await call('mail', { doc: S.doc.id, pages: all ? null : pagesOf(v, at), subject: v.subject });
  toast('A new message opens in your mail program.');
}

// ---- Pages of the web

async function fromWeb() {
  const last = prefs.get('web', {});
  const v = await askForm({
    title: 'PDF from a web page', ok: 'Make PDF', note: 'The page is loaded once, from this address and from those it uses itself. You are not signed in there, so it can look different from what your browser shows.',
    fields: [
      { id: 'url', label: 'Address', placeholder: 'https://example.com/page' },
      { id: 'paper', label: 'Paper', type: 'select', options: Object.entries(PAPERS).map(([k, [t]]) => [k, t]), value: last.paper ?? (INCH ? 'letter' : 'a4') },
      { id: 'w', label: `Width (${UNIT})`, type: 'number', min: toUnit(144), max: toUnit(14400), step: 'any', value: last.w ?? toUnit(420), when: (x) => x.paper === 'own' },
      { id: 'h', label: `Height (${UNIT})`, type: 'number', min: toUnit(144), max: toUnit(14400), step: 'any', value: last.h ?? toUnit(595), when: (x) => x.paper === 'own' },
      { id: 'turned', label: 'Sideways', type: 'check', value: last.turned },
      { id: 'margin', label: `Margin (${UNIT})`, type: 'number', min: 0, max: toUnit(200), step: 'any', value: last.margin ?? toUnit(INCH ? 36 : 34.02) },
      { id: 'links', label: 'Links', type: 'select', options: [['keep', 'Keep them'], ['drop', 'Leave them out']], value: last.links ?? 'keep' },
      { id: 'background', label: 'Colours and pictures behind the text', type: 'check', value: last.background ?? true },
    ],
    check: (x) => (!x.url.trim() ? 'Type the address of the page.' : x.paper === 'own' && (!x.w || !x.h) ? 'Type the width and the height of the paper.' : null),
  });
  const to = await askApp('web_place', { url: v.url });
  if (to.own && !(await dialog({
    title: 'This address is in your own network', body: [`${to.url} is on this computer or on another one near you, not on the internet.`, 'Go on only if you typed it yourself and know what is there.'],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Open It', value: 'ok', primary: true }],
  }))) return;
  const { url, turned, ...rest } = v;
  prefs.set('web', { ...rest, turned });
  let [w, hh] = paperOf(v);
  if (turned) [w, hh] = [hh, w];
  const page = await progress('PDF from a web page', async (step, stopped) => {
    step(0, 0, `Opening ${to.url}`);
    const work = askApp('web_page', { ask: { url: to.url, w, h: hh, margin: toPt(v.margin), background: v.background, own: to.own } });
    let over = false;
    work.catch(() => {}).finally(() => { over = true; });
    while (!over) {
      await new Promise((r) => { setTimeout(r, 100); });
      if (stopped()) { await askApp('web_stop'); await work.catch(() => {}); throw CANCELLED; }
    }
    return work;
  });
  const info = await call('web_open', { path: page.path, title: page.title || to.host, links: v.links === 'keep' });
  emit('new-doc', info);
  toast(`The new PDF has ${plural(info.pages.length, 'page')}. It is not saved yet.`);
}

feature({ id: 'web-page', group: 'Convert', title: 'Web page', text: 'Make a PDF of a page of the web.', icon: 'webpdf', run: fromWeb, always: true });
feature({ id: 'send-mail', group: 'Share', title: 'Send by email', text: 'Start a message in your mail program with this PDF attached.', icon: 'mail', run: sendMail });
feature({ id: 'print', group: 'Share', title: 'Print', text: 'Choose pages, paper and layout, and see the sheets before they are printed.', icon: 'print', run: print });
feature({ id: 'print-files', group: 'Share', title: 'Print files', text: 'Print several PDFs with the same settings.', icon: 'printfiles', run: printFiles, always: true });
