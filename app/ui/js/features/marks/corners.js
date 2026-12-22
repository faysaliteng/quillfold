// Setting corners one after the other, for shapes and for measuring.
import { setUnfinished } from '../../tools.js';
import { on, report, svg } from '../../ui.js';
import { pathOf, sheet, snap } from './parts.js';

/** What is being drawn, if anything. */
let now = null;
on('active', () => now?.stop());

/**
 * A press handler that collects corners. Options, each a function of nothing unless it says otherwise:
 * closed, need, most (numbers of corners), look (attributes of the line), done(pv, points), tell(points) for a label at the mouse.
 */
export const corners = (o) => (pv, e, point) => {
  e.preventDefault();
  const at = [point.x, point.y];
  if (now) {
    if (now.pv !== pv) return;
    now.add(at, e);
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
  const move = (m) => { const p = pv.toPoint(m.clientX, m.clientY); to = snap(points.at(-1), [p.x, p.y], m.shiftKey); draw(); };
  const stop = () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    removeEventListener('keydown', keys, true);
    el.remove();
    now = null;
    setUnfinished(null);
  };
  const need = o.need?.() ?? 2;
  const most = o.most?.() ?? Infinity;
  const finish = async () => {
    if (points.length < need) { stop(); return true; }
    const kept = [...points];
    // The drawing stays until the page shows the result.
    removeEventListener('pointermove', move);
    removeEventListener('keydown', keys, true);
    now = null;
    setUnfinished(null);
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
    const p = pv.toPoint(u.clientX, u.clientY);
    if (now && points.length === 1 && !same([p.x, p.y], points[0], 8)) add([p.x, p.y], { shiftKey: u.shiftKey, detail: 1 });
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
  addEventListener('pointerup', up);
  addEventListener('keydown', keys, true);
  now = { pv, add, stop };
  setUnfinished(finish);
  draw();
};
