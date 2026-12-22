// Guides that are dragged out of the ruler, and snapping to them and to the grid. Alt switches snapping off for a while.
import { S, addDecorator } from './tools.js';
import { clamp, emit, h, on, prefs } from './ui.js';

export const METRIC = !/-(US|LR|MM)$/i.test(navigator.language);
/** The space between two lines of the grid, in points. */
export const gridStep = () => prefs.get('grid-step', METRIC ? 72 / 2.54 : 36);
const gridded = () => prefs.get('snap-grid', false);
const shown = () => prefs.get('guides', true);
/** How near something has to come, in dots of the screen. */
const NEAR = 6;

// ---- The guides of each page: {x: [from the left], y: [from the top]}

const guides = new WeakMap();
const of = (page) => guides.get(page) ?? { x: [], y: [] };
const read = new WeakSet();
/** The guides of a file are remembered on this computer, by the numbers of its pages. */
function recall(doc) {
  if (read.has(doc)) return;
  read.add(doc);
  for (const [i, g] of Object.entries(prefs.get('guide-lines', {})[doc.info.path] ?? {})) if (doc.pages[i]) guides.set(doc.pages[i], { x: [...g.x], y: [...g.y] });
}
function keep(doc) {
  if (!doc?.info.path || !read.has(doc)) return;
  const mine = Object.fromEntries(doc.pages.map((p, i) => [i, of(p)]).filter(([, g]) => g.x.length + g.y.length));
  const { [doc.info.path]: old, ...rest } = prefs.get('guide-lines', {});
  if (JSON.stringify(old ?? {}) === JSON.stringify(mine)) return;
  prefs.set('guide-lines', Object.fromEntries([...(Object.keys(mine).length ? [[doc.info.path, mine]] : []), ...Object.entries(rest)].slice(0, 60)));
}
// Pages may have moved, and the file may have another name.
on('changed', keep);

function draw(pv) {
  recall(pv.view.doc);
  if (!pv.leads) {
    pv.leads = h('div', { class: 'leads' });
    // Under the handles of what is chosen.
    pv.over.before(pv.leads);
  }
  const g = of(pv.page);
  pv.leads.replaceChildren(...(shown() ? ['x', 'y'].flatMap((way) => g[way].map((at) => line(pv, way, at))) : []));
}
const redraw = () => S.view?.mounted.forEach((pv) => { if (pv.leads || pv.have.ver >= 0) draw(pv); });
addDecorator((pv) => draw(pv));
on('settings', redraw);

const cm = (v) => (METRIC ? `${(v / 72 * 2.54).toFixed(2)} cm` : `${(v / 72).toFixed(2)} in`);
function line(pv, way, at) {
  const el = h('i', {
    class: `lead ${way}`, tabIndex: 0, role: 'separator', 'aria-orientation': way === 'x' ? 'vertical' : 'horizontal', 'aria-label': `Guide, ${cm(at)} from the ${way === 'x' ? 'left' : 'top'}. Arrow keys move it, Delete removes it.`,
    title: 'Drag to move. Drag it off the page to remove it.', style: { [way === 'x' ? 'left' : 'top']: `${at}px` },
    onpointerdown: (e) => { if (e.button) return; e.preventDefault(); e.stopPropagation(); take(pv, way, at); draw(pv); carry(way, e); },
    onkeydown: (e) => {
      const by = { x: { ArrowLeft: -1, ArrowRight: 1 }, y: { ArrowUp: -1, ArrowDown: 1 } }[way][e.key];
      if (!by && e.key !== 'Delete' && e.key !== 'Backspace') return;
      e.preventDefault();
      e.stopPropagation();
      take(pv, way, at);
      if (by) put(pv, way, clamp(at + by * (e.shiftKey ? 10 : 1), 0, way === 'x' ? pv.page.w : pv.page.h));
      draw(pv);
      if (by) pv.leads.querySelector(`.lead.${way}:last-of-type`)?.focus();
      keep(pv.view.doc);
    },
  });
  return el;
}
function take(pv, way, at) { const g = of(pv.page); guides.set(pv.page, { ...g, [way]: g[way].filter((v) => v !== at) }); }
function put(pv, way, at) { const g = of(pv.page); if (!g[way].includes(at)) guides.set(pv.page, { ...g, [way]: [...g[way], at] }); }
/** Follows the pointer with a guide until it is let go on a page. */
function carry(way, e) {
  let last = null;
  const move = (m) => {
    last?.remove();
    last = null;
    const el = document.elementsFromPoint(m.clientX, m.clientY).find((x) => x.matches('.page'));
    const pv = el && [...S.view.mounted.values()].find((p) => p.el === el);
    if (!pv) return;
    let at = pv.toPoint(m.clientX, m.clientY)[way];
    if (gridded() && !m.altKey) at = Math.round(at / gridStep()) * gridStep();
    last = h('i', { class: `lead moving ${way}`, style: { [way === 'x' ? 'left' : 'top']: `${at}px` } });
    pv.leads.append(last);
    last.goal = [pv, at];
  };
  const stop = (u) => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', stop);
    removeEventListener('pointercancel', stop);
    const goal = last?.goal;
    last?.remove();
    if (goal && u.type === 'pointerup') { put(goal[0], way, Math.round(goal[1] * 100) / 100); draw(goal[0]); }
    keep(S.doc);
    emit('view');
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}
/** Pulls a guide out of a ruler. `flat`: out of the one at the top. */
export function pull(e, flat) {
  if (e.button || !S.view) return;
  e.preventDefault();
  if (!shown()) { prefs.set('guides', true); redraw(); }
  // On a page that is shown lying on its side, what is flat on the screen is upright on the page.
  carry(flat === (S.view.turned % 2 === 0) ? 'y' : 'x', e);
}
export const hasGuides = () => !!S.doc?.pages.some((p) => of(p).x.length + of(p).y.length);
export function clearGuides() {
  for (const p of S.doc.pages) guides.delete(p);
  redraw();
  keep(S.doc);
  emit('view');
}

// ---- Snapping

/** How far one of these values is from the nearest line of a page, or 0 if none is near. The first value counts for the grid. */
function pullTo(pv, way, values) {
  const near = NEAR / pv.view.scale;
  let best = null;
  if (shown()) for (const g of of(pv.page)[way]) for (const v of values) if (Math.abs(g - v) < near && Math.abs(g - v) < Math.abs(best ?? 1e9)) best = g - v;
  if (best == null && gridded()) best = Math.round(values[0] / gridStep()) * gridStep() - values[0];
  return best ?? 0;
}
const off = (e) => e?.altKey;
/** A point, put on a near line. */
export const snapPoint = (pv, p, e) => (off(e) ? p : { ...p, x: p.x + pullTo(pv, 'x', [p.x]), y: p.y + pullTo(pv, 'y', [p.y]) });
/** How far to push an area so that an edge or its middle comes onto a line. */
export const snapArea = (pv, r, e) => (off(e) ? [0, 0] : [pullTo(pv, 'x', [r.x, r.x + r.w, r.x + r.w / 2]), pullTo(pv, 'y', [r.y, r.y + r.h, r.y + r.h / 2])]);
/** The guides of a page, for tools that find lines by themselves. */
export const linesOf = (pv) => (shown() ? of(pv.page) : { x: [], y: [] });
/** How far a value is from the grid, or 0 if things do not snap to it. */
export const toGrid = (v) => (gridded() ? Math.round(v / gridStep()) * gridStep() - v : 0);
