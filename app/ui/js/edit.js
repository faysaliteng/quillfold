// The Edit tool: opening paragraphs, the Format panel for text and objects, and the tools that add text and pictures.
import { align, apply, choose, chooseLater, chosen, clearPick, copyPick, distribute, duplicate, filter, follow, hit, hooks, pastePick, pick, reachAlso, removePick, reorder, rotation, setRect, setShape, slide, turnAll, union, viewOf } from './arrange.js';
import { makeBox } from './box.js';
import { FOOT, carryOn, link, unlink } from './flow.js';
import { SIGNS, signOf } from './layout.js';
import { call, pickFiles, pickSave } from './host.js';
import { addCommands } from './ribbon.js';
import { Editor, LINKED, editor, newStyle, prepare, read } from './rich.js';
import { S, hint, redecorate, refreshBar, setTool, setUnfinished, settle, swatch, tools } from './tools.js';
import { $, button, clamp, emit, h, icon, isMac, on, popupMenu, prefs, report, safely, toast } from './ui.js';

// ---- Small controls of the panel

const cap = (text, ...nodes) => h('label', { class: 'cap' }, h('span', {}, text), nodes);
export const row = (label, ...nodes) => h('div', { class: 'tools', role: 'group', 'aria-label': label }, nodes.flat().filter(Boolean));
const tool = (name, label, run, o = {}) => button({ icon: name, label, title: o.title ?? label, pressed: o.pressed, disabled: o.disabled, onclick: safely(run) });
const wide = (name, text, run, o = {}) => button({ icon: name, text, title: o.title, class: `fill ${o.class ?? ''}`, disabled: o.disabled, pressed: o.pressed, onclick: safely(run) });
/** A number with its name. Empty while the chosen things differ. */
export function amount(label, value, { min, max, step = 1, unit, digits = 1 }, change) {
  const show = value == null ? '' : +(+value).toFixed(digits);
  const el = h('input', { type: 'number', 'aria-label': label, value: show, min, max, step, placeholder: value == null ? '—' : null, onchange: safely(async (e) => {
    // What is not a number is put back.
    if (e.target.value === '') { e.target.value = show; return; }
    const v = clamp(+e.target.value, min, max);
    e.target.value = v;
    if (v !== show) await change(v);
  }) });
  el.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); el.blur(); } });
  return cap(label, unit ? h('span', { class: 'unit' }, el, h('small', {}, unit)) : el);
}
const hex = (c) => '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');
const COLOURS = [['#000000', 'Black'], ['#5f6368', 'Grey'], ['#b3261e', 'Red'], ['#d9632a', 'Orange'], ['#e3a008', 'Yellow'], ['#2e7d32', 'Green'], ['#14666b', 'Teal'], ['#1f5fbf', 'Blue'], ['#6a3fb5', 'Purple'], ['#ffffff', 'White']];
/** Colours to pick from, and any other. `none` adds a choice without a colour. */
export function colours(label, value, change, none) {
  const pickOne = safely(async (v) => change(v && [1, 3, 5].map((i) => parseInt(v.slice(i, i + 2), 16))));
  const now = value && hex(value);
  return h('div', { class: 'colours', role: 'group', 'aria-label': label },
    h('span', { class: 'cap-text' }, label),
    none && h('button', { type: 'button', class: 'no-colour', title: none, 'aria-label': none, 'aria-pressed': String(value === null), onclick: () => pickOne(null) }),
    COLOURS.map(([c, name]) => h('button', { type: 'button', title: name, 'aria-label': `${label}: ${name}`, 'aria-pressed': String(c === now), style: { background: c }, onclick: () => pickOne(c) })),
    h('input', { type: 'color', title: 'Another colour', 'aria-label': `${label}: another colour`, value: now ?? '#000000', onchange: (e) => pickOne(e.target.value) }));
}

// ---- Choosing a font

let families = null;
const askFonts = () => { families ??= call('fonts').catch((e) => { families = null; throw e; }); return families; };
const fontUsed = () => prefs.get('fonts-used', []);
function fontMenu(anchor, now, change) {
  const search = h('input', { type: 'search', placeholder: 'Search fonts', 'aria-label': 'Search fonts' });
  const list = h('div', { class: 'font-list', role: 'listbox', 'aria-label': 'Fonts' });
  const m = h('div', { class: 'menu fonts', popover: 'auto' }, search, list);
  const choice = (f) => h('button', { type: 'button', role: 'option', 'aria-selected': String(f === now), style: { fontFamily: `"${f.replace(/["\\]/g, '')}"` }, onclick: () => {
    m.hidePopover();
    prefs.set('fonts-used', [f, ...fontUsed().filter((x) => x !== f)].slice(0, 5));
    change(f);
  } }, f);
  const fill = safely(async () => {
    const all = await askFonts();
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const fits = all.filter((f) => words.every((w) => f.toLowerCase().includes(w)));
    const used = words.length ? [] : fontUsed().filter((f) => all.includes(f));
    list.replaceChildren(...(used.length ? [h('h3', {}, 'Used last'), ...used.map(choice), h('h3', {}, 'All fonts')] : []), ...fits.map(choice));
    if (!fits.length) list.append(h('p', { class: 'small' }, 'No font has that name.'));
    if (!words.length) list.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' });
  });
  search.addEventListener('input', fill);
  m.addEventListener('keydown', (e) => {
    const all = [search, ...list.querySelectorAll('button')];
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (by) all.at((all.indexOf(document.activeElement) + by) % all.length)?.focus();
    else if (e.key === 'Enter' && e.target === search) list.querySelector('button')?.click();
    else return;
    e.preventDefault();
  });
  m.addEventListener('toggle', (e) => { if (e.newState === 'closed') m.remove(); });
  document.body.append(m);
  m.showPopover();
  const r = anchor.getBoundingClientRect();
  m.style.left = `${clamp(r.left, 6, innerWidth - m.offsetWidth - 6)}px`;
  m.style.top = `${Math.min(r.bottom + 4, innerHeight - m.offsetHeight - 6)}px`;
  search.focus();
  fill();
}

// ---- Changing paragraphs that are chosen but not open

/** Editors that stay out of sight, one for each chosen paragraph. */
let behind = null;
const stamp = () => (pick ? JSON.stringify([S.doc.id, S.doc.pages.indexOf(pick.page), pick.page.ver, chosen('text').map((i) => i.id)]) : '');
function quietly() {
  const texts = chosen('text').filter((i) => !i.locked);
  if (!texts.length) return null;
  const key = stamp();
  if (behind?.key === key) return behind.list;
  const mine = (behind = { key, list: null });
  const pv = viewOf(pick.page);
  Promise.all(texts.map(async (i) => {
    const e = new Editor(pv, { ids: [i.id], sheet: await read(pv, [i.id]) }, { quiet: true });
    e.rect = i.rect;
    return e;
  })).then((list) => { if (behind === mine) { mine.list = list; refreshBar(); } }, report);
  return null;
}
/** Runs a change on the open text, or on every chosen paragraph as one step. */
async function change(fn) {
  if (editor) return fn(editor);
  const list = behind?.list;
  if (!list) return;
  const { page } = pick;
  const pv = viewOf(page);
  const others = pick.items.filter((i) => i.kind !== 'text' || i.locked);
  const rects = [];
  // Numbers may change with each step, so paragraphs are done from the last to the first.
  let join = false;
  for (const e of [...list].sort((a, b) => b.ids[0] - a.ids[0])) {
    await fn(e);
    if (!e.changed) { rects.push(e.rect); continue; }
    e.join = join;
    if (!(await e.finish())) break;
    join = true;
    rects.push(nearest(await S.doc.get('blocks', pv.i), e.rect)?.rect);
  }
  behind = null;
  chooseLater(page, [...others, ...rects.filter(Boolean).map((rect) => ({ kind: 'text', rect }))]);
}
/** The paragraph that is at a place now. */
export function nearest(blocks, r) {
  const far = (b) => Math.hypot(b.rect.x + b.rect.w / 2 - r.x - r.w / 2, b.rect.y - r.y);
  return blocks.reduce((best, b) => (!best || far(b) < far(best) ? b : best), null);
}

// ---- The panel for text

const ALIGN = [['left', 'alignleft', 'Left'], ['center', 'aligncenter', 'Centre'], ['right', 'alignright', 'Right'], ['both', 'alignboth', 'Both edges']];
const key = (k) => (isMac ? `⌘${k}` : `Ctrl+${k}`);
function fontSection(now, set, script) {
  const fontName = now.family ?? 'Several fonts';
  const toggle = (k, name, label) => tool(name, label, () => set((n) => ({ [k]: !n[k] })), { pressed: !!now[k] });
  return ['Font', [
    h('button', { type: 'button', class: 'font-name', title: 'Font', 'aria-label': `Font: ${fontName}`, 'aria-haspopup': 'listbox', onclick: (e) => fontMenu(e.currentTarget, now.family, (family) => set({ family })) }, h('span', {}, fontName), icon('down')),
    h('div', { class: 'pair' }, amount('Size', now.size, { min: 1, max: 500, step: 0.5, unit: 'pt' }, (size) => set({ size })),
      row('Size', tool('smallertext', 'Smaller', () => set(({ size }) => ({ size: Math.max(1, Math.round(size - (size > 24 ? 2 : 1))) })), { disabled: !now.size }), tool('largertext', 'Larger', () => set(({ size }) => ({ size: Math.min(500, Math.round(size + (size >= 24 ? 2 : 1))) })), { disabled: !now.size }))),
    row('Style', toggle('bold', 'bold', `Bold (${key('B')})`), toggle('italic', 'italic', `Italic (${key('I')})`), script && [
      toggle('under', 'underline', `Underline (${key('U')})`), toggle('strike', 'strikeout', 'Strike through'),
      tool('raised', 'Raised', () => script(true), { pressed: now.raised }), tool('lowered', 'Lowered', () => script(false), { pressed: now.lowered })]),
    colours('Colour', now.color ?? undefined, (color) => set({ color })),
  ]];
}
/** Text that begins at one side begins at the other one when it is turned around. */
const turned = (rtl) => (p) => ({ rtl, align: !!p.rtl === rtl ? p.align : { left: 'right', right: 'left' }[p.align] ?? p.align });
function liveText(now) {
  const set = (c) => change((e) => e.style(c));
  const format = (c) => change((e) => e.format(c));
  const tight = Math.round(now.textSize ?? 12) / 10;
  const list = (kind) => () => format({ list: now.list === kind ? null : kind, num: undefined, sign: prefs.get('list-signs', {})[kind] });
  // The next list looks the same.
  const signed = (sign) => { prefs.set('list-signs', { ...prefs.get('list-signs', {}), [now.list]: sign }); return format({ sign }); };
  return [
    fontSection(now, set, (up) => change((e) => e.script(up))),
    ['Paragraph', [
      row('Align', ALIGN.map(([k, name, label]) => tool(name, label, () => format({ align: k }), { pressed: now.align === k }))),
      row('Direction', [[false, 'ltr', 'Left to right'], [true, 'rtl', 'Right to left']].map(([rtl, name, label]) => tool(name, label, () => format(turned(rtl)), { pressed: now.rtl === rtl }))),
      row('Lists', tool('bullets', 'Bullets', list('bullet'), { pressed: now.list === 'bullet' }), tool('numbers', 'Numbers', list('number'), { pressed: now.list === 'number' }),
        tool('outdent', 'Indent less', () => format((p) => ({ left: Math.max(0, p.left - 18) }))), tool('indent', 'Indent more', () => format((p) => ({ left: p.left + 18 })))),
      now.list && row('In front of each entry', Object.keys(SIGNS[now.list]).map((k) => button({ text: signOf(now.list, k), class: 'sign', title: `${now.list === 'number' ? 'Numbers' : 'Bullets'} like ${signOf(now.list, k)}`, pressed: now.sign === k, onclick: safely(() => signed(k)) }))),
      now.list === 'number' && amount('Begin with', now.from, { min: 1, max: 9999, digits: 0 }, (from) => { let first = true; return format(() => { const c = { num: first ? from : undefined }; first = false; return c; }); }),
      h('div', { class: 'pair' }, amount('Indent', now.left, { min: 0, max: 400, unit: 'pt' }, (left) => format({ left })), amount('First line', now.first, { min: -200, max: 400, unit: 'pt' }, (first) => format({ first }))),
    ]],
    ['Spacing', [
      h('div', { class: 'pair' },
        amount('Lines', now.k, { min: 0.6, max: 5, step: 0.1, unit: '×', digits: 2 }, (k) => format({ k })), amount('Before paragraph', now.before, { min: -20, max: 200, unit: 'pt' }, (before) => format({ before })),
        amount('Letters', now.track, { min: -tight, max: 40, step: 0.1, unit: 'pt' }, (track) => set({ track })), amount('Words', now.space, { min: Math.round(-6 * tight) / 10, max: 60, step: 0.5, unit: 'pt' }, (space) => set({ space })),
        amount('Letter width', now.wide, { min: 30, max: 300, step: 5, unit: '%', digits: 0 }, (v) => set({ wide: v / 100 }))),
    ]],
  ];
}
const editing = () => ['Text', [
  h('div', { class: 'pair' }, button({ class: 'primary', text: 'Apply', title: `Apply (${isMac ? 'Command' : 'Ctrl'}-Enter)`, onclick: () => editor?.finish() }), button({ text: 'Cancel', title: 'Cancel (Escape)', onclick: () => editor?.close() })),
]];
function boxSection() {
  const texts = chosen('text').filter((i) => !i.locked);
  const turn = (by) => () => change((e) => e.turnTo(e.turn + by));
  return ['Text box', [
    h('div', { class: 'pair' }, amount('Turn by', 0, { min: -180, max: 180, step: 5, unit: '°' }, (v) => change((e) => e.turnTo(e.turn + v))), row('Turn', tool('left', 'Turn left', turn(-90)), tool('right', 'Turn right', turn(90)))),
    editor ? wide('cutbox', 'Split at the caret', () => editor.splitBox(), { title: 'The text after the caret becomes a box of its own' })
      : [wide('joinbox', 'Join as one paragraph', () => join(true), { disabled: texts.length < 2, title: 'Choose several paragraphs first, with Shift' }), wide('linkbox', 'Join as one box', () => join(false), { disabled: texts.length < 2, title: 'The paragraphs stay apart but move and wrap together' })],
  ]];
}
/** Gives the paragraphs of the chosen boxes, or even their lines, boxes of their own. */
const takeApart = (lines) => () => (behind?.list?.some((e) => e.layout.flows) ? toast(LINKED) : change((e) => { if ((lines ? e.layout.rows() : e.layout.pars).length > 1) e.layout.apart(lines); }));
function joinSection() {
  const texts = chosen('text').filter((i) => !i.locked);
  const list = texts.length ? quietly() : null;
  const far = (pick?.far ?? []).flatMap((f) => f.items).length;
  const count = texts.length + far;
  const most = (get) => Math.max(0, ...(list ?? []).map(get));
  return ['Text boxes', [
    h('p', { class: 'small' }, count ? `${count} text ${count === 1 ? 'box is' : 'boxes are'} chosen${far ? ' on several pages' : ''}. Click a box to add it or to leave it out.` : 'Click the text boxes that belong together, or drag a frame around them.'),
    wide('joinbox', 'Join as one paragraph', () => join(true), { disabled: !!far || texts.length < 2, title: 'The words run on from one box into the next' }),
    wide('linkbox', 'Link as one box', () => join(false), { disabled: !!far || texts.length < 2, title: 'The paragraphs stay apart but move and wrap together' }),
    wide('unlinkbox', 'Unlink the paragraphs', takeApart(false), { disabled: most((e) => e.layout.pars.length) < 2, title: 'Every paragraph becomes a box of its own' }),
    wide('linesbox', 'Split into lines', takeApart(true), { disabled: most((e) => e.layout.rows().length) < 2, title: 'Every line becomes a box of its own' }),
    h('span', { class: 'cap-text' }, 'Over several pages'),
    wide('flowbox', 'Let the text run on', flowOn, { disabled: !far, title: 'Choose a box on each page. What has no room in one box goes on in the next' }),
    wide('stopbox', 'Stop running on', () => stopFlow(list.find((e) => e.layout.flows)), { disabled: !!far || !most((e) => (e.layout.flows ? 1 : 0)), title: 'Every box keeps the words that are in it now' }),
  ]];
}
/** Links the chosen boxes of several pages, in the order of the pages. */
async function flowOn() {
  const list = [pick, ...pick.far].map(({ page, items }) => {
    const all = [...items].sort((a, b) => a.rect.y - b.rect.y || a.rect.x - b.rect.x);
    return { page: S.doc.pages.indexOf(page), ids: all.map((i) => i.id), w: Math.max(...all.map((i) => i.rect.x + i.rect.w)) - all[0].rect.x };
  }).sort((a, b) => a.page - b.page);
  await link(list);
  behind = null;
  clearPick();
  toast(`The text now runs on over ${list.length} pages. Change it in one box, and the others follow.`);
}
async function stopFlow(e) {
  const [flow] = e.layout.flows;
  behind = null;
  clearPick();
  await unlink(flow);
  toast('Every box now stands for itself.');
}
/** Makes one text box of several. */
async function join(unite) {
  const { page } = pick;
  const pv = viewOf(page);
  const list = chosen('text').filter((i) => !i.locked).sort((a, b) => a.rect.y - b.rect.y || a.rect.x - b.rect.x);
  if (list.some((i) => Math.abs(i.block.angle - list[0].block.angle) > 1)) return toast('Only text with the same direction can be joined.');
  const ids = list.map((i) => i.id);
  const sheet = await read(pv, ids);
  if (sheet.lines.some((l) => l.note?.includes('"c":'))) return toast(LINKED);
  const e = new Editor(pv, { ids, sheet }, { quiet: true });
  // The widest of them decides where lines end.
  if (Math.abs(list[0].block.angle) < 1) e.layout.w = Math.max(e.layout.w, ...list.map((i) => i.rect.x + i.rect.w - list[0].rect.x));
  if (unite) e.layout.unite(); else e.layout.noted = true;
  e.rect = union(list.map((i) => i.rect));
  if (!(await e.finish())) return;
  behind = null;
  const now = nearest(await S.doc.get('blocks', pv.i), { ...list[0].rect, w: e.rect.w });
  if (now) chooseLater(page, [{ kind: 'text', rect: now.rect }]);
}

// ---- The panel for objects

const say = (o) => ({ page: S.doc.pages.indexOf(pick.page), ...o });
/** Runs a change that leaves the chosen things where they are. */
async function keep(cmd, args) {
  chooseLater(pick.page, pick.items.map((i) => ({ kind: i.kind, id: i.id, rect: i.rect })));
  await S.doc.run(cmd, say(args), { pages: [say().page] });
}
const tan = (deg) => Math.tan((clamp(deg, -75, 75) * Math.PI) / 180);
const EDGES = [['left', 'alignl', 'left edges'], ['center', 'alignc', 'centres, side to side'], ['right', 'alignr', 'right edges'], ['top', 'alignt', 'top edges'], ['middle', 'alignm', 'middles, up and down'], ['bottom', 'alignb', 'bottom edges']];
/** What the panel holds while nothing is chosen, so that one sees what there is. */
const NOTHING = [{ kind: 'image', id: -1, rect: { x: 0, y: 0, w: 2, h: 2 }, alpha: 1, clip: '' }];
function asleep(sections) {
  for (const n of sections.flatMap((s) => s[1]).flat(3)) for (const el of n?.querySelectorAll?.('button, input, select') ?? []) {
    if (el.dataset.awake) continue;
    el.disabled = true;
    if (el.type === 'number') Object.assign(el, { value: '', placeholder: '' });
    if (el.ariaPressed) el.ariaPressed = 'false';
  }
  // A button that is not inside of anything.
  for (const n of sections.flatMap((s) => s[1]).flat(3)) if (n?.matches?.('button')) n.disabled = true;
  return sections;
}
function centre(how) {
  const { w, h: hh } = pick.page;
  const r = union(pick.items.map((i) => i.rect));
  return apply(() => slide(how === 'down' ? 0 : w / 2 - r.x - r.w / 2, how === 'across' ? 0 : hh / 2 - r.y - r.h / 2));
}
const CENTRE = [['across', 'centerx', 'side to side'], ['down', 'centery', 'up and down'], ['both', 'centerpage', 'both ways']];
const CLIPS = [['circle', 'round', 'Circle'], ['ellipse', 'circle', 'Ellipse'], ['rect', 'square', 'Rectangle'], ['polygon', 'polygon', 'Polygon'], ['polyline', 'polyline', 'Connected lines'], ['curve', 'curve', 'Free curve']];
/** Shows all of the chosen objects again. */
async function unclip() {
  const { page, items } = pick;
  const pv = viewOf(page);
  const ids = items.filter((i) => i.kind !== 'text').map((i) => i.id);
  const { left } = await S.doc.run('unclip_objects', say({ ids }), { pages: [pv.i] });
  const now = await S.doc.get('objects', pv.i);
  chooseLater(page, items.map((i) => ({ kind: i.kind, id: i.id, rect: i.kind === 'text' ? i.rect : now.find((o) => o.id === i.id)?.rect ?? i.rect })));
  if (left) toast('A part is still hidden by a clipping that belongs to a group in the file. That one has to stay.');
}
function clipSection(objects) {
  const loose = objects.some((o) => o.clip === 'loose');
  const why = objects.every((o) => o.kind === 'shading') ? 'The clipping of a shading is its shape, so it stays.'
    : objects.some((o) => o.clip === 'fixed') ? `${loose ? 'One' : 'This'} clipping belongs to a group in the file. Other things need it, so it cannot be removed.` : null;
  return ['Clipping', [
    row('Clip to a shape', CLIPS.map(([k, name, label]) => tool(name, `Clip to a shape: ${label}`, () => hooks.clip(k)))),
    wide('crop', 'Change clipping…', () => startCrop(viewOf(pick.page), objects[0], true), { disabled: objects.length > 1 || !objects[0].part, title: 'Moves and sizes the shape that decides what can be seen' }),
    wide('unclip', 'Remove clipping', unclip, { disabled: !loose, title: 'Shows all of it again' }),
    why && h('p', { class: 'small' }, why),
  ]];
}
/** Works with nothing chosen, too. */
const pasteTool = (name, label, same) => { const b = tool(name, label, () => pastePick(same), { disabled: !copyPick.has }); b.dataset.awake = copyPick.has ? 'yes' : ''; return b; };
on('copied', refreshBar);
function arrangePanel(items) {
  const objects = items.filter((i) => i.kind !== 'text');
  const mixed = objects.length < items.length;
  const r = union(items.map((i) => i.rect));
  const list = [];
  const [one] = objects;
  if (items.length === 1 && one?.kind === 'image') list.push(['Picture', [h('div', { class: 'pair' }, wide('swapfile', 'Replace…', replacePicture, { title: 'Puts another picture in the same place' }), wide('save', 'Save…', savePicture, { title: 'Saves the picture as a file' })), hooks.outside?.()]]);
  if (items.length === 1 && one?.shape) list.push(shapeSection(one.shape, one.alpha, (c) => setShape(c)));
  if (items.length === 1 && one && !one.shape && one.id >= 0 && (one.filled || one.kind === 'shading')) list.push(paintSection(one));
  list.push(['Arrange', [
    row('Order', tool('tofront', 'Bring to front', () => reorder(true), { disabled: !one }), tool('stepup', 'One step forward', () => reorder(true, true), { disabled: !one }), tool('stepdown', 'One step back', () => reorder(false, true), { disabled: !one }), tool('toback', 'Send to back', () => reorder(false), { disabled: !one }),
      tool('duplicate', `Duplicate (${key('D')})`, duplicate), tool('trash', 'Delete', removePick)),
    row('Clipboard', tool('cut', `Cut (${key('X')})`, () => copyPick(true)), tool('copy', `Copy (${key('C')})`, () => copyPick()), pasteTool('paste', 'Paste what was copied in Quillfold', false), pasteTool('pasteplace', `Paste it in the same place (${isMac ? '⇧⌘V' : 'Ctrl+Shift+V'})`, true)),
    !mixed && row('Turn and mirror', tool('left', 'Turn left', () => turnAll(rotation(-90))), tool('right', 'Turn right', () => turnAll(rotation(90))),
      tool('mirror', 'Mirror left to right', () => turnAll([-1, 0, 0, 1])), tool('flip', 'Mirror top to bottom', () => turnAll([1, 0, 0, -1]))),
    h('div', { class: 'pair' },
      amount('Left', r.x, { min: -5000, max: 15000, unit: 'pt' }, (x) => setRect({ x })), amount('Top', r.y, { min: -5000, max: 15000, unit: 'pt' }, (y) => setRect({ y })),
      !mixed && [r.w > 0.5 && amount('Width', r.w, { min: 1, max: 15000, unit: 'pt' }, (w) => setRect({ w })), r.h > 0.5 && amount('Height', r.h, { min: 1, max: 15000, unit: 'pt' }, (hh) => setRect({ h: hh })),
        amount('Turn by', 0, { min: -360, max: 360, step: 5, unit: '°' }, (deg) => turnAll(rotation(deg)))]),
  ]]);
  const six = (toPage) => EDGES.map(([k, name, label]) => tool(name, `${toPage ? 'To the page' : 'To each other'}: ${label}`, () => align(k, toPage)));
  list.push(['Align', [
    items.length > 1 && [h('span', { class: 'cap-text' }, 'To each other'), row('To each other', six(false)), h('span', { class: 'cap-text' }, 'To the page')], row('To the page', six(true)),
    h('span', { class: 'cap-text' }, 'Centre on the page'), row('Centre on the page', CENTRE.map(([k, name, label]) => tool(name, `Centre on the page: ${label}`, () => centre(k)))),
  ]]);
  list.push(['Distribute', [row('Distribute', tool('spreadx', 'Same room between, side to side', () => distribute(true), { disabled: items.length < 3 }), tool('spready', 'Same room between, up and down', () => distribute(false), { disabled: items.length < 3 })), items.length < 3 && items !== NOTHING && h('p', { class: 'small' }, 'Choose three or more things.')]]);
  if (one) {
    const alphas = new Set(objects.map((o) => Math.round(o.alpha * 100)));
    const alpha = alphas.size === 1 ? [...alphas][0] : 100;
    const said = h('output', {}, `${alpha}%`);
    list.push(['Effect', [
      cap('Opacity', h('span', { class: 'slide' }, h('input', { type: 'range', min: 0, max: 100, value: alpha, 'aria-label': 'Opacity', oninput: (e) => { said.value = `${e.target.value}%`; }, onchange: safely((e) => keep('set_alpha', { ids: objects.map((o) => o.id), alpha: e.target.value / 100 })) }), said)),
      !mixed && h('div', { class: 'pair' }, amount('Lean sideways', 0, { min: -75, max: 75, step: 5, unit: '°' }, (d) => turnAll([1, 0, -tan(d), 1])), amount('Lean upwards', 0, { min: -75, max: 75, step: 5, unit: '°' }, (d) => turnAll([1, -tan(d), 0, 1]))),
      items.length === 1 && wide('crop', one.kind === 'image' ? 'Crop…' : 'Show only a part…', () => startCrop(viewOf(pick.page), one)),
    ]]);
    if (!mixed) list.push(clipSection(objects));
  }
  return list;
}

/** The colours of an area. With a second one they run into each other, straight or from the middle, over as many others as one likes. */
function fillControls(s, set, { none, one }) {
  const more = s.more ?? [];
  const put = (i, v) => set({ more: more.flatMap((m, k) => (k === i ? (v ? [v] : []) : [m])) });
  const add = () => {
    // In the middle of the widest gap, with the colour that is there now.
    const all = [[0, s.fill], ...[...more].sort((a, b) => a[0] - b[0]), [1, s.fill2]];
    const [a, b] = all.slice(1).map((q, i) => [all[i], q]).reduce((x, y) => (y[1][0] - y[0][0] > x[1][0] - x[0][0] + 1e-6 ? y : x));
    return set({ more: [...more, [(a[0] + b[0]) / 2, a[1].map((v, i) => Math.round((v + b[1][i]) / 2))]].sort((p, q) => p[0] - q[0]) });
  };
  return [
    colours('Fill', s.fill, (fill) => set({ fill, ...(!fill && { fill2: null, more: [], radial: false }) }), none),
    s.fill && colours('Second colour', s.fill2, (fill2) => set({ fill2, ...(!fill2 && { more: [], radial: false }) }), one),
    s.fill && s.fill2 && [
      row('How the colours run', tool('blend', 'Straight', () => set({ radial: false }), { pressed: !s.radial }), tool('blendround', 'From the middle', () => set({ radial: true }), { pressed: !!s.radial })),
      !s.radial && amount('Direction', s.angle, { min: -360, max: 360, step: 15, unit: '°' }, (angle) => set({ angle })),
      more.map(([at, c], i) => h('div', { class: 'between' }, swatch(`Colour between ${i + 1}`, c, safely((v) => put(i, [at, v]))), amount(`Place of colour ${i + 1}`, at * 100, { min: 1, max: 99, step: 5, unit: '%', digits: 0 }, (v) => put(i, [v / 100, c])), tool('trash', `Remove colour ${i + 1}`, () => put(i, null)))),
      more.length < 8 && wide('plus', 'Add a colour between', add),
    ],
  ].flat(2);
}
/** The fill of a drawing or a shading that is part of the file. */
function paintSection(one) {
  if (!one.filled) return ['Fill', [h('p', { class: 'small' }, 'The colours of this shading are made in a way that cannot be changed here.')]];
  const now = one.paint ?? { fill: undefined, fill2: null, angle: 0, radial: false, more: [] };
  const set = async (change) => {
    const { page } = pick;
    const paint = { ...now, ...change };
    const i = say().page;
    await S.doc.run('set_paint', { page: i, id: one.id, paint }, { pages: [i] });
    // An area with several colours is a shading from now on. It has the same number.
    const o = (await S.doc.get('objects', i)).find((x) => x.id === one.id);
    if (o) chooseLater(page, [{ kind: o.kind, id: o.id, rect: o.rect }]);
    await viewOf(page)?.painted();
  };
  return ['Fill', [fillControls(now, set, { none: null, one: 'One colour only' })]];
}

const DASHES = [['solid', 'Solid'], ['dashed', 'Dashed'], ['dotted', 'Dotted']];
/** The controls for the look of a shape, for one that is chosen and for the next one to be drawn. */
export function shapeSection(s, alpha, set, setAlpha) {
  const open = ['line', 'polyline', 'curve'].includes(s.kind);
  if (s.cover) return ['White-out', [colours('Colour', s.fill, (fill) => set({ fill })), h('p', { class: 'small' }, 'This only covers what is under it. The words are still in the file. Use Redact to remove them.')]];
  return ['Shape', [
    !open && fillControls(s, set, { none: 'No fill', one: 'One colour only' }),
    colours(open ? 'Line' : 'Border', s.border, (border) => set({ border }), open ? null : 'No border'),
    s.border && h('div', { class: 'pair' }, amount('Thickness', s.width, { min: 0.1, max: 100, step: 0.5, unit: 'pt' }, (width) => set({ width })),
      cap('Pattern', h('select', { 'aria-label': 'Pattern', onchange: safely((e) => set({ dash: e.target.value })) }, DASHES.map(([v, t]) => h('option', { value: v, selected: v === s.dash }, t))))),
    s.kind === 'rounded' && amount('Corners', s.radius, { min: 0, max: 500, unit: 'pt' }, (radius) => set({ radius })),
    open && h('div', { class: 'pair' }, wide('arrowstart', 'At the start', () => set({ start: !s.start }), { pressed: !!s.start, title: 'Arrow head at the start' }), wide('arrow', 'At the end', () => set({ end: !s.end }), { pressed: !!s.end, title: 'Arrow head at the end' })),
    setAlpha && amount('Opacity', alpha * 100, { min: 5, max: 100, step: 5, unit: '%', digits: 0 }, (v) => setAlpha(v / 100)),
  ]];
}

async function replacePicture() {
  const [path] = await pickFiles('picture');
  if (path) await keep('replace_picture', { id: pick.items[0].id, path });
}
async function savePicture() {
  const args = { doc: S.doc.id, ...say({ id: pick.items[0].id }) };
  const kind = await call('object_picture', args);
  const path = await pickSave(kind === 'jpg' ? 'jpeg' : 'png', `picture.${kind}`);
  if (!path) return;
  await call('object_picture', { ...args, path });
  toast('Picture saved.');
}

// ---- Cropping

let crop = null;
/** `clip`: moves and sizes the clipping that is there, instead of cutting more away. */
async function startCrop(pv, item, clip = false) {
  if (!(await settle())) return;
  const r = clip ? union([item.whole, item.part]) : item.rect;
  const [x, y] = clip ? [r.x, r.y] : [Math.max(r.x, 0), Math.max(r.y, 0)];
  const full = { x, y, w: Math.min(r.x + r.w, clip ? Infinity : pv.page.w) - x, h: Math.min(r.y + r.h, clip ? Infinity : pv.page.h) - y };
  const start = clip ? item.part : full;
  const box = makeBox(pv, start, { class: 'cropping', label: clip ? 'Clipping. Drag it or its corners. Enter applies.' : 'Part to keep. Drag the corners. Enter crops.', resize: true, free: true, move: async (to) => {
    const [x0, y0] = [clamp(to.x, x, x + full.w - 2), clamp(to.y, y, y + full.h - 2)];
    crop.rect = { x: x0, y: y0, w: Math.max(2, Math.min(to.x + to.w, x + full.w) - x0), h: Math.max(2, Math.min(to.y + to.h, y + full.h) - y0) };
  } });
  box.addEventListener('keydown', (e) => { if (e.key === 'Enter') safely(endCrop)(true); else if (e.key === 'Escape') endCrop(false); else return; e.preventDefault(); e.stopPropagation(); });
  // All of the object, so that one sees how far the clipping can go.
  const all = clip && h('div', { class: 'part', style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } });
  crop = { pv, item, clip, rect: start, el: h('div', { class: 'crop-area' }, all, box) };
  pv.over.replaceChildren();
  pv.live.append(crop.el);
  box.focus({ preventScroll: true });
  setUnfinished(() => endCrop(true).then(() => true, (e) => { report(e); return false; }));
  refreshBar();
}
async function endCrop(yes) {
  const { pv, item, rect, el, clip } = crop;
  crop = null;
  setUnfinished(null);
  el.remove();
  if (yes) {
    chooseLater(pv.page, [{ kind: item.kind, id: item.id, rect }]);
    if (clip) await S.doc.run('move_clip', { page: pv.i, id: item.id, to: rect }, { pages: [pv.i] });
    else await S.doc.run('crop_object', { page: pv.i, id: item.id, keep: rect }, { pages: [pv.i] });
    if (clip) {
      const now = (await S.doc.get('objects', pv.i)).find((o) => o.id === item.id);
      if (now) chooseLater(pv.page, [{ kind: now.kind, id: now.id, rect: now.rect }]);
      await pv.painted();
    }
  } else choose(pv, [item]);
  refreshBar();
}
on('active', () => { crop?.el.remove(); crop = null; });

// ---- Opening paragraphs

let opening = false;
hooks.busy = () => !!crop || opening;
const same = (a, b) => Math.abs(a.x - b.x) < 3 && Math.abs(a.y - b.y) < 3;
hooks.openText = safely(async (pv, block, at) => {
  if (opening || !(await settle())) return;
  opening = true;
  try {
    // The page may just have been changed by the text that was open before.
    const now = await S.doc.get('blocks', pv.i);
    const b = now[block.id] && same(now[block.id].rect, block.rect) ? now[block.id] : nearest(now, block.rect);
    if (!b?.editable) return;
    const ready = await prepare(pv, [b.id]);
    if (S.tool !== 'edit' || !pv.el.isConnected) return;
    clearPick();
    if (pv.hover) pv.hover.hidden = true;
    const e = new Editor(pv, ready, { click: at && { x: at.clientX, y: at.clientY } });
    e.rect = b.rect;
    e.after = safely(afterEdit);
  } finally { opening = false; }
});

/** If a paragraph has grown over what comes next, offers to push that down, or to go on on another page. */
async function afterEdit(e) {
  const { pv, rect: was } = e;
  if (!was || e.angle || e.turn || !e.layout.text().trim()) return;
  // The document may be closed while this looks at it.
  const { doc } = S;
  if (!doc || doc !== pv.view.doc) return;
  if (e.beyond) await makeRoom(doc, e.beyond.i, e.beyond.was, e.flow, true);
  else await makeRoom(doc, pv.i, { ...was, x: was.x + e.shift.x, y: was.y + e.shift.y }, e.flow);
}
/** Looks at the text on page `i` that was at `at`. `far`: it was changed from another page. */
async function makeRoom(doc, i, at, flow, far) {
  const { rev } = doc.info;
  const page = doc.pages[i];
  const blocks = await doc.get('blocks', i);
  const objects = await doc.get('objects', i);
  if (S.doc !== doc) return;
  const me = nearest(blocks, at);
  if (!me) return;
  const [oldEnd, end] = [at.y + at.h, me.rect.y + me.rect.h];
  if (end < oldEnd + 1) return;
  const column = (r) => Math.min(r.x + r.w, me.rect.x + me.rect.w) - Math.max(r.x, me.rect.x) > 0.25 * Math.min(r.w, me.rect.w);
  const below = [
    ...blocks.filter((b) => b.id !== me.id).map((b) => ({ kind: 'text', id: b.id, rect: b.rect, ok: b.editable, block: b })),
    ...objects.filter((o) => o.rect.h < page.h * 0.5).map((o) => ({ kind: o.kind, id: o.id, rect: o.rect, ok: true })),
  ].filter((t) => t.rect.y > oldEnd - 3 && column(t.rect)).sort((a, b) => a.rect.y - b.rect.y);
  const past = end > page.h - 4;
  if (!past && (!below.length || below[0].rect.y > end + 1)) return;
  // Everything keeps its distance to what is above it, but wide gaps take up some of the push.
  const { size } = me.lines[0];
  let [oldBottom, newBottom] = [oldEnd, end];
  const moves = [];
  for (const t of below) {
    const dy = Math.max(0, newBottom + Math.min(t.rect.y - oldBottom, size * 1.2) - t.rect.y);
    if (dy < 0.5) break;
    moves.push({ t, dy });
    oldBottom = Math.max(oldBottom, t.rect.y + t.rect.h);
    newBottom = Math.max(newBottom, t.rect.y + t.rect.h + dy);
  }
  if (!past && !moves.length) return;
  const where = far ? `The text on page ${i + 1}` : 'This text';
  const covers = `${where} now ${past && !moves.length ? 'goes beyond the end of the page' : 'covers what comes after it'}`;
  if (newBottom > page.h - 4) {
    // The number of a page stays at its foot.
    const last = below.at(-1);
    const before = Math.max(oldEnd, ...below.slice(0, -1).map((t) => t.rect.y + t.rect.h));
    const words = last?.kind === 'text' ? last.block.lines.map((l) => l.text).join(' ').trim() : '';
    const foot = words && last.block.lines.length === 1 && last.rect.y > page.h * 0.88 && last.rect.y > before + size * (/^\D{0,12}\d+\D{0,12}$/.test(words) ? 0.5 : 2) ? last : null;
    const all = moves.filter(({ t }) => t !== foot);
    if (!me.editable || all.some(({ t }) => t.kind !== 'text' || !t.ok || Math.abs(t.block.angle) > 0.5)) return toast(`${covers}, and there is no room below to move that down.`, 'error');
    const texts = [{ id: me.id, lines: me.lines.length, dy: 0 }, ...all.map(({ t, dy }) => ({ id: t.id, lines: t.block.lines.length, dy }))];
    const stop = foot ? foot.rect.y - size : Math.max(page.h - FOOT, Math.min(oldBottom, page.h - 8));
    const top = clamp(Math.min(...blocks.map((b) => b.rect.y)), FOOT, page.h / 4) + size;
    return toast(`${covers}, and the page is full.`, '', { text: 'Go on on a new page', run: safely(async () => {
      if (S.doc !== doc || doc.info.rev !== rev) return;
      await carryOn({ page: i, texts, flow, end: stop - size * 0.25, top });
      toast(`The text goes on on page ${i + 2}.`);
    }) });
  }
  if (moves.some(({ t }) => !t.ok)) return toast(`${covers}.`, 'error');
  toast(`${covers}.`, '', { text: 'Move the rest down', run: safely(async () => {
    if (S.doc !== doc || doc.info.rev !== rev) return;
    const send = (text) => moves.filter(({ t }) => (t.kind === 'text') === text).map(({ t, dy }) => ({ id: t.id, m: slide(0, dy) }));
    await S.doc.run('arrange', { page: i, objects: send(false), moved_texts: send(true), join: true }, { pages: [i] });
  }) });
}

// ---- The tools

const FILTERS = [['all', 'All'], ['text', 'Text'], ['image', 'Pictures'], ['path', 'Shapes'], ['shading', 'Shadings']];
/** Starts the Edit tool in one of its ways. */
export const work = safely(async (mode, now = 'all') => {
  if (S.tool === 'edit' && !(await settle())) return;
  Object.assign(filter, { mode, now });
  if (S.tool === 'edit') { clearPick(); redecorate(); refreshBar(); emit('view'); } else await setTool('edit');
});
const TELLS = {
  all: 'Click words to change them. Drag their edge to move them. Click a picture or a drawing to choose it; hold Shift for several, or drag a frame around them.',
  text: 'Click words to change them. Drag the edge of a text box to move it. Pictures and drawings do not react.',
  objects: 'Click something to choose it, also a text box as a whole. Hold Shift for several, or drag a frame around them. Double-click a text box to change its words.',
};
const chooser = () => ['Choose', [
  filter.mode !== 'text' && row('What a click reaches', FILTERS.map(([k, text]) => button({ text, pressed: filter.now === k, onclick: () => work(filter.mode, k) }))),
  h('p', { class: 'small' }, TELLS[filter.mode]),
  h('div', { class: 'pair' }, wide('text', 'Add text', () => setTool('text')), wide('picture', 'Add picture', addPicture)),
]];
const said = (text) => ['', [hint(text)]];
tools.edit = {
  label: 'Edit', icon: 'edit', title: 'Edit text, pictures and drawings',
  panel() {
    if (crop) return [[crop.clip ? 'Clipping' : 'Crop', [h('p', { class: 'small' }, crop.clip ? 'Drag the clipping or its corners. What lies inside can be seen.' : 'Drag the corners around the part to keep. The rest is hidden, not removed from the file.'), h('div', { class: 'pair' }, button({ class: 'primary', text: crop.clip ? 'Apply' : 'Crop', onclick: safely(() => endCrop(true)) }), button({ text: 'Cancel', onclick: () => endCrop(false) }))]]];
    if (editor) return [editing(), ...liveText(editor.now), boxSection()];
    const items = chosen();
    if (filter.mode === 'join') return [joinSection(), said('Click text boxes to choose them, then join, link or split them on the right.')];
    if (!items.length) {
      const now = { ...newStyle(), align: null, rtl: null, left: null, first: null, k: null, before: null, track: null, space: null, wide: null };
      return [chooser(), ...asleep([...(filter.mode === 'text' || filter.now === 'text' ? liveText(now) : []), ...(filter.mode === 'text' ? [] : arrangePanel(NOTHING))]), said(filter.mode === 'text' ? 'Click words to change them.' : 'Click words to change them, or a picture or drawing to choose it.')];
    }
    const list = [];
    if (items.every((i) => i.kind === 'text' && !i.locked)) {
      const quiet = quietly();
      if (quiet) list.push(...liveText(common(quiet.map((e) => e.now))), boxSection());
    }
    return [...list, ...arrangePanel(items), said(items.length > 1 ? `${items.length} things chosen.` : 'Drag to move. Arrow keys move by one point.')];
  },
  // The frames take a moment to appear. A click before that still opens the text under it.
  press: safely(async (pv, e, { x, y }) => {
    if (editor || pv.things) return;
    e.preventDefault();
    const inside = ({ rect: r }) => x >= r.x && y >= r.y && x <= r.x + r.w && y <= r.y + r.h;
    const b = (await S.doc.get('blocks', pv.i)).filter(inside).sort((p, q) => p.rect.w * p.rect.h - q.rect.w * q.rect.h)[0];
    if (b) await hooks.openText(pv, b, e);
  }),
};
/** What several looks have in common. */
const common = (all) => Object.fromEntries(Object.keys(all[0]).map((k) => [k, all.every((a) => String(a[k]) === String(all[0][k])) ? all[0][k] : typeof all[0][k] === 'boolean' ? false : null]));

tools.text = {
  label: 'Add text', icon: 'text', title: 'Add new text', cursor: 'text',
  panel() {
    if (editor) return [editing(), ...liveText(editor.now), boxSection()];
    const s = newStyle();
    return [fontSection(s, (c) => { prefs.set('text-style', { ...s, ...(typeof c === 'function' ? c(s) : c) }); refreshBar(); }), said('Click where the text should start, or drag a frame for it.')];
  },
  press(pv, e, { x, y }) {
    if (editor) return;
    e.preventDefault();
    const { size } = newStyle();
    const start = (at, w) => settle().then((ok) => ok && new Editor(pv, { at, width: w }));
    const el = h('div', { class: 'frame' });
    let r = null;
    follow(e, (m) => {
      const p = pv.toPoint(m.clientX, m.clientY);
      r = { x: Math.min(x, p.x), y: Math.min(y, p.y), w: Math.abs(p.x - x), h: Math.abs(p.y - y) };
      Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
      pv.live.append(el);
    }, () => { el.remove(); start({ x: r.x, y: r.y + size }, r.w > 20 ? r.w : null); }, () => start({ x, y: clamp(y + size * 0.35, size, pv.page.h - 2) }));
  },
};

// Buttons of the panel leave the caret where it is.
$('props').addEventListener('mousedown', (e) => { if (editor && e.target.closest('button')) e.preventDefault(); });

// ---- A menu under the right mouse button

document.addEventListener('contextmenu', (e) => {
  if (S.tool !== 'edit' || editor || crop || !e.target.closest?.('.page')) return;
  e.preventDefault();
  // The menu is about what is under the pointer.
  const pv = [...S.view.mounted.values()].find((p) => p.el === e.target.closest('.page'));
  const item = pv?.things && hit(pv, pv.toPoint(e.clientX, e.clientY));
  const inside = pick?.page === pv?.page && e.target.closest('.pick');
  if (item && !inside && !chosen().some((i) => i.kind === item.kind && i.id === item.id)) choose(pv, [item]);
  const any = chosen().length > 0;
  const some = chosen().some((i) => i.kind !== 'text');
  const run = safely;
  popupMenu({ getBoundingClientRect: () => ({ left: e.clientX, bottom: e.clientY - 4 }), focus: () => document.querySelector('.pick')?.focus({ preventScroll: true }) }, [
    { text: 'Cut', disabled: !any, run: run(() => copyPick(true)) }, { text: 'Copy', disabled: !any, run: run(() => copyPick()) }, { text: 'Paste what was copied in Quillfold', disabled: !copyPick.has, run: run(() => pastePick()) }, { text: 'Paste it in the same place', disabled: !copyPick.has, run: run(() => pastePick(true)) }, { text: 'Duplicate', disabled: !any, run: run(duplicate) }, null,
    { text: 'Bring to front', disabled: !some, run: run(() => reorder(true)) }, { text: 'One step forward', disabled: !some, run: run(() => reorder(true, true)) }, { text: 'One step back', disabled: !some, run: run(() => reorder(false, true)) }, { text: 'Send to back', disabled: !some, run: run(() => reorder(false)) }, null,
    ...(pick?.items.length === 1 && pick.items[0].kind === 'image' ? [{ text: 'Replace…', run: run(replacePicture) }, { text: 'Edit in another app', run: run(() => hooks.openOutside()) }] : []),
    { text: 'Remove clipping', disabled: !chosen().some((i) => i.clip === 'loose'), run: run(unclip) }, null,
    { text: 'Delete', disabled: !pick, run: run(removePick) },
  ]);
});

// ---- The same in the ribbon

const editing2 = (mode) => () => S.tool === 'edit' && filter.mode === mode;
const none = (n = 1) => () => !!editor || !S.doc || S.tool !== 'edit' || filter.mode === 'join' || chosen().filter((i) => i.kind !== 'text').length < n;
const list = (items) => (el) => popupMenu(el, items().map((i) => i && { ...i, run: safely(i.run) }));
const FACES = { all: 'everything', text: 'edittext', image: 'picture', path: 'shapes', shading: 'shading' };
addCommands({
  'edit-all': { icon: 'edit', label: 'Edit', title: 'Edit text, pictures and drawings', on: editing2('all'), run: () => work('all') },
  'edit-text': { icon: 'edittext', label: 'Edit text', title: 'Only text reacts to clicks', on: editing2('text'), run: () => work('text') },
  'edit-objects': { icon: 'editobjects', label: 'Edit objects', title: 'Choose text boxes, pictures, shapes or shadings to move and change them', on: editing2('objects'),
    menu: list(() => FILTERS.map(([k, text]) => ({ text, icon: FACES[k], on: editing2('objects')() && filter.now === k, run: () => work('objects', k) }))) },
  'edit-join': { icon: 'editjoin', label: 'Link and join text', title: 'Join, link, split and unlink text boxes', on: editing2('join'), run: () => work('join') },
  'object-order': { icon: 'tofront', label: 'Order', title: 'What lies in front', off: none(), menu: list(() => [{ text: 'Bring to front', run: () => reorder(true) }, { text: 'One step forward', run: () => reorder(true, true) }, { text: 'One step back', run: () => reorder(false, true) }, { text: 'Send to back', run: () => reorder(false) }]) },
  'object-align': { icon: 'alignl', label: 'Align', title: 'Line up what is chosen', off: none(), menu: list(() => [
    ...EDGES.map(([k, , label]) => ({ text: `${pick.items.length > 1 ? 'To each other' : 'To the page'}: ${label}`, run: () => align(k) })), null,
    ...CENTRE.map(([k, , label]) => ({ text: `Centre on the page: ${label}`, run: () => centre(k) })), null,
    { text: 'Same room between, side to side', disabled: pick.items.length < 3, run: () => distribute(true) }, { text: 'Same room between, up and down', disabled: pick.items.length < 3, run: () => distribute(false) }]) },
  'object-turn': { icon: 'right', label: 'Turn', title: 'Turn and mirror', off: () => none()() || chosen('text').length > 0, menu: list(() => [
    { text: 'Turn left', run: () => turnAll(rotation(-90)) }, { text: 'Turn right', run: () => turnAll(rotation(90)) }, { text: 'Mirror left to right', run: () => turnAll([-1, 0, 0, 1]) }, { text: 'Mirror top to bottom', run: () => turnAll([1, 0, 0, -1]) }]) },
  'object-clip': { icon: 'clip', label: 'Clip', title: 'Show only what lies inside a shape', off: () => none()() || chosen('text').length > 0, menu: list(() => [
    ...CLIPS.map(([k, , label]) => ({ text: label, run: () => hooks.clip(k) })), null, { text: 'Remove clipping', disabled: !chosen().some((i) => i.clip === 'loose'), run: unclip }]) },
  'object-outside': { icon: 'outside', label: 'Edit in another app', title: 'Opens the chosen picture in another app and takes over what is saved there', off: () => none()() || pick.items.length > 1 || pick.items[0].kind !== 'image', menu: (el) => hooks.outsideMenu(el) },
});

// ---- Adding pictures

/** Puts a picture of `size` in the middle of what is on screen, ready to be moved and resized. */
async function placePicture(source, size) {
  reachAlso('image');
  if (!(await setTool('edit'))) return;
  const { pv, x, y } = S.view.middle();
  const { w: pw, h: ph } = pv.page;
  const k = Math.min(0.75, (pw * 0.5) / size[0], (ph * 0.5) / size[1]);
  const [w, hh] = [size[0] * k, size[1] * k];
  const at = { x: clamp(x - w / 2, 0, pw - w), y: clamp(y - hh / 2, 0, ph - hh), w, h: hh };
  chooseLater(pv.page, [{ kind: 'image', rect: at }]);
  await S.doc.run('add_image', { page: pv.i, at, ...source }, { pages: [pv.i] });
}
export async function addPicture() {
  const [path] = await pickFiles('picture');
  if (path) await placePicture({ path }, await call('picture_size', { path }));
}
hooks.pasteFile = async (file) => {
  const img = await createImageBitmap(file);
  const url = await new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = () => no(new Error('Could not read the picture.')); r.readAsDataURL(file); });
  await placePicture({ data: url.slice(url.indexOf(',') + 1) }, [img.width, img.height]);
};
