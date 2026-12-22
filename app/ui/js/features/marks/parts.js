// Controls and gestures that several of these tools share.
import { snapPoint } from '../../snap.js';
import { S, css, settle, swatch } from '../../tools.js';
import { clamp, h, svg } from '../../ui.js';

/** A control with its name in front, for the Format panel. */
export const row = (label, control) => h('label', { class: 'opt' }, h('span', {}, label), control);
export const choose = (label, options, value, change) => row(label, h('select', { 'aria-label': label, onchange: (e) => change(e.target.value) }, options.map(([v, text]) => h('option', { value: v, selected: v === value }, text))));
export const check = (label, value, change) => h('label', { class: 'opt check' }, h('input', { type: 'checkbox', checked: value, onchange: (e) => change(e.target.checked) }), h('span', {}, label));
/** A colour that can also be none. */
export function maybeColor(label, value, usual, change) {
  const box = h('input', { type: 'checkbox', checked: !!value, 'aria-label': `${label}, on or off`, onchange: (e) => { pick.hidden = !e.target.checked; change(e.target.checked ? (value ??= usual) : null); } });
  const pick = swatch(label, value ?? usual, (c) => { value = c; change(c); });
  pick.hidden = !value;
  return h('div', { class: 'opt' }, h('span', {}, label), h('span', { class: 'row' }, pick, box));
}

/** Shows a place in the document. */
export async function goTo(page, y = null) {
  if (!(await settle())) return;
  S.view.goTo(page);
  if (y == null) return;
  const { el, tops, lefts, scale, turned } = S.view;
  const at = S.view.placeOf(page, { x: 0, y, w: 0, h: 0 });
  // The place comes to the edge of the window where reading starts, which is another one in a turned view.
  if (!turned) el.scrollTop = tops[page] + at.y * scale - 24;
  else if (turned === 2) el.scrollTop = tops[page] + at.y * scale - el.clientHeight + 24;
  else el.scrollLeft = lefts[page] + at.x * scale + (turned === 1 ? 24 - el.clientWidth : -24);
  S.view.update();
}
/** The place at the top of the window: {page, y}. */
export function place() {
  const { view } = S;
  const page = view.current ?? 0;
  if (view.turned) return { page, y: null };
  const y = (view.el.scrollTop - view.tops[page]) / view.scale;
  return { page, y: y > 4 ? Math.min(y, view.doc.pages[page].h) : null };
}

/** Follows the mouse until the button is let go. */
export function follow(move, up) {
  const stop = (e) => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', stop);
    removeEventListener('pointercancel', stop);
    up(e);
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}
/** Lets the person draw a frame. Calls done(rect), with null for a click. */
export function drag(pv, e, a, done, name = 'frame') {
  e.preventDefault();
  a = snapPoint(pv, a, e);
  const el = h('div', { class: name });
  pv.live.append(el);
  let r = null;
  follow((m) => {
    const b = snapPoint(pv, pv.toPoint(m.clientX, m.clientY), m);
    const [x0, x1] = [a.x, b.x].map((v) => clamp(v, 0, pv.page.w)).sort((p, q) => p - q);
    const [y0, y1] = [a.y, b.y].map((v) => clamp(v, 0, pv.page.h)).sort((p, q) => p - q);
    r = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
  }, () => { el.remove(); done(r && r.w > 4 && r.h > 4 ? r : null); });
}

/** `b`, or with Shift the nearest point in one of eight directions from `a`. */
export function snap(a, b, on) {
  if (!on) return b;
  const turn = Math.round(Math.atan2(b[1] - a[1], b[0] - a[0]) / (Math.PI / 4)) * (Math.PI / 4);
  const far = Math.hypot(b[0] - a[0], b[1] - a[1]);
  return [a[0] + far * Math.cos(turn), a[1] + far * Math.sin(turn)];
}

/** A drawing over a whole page, in points. */
export const sheet = (pv, ...kids) => svg('svg', { class: 'sheet', viewBox: `0 0 ${pv.page.w} ${pv.page.h}` }, ...kids);
export const pen = (color, width, more = {}) => ({ fill: 'none', stroke: css(color), 'stroke-width': width, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', ...more });
export const pathOf = (points, closed) => points.length ? `M${points.map((p) => p.join(' ')).join('L')}${closed ? 'Z' : ''}` : '';
export const sizeOf = (n) => (n == null ? '' : n < 1000 ? `${n} bytes` : n < 1e6 ? `${(n / 1000).toFixed(n < 1e4 ? 1 : 0)} kB` : `${(n / 1e6).toFixed(1)} MB`);
