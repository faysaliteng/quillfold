// Comments and drawings: making them, and opening, moving and deleting the ones that are there.
import { makeBox } from './box.js';
import { snapPoint } from './snap.js';
import { clearSelection, selectedAreas, selectionActions } from './text.js';
import { S, css, floatAt, hint, numberBox, refreshBar, setTool, setUnfinished, settle, swatch, tools } from './tools.js';
import { button, emit, h, mod, on, prefs, report, safely, svg } from './ui.js';

const KINDS = {
  highlight: ['Highlight', 'Select text to highlight it.'],
  underline: ['Underline', 'Select text to underline it.'],
  strikeout: ['Strike out', 'Select text to strike it out.'],
  squiggly: ['Squiggly line', 'Select text to draw a wavy line under it.'],
  note: ['Note', 'Click where the note should go.'],
  pen: ['Pen', 'Draw on the page.'],
  line: ['Line', 'Drag to draw a line. Hold Shift for a straight one.'],
  arrow: ['Arrow', 'Drag towards what the arrow should point at.'],
  square: ['Rectangle', 'Drag to draw a rectangle.'],
  circle: ['Ellipse', 'Drag to draw an ellipse.'],
};
export const KIND_NAMES = { ...Object.fromEntries(Object.entries(KINDS).map(([k, [name]]) => [k, name])), ink: 'Drawing', freetext: 'Text box', polygon: 'Polygon', stamp: 'Stamp', caret: 'Insert', file: 'Attached file' };
const VARIANTS = { callout: 'Callout', cloud: 'Cloud', polyline: 'Open shape', distance: 'Distance', path: 'Path length', area: 'Area', replace: 'Replace' };
/** What a comment is called. */
export const nameOf = (a) => VARIANTS[a.variant] ?? KIND_NAMES[a.kind];
const MARKUP = ['highlight', 'underline', 'strikeout', 'squiggly'];
/** Kinds from other files: {id: {label, hint, icon, text, cursor, press, selected, bar}}, as in tools. */
const added = {};

let kind = 'highlight';
const COLORS = { highlight: [255, 226, 110], note: [255, 214, 64], underline: [30, 120, 200] };
let colors = { ...COLORS, ...prefs.get('comment-colors', {}) };
let width = prefs.get('pen-width', 2);
on('settings', () => { colors = { ...COLORS, ...prefs.get('comment-colors', {}) }; width = prefs.get('pen-width', 2); });
export const colorOf = (k) => colors[k] ?? [210, 45, 45];
export const setColor = (k, c) => { colors[k] = c; prefs.set('comment-colors', colors); };
export const lineWidth = () => width;

/** Changes one page with a comment tool. Goes back to selecting afterwards, unless tools stay in the hand. */
export async function put(pv, cmd, args) {
  const r = await S.doc.run(cmd, { page: pv.i, ...args }, { pages: [pv.i] });
  if (!prefs.get('keep-tool', true) && S.tool !== 'select') { await pv.painted(); await setTool('select'); }
  return r;
}
const add = (pv, annot) => put(pv, 'add_annot', { annot });

async function markSelection(k) {
  const areas = selectedAreas();
  clearSelection();
  for (const [pv, rects] of areas) await add(pv, { kind: k, rects, color: colorOf(k) });
}
selectionActions.unshift(...MARKUP.map((k) => ({ icon: k, label: KINDS[k][0], more: k === 'squiggly', run: () => markSelection(k) })));

// ---- Drawing

/** The strokes of a shape dragged from `a` to `b`. */
function strokes(k, a, b) {
  if (k === 'line') return [[a, b]];
  const angle = Math.atan2(b[1] - a[1], b[0] - a[0]);
  const size = Math.min(6 + width * 3, Math.hypot(b[0] - a[0], b[1] - a[1]) / 2);
  const side = (t) => [b[0] - size * Math.cos(angle + t), b[1] - size * Math.sin(angle + t)];
  return [[a, b], [side(0.5), b, side(-0.5)]];
}
const pathOf = (all) => all.map((s) => `M${s.map((p) => p.join(' ')).join('L')}`).join('');

function draw(pv, e, from) {
  e.preventDefault();
  const k = kind;
  const color = colorOf(k);
  // A pen is led by the hand alone.
  const near = (p, m) => (k === 'pen' ? p : snapPoint(pv, p, m));
  from = near(from, e);
  const a = [from.x, from.y];
  let [b, line] = [a, [a]];
  const pen = { fill: 'none', stroke: css(color), 'stroke-width': width, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' };
  const shape = svg({ square: 'rect', circle: 'ellipse' }[k] ?? 'path', pen);
  const sheet = svg('svg', { class: 'sheet', viewBox: `0 0 ${pv.page.w} ${pv.page.h}` }, shape);
  pv.live.append(sheet);
  const rect = () => ({ x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), w: Math.abs(a[0] - b[0]), h: Math.abs(a[1] - b[1]) });
  const show = () => {
    const r = rect();
    const set = (o) => Object.entries(o).forEach(([n, v]) => shape.setAttribute(n, v));
    if (k === 'pen') set({ d: pathOf([line]) });
    else if (k === 'square') set({ x: r.x, y: r.y, width: r.w, height: r.h });
    else if (k === 'circle') set({ cx: r.x + r.w / 2, cy: r.y + r.h / 2, rx: r.w / 2, ry: r.h / 2 });
    else set({ d: pathOf(strokes(k, a, b)) });
  };
  const move = (m) => {
    for (const c of k === 'pen' ? m.getCoalescedEvents?.() ?? [m] : [m]) {
      const p = near(pv.toPoint(c.clientX, c.clientY), m);
      const last = line.at(-1);
      b = [p.x, p.y];
      if (Math.hypot(b[0] - last[0], b[1] - last[1]) > 0.7) line.push(b);
    }
    if (m.shiftKey) {
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      if (k === 'square' || k === 'circle') { const n = Math.max(Math.abs(dx), Math.abs(dy)); b = [a[0] + n * Math.sign(dx), a[1] + n * Math.sign(dy)]; }
      else if (k !== 'pen') b = Math.abs(dx) > 2 * Math.abs(dy) ? [b[0], a[1]] : Math.abs(dy) > 2 * Math.abs(dx) ? [a[0], b[1]] : [b[0], a[1] + Math.abs(dx) * Math.sign(dy)];
    }
    show();
  };
  const up = async () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    try {
      if (k === 'pen') await add(pv, { kind: 'ink', strokes: [line], color, width });
      else if (Math.hypot(b[0] - a[0], b[1] - a[1]) < 3) return;
      else if (k === 'square' || k === 'circle') await add(pv, { kind: k, rect: rect(), color, width });
      else await add(pv, { kind: 'ink', strokes: strokes(k, a, b), color, width });
      await pv.painted();
    } catch (err) { report(err); } finally { sheet.remove(); }
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
  show();
}

// ---- Looking at a comment

let closeCard = null;
/** Stores the text of the open comment if it was changed. */
let keepText = null;
/** Closes the open comment. */
export function unpick() {
  if (!closeCard) return;
  closeCard();
  closeCard = keepText = null;
  setUnfinished(null);
}
/** Closes the open comment and keeps what was typed. Returns whether that worked. */
async function leave() {
  try { await keepText?.(); unpick(); return true; } catch (e) { report(e); return false; }
}
on('tool', unpick);
on('changed', unpick);
document.addEventListener('pointerdown', (e) => { if (closeCard && !e.target.closest('.card, .picked, .menu, dialog')) leave(); }, true);

/** Asks for some words next to a place on a page: {title, text, actions, submit(text), more, first()}. */
export function card(pv, rect, { title, by, text, actions, submit, more, first, ok = 'Save', hint: placeholder = 'Write a comment' }) {
  const area = submit && h('textarea', { rows: 4, 'aria-label': 'Comment text', placeholder, value: text });
  let job = null;
  // Once at a time: a click on another tool both leaves the comment and asks for it to be finished.
  const store = () => (job ??= (async () => {
    const changed = area && area.value !== text;
    await first?.();
    return changed ? submit(area.value) : unpick();
  })().finally(() => { job = null; }));
  const save = safely(store);
  const el = h('div', { class: 'card', role: 'dialog', 'aria-label': title, onkeydown: (e) => {
    if (e.key === 'Escape') unpick();
    else if (e.key === 'Enter' && mod(e)) save();
    else return;
    e.stopPropagation();
  } }, h('strong', {}, title), by && h('small', {}, by), area, more, h('footer', {}, actions, area && h('button', { type: 'button', class: 'primary', onclick: save }, ok)));
  const close = floatAt(pv, rect, el, true);
  keepText = store;
  setUnfinished(leave);
  closeCard = close;
  return { el, area, close };
}
/** Opens a card for a new comment, which is closed first if one is open. */
export function newCard(pv, rect, o) {
  unpick();
  const { area } = card(pv, rect, { text: '', actions: [h('button', { type: 'button', onclick: unpick }, 'Cancel')], ...o });
  area.focus();
}

function writeNote(pv, { x, y }) {
  const color = colorOf('note');
  const rect = { x: Math.min(x, pv.page.w - 20), y: Math.min(y, pv.page.h - 20), w: 20, h: 20 };
  newCard(pv, rect, { title: 'New note', submit: (text) => add(pv, { kind: 'note', x: rect.x, y: rect.y, text, color }) });
}

export const STATES = { None: 'No status', Accepted: 'Accepted', Rejected: 'Rejected', Cancelled: 'Cancelled', Completed: 'Completed' };
/** A date from the file as people on this computer write it. */
export function dateOf(a) {
  const m = /^D:(\d{4})(\d\d)?(\d\d)?(\d\d)?(\d\d)?(\d\d)?(Z|([+-])(\d\d)'?(\d\d)?)?/.exec(a.date);
  if (!m) return null;
  const away = m[8] ? (m[8] === '+' ? 1 : -1) * (+m[9] * 60 + +(m[10] ?? 0)) : 0;
  const d = new Date(Date.UTC(+m[1], +(m[2] ?? 1) - 1, +(m[3] ?? 1), +(m[4] ?? 0), +(m[5] ?? 0), +(m[6] ?? 0)) - away * 60000);
  return Number.isNaN(+d) ? null : d;
}
export const byLine = (a) => [a.author, dateOf(a)?.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })].filter(Boolean).join(', ');
/** The answers to a comment, also those to other answers, and its status. */
export function threadOf(a, all) {
  const ids = [a.id];
  for (const id of ids) ids.push(...all.filter((b) => b.reply_to === id && b.variant !== 'part' && !ids.includes(b.id)).map((b) => b.id));
  const under = all.filter((b) => b.id !== a.id && ids.includes(b.id));
  return { answers: under.filter((b) => !b.state), status: under.findLast((b) => b.state && b.state !== 'None')?.state ?? 'None' };
}

/** More buttons for the card of a comment: functions of (pv, comment) that return {icon, text, run}, or nothing. */
export const cardActions = [];
/** How some kinds take a new size: {kind: (pv, comment, rect) => ...}. The rest is stretched, or cannot be resized. */
export const resizers = { stamp: null };

export function pick(pv, a) {
  unpick();
  const only = { pages: [pv.i] };
  const run = (cmd, args) => S.doc.run(cmd, { page: pv.i, id: a.id, ...args }, only);
  const remove = safely(() => run('delete_annot'));
  const move = (to) => (resizers[a.kind] && (Math.abs(to.w - a.rect.w) > 0.01 || Math.abs(to.h - a.rect.h) > 0.01) ? resizers[a.kind](pv, a, to) : run('move_annot', { to }));
  const box = makeBox(pv, a.rect, { class: 'picked', label: `${nameOf(a)}. Delete removes it.`, ghost: true, remove, move: a.movable && move, resize: a.movable && a.kind in resizers && !a.variant });
  pv.live.append(box);
  const talk = h('div', { class: 'talk' });
  const c = card(pv, a.rect, {
    title: nameOf(a), by: byLine(a), text: a.contents,
    actions: [button({ icon: 'trash', text: 'Delete', onclick: remove }), ...cardActions.map((f) => f(pv, a)).filter(Boolean).map((o) => button({ icon: o.icon, text: o.text, onclick: safely(o.run) }))],
    // The words of a text box are changed in their place, and those of a measurement are its value.
    submit: a.kind !== 'freetext' && !['distance', 'path', 'area'].includes(a.variant) && ((text) => run('set_note', { text })),
    more: talk,
    // An answer that was typed but not sent is kept as well.
    first: async () => { const said = talk.querySelector('input')?.value.trim(); if (said) await run('add_reply', { text: said }); },
  });
  closeCard = () => { box.remove(); c.close(); };
  converse(pv, a, talk, run).catch(report);
  if (a.kind === 'note') c.area.focus(); else box.focus({ preventScroll: true });
}
/** Fills in the answers to a comment and its status. */
async function converse(pv, a, el, run) {
  const { answers, status } = threadOf(a, await S.doc.get('annots', pv.i));
  const input = h('input', { type: 'text', placeholder: 'Answer', 'aria-label': 'Answer' });
  const send = safely(async () => { if (input.value.trim()) await keepText?.(); });
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !mod(e)) { e.preventDefault(); send(); } });
  el.replaceChildren(
    ...answers.map((r) => h('div', { class: 'answer' }, h('small', {}, byLine(r)), button({ icon: 'close', label: 'Delete this answer', onclick: safely(() => S.doc.run('delete_annot', { page: pv.i, id: r.id }, { pages: [pv.i] })) }), h('p', {}, r.contents))),
    h('div', { class: 'row' }, input, button({ icon: 'send', label: 'Send the answer', onclick: send })),
    h('select', { 'aria-label': 'Status', onchange: safely(async (e) => { const state = e.target.value; await keepText?.(); await run('set_state', { state }); }) }, Object.entries(STATES).map(([v, text]) => h('option', { value: v, selected: v === status }, text))),
  );
  emit('scrolled'); // The card has grown, so it is put in its place again.
}
const inside = (r, { x, y }, slack = 2) => x >= r.x - slack && y >= r.y - slack && x <= r.x + r.w + slack && y <= r.y + r.h + slack;
/** Opens the topmost comment at a point. */
async function pickAt(pv, point) {
  const all = await S.doc.get('annots', pv.i);
  const hit = all.filter((a) => (a.reply_to == null || a.variant === 'part') && inside(a.rect, point)).at(-1);
  if (hit) return pick(pv, hit.variant === 'part' ? all.find((a) => a.id === hit.reply_to) ?? hit : hit);
  for (const other of otherClicks) if (await other(pv, point)) return;
}
/** What else a click can open when there is no comment: functions of (pv, point) that say whether they did something. */
export const otherClicks = [];
/** A press that turns out to be a click, and not the start of a selection. */
function clickToPick(pv, e, point) {
  addEventListener('pointerup', (u) => {
    if (Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 4) setTimeout(() => getSelection().isCollapsed && pickAt(pv, point).catch(report));
  }, { once: true });
}

export async function setKind(k) {
  if (!(await settle())) return;
  added[kind]?.leave?.();
  kind = k;
  await setTool('comment');
}
const kindButton = (k, [label, text]) => ({
  icon: added[k]?.icon ?? k, label, title: text, on: () => !!S.doc && S.tool === 'comment' && kind === k,
  run: safely(async () => {
    if (MARKUP.includes(k) && selectedAreas().length) return markSelection(k);
    if (added[k]?.selected && selectedAreas().length) return added[k].selected();
    await setKind(k);
  }),
});
/** The kinds of comments as buttons for the ribbon: a click takes up the tool, or marks the text that is selected. */
export const kindButtons = Object.fromEntries(Object.entries(KINDS).map(([k, o]) => [`mark-${k}`, kindButton(k, o)]));
/** Adds a kind of comment that works in its own way. */
export function addKind(k, o) {
  added[k] = o;
  KINDS[k] = [o.label, o.hint];
  kindButtons[`mark-${k}`] = kindButton(k, KINDS[k]);
}

tools.select = {
  quiet: true,
  label: 'Select', icon: 'select', title: 'Select text, open comments and fill in forms', text: true,
  bar: () => hint('Select text to copy or mark it. Click a comment to open it.'),
  press: clickToPick,
};

tools.comment = {
  get label() { return S.tool === 'comment' ? KINDS[kind][0] : 'Comment'; }, icon: 'comment', title: 'Highlight, draw and add notes',
  get text() { return MARKUP.includes(kind) || !!added[kind]?.text; },
  get cursor() { return this.text ? 'text' : added[kind]?.cursor ?? 'crosshair'; },
  selected: safely(() => (added[kind] ? added[kind].selected?.() : markSelection(kind))),
  leave: () => added[kind]?.leave?.(),
  bar: () => [
    ...(added[kind] ? added[kind].bar?.() ?? [] : [swatch('Colour', colorOf(kind), (c) => setColor(kind, c))]),
    !added[kind] && !MARKUP.includes(kind) && kind !== 'note' && numberBox('Line width', width, { min: 0.5, max: 30, step: 0.5 }, (w) => { width = w; prefs.set('pen-width', w); }),
    hint(KINDS[kind][1]),
  ].filter(Boolean),
  press(pv, e, point) {
    if (added[kind]?.press) added[kind].press(pv, e, point);
    else if (this.text) clickToPick(pv, e, point);
    else if (kind === 'note') { e.preventDefault(); writeNote(pv, point); }
    else draw(pv, e, point);
  },
};
on('tool', refreshBar);
