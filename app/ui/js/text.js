// Selecting text on the page: an invisible copy of each line lies exactly over its picture.
import { S, addDecorator, floatAt, tools } from './tools.js';
import { button, h, on, popupMenu, report } from './ui.js';

const ctx = document.createElement('canvas').getContext('2d');
/** The nearest fonts on this computer for a font of the document. */
export const cssFamily = (l) => `"${(l.family ?? '').replace(/["\\]/g, '')}", ${l.mono ? '"Courier New", monospace' : l.serif ? '"Times New Roman", serif' : 'Helvetica, Arial, sans-serif'}`;
/** Width of `text` and height above and below the baseline, for a font size of 1. */
export function measure(l, text) {
  ctx.font = `${l.italic ? 'italic ' : ''}${l.bold ? 700 : 400} 100px ${cssFamily(l)}`;
  const m = ctx.measureText(text);
  return { width: m.width / 100, up: m.fontBoundingBoxAscent / 100, down: m.fontBoundingBoxDescent / 100 };
}
/** The box of a line before it is turned by `angle`: its centre, length and height. */
export function lineBox(l, angle) {
  const [c, s] = [Math.abs(Math.cos(angle)), Math.abs(Math.sin(angle))];
  const height = 1.1 * l.size;
  const length = c > s ? (l.rect.w - height * s) / c : (l.rect.h - height * c) / s;
  return { cx: l.rect.x + l.rect.w / 2, cy: l.rect.y + l.rect.h / 2, length: Math.max(length, 0.1), height };
}

// ---- The layer

addDecorator(async (pv, ok) => {
  if (!tools[S.tool].text) {
    delete pv.text.dataset.ver;
    pv.text.replaceChildren();
    return;
  }
  if (pv.text.dataset.ver === String(pv.page.ver)) return;
  const blocks = await S.doc.get('blocks', pv.i);
  if (!ok()) return;
  const kids = [];
  for (const b of blocks) {
    const angle = (b.angle * Math.PI) / 180;
    for (const [k, l] of b.lines.entries()) {
      const { cx, cy, length, height } = lineBox(l, angle);
      const wide = measure(l, l.text).width * l.size;
      const span = h('span', { style: {
        fontFamily: cssFamily(l), fontSize: `${l.size}px`, fontWeight: l.bold ? 700 : 400, fontStyle: l.italic ? 'italic' : '', lineHeight: `${height}px`,
        transform: `translate(${cx}px, ${cy}px) rotate(${angle}rad) translate(${-length / 2}px, ${-height / 2}px) scaleX(${wide ? length / wide : 1})`,
      } }, l.text);
      span.line = l;
      span.at = { block: b.id, line: k };
      span.box = { cx, cy, length, height, angle };
      span.upright = Math.abs(b.angle) < 0.5;
      kids.push(span);
    }
    if (kids.length) kids.at(-1).lastOfBlock = true;
  }
  pv.text.dataset.ver = pv.page.ver;
  pv.text.replaceChildren(...kids);
});

// ---- Dragging over text. The ends of the selection are chosen here, as the nearest line and letter to the
// mouse, because browsers jump about when the mouse is over the empty space between lines.

/** The text position nearest to a place on screen, as [node, offset]. */
export function nearest(clientX, clientY) {
  let best = null;
  for (const pv of S.view.mounted.values()) {
    const { x, y } = pv.toPoint(clientX, clientY);
    const off = Math.max(-y, y - pv.page.h, 0) * 100;
    for (const span of pv.text.querySelectorAll('span')) {
      const { cx, cy, length, height, angle } = span.box;
      const [c, s] = [Math.cos(angle), Math.sin(angle)];
      const along = (x - cx) * c + (y - cy) * s + length / 2;
      const across = (y - cy) * c - (x - cx) * s;
      const d = off + Math.max(-along, along - length, 0) + 4 * Math.max(Math.abs(across) - height / 2, 0);
      if (!best || d < best.d) best = { d, span, part: along / length, across, height };
    }
  }
  if (!best) return null;
  const { span, part, across, height } = best;
  const node = span.firstChild;
  if (!node) return null;
  if (Math.abs(across) > 1.5 * height) return [node, across > 0 ? node.length : 0];
  const wide = (n) => measure(span.line, node.data.slice(0, n)).width;
  const goal = part * wide(node.length);
  let [lo, hi] = [0, node.length];
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((wide(mid) + wide(mid + 1)) / 2 < goal) lo = mid + 1; else hi = mid;
  }
  return [node, lo];
}

/** Starts a selection where the mouse was pressed. `done` runs when the button is let go. */
function dragSelection(e, done) {
  const sel = getSelection();
  const start = e.shiftKey && !sel.isCollapsed ? [sel.anchorNode, sel.anchorOffset] : nearest(e.clientX, e.clientY);
  let at = e;
  let frame;
  const extend = () => {
    const end = nearest(at.clientX, at.clientY);
    if (start?.[0].isConnected && end) sel.setBaseAndExtent(...start, ...end);
  };
  const scroll = () => {
    const r = S.view.el.getBoundingClientRect();
    const by = at.clientY < r.top + 15 ? -12 : at.clientY > r.bottom - 15 ? 12 : 0;
    if (by) { S.view.el.scrollTop += by; extend(); }
    frame = requestAnimationFrame(scroll);
  };
  const move = (m) => {
    if (!frame && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return;
    at = m;
    extend();
    frame ??= requestAnimationFrame(scroll);
  };
  const up = () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    cancelAnimationFrame(frame);
    done();
  };
  if (e.shiftKey) extend(); else sel.removeAllRanges();
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
}
document.addEventListener('mousedown', (e) => {
  if (e.button || !S.view || !tools[S.tool].text || !e.target.closest('.page') || e.target.closest('.box, .field-input')) return;
  // The browser itself takes care of double and triple clicks.
  if (e.detail > 1) return addEventListener('mouseup', () => setTimeout(showBar), { once: true });
  e.preventDefault();
  S.view.el.focus({ preventScroll: true });
  dragSelection(e, showBar);
});

// ---- What is selected

/** The selected pieces of lines: [{pv, span, text, from, rect}], in reading order. `from` is where they begin in the line. */
export function selection() {
  const sel = getSelection();
  if (sel.isCollapsed || !S.view) return [];
  const all = sel.getRangeAt(0);
  const out = [];
  for (const pv of [...S.view.mounted.values()].sort((a, b) => a.i - b.i)) {
    if (!all.intersectsNode(pv.text)) continue;
    for (const span of pv.text.querySelectorAll('span')) {
      if (!all.intersectsNode(span)) continue;
      const r = document.createRange();
      r.selectNodeContents(span);
      if (span.contains(all.startContainer)) r.setStart(all.startContainer, all.startOffset);
      if (span.contains(all.endContainer)) r.setEnd(all.endContainer, all.endOffset);
      const rect = pv.toRect(r.getBoundingClientRect());
      if (r.collapsed || rect.w < 0.2) continue;
      if (span.upright) Object.assign(rect, { y: span.line.rect.y, h: span.line.rect.h });
      out.push({ pv, span, text: r.toString(), from: r.startContainer === span ? 0 : r.startOffset, rect });
    }
  }
  return out;
}
/** The selection by page: [[pv, rects]]. */
export function selectedAreas() {
  const by = new Map();
  for (const { pv, rect } of selection()) by.set(pv, [...(by.get(pv) ?? []), rect]);
  return [...by];
}
export const clearSelection = () => getSelection().removeAllRanges();

document.addEventListener('copy', (e) => {
  const parts = selection();
  if (!parts.length || e.target.closest?.('input, textarea, [contenteditable]')) return;
  e.preventDefault();
  e.clipboardData.setData('text/plain', parts.map((p) => p.text + (p.span.lastOfBlock ? '\n' : '')).join('\n').trimEnd());
});

// ---- The bar that appears next to a selection

let closeBar;
/** Buttons for a selection: [{icon, label, run, more}]. Filled by the tools. Those with `more` are in a menu at the end. */
export const selectionActions = [{ icon: 'copy', label: 'Copy', run: () => document.execCommand('copy') }];
function showBar() {
  closeBar?.();
  closeBar = null;
  const parts = selection();
  if (!parts.length) return;
  if (tools[S.tool].selected) return tools[S.tool].selected();
  const bar = h('div', { class: 'selection-bar', role: 'toolbar', 'aria-label': 'Selected text', onpointerdown: (e) => e.preventDefault() },
    selectionActions.filter((a) => !a.more).map((a) => button({ icon: a.icon, label: a.label, text: a.label, onclick: () => act(a) })),
    button({ icon: 'more', label: 'More', onclick: (e) => popupMenu(e.currentTarget, selectionActions.filter((a) => a.more).map((a) => ({ text: a.label, run: () => act(a) }))) }));
  closeBar = floatAt(parts[0].pv, parts[0].rect, bar);
}
async function act(a) {
  try { await a.run(); } catch (e) { report(e); }
  hideBar();
}
function hideBar() { closeBar?.(); closeBar = null; }
document.addEventListener('keyup', (e) => { if (e.shiftKey && e.key.startsWith('Arrow') && getSelection().anchorNode?.parentElement?.closest('.text')) showBar(); });
document.addEventListener('selectionchange', () => { if (getSelection().isCollapsed) hideBar(); });
on('changed', hideBar);
on('tool', hideBar);
