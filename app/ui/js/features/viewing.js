// The frame in the page column, fitting to what can be seen on a page, full screen that goes on by itself, and how a file wants to be shown.
import { call } from '../host.js';
import { feature } from '../features.js';
import { column, grid } from '../pages.js';
import { addCommands } from '../ribbon.js';
import { showSide } from '../side.js';
import { S, settle } from '../tools.js';
import { askForm, clamp, emit, h, on, prefs, safely, toast } from '../ui.js';
import { FULL_SIZE } from '../view.js';
import { follow } from './marks/parts.js';

// ---- The frame around the visible part

let frames = [];
function drawFrames() {
  const { view } = S;
  if (!view?.tops || !column.el.offsetParent || !view.el.clientHeight) { frames.forEach((f) => f.remove()); frames = []; return; }
  const r = view.el.getBoundingClientRect();
  const seen = [];
  for (const [page, pv] of view.mounted) {
    const p = pv.el.getBoundingClientRect();
    const [left, top, right, bottom] = [Math.max(r.left, p.left), Math.max(r.top, p.top), Math.min(r.left + view.el.clientWidth, p.right), Math.min(r.top + view.el.clientHeight, p.bottom)];
    const it = column.items.get(page);
    if (right - left < 2 || bottom - top < 2 || !it) continue;
    seen.push([it, page, pv.toRect({ left, top, width: right - left, height: bottom - top })]);
  }
  while (frames.length > seen.length) frames.pop().remove();
  seen.forEach(([it, page, part], n) => {
    const el = (frames[n] ??= h('i', { class: 'seen-part', title: 'Drag to move what you see', onpointerdown: drag, onclick: (e) => e.stopPropagation() }));
    if (el.parentElement !== it.canvas.parentElement) it.canvas.parentElement.append(el);
    const c = it.canvas;
    const k = c.offsetWidth / page.w;
    const [x, y] = [clamp(part.x, 0, page.w), clamp(part.y, 0, page.h)];
    Object.assign(el.style, { left: `${c.offsetLeft + x * k}px`, top: `${c.offsetTop + y * k}px`, width: `${Math.min(part.w, page.w - x) * k}px`, height: `${Math.min(part.h, page.h - y) * k}px` });
  });
}
function drag(e) {
  if (e.button) return;
  e.preventDefault();
  e.stopPropagation();
  const { view } = S;
  const page = view.doc.pages.find((p) => column.items.get(p)?.canvas.parentElement === e.currentTarget.parentElement);
  const k = view.scale / column.items.get(page).scale;
  let [x, y] = [e.clientX, e.clientY];
  follow((m) => {
    const [dx, dy] = [(m.clientX - x) * k, (m.clientY - y) * k];
    [x, y] = [m.clientX, m.clientY];
    // In a turned view, down on the page is another way on the screen.
    const way = [[dx, dy], [-dy, dx], [-dx, -dy], [dy, -dx]][view.turned];
    view.el.scrollLeft += way[0];
    view.el.scrollTop += way[1];
  }, () => {});
}
for (const name of ['scrolled', 'zoom', 'page', 'active', 'changed', 'tool', 'view']) on(name, () => requestAnimationFrame(drawFrames));
new ResizeObserver(drawFrames).observe(column.el);

// ---- Fit to what can be seen on the page

const fitSeen = safely(async () => {
  if (!(await settle())) return;
  const { doc, view } = S;
  const i = view.current ?? 0;
  const r = await call('content_box', { doc: doc.id, page: i });
  if (view !== S.view || !doc.pages[i]) return;
  emit('jump', view);
  const p = view.placeOf(i, r);
  view.zoomTo(Math.min((view.el.clientWidth - 24) / p.w, 8 * FULL_SIZE));
  view.el.scrollLeft = view.lefts[i] + (p.x + p.w / 2) * view.scale - view.el.clientWidth / 2;
  view.el.scrollTop = view.tops[i] + p.y * view.scale - 12;
  view.asked = i;
  view.update();
});

// ---- Full screen that goes on by itself

/** What the file says about each page: {effect, time, stay}. */
let turns = [];
let showing = false;
let timer = 0;
/** Effects of other programs, by what comes nearest here. */
const LIKE = { cover: 'slide', blinds: 'wipe', split: 'wipe', dissolve: 'fade', other: 'fade' };
const heeds = () => prefs.get('heed-turns', true);
function turned() {
  clearTimeout(timer);
  if (!showing || !S.view) return;
  const t = heeds() ? turns[S.view.current ?? 0] : null;
  const effect = t?.effect ? LIKE[t.effect] ?? t.effect : prefs.get('effect', '');
  document.body.dataset.effect = effect;
  document.body.style.setProperty('--turn', t?.effect ? `${clamp(t.time, 0.1, 5)}s` : '');
  const stay = t?.stay ?? (prefs.get('advance', 0) || null);
  if (stay == null) return;
  timer = setTimeout(() => {
    if (!showing || S.view.turn(1) || !prefs.get('advance-loop', false)) return;
    S.view.goTo(0, null, true);
  }, Math.max(0.2, stay) * 1000);
}
on('present', safely(async (yes) => {
  showing = yes;
  clearTimeout(timer);
  turns = [];
  if (!yes) return;
  turned();
  const { doc } = S;
  const got = heeds() ? await call('turns', { doc: doc.id }) : [];
  if (doc !== S.doc || !showing) return;
  turns = got;
  turned();
}));
on('page', turned);

const EFFECTS = [['', 'None'], ['fade', 'Fade'], ['slide', 'Push'], ['cover', 'Cover'], ['wipe', 'Wipe'], ['grow', 'Grow from the middle'], ['dissolve', 'Dissolve'], ['blinds', 'Blinds'], ['split', 'Split']];
async function pageTurns() {
  const { doc } = S;
  const now = S.view.current ?? 0;
  const chosen = S.tool === 'pages' ? grid.indexes() : [];
  const t = (await call('turns', { doc: doc.id }))[now];
  const known = EFFECTS.some(([k]) => k === t.effect);
  const v = await askForm({
    title: 'Page changes in the file', note: 'They are stored in the PDF, and other programs show them in full screen, too.', wide: false,
    fields: [
      { id: 'effect', label: 'When a page appears', type: 'select', options: known ? EFFECTS : [[t.effect, 'As it is'], ...EFFECTS], value: t.effect },
      { id: 'time', label: 'Seconds for the change', type: 'number', min: 0.1, max: 30, step: 0.1, value: t.time },
      { id: 'goes', label: 'The next page comes by itself', type: 'check', value: t.stay != null },
      { id: 'stay', label: 'After how many seconds', type: 'number', min: 0, max: 3600, step: 0.5, value: t.stay ?? 5, when: (f) => f.goes },
      { id: 'where', label: 'For', type: 'select', options: [['all', 'All pages'], ['this', `Page ${now + 1}`], ...(chosen.length ? [['chosen', 'The chosen pages']] : [])], value: chosen.length ? 'chosen' : 'all' },
    ],
    ok: 'Save', check: (f) => !EFFECTS.some(([k]) => k === f.effect) && 'Choose a way that can be stored here.',
  });
  const pages = { all: doc.pages.map((_, i) => i), this: [now], chosen }[v.where];
  await doc.run('set_turns', { pages, turn: { effect: v.effect, time: v.time ?? 1, stay: v.goes ? v.stay ?? 5 : null } }, { pages: [] });
  toast('Page changes set. They show in full screen.');
}

// ---- How a file wants to be opened

const PANELS = { bookmarks: 'bookmarks', thumbnails: 'pages', layers: 'layers', files: 'attachments' };
const LAYOUTS = { single: { spread: 'one', paged: true }, column: { spread: 'one', paged: false }, facing: { spread: 'two', paged: false }, book: { spread: 'cover', paged: false } };
/** Shows a document that is new here as its file asks for. */
export const openAsAsked = safely(async (doc) => {
  if (!prefs.get('heed-opening', true)) return;
  const p = await call('opening', { doc: doc.id });
  const { view } = doc;
  if (!p || doc !== S.doc) return;
  if (LAYOUTS[p.layout]) { view.asks = LAYOUTS[p.layout]; view.arrange(view.asks); }
  if (p.zoom === 'page' || p.zoom === 'width') view.applyFit(p.zoom);
  else if (p.zoom) view.zoomTo((parseFloat(p.zoom) / 100) * FULL_SIZE);
  if (p.page) view.goTo(p.page, null, true);
  if (PANELS[p.panel]) showSide(PANELS[p.panel]);
  if (p.full_screen) toast('This document is made for the full screen.', '', { text: 'Show it there', run: () => emit('command', 'present') });
});

addCommands({ 'fit-visible': { icon: 'fitseen', label: 'Fit content', title: 'Makes what is on the page as wide as the window, without the margins', run: fitSeen } });
feature({ id: 'page-turns', group: 'View', title: 'Changes in the file', text: 'Stores how pages appear in full screen, and how long each stays.', icon: 'effect', run: pageTurns });
