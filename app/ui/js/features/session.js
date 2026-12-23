// Remembers which documents were open and where each one was left, and opens them again.
import { S } from '../tools.js';
import { emit, on, prefs } from '../ui.js';

/** How many documents are remembered. */
const MANY = 60;

/** Whether the documents of last time are opened at the start, and whether a document opens where it was left. */
export const reopens = () => prefs.get('reopen', true);
export const remembers = () => prefs.get('remember-places', true);

/** Once quitting has begun, the documents are closed one after the other. What was open before that counts. */
let frozen = false;
export const freeze = (yes) => { frozen = yes; if (!yes) note(); };

function note() {
  if (frozen) return;
  const open = S.docs.filter((d) => d.info.path).map((d) => d.info.path);
  prefs.set('session', { open, active: S.doc?.info.path ?? null });
}
/** The documents of last time, and the one that was in front. */
export const lastTime = () => prefs.get('session', { open: [], active: null });

let soon;
function place() {
  const { doc, view } = S;
  if (!doc?.info.path || !view?.tops || !view.ready || !remembers()) return;
  clearTimeout(soon);
  soon = setTimeout(() => {
    if (S.view !== view || !view.el.clientHeight || document.body.classList.contains('present')) return;
    const page = view.current ?? 0;
    if (view.tops[page] == null) return;
    // From the top left of the page, in points, so that it fits windows of any size.
    const at = [view.el.scrollLeft - view.lefts[page], view.el.scrollTop - view.tops[page]].map((v) => Math.round(v / view.scale * 10) / 10);
    const now = { page, at, zoom: view.scale, fit: view.fit, turned: view.turned };
    const { [doc.info.path]: _, ...rest } = prefs.get('places', {});
    prefs.set('places', Object.fromEntries([[doc.info.path, now], ...Object.entries(rest)].slice(0, MANY)));
  }, 250);
}
for (const name of ['scrolled', 'zoom', 'page', 'view']) on(name, place);
for (const name of ['active', 'saved-as', 'closed']) on(name, note);

/** Puts a document that was just opened where it was left. False if it was not here before. */
export function putBack({ doc, view } = S) {
  view.ready = true;
  const p = remembers() && prefs.get('places', {})[doc.info.path];
  if (!p || !(p.page < doc.pages.length) || !view.el.clientHeight) return false;
  view.turned = p.turned ?? 0;
  view.current = p.page;
  view.layout();
  if (p.fit) view.applyFit(p.fit); else view.zoomTo(p.zoom);
  view.goTo(p.page, null, true);
  view.el.scrollLeft = view.lefts[p.page] + p.at[0] * view.scale;
  view.el.scrollTop = view.tops[p.page] + p.at[1] * view.scale;
  view.update();
  emit('view');
  // The page was not turned to, so nobody has heard of it yet, such as the list of pages.
  emit('page', view);
  return true;
}
