// Comments and drawings: making them, and opening, moving and deleting the ones that are there.
import { makeBox } from './box.js';
import { clearSelection, selectedAreas, selectionActions } from './text.js';
import { S, css, floatAt, hint, numberBox, refreshBar, setTool, setUnfinished, swatch, tools } from './tools.js';
import { button, h, mod, on, prefs, report, safely, svg } from './ui.js';

const KINDS = {
  highlight: ['Highlight', 'Select text to highlight it.'],
  underline: ['Underline', 'Select text to underline it.'],
  strikeout: ['Strike out', 'Select text to strike it out.'],
  note: ['Note', 'Click where the note should go.'],
  pen: ['Pen', 'Draw on the page.'],
  line: ['Line', 'Drag to draw a line. Hold Shift for a straight one.'],
  arrow: ['Arrow', 'Drag towards what the arrow should point at.'],
  square: ['Rectangle', 'Drag to draw a rectangle.'],
  circle: ['Ellipse', 'Drag to draw an ellipse.'],
};
export const KIND_NAMES = { ...Object.fromEntries(Object.entries(KINDS).map(([k, [name]]) => [k, name])), ink: 'Drawing', freetext: 'Text box', polygon: 'Shape', squiggly: 'Squiggly line', stamp: 'Stamp' };
const MARKUP = ['highlight', 'underline', 'strikeout'];

let kind = 'highlight';
const colors = { highlight: [255, 226, 110], note: [255, 214, 64], underline: [30, 120, 200], ...prefs.get('comment-colors', {}) };
let width = prefs.get('pen-width', 2);
const colorOf = (k) => colors[k] ?? [210, 45, 45];

const add = (pv, annot) => S.doc.run('add_annot', { page: pv.i, annot }, { pages: [pv.i] });

async function markSelection(k) {
  const areas = selectedAreas();
  clearSelection();
  for (const [pv, rects] of areas) await add(pv, { kind: k, rects, color: colorOf(k) });
}
selectionActions.unshift(...MARKUP.map((k) => ({ icon: k, label: KINDS[k][0], run: () => markSelection(k) })));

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
      const p = pv.toPoint(c.clientX, c.clientY);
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
function unpick() {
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
document.addEventListener('pointerdown', (e) => { if (closeCard && !e.target.closest('.card, .picked, dialog')) leave(); }, true);

function card(pv, rect, { title, text, actions, submit }) {
  const area = h('textarea', { rows: 4, 'aria-label': 'Comment text', placeholder: 'Write a comment', value: text });
  let job = null;
  // Once at a time: a click on another tool both leaves the comment and asks for it to be finished.
  const store = () => (job ??= Promise.resolve(area.value === text ? unpick() : submit(area.value)).finally(() => { job = null; }));
  const save = safely(store);
  const el = h('div', { class: 'card', role: 'dialog', 'aria-label': title, onkeydown: (e) => {
    if (e.key === 'Escape') unpick();
    else if (e.key === 'Enter' && mod(e)) save();
    else return;
    e.stopPropagation();
  } }, h('strong', {}, title), area, h('footer', {}, actions, h('button', { type: 'button', class: 'primary', onclick: save }, 'Save')));
  const close = floatAt(pv, rect, el, true);
  keepText = store;
  setUnfinished(leave);
  return { area, close };
}

function writeNote(pv, { x, y }) {
  unpick();
  const color = colorOf('note');
  const rect = { x: Math.min(x, pv.page.w - 20), y: Math.min(y, pv.page.h - 20), w: 20, h: 20 };
  const { area, close } = card(pv, rect, {
    title: 'New note', text: '', actions: [h('button', { type: 'button', onclick: unpick }, 'Cancel')],
    submit: (text) => add(pv, { kind: 'note', x: rect.x, y: rect.y, text, color }),
  });
  closeCard = close;
  area.focus();
}

export function pick(pv, a) {
  unpick();
  const only = { pages: [pv.i] };
  const run = (cmd, args) => S.doc.run(cmd, { page: pv.i, id: a.id, ...args }, only);
  const remove = safely(() => run('delete_annot'));
  const box = makeBox(pv, a.rect, { class: 'picked', label: `${KIND_NAMES[a.kind]}. Delete removes it.`, ghost: true, remove, move: a.movable && ((to) => run('move_annot', { to })) });
  pv.live.append(box);
  const c = card(pv, a.rect, {
    title: KIND_NAMES[a.kind], text: a.contents, actions: [button({ icon: 'trash', text: 'Delete', onclick: remove })],
    submit: (text) => run('set_note', { text }),
  });
  closeCard = () => { box.remove(); c.close(); };
  if (a.kind === 'note') c.area.focus(); else box.focus({ preventScroll: true });
}
const inside = (r, { x, y }, slack = 2) => x >= r.x - slack && y >= r.y - slack && x <= r.x + r.w + slack && y <= r.y + r.h + slack;
/** Opens the topmost comment at a point. */
async function pickAt(pv, point) {
  const hit = (await S.doc.get('annots', pv.i)).filter((a) => inside(a.rect, point)).at(-1);
  if (hit) pick(pv, hit);
}
/** A press that turns out to be a click, and not the start of a selection. */
function clickToPick(pv, e, point) {
  addEventListener('pointerup', (u) => {
    if (Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) < 4) setTimeout(() => getSelection().isCollapsed && pickAt(pv, point).catch(report));
  }, { once: true });
}

/** The kinds of comments as buttons for the ribbon: a click takes up the tool, or marks the text that is selected. */
export const kindButtons = Object.fromEntries(Object.entries(KINDS).map(([k, [label, text]]) => [`mark-${k}`, {
  icon: k, label, title: text, on: () => !!S.doc && S.tool === 'comment' && kind === k,
  run: safely(async () => {
    if (MARKUP.includes(k) && selectedAreas().length) return markSelection(k);
    kind = k;
    await setTool('comment');
  }),
}]));

tools.select = {
  quiet: true,
  label: 'Select', icon: 'select', title: 'Select text, open comments and fill in forms', text: true,
  bar: () => hint('Select text to copy or mark it. Click a comment to open it.'),
  press: clickToPick,
};

tools.comment = {
  get label() { return S.tool === 'comment' ? KINDS[kind][0] : 'Comment'; }, icon: 'comment', title: 'Highlight, draw and add notes',
  get text() { return MARKUP.includes(kind); },
  get cursor() { return this.text ? 'text' : 'crosshair'; },
  selected: safely(() => markSelection(kind)),
  bar: () => [
    swatch('Colour', colorOf(kind), (c) => { colors[kind] = c; prefs.set('comment-colors', colors); }),
    !MARKUP.includes(kind) && kind !== 'note' && numberBox('Line width', width, { min: 0.5, max: 30, step: 0.5 }, (w) => { width = w; prefs.set('pen-width', w); }),
    hint(KINDS[kind][1]),
  ].filter(Boolean),
  press(pv, e, point) {
    if (this.text) clickToPick(pv, e, point);
    else if (kind === 'note') { e.preventDefault(); writeNote(pv, point); }
    else draw(pv, e, point);
  },
};
on('tool', refreshBar);
