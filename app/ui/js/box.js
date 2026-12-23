// A frame around something on a page that can be opened, dragged, resized, nudged with the arrow keys and deleted.
import { snapArea, snapPoint } from './snap.js';
import { clamp, h, report } from './ui.js';

const MIN = 6;
const setRect = (el, r) => Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });

/**
 * Options: label, class, title,
 *   open(event)      a click or Enter,
 *   move(rect, d)    after dragging or nudging, d = {dx, dy},
 *   follow(rect)     at every step, before `move`,
 *   remove()         the Delete key,
 *   border           only the border drags; the inside is for clicks,
 *   resize           corner handles, keeping the shape unless Shift is held,
 *   free             the other way round: Shift keeps the shape,
 *   sides            handles at the sides as well, which change only one direction,
 *   inside           keeps all of it on the page,
 *   min              the smallest width and height,
 *   ghost            whether to drag a copy of the page picture along.
 */
export function makeBox(pv, rect, o) {
  const el = h('div', { class: `box ${o.move ? 'movable ' : ''}${o.class ?? ''}`, tabIndex: 0, role: 'button', 'aria-label': o.label, title: o.title });
  if (o.border && o.move) el.append(...['n', 'e', 's', 'w'].map((s) => h('i', { class: `grip ${s}` })));
  if (o.resize) el.append(...['nw', 'ne', 'sw', 'se'].map((c) => h('b', { class: `corner ${c}`, dataset: { corner: c } })));
  // On a small frame they would lie on top of the corners.
  if (o.resize && o.sides) {
    const room = 34 / pv.view.scale;
    el.append(...[...(rect.w > room ? 'ns' : ''), ...(rect.h > room ? 'ew' : '')].map((c) => h('b', { class: `corner ${c}`, dataset: { corner: c } })));
  }
  let start = { ...rect };
  let at = { ...rect };
  let ghost;
  let later;
  setRect(el, at);

  const show = (r) => {
    // Something always stays on the page, so that it can be dragged back.
    const [w, hh] = o.inside ? [r.w, r.h] : [MIN, MIN];
    r = { ...r, x: clamp(r.x, w - r.w, pv.page.w - w), y: clamp(r.y, hh - r.h, pv.page.h - hh) };
    at = r;
    setRect(el, r);
    o.follow?.(r);
    if (o.ghost && !ghost) {
      ghost = pv.snapshot(start);
      pv.live.append(ghost);
    }
    if (ghost) setRect(ghost, r);
  };
  const finish = async () => {
    el.classList.add('busy');
    try {
      await o.move(at, { dx: at.x - start.x, dy: at.y - start.y });
      start = { ...at };
      await pv.painted();
    } catch (e) {
      at = { ...start };
      setRect(el, at);
      o.follow?.(at);
      report(e);
    } finally {
      ghost?.remove();
      ghost = null;
      el.classList.remove('busy');
    }
  };
  const resized = (corner, dx, dy, free) => {
    const [left, top] = [corner.includes('w'), corner.includes('n')];
    if (corner.length === 1) return pushed(corner, left, top, dx, dy, free !== !!o.free);
    // Corners stop at the edge of the page.
    const maxW = Math.max(start.w, left ? start.x + start.w : pv.page.w - start.x);
    const maxH = Math.max(start.h, top ? start.y + start.h : pv.page.h - start.y);
    const min = o.min ?? MIN;
    let w = clamp(start.w + (left ? -dx : dx), min, maxW);
    let hh = clamp(start.h + (top ? -dy : dy), min, maxH);
    if (!free) {
      const k = Math.min(Math.max(w / start.w, hh / start.h), maxW / start.w, maxH / start.h);
      [w, hh] = [start.w * k, start.h * k];
    }
    return { x: left ? start.x + start.w - w : start.x, y: top ? start.y + start.h - hh : start.y, w, h: hh };
  };

  /** One side is moved. To keep the shape, the frame grows or shrinks to both sides of the other direction. */
  const pushed = (side, left, top, dx, dy, shift) => {
    const min = o.min ?? MIN;
    const flat = 'ew'.includes(side);
    const [p, s, q, t, far, by, back] = flat ? ['x', 'w', 'y', 'h', pv.page.w, dx, left] : ['y', 'h', 'x', 'w', pv.page.h, dy, top];
    const size = clamp(start[s] + (back ? -by : by), min, Math.max(start[s], back ? start[p] + start[s] : far - start[p]));
    const other = shift ? (start[t] * size) / start[s] : start[t];
    return { [p]: back ? start[p] + start[s] - size : start[p], [s]: size, [q]: start[q] + (start[t] - other) / 2, [t]: other };
  };

  el.addEventListener('pointerdown', (e) => {
    const { corner } = e.target.dataset;
    const grip = e.target.matches('.grip');
    if (e.button || el.classList.contains('busy') || (e.target !== el && !corner && !grip)) return;
    e.stopPropagation();
    e.preventDefault();
    el.focus({ preventScroll: true });
    el.setPointerCapture(e.pointerId);
    let moved = false;
    // The window hears the release even if this frame has been drawn again in the meantime.
    const drag = (m) => {
      let [dx, dy] = pv.way(e, m);
      if (!o.move || (o.border && !grip && !corner)) return;
      if (!moved && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 4) return;
      moved = true;
      if (corner) {
        const [x, y] = [start.x + (corner.includes('w') ? 0 : start.w), start.y + (corner.includes('n') ? 0 : start.h)];
        const to = snapPoint(pv, { x: x + dx, y: y + dy }, m);
        [dx, dy] = [to.x - x, to.y - y];
      } else {
        const [sx, sy] = snapArea(pv, { ...start, x: start.x + dx, y: start.y + dy }, m);
        [dx, dy] = [dx + sx, dy + sy];
      }
      show(corner ? resized(corner, dx, dy, m.shiftKey !== !!o.free) : { ...start, x: start.x + dx, y: start.y + dy });
    };
    const stop = (u) => {
      window.removeEventListener('pointermove', drag);
      window.removeEventListener('pointerup', stop);
      window.removeEventListener('pointercancel', stop);
      if (moved) finish();
      else if (u.type === 'pointerup' && !grip && !corner) o.open?.(u);
    };
    window.addEventListener('pointermove', drag);
    window.addEventListener('pointerup', stop);
    window.addEventListener('pointercancel', stop);
  });
  el.addEventListener('keydown', (e) => {
    if (e.target !== el || e.metaKey || e.ctrlKey || el.classList.contains('busy')) return;
    const arrow = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (arrow && o.move) {
      const step = e.shiftKey ? 10 : 1;
      show({ ...at, x: at.x + arrow[0] * step, y: at.y + arrow[1] * step });
      clearTimeout(later);
      later = setTimeout(finish, 600);
    } else if ((e.key === 'Delete' || e.key === 'Backspace') && o.remove) {
      Promise.resolve(o.remove()).catch(report);
    } else if (e.key === 'Enter' && o.open) {
      o.open(null);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  });
  return el;
}
