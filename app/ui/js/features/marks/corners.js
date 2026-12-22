// Setting corners one after the other, for shapes and for measuring.
import { setUnfinished } from '../../tools.js';
import { clamp, on as listen, report, svg } from '../../ui.js';
import { snapPoint } from '../../snap.js';
import { pathOf, sheet, snap } from './parts.js';

/** What is being drawn, if anything. */
let now = null;
listen('active', () => now?.stop());

/**
 * A press handler that collects corners. Options, each a function of nothing unless it says otherwise:
 * closed, need, most (numbers of corners), look (attributes of the line), done(pv, points), tell(points) for a label at the mouse.
 */
export const corners = (o) => (pv, e, point) => {
  e.preventDefault();
  const first = snapPoint(pv, point, e);
  const at = [first.x, first.y];
  if (now) {
    if (now.pv === pv) now.add(at, e);
    return;
  }
  const points = [at];
  let to = at;
  const line = svg('path', o.look());
  const dots = svg('path', { class: 'dots' });
  const words = svg('text', { class: 'live-value' });
  const el = sheet(pv, line, dots, words);
  pv.live.append(el);
  const same = (a, b, px = 6) => Math.hypot(a[0] - b[0], a[1] - b[1]) * pv.view.scale < px;
  const draw = () => {
    const all = same(to, points.at(-1), 1) ? points : [...points, to];
    line.setAttribute('d', pathOf(all, o.closed?.() && all.length > 2));
    const r = 3 / pv.view.scale;
    dots.setAttribute('d', points.map(([x, y]) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`).join(''));
    const said = o.tell?.(all);
    words.textContent = said ?? '';
    if (said) { words.setAttribute('font-size', 12 / pv.view.scale); words.setAttribute('x', to[0] + 10 / pv.view.scale); words.setAttribute('y', to[1] - 8 / pv.view.scale); words.setAttribute('stroke-width', 4 / pv.view.scale); }
  };
  const on = (e) => { const p = snapPoint(pv, pv.toPoint(e.clientX, e.clientY), e); return [clamp(p.x, 0, pv.page.w), clamp(p.y, 0, pv.page.h)]; };
  const move = (m) => { to = snap(points.at(-1), on(m), m.shiftKey); draw(); };
  // Clicks next to the page set corners at its edge.
  const beside = (m) => { if (!m.button && pv.view.el.contains(m.target) && !pv.el.contains(m.target)) { m.preventDefault(); m.stopPropagation(); add(on(m), m); } };
  const stop = () => {
    rest();
    el.remove();
  };
  /** No more corners. */
  const rest = () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerdown', beside, true);
    removeEventListener('pointerup', up);
    removeEventListener('keydown', keys, true);
    now = null;
    setUnfinished(null);
  };
  const need = o.need?.() ?? 2;
  const most = o.most?.() ?? Infinity;
  const finish = async () => {
    if (points.length < need) { stop(); return true; }
    const kept = [...points];
    // The drawing stays until the page shows the result.
    rest();
    try { await o.done(pv, kept); await pv.painted(); return true; } catch (err) { report(err); return false; } finally { el.remove(); }
  };
  const add = (p, ev) => {
    p = snap(points.at(-1), p, ev.shiftKey);
    const back = o.closed?.() && points.length >= 3 && same(p, points[0], 9);
    if (back || ev.detail > 1 || same(p, points.at(-1), 2)) { if (points.length >= need) finish(); return; }
    points.push(p);
    to = p;
    if (points.length >= most) finish(); else draw();
  };
  // A line can also be drawn by dragging.
  const up = (u) => {
    removeEventListener('pointerup', up);
    if (points.length === 1 && !same(on(u), points[0], 8)) add(on(u), { shiftKey: u.shiftKey, detail: 1 });
  };
  const keys = (k) => {
    if (k.target.closest?.('input, textarea, select')) return;
    if (k.key === 'Enter') finish();
    else if (k.key === 'Escape') stop();
    else if (k.key === 'Backspace') { if (points.length > 1) points.pop(); else return stop(); draw(); }
    else return;
    k.preventDefault();
    k.stopPropagation();
  };
  addEventListener('pointermove', move);
  addEventListener('pointerdown', beside, true);
  addEventListener('pointerup', up);
  addEventListener('keydown', keys, true);
  now = { pv, add, stop };
  setUnfinished(finish);
  draw();
};
