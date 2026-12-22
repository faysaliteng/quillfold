// Back and forward: the places that somebody jumped away from.
import { S, settle } from './tools.js';
import { emit, on } from './ui.js';

const MOST = 60;
/** The places before and after the present one, for each view. */
const trails = new WeakMap();
const trail = (view) => { if (!trails.has(view)) trails.set(view, { past: [], next: [] }); return trails.get(view); };

function here(view) {
  const i = view.current ?? 0;
  return { page: view.doc.pages[i], x: (view.el.scrollLeft - (view.lefts[i] ?? 0)) / view.scale, y: (view.el.scrollTop - (view.tops[i] ?? 0)) / view.scale, scale: view.scale, fit: view.fit };
}
const near = (a, b) => a.page === b.page && Math.abs(a.y - b.y) < 12 && Math.abs(a.x - b.x) < 12 && Math.abs(a.scale / b.scale - 1) < 0.01;
/** Leaves out pages that are gone, and places that are where the window is already. */
function trim(view, list) {
  const now = here(view);
  while (list.length && (near(list.at(-1), now) || !view.doc.pages.includes(list.at(-1).page))) list.pop();
}
/** Whether there is a place to go to: 'past' or 'next'. */
export function can(way) {
  const { view } = S;
  if (!view?.tops) return false;
  const now = here(view);
  return trail(view)[way].some((p) => view.doc.pages.includes(p.page) && !near(p, now));
}

let moving = false;
// Every jump says so before it happens: links, bookmarks, search, page numbers.
on('jump', (view) => {
  if (moving || !view.tops || view.plain || view.tops[view.current ?? 0] == null) return;
  const t = trail(view);
  const now = here(view);
  if (!t.past.length || !near(t.past.at(-1), now)) t.past.push(now);
  if (t.past.length > MOST) t.past.shift();
  t.next = [];
  // The buttons follow when the view has arrived.
  requestAnimationFrame(() => emit('view'));
});
export async function travel(from, to) {
  const { view } = S;
  if (!view || !(await settle())) return;
  const t = trail(view);
  trim(view, t[from]);
  const p = t[from].pop();
  if (!p) return;
  t[to].push(here(view));
  moving = true;
  try {
    const i = view.doc.pages.indexOf(p.page);
    view.goTo(i);
    if (p.fit) { if (p.fit !== view.fit || Math.abs(p.scale / view.scale - 1) > 0.001) view.applyFit(p.fit); } else if (p.scale !== view.scale || view.fit) view.zoomTo(p.scale);
    view.el.scrollTop = view.tops[i] + p.y * view.scale;
    view.el.scrollLeft = view.lefts[i] + p.x * view.scale;
    view.asked = i;
    view.update();
  } finally { moving = false; }
  emit('view');
}
export const back = () => travel('past', 'next');
export const forward = () => travel('next', 'past');
// The two extra buttons of a mouse.
addEventListener('mouseup', (e) => {
  if (!S.doc || (e.button !== 3 && e.button !== 4)) return;
  e.preventDefault();
  if (e.button === 3) back(); else forward();
});
