// Comments and drawings: making them, and opening, moving and deleting the ones that are there.
import { makeBox } from './box.js';
import { call } from './host.js';
import { snapPoint } from './snap.js';
import { clearSelection, nearest, selectedAreas, selectionActions } from './text.js';
import { S, css, floatAt, hint, numberBox, refreshBar, setTool, setUnfinished, settle, swatch, tools } from './tools.js';
import { button, emit, h, mod, on, plural, prefs, report, safely, svg } from './ui.js';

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
const VARIANTS = { callout: 'Callout', cloud: 'Cloud', polyline: 'Open shape', distance: 'Distance', path: 'Path length', area: 'Area', replace: 'Replace', tape: 'Calculator tape' };
/** What a comment is called. */
export const nameOf = (a) => VARIANTS[a.variant] ?? KIND_NAMES[a.kind];
const MARKUP = ['highlight', 'underline', 'strikeout', 'squiggly'];
/** Kinds from other files: {id: {label, hint, icon, text, cursor, press, selected, bar}}, as in tools. */
const added = {};

let kind = 'highlight';
const FIRST_COLORS = { highlight: [255, 226, 110], note: [255, 214, 64], underline: [30, 120, 200] };
let colors = { ...FIRST_COLORS, ...prefs.get('comment-colors', {}) };
let width = prefs.get('pen-width', 2);
on('settings', () => { colors = { ...FIRST_COLORS, ...prefs.get('comment-colors', {}) }; width = prefs.get('pen-width', 2); });
export const colorOf = (k) => colors[k] ?? [210, 45, 45];
export const setColor = (k, c) => { colors[k] = c; prefs.set('comment-colors', colors); };
export const lineWidth = () => width;
export const setLineWidth = (w) => { width = w; prefs.set('pen-width', w); };
/** What else belongs to the usual look of a kind: opacity, line style, ends, fill, note picture. */
export const usual = (k) => prefs.get('usual-looks', {})[k] ?? null;
/** How some tools take over the look of a comment: {kind: (look, kind) => ...}. */
export const onUsual = {};
export const setUsual = (k, look) => {
  const looks = prefs.get('usual-looks', {});
  looks[k] = { ...looks[k], ...look };
  for (const [n, v] of Object.entries(looks[k])) if (v === undefined) delete looks[k][n];
  prefs.set('usual-looks', looks);
};

/** Changes one page with a comment tool. Goes back to selecting afterwards, unless tools stay in the hand. */
export async function put(pv, cmd, args) {
  pv.view.showNotes(true);
  const r = await S.doc.run(cmd, { page: pv.i, ...args }, { pages: [pv.i] });
  if (!prefs.get('keep-tool', true) && S.tool !== 'select') { await pv.painted(); await setTool('select'); }
  return r;
}
const add = (pv, annot, k = annot.kind) => put(pv, 'add_annot', { annot, dress: usual(k) });

async function markSelection(k) {
  const areas = selectedAreas();
  clearSelection();
  for (const [pv, rects] of areas) await add(pv, { kind: k, rects, color: colorOf(k) });
  if (areas.length) await afterMark(...areas[0]);
}
selectionActions.unshift(...MARKUP.map((k) => ({ icon: k, label: KINDS[k][0], more: k === 'squiggly', run: () => markSelection(k) })));

// ---- Drawing

/** A line from `a` to `b`, with its tip for an arrow, as long as it is being drawn. */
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
      if (k === 'pen') await add(pv, { kind: 'ink', strokes: [line], color, width }, 'pen');
      else if (Math.hypot(b[0] - a[0], b[1] - a[1]) < 3) return;
      else if (k === 'square' || k === 'circle') await add(pv, { kind: k, rect: rect(), color, width });
      else await put(pv, 'add_line', { line: { from: a, to: b, look: { color, width, end: k === 'arrow' ? 'OpenArrow' : 'None', ...usual(k) } } });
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
/** Stores what was typed, and says whether there was anything. The comment stays open if not. */
let keepTyped = null;
/** What is chosen: {pv, list}. */
let chosen = null;
export const picked = () => chosen;
/** Closes the open comment. */
export function unpick() {
  if (!closeCard) return;
  closeCard();
  closeCard = keepText = keepTyped = chosen = null;
  setUnfinished(null);
}
/** Closes the open comment and keeps what was typed. Returns whether that worked. */
async function leave() {
  try { await keepText?.(); unpick(); return true; } catch (e) { report(e); return false; }
}
/** With this key held, a click adds a comment to those that are chosen, or takes it away. */
const adding = (e) => e.shiftKey || mod(e);
on('tool', unpick);
on('changed', unpick);
document.addEventListener('pointerdown', (e) => {
  if (!closeCard || e.target.closest('.card, .picked, .mark-end, .menu, dialog, #ribbon-tabs, .ribbon-more, [data-id=comments-copy]') || (chosen && adding(e) && tools[S.tool].text && e.target.closest('.page'))) return;
  leave();
}, true);

/** Asks for some words next to a place on a page: {title, text, actions, submit(text), more, first()}. */
export function card(pv, rect, { title, by, text, actions, submit, more, first, ok = 'Save', hint: placeholder = 'Write a comment' }) {
  const area = submit && h('textarea', { rows: 4, 'aria-label': 'Comment text', placeholder, value: text });
  let job = null;
  // Once at a time: a click on another tool both leaves the comment and asks for it to be finished.
  const typed = async () => {
    const changed = area && area.value !== text;
    const more = await first?.();
    if (changed) await submit(area.value);
    return !!(changed || more);
  };
  const store = () => (job ??= (async () => { if (!(await typed())) unpick(); })().finally(() => { job = null; }));
  const save = safely(store);
  const el = h('div', { class: 'card', role: 'dialog', 'aria-label': title, onkeydown: (e) => {
    if (e.key === 'Escape') unpick();
    else if (e.key === 'Enter' && mod(e)) save();
    else return;
    e.stopPropagation();
  } }, h('strong', {}, title), by && h('small', {}, by), area, more, h('footer', {}, actions, area && h('button', { type: 'button', class: 'primary', onclick: save }, ok)));
  const close = floatAt(pv, rect, el, true);
  keepText = store;
  keepTyped = typed;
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
export const resizers = { stamp: null, square: null, circle: null, ink: null, line: null, polygon: null };
const FIXED = ['callout', 'distance', 'path', 'area'];

/** More parts for the card: functions of (pv, comments, {ids, group}) that return a node, or nothing. */
export const cardParts = [];
/** All comments that act as one with this one. The first speaks for all. */
export function groupOf(a, all) {
  const lead = a.variant === 'part' ? all.find((b) => b.id === a.reply_to) ?? a : a;
  // The two marks of a suggestion to replace words are one comment for the person.
  return lead.variant === 'replace' ? [lead] : [lead, ...all.filter((b) => b.variant === 'part' && b.reply_to === lead.id)];
}
/** Does something with chosen comments and leaves them chosen. */
export async function keep(pv, ids, work) {
  const { ariaLabel, value } = document.activeElement?.closest('.card') ? document.activeElement : {};
  await keepTyped?.();
  await work();
  const all = await S.doc.get('annots', pv.i);
  const list = ids.map((i) => all.find((a) => a.id === i)).filter(Boolean);
  if (chosen || !list.length || !pv.el.isConnected) return;
  pick(pv, list, false);
  // The keyboard goes on where it was.
  if (ariaLabel) setTimeout(() => { const el = [...document.querySelectorAll('.card [aria-label]')].find((x) => x.ariaLabel === ariaLabel && (x.type !== 'radio' || x.value === value)); if (el && document.activeElement?.closest('.picked, body')) el.focus(); }, 60);
}

/** Opens a comment, or chooses several of the same page. */
export function pick(pv, which, write = true) {
  unpick();
  const list = [which].flat();
  const [a] = list;
  const many = list.length > 1;
  const group = many && list.slice(1).every((b) => b.variant === 'part' && b.reply_to === a.id);
  const ids = list.map((b) => b.id);
  const only = { pages: [pv.i] };
  const run = (cmd, args) => S.doc.run(cmd, { page: pv.i, id: a.id, ...args }, only);
  const remove = safely(() => (many ? run('delete_annots', { ids }) : run('delete_annot')));
  const area = !many && MARKUP.includes(a.kind) && !overText(pv, a.rect);
  const move = (to, d) => keep(pv, ids, async () => {
    if (many) return run('move_annots', { all: list.filter((b) => b.movable).map((b) => ({ id: b.id, to: { ...b.rect, x: b.rect.x + d.dx, y: b.rect.y + d.dy } })), label: 'Move comments' });
    if (area) return run('set_marked', { rects: (await call('marked', { doc: S.doc.id, page: pv.i, id: a.id })).map(({ rect: r }) => stretched(r, a.rect, to)) });
    return resizers[a.kind] && (Math.abs(to.w - a.rect.w) > 0.01 || Math.abs(to.h - a.rect.h) > 0.01) ? resizers[a.kind](pv, a, to) : run('move_annot', { to });
  });
  const boxes = list.map((b) => makeBox(pv, b.rect, {
    class: 'picked', label: many ? `${nameOf(b)}, one of ${list.length} chosen. Delete removes them all.` : `${nameOf(a)}. Delete removes it.`, ghost: true, remove,
    move: (area || b.movable) && move,
    // The others come along.
    follow: !many ? null : ((r) => boxes.forEach((el, i) => { if (list[i] !== b && list[i].movable) Object.assign(el.style, { left: `${list[i].rect.x + r.x - b.rect.x}px`, top: `${list[i].rect.y + r.y - b.rect.y}px` }); })),
    resize: !many && (area || (a.movable && a.kind in resizers && !FIXED.includes(a.variant))), sides: true,
    // Stamps are pictures, which look wrong when they are pulled out of shape by accident.
    free: a.kind !== 'stamp',
    open: (u) => { if (u && (many || adding(u))) pickAt(pv, pv.toPoint(u.clientX, u.clientY), adding(u)).catch(report); },
  }));
  pv.live.append(...boxes);
  const talk = (!many || group) && h('div', { class: 'talk' });
  const parts = cardParts.map((f) => f(pv, list, { ids, group })).filter(Boolean);
  const c = card(pv, around(list.map((b) => b.rect)), {
    title: group ? `Group of ${plural(list.length, 'comment')}` : many ? plural(list.length, 'comment') : nameOf(a), by: talk && byLine(a), text: a.contents,
    actions: [button({ icon: 'trash', text: 'Delete', onclick: remove }), ...(many ? [] : cardActions.map((f) => f(pv, a)).filter(Boolean)).map((o) => button({ icon: o.icon, text: o.text, onclick: safely(o.run) }))],
    // The words of a text box are changed in their place, and those of a measurement are its value.
    submit: !!talk && a.kind !== 'freetext' && !['distance', 'path', 'area', 'tape'].includes(a.variant) && ((text) => run('set_note', { text })),
    more: [talk, ...parts],
    // An answer that was typed but not sent is kept as well.
    first: !talk ? null : (async () => { const said = talk.querySelector('input')?.value.trim(); if (said) await run('add_reply', { text: said }); return !!said; }),
  });
  const ends = !many && !area && MARKUP.includes(a.kind) ? endsOf(pv, a) : null;
  closeCard = () => { boxes.forEach((b) => b.remove()); ends?.(); c.close(); };
  chosen = { pv, list };
  if (talk) converse(pv, a, talk, run).catch(report);
  if (a.kind === 'note' && !many && write) c.area.focus(); else boxes[0].focus({ preventScroll: true });
}
const around = (all) => {
  const [x, y] = [Math.min(...all.map((r) => r.x)), Math.min(...all.map((r) => r.y))];
  return { x, y, w: Math.max(...all.map((r) => r.x + r.w)) - x, h: Math.max(...all.map((r) => r.y + r.h)) - y };
};
/** Where a part of `from` is once that has become `to`. */
const stretched = (r, from, to) => ({ x: to.x + ((r.x - from.x) * to.w) / from.w, y: to.y + ((r.y - from.y) * to.h) / from.h, w: (r.w * to.w) / from.w, h: (r.h * to.h) / from.h });

// ---- The words that a mark covers

/** Whether there is text to hold on to. Where the page shows no text to select, there might be. */
function overText(pv, r) {
  if (!tools[S.tool].text) return true;
  return [...pv.text.querySelectorAll('span')].some(({ line: { rect: l } }) => Math.min(l.x + l.w, r.x + r.w) - Math.max(l.x, r.x) > 0.5 && Math.min(l.y + l.h, r.y + r.h) - Math.max(l.y, r.y) > Math.min(l.h, r.h) * 0.4);
}
/** Handles at the first and the last letter. Returns a function that takes them away. */
function endsOf(pv, a) {
  if (!tools[S.tool].text) return null;
  const knobs = [];
  let gone = false;
  call('marked', { doc: S.doc.id, page: pv.i, id: a.id }).then((all) => {
    if (gone || !all.length) return;
    // The lower corner at either end, and a place just inside of the letters there. Text can run in four directions.
    const spots = ({ rect: { x, y, w, h: hh }, way }) => [
      { at: [[x, y + hh], [x + w, y + hh]], in: [[x + 0.5, y + hh / 2], [x + w - 0.5, y + hh / 2]] },
      { at: [[x, y], [x, y + hh]], in: [[x + w / 2, y + 0.5], [x + w / 2, y + hh - 0.5]] },
      { at: [[x + w, y], [x, y]], in: [[x + w - 0.5, y + hh / 2], [x + 0.5, y + hh / 2]] },
      { at: [[x + w, y + hh], [x + w, y]], in: [[x + w / 2, y + hh - 0.5], [x + w / 2, y + 0.5]] },
    ][way];
    const [first, last] = [spots(all[0]), spots(all.at(-1))];
    for (const [n, spot, other] of [[0, first, last], [1, last, first]]) {
      const [x, y] = spot.at[n];
      const knob = h('b', { class: 'mark-end', title: 'Drag to mark more words, or fewer', dataset: { end: n ? 'last' : 'first' }, style: { left: `${x}px`, top: `${y}px` } });
      knob.addEventListener('pointerdown', (e) => pull(pv, a, e, other.in[1 - n], spot.in[n], [x, y]));
      knobs.push(knob);
    }
    pv.live.append(...knobs);
  }, report);
  return () => { gone = true; knobs.forEach((k) => k.remove()); };
}
/** Follows a handle. The words are shown as selected until it is let go. */
function pull(pv, a, e, fixed, held, corner) {
  if (e.button) return;
  e.preventDefault();
  e.stopPropagation();
  const spot = (p) => { const c = pv.toScreen(...p); return nearest(c.x, c.y); };
  const from = spot(fixed);
  const start = pv.toScreen(...corner);
  const middle = pv.toScreen(...held);
  // The finger is on the handle below the line, and means the letters above it.
  const off = [middle.x - start.x, middle.y - start.y];
  let moved = false;
  const move = (m) => {
    if (!moved && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return;
    moved = true;
    const to = nearest(m.clientX + off[0], m.clientY + off[1]);
    if (from && to && pv.text.contains(to[0])) getSelection().setBaseAndExtent(...from, ...to);
  };
  const up = safely(async () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    const rects = moved && selectedAreas().find(([p]) => p === pv)?.[1];
    clearSelection();
    if (rects) await keep(pv, [a.id], () => S.doc.run('set_marked', { page: pv.i, id: a.id, rects }, { pages: [pv.i] }));
  });
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
}

/** A small bar at a mark that was just made, to give it another colour, words, or take it back. */
let closeBar = null;
export const hideMarkBar = () => { closeBar?.(); closeBar = null; };
on('tool', hideMarkBar);
on('changed', hideMarkBar);
document.addEventListener('pointerdown', (e) => { if (closeBar && !e.target.closest('.mark-bar')) hideMarkBar(); }, true);
document.addEventListener('keydown', () => hideMarkBar(), true);
/** Colours to choose from with one click. */
export const COLORS = {
  pale: [['Yellow', [255, 226, 110]], ['Green', [160, 228, 150]], ['Blue', [150, 205, 255]], ['Pink', [255, 180, 215]], ['Orange', [255, 200, 130]], ['Violet', [210, 185, 255]]],
  strong: [['Red', [210, 45, 45]], ['Orange', [225, 120, 10]], ['Green', [30, 135, 60]], ['Blue', [30, 120, 200]], ['Violet', [120, 70, 190]], ['Black', [30, 30, 30]]],
};
export const dots = (k, now, change) => h('div', { class: 'dots-row', role: 'group', 'aria-label': 'Colours' }, COLORS[['highlight', 'note'].includes(k) ? 'pale' : 'strong'].map(([name, c]) =>
  h('button', { type: 'button', class: 'dot', title: name, 'aria-label': name, 'aria-pressed': String(css(c) === css(now ?? [])), style: { background: css(c) }, onclick: () => change(c) })));
async function afterMark(pv, rects) {
  const a = (await S.doc.get('annots', pv.i)).at(-1);
  if (!a || !MARKUP.includes(a.kind) || !pv.el.isConnected) return;
  hideMarkBar();
  const only = { pages: [pv.i] };
  const show = (now) => {
    const bar = h('div', { class: 'mark-bar', role: 'toolbar', 'aria-label': 'New mark', onpointerdown: (e) => e.preventDefault() },
      dots(a.kind, now, safely(async (c) => {
        // Part of the same step, so that one Undo takes the mark away.
        await S.doc.run('set_looks', { page: pv.i, ids: [a.id], look: { color: c }, join: true }, only);
        show(c);
      })),
      button({ icon: 'note', label: 'Write a comment to it', onclick: safely(async () => { hideMarkBar(); const all = await S.doc.get('annots', pv.i); pick(pv, all.find((b) => b.id === a.id)); document.querySelector('.card textarea')?.focus(); }) }),
      button({ icon: 'trash', label: 'Delete the mark', onclick: safely(() => S.doc.run('delete_annot', { page: pv.i, id: a.id }, only)) }));
    closeBar = floatAt(pv, rects.at(-1), bar, true);
  };
  show(a.color);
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
/** Opens the topmost comment at a point. With `more`, it is added to those that are chosen, or taken away. */
async function pickAt(pv, point, more = false) {
  const all = pv.view.bare ? [] : await S.doc.get('annots', pv.i);
  const hit = all.filter((a) => (a.reply_to == null || a.variant === 'part') && inside(a.rect, point)).at(-1);
  if (more && chosen) {
    if (!hit || chosen.pv !== pv) return;
    const mine = groupOf(hit, all).map((a) => a.id);
    const old = chosen.list.map((a) => a.id);
    const ids = old.includes(hit.id) ? old.filter((i) => !mine.includes(i)) : [...old, ...mine];
    if (!(await leave())) return;
    const now = await S.doc.get('annots', pv.i);
    if (ids.length) pick(pv, ids.map((i) => now.find((a) => a.id === i)).filter(Boolean), false);
    return;
  }
  if (hit) return pick(pv, groupOf(hit, all));
  for (const other of otherClicks) if (await other(pv, point)) return;
}
/** What else a click can open when there is no comment: functions of (pv, point) that say whether they did something. */
export const otherClicks = [];
/** A press that turns out to be a click, and not the start of a selection. */
function clickToPick(pv, e, point) {
  addEventListener('pointerup', (u) => {
    if (Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 4) setTimeout(() => getSelection().isCollapsed && pickAt(pv, point, adding(e)).catch(report));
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

/** More controls for the Format panel, by kind of comment. */
export const moreBar = [];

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
    !added[kind] && !MARKUP.includes(kind) && kind !== 'note' && numberBox('Line width', width, { min: 0.5, max: 30, step: 0.5 }, setLineWidth),
    ...moreBar.map((f) => f(kind)),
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
