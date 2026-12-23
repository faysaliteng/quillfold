// The panel for what stands on the page: text boxes, pictures and drawings. A click chooses one, also where others cover it.
import { choose, chosen, filter, pick, things, viewOf } from '../arrange.js';
import { work } from '../edit.js';
import { feature } from '../features.js';
import { addPanel, showSide } from '../side.js';
import { METRIC } from '../snap.js';
import { S } from '../tools.js';
import { h, icon, on, safely } from '../ui.js';

const KINDS = [['text', 'Text', 'edittext'], ['image', 'Pictures', 'picture'], ['path', 'Drawings', 'shapes'], ['shading', 'Shadings', 'shading']];
const ONE = { image: 'Picture', path: 'Drawing', shading: 'Shading' };
const SHAPES = { line: 'Line', polyline: 'Lines', polygon: 'Polygon', rect: 'Rectangle', rounded: 'Rounded rectangle', ellipse: 'Ellipse' };
/** So many of each kind are listed. Plans can have a hundred thousand lines. */
const MOST = 500;

const title = h('p', { class: 'small', role: 'status' });
const list = h('div', { class: 'list tree', role: 'tree', 'aria-label': 'On this page', 'aria-multiselectable': 'true' });
const panel = h('div', { class: 'panel' }, h('div', { class: 'panel-bar' }, title), list);
const folded = new Set();
/** The page that is listed, and what is on it. */
let listed = { page: null, all: [] };

const key = (t) => `${t.kind} ${t.id}`;
const long = (v) => (METRIC ? `${Math.round(v / 72 * 25.4)}` : `${(v / 72).toFixed(1)}`);
const size = (r) => `${long(r.w)} × ${long(r.h)} ${METRIC ? 'mm' : 'in'}`;
const nameOf = (t, n) => (t.kind === 'text' ? t.block.lines.map((l) => l.text).join(' ').trim().slice(0, 120) || 'Text without letters' : `${t.shape?.cover ? 'White-out' : SHAPES[t.shape?.kind] ?? ONE[t.kind]} ${n + 1}`);

async function fill() {
  const { doc, view } = S;
  if (!doc || view.current == null) return;
  const page = doc.pages[view.current];
  const all = await things(view.current);
  if (doc !== S.doc || page !== doc.pages[S.view.current]) return;
  listed = { page, all };
  draw();
}
function draw() {
  const { page, all } = listed;
  title.textContent = `Page ${S.doc.called(S.doc.pages.indexOf(page))}`;
  const rows = KINDS.flatMap(([kind, label, picture]) => {
    const mine = all.filter((t) => t.kind === kind);
    if (!mine.length) return [];
    const open = !folded.has(kind);
    const flip = () => { if (!folded.delete(kind)) folded.add(kind); draw(); list.querySelector(`[data-kind=${kind}]`)?.focus(); };
    return [
      h('div', { class: 'leaf group', role: 'treeitem', tabIndex: -1, dataset: { kind }, 'aria-level': 1, 'aria-expanded': String(open), onclick: flip, onkeydown: (e) => keys(e, flip, open) },
        h('span', { class: 'twist' }, icon(open ? 'down' : 'forward')), icon(picture), h('span', { class: 'name' }, label), h('small', {}, mine.length)),
      ...(open ? mine.slice(0, MOST).map((t, n) => h('div', {
        class: 'leaf thing', role: 'treeitem', tabIndex: -1, dataset: { thing: key(t) }, 'aria-level': 2, title: nameOf(t, n),
        onclick: (e) => take(t, e.shiftKey || e.metaKey || e.ctrlKey), onkeydown: (e) => keys(e, () => take(t, e.shiftKey)),
      }, h('span', { class: 'name' }, nameOf(t, n)), h('small', {}, t.away ? 'beside the page' : size(t.rect)))) : []),
      open && mine.length > MOST && h('p', { class: 'small' }, `The first ${MOST} are listed.`),
    ].filter(Boolean);
  });
  list.replaceChildren(...(rows.length ? rows : [h('p', { class: 'small' }, 'There is nothing on this page that can be chosen.')]));
  mark();
}
function keys(e, act, open) {
  const all = [...list.querySelectorAll('.leaf')];
  const n = all.indexOf(e.currentTarget);
  const to = { ArrowDown: n + 1, ArrowUp: n - 1, Home: 0, End: all.length - 1 }[e.key];
  if (to != null) all[to]?.focus();
  else if (e.key === 'Enter' || e.key === ' ' || (open != null && e.key === (open ? 'ArrowLeft' : 'ArrowRight'))) act();
  else return;
  e.preventDefault();
  e.stopPropagation();
}
/** Shows in the list what is chosen on the page. */
function mark() {
  const now = new Set(pick?.page === listed.page ? chosen().map(key) : []);
  const all = [...list.querySelectorAll('.leaf')];
  for (const el of all) if (el.dataset.thing) el.setAttribute('aria-selected', String(now.has(el.dataset.thing)));
  const at = all.find((el) => el === document.activeElement) ?? all.find((el) => now.has(el.dataset.thing)) ?? all[0];
  for (const el of all) el.tabIndex = el === at ? 0 : -1;
}
const take = safely(async (t, more) => {
  const { page } = listed;
  // The way of editing that lets every kind of thing be chosen.
  if (S.tool !== 'edit' || !['all', 'objects'].includes(filter.mode)) await work('all');
  const i = S.doc.pages.indexOf(page);
  if (S.tool !== 'edit' || i < 0) return;
  if (!t.away) S.view.goTo(i, t.rect);
  const pv = viewOf(page);
  await pv?.painted();
  // The page may have changed since it was listed.
  const now = (await things(i)).find((x) => key(x) === key(t) && Math.abs(x.rect.x - t.rect.x) + Math.abs(x.rect.y - t.rect.y) < 3);
  if (!pv || !now) return;
  const had = more && pick?.page === page ? chosen() : [];
  const there = had.some((x) => key(x) === key(now));
  choose(pv, there ? had.filter((x) => key(x) !== key(now)) : [...had, now]);
});

on('pick', () => { if (panel.isConnected) mark(); });
on('page', (view) => { if (panel.isConnected && view === S.view && S.doc && listed.page !== S.doc.pages[view.current]) safely(fill)(); });
addPanel('contents', 'On this page', panel, fill, 'contents');
feature({ id: 'panel-contents', group: 'View', title: 'On this page', text: 'Lists the text boxes, pictures and drawings of the page. A click chooses one.', icon: 'contents', run: () => showSide('contents') });
