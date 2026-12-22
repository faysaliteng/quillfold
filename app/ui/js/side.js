// The sidebar: page thumbnails, the list of comments, and find.
import { KIND_NAMES, pick } from './comment.js';
import { focusFind, panel as findPanel } from './find.js';
import { column } from './pages.js';
import { S, css, redecorate, setTool } from './tools.js';
import { $, h, on, prefs, safely } from './ui.js';

const comments = h('div', { class: 'panel list', 'aria-label': 'Comments' });
const PANELS = { pages: ['Pages', column.el], comments: ['Comments', comments], find: ['Find', findPanel] };
const FILLERS = {};
/** Adds a panel to the sidebar. `fill()` runs when it is shown, and again after every change while it is open. */
export function addPanel(id, label, el, fill) { PANELS[id] = [label, el]; FILLERS[id] = safely(fill); }
let open = null;

export function showSide(name) {
  open = name;
  if (name !== 'find') prefs.set('side', name);
  const side = $('side');
  side.hidden = !name || !S.doc;
  if (side.hidden) { side.replaceChildren(); redecorate(); return; }
  side.replaceChildren(
    h('div', { class: 'side-tabs', role: 'tablist', 'aria-label': 'Sidebar' }, Object.entries(PANELS).map(([k, [label]]) => h('button', { type: 'button', role: 'tab', 'aria-selected': String(k === name), onclick: () => showSide(k) }, label))),
    PANELS[name][1],
  );
  if (name === 'pages') { column.sync(S.doc); column.show(S.view.current ?? 0); }
  if (name === 'comments') listComments();
  if (name === 'find') focusFind();
  FILLERS[name]?.();
  redecorate();
}
export const toggleSide = () => showSide(open ? null : 'pages');

let reading = 0;
const listComments = safely(async () => {
  const run = ++reading;
  const { doc } = S;
  const rows = [];
  const show = () => comments.replaceChildren(...(rows.length ? rows : [h('p', { class: 'small' }, 'No comments yet. The Comment tool adds them.')]));
  for (let i = 0; i < doc.pages.length; i++) {
    const list = await doc.get('annots', i);
    if (run !== reading || doc !== S.doc || open !== 'comments') return;
    if (list.length) rows.push(h('h3', {}, `Page ${i + 1}`));
    rows.push(...list.map((a) => {
      const page = doc.pages[i];
      // Plain black is also what the engine says when it cannot tell the colour.
      const dot = a.color.some(Boolean) && h('i', { class: 'dot', style: { background: css(a.color) } });
      return h('button', { type: 'button', class: 'item', onclick: safely(async () => {
        if (!(await setTool('select'))) return;
        S.view.goTo(doc.pages.indexOf(page), a.rect);
        pick(S.view.mounted.get(page), a);
      }) }, dot, h('span', {}, h('b', {}, KIND_NAMES[a.kind]), a.contents && h('span', { class: 'said' }, a.contents)));
    }));
    if (i % 50 === 49) show();
  }
  show();
});

on('changed', (doc) => { if (open === 'comments' && doc === S.doc) listComments(); if (doc === S.doc) FILLERS[open]?.(); });
on('active', () => showSide(S.doc ? open ?? prefs.get('side', 'pages') : open));
