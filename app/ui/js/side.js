// The sidebar: page thumbnails, the list of comments, and find.
import { KIND_NAMES, pick } from './comment.js';
import { focusFind, panel as findPanel } from './find.js';
import { column } from './pages.js';
import { S, css, redecorate, setTool } from './tools.js';
import { $, button, h, icon, on, prefs, safely } from './ui.js';

const comments = h('div', { class: 'panel list', 'aria-label': 'Comments' });
/** Panels by id: [name, element, icon]. */
const PANELS = { pages: ['Pages', column.el, 'pages'], comments: ['Comments', comments, 'comment'], find: ['Find and replace', findPanel, 'find'] };
const ORDER = ['bookmarks', 'pages', 'comments', 'attachments'];
const rank = (id) => (ORDER.includes(id) ? ORDER.indexOf(id) : ORDER.length);
const FILLERS = {};
/** Adds a panel with a button in the icon strip. `fill()` runs when it is shown, and again after every change while it is open. */
export function addPanel(id, label, el, fill, picture = id) { PANELS[id] = [label, el, picture]; FILLERS[id] = safely(fill); }
let open = null;

export function showSide(name) {
  open = name;
  if (name !== 'find') prefs.set('side', name);
  const side = $('side');
  side.hidden = !name || !S.doc;
  $('strip').hidden = $('side-handle').hidden = !S.doc;
  $('strip').replaceChildren(...Object.entries(PANELS).sort((a, b) => rank(a[0]) - rank(b[0])).map(([k, [label, , picture]]) => {
    const b = button({ icon: picture, label, onclick: () => showSide(k === open ? null : k) });
    b.setAttribute('role', 'tab');
    b.setAttribute('aria-selected', String(k === name));
    return b;
  }));
  const [title, to] = name ? ['Hide the sidebar', 'left-fold'] : ['Show the sidebar', 'right-fold'];
  $('side-handle').title = title;
  $('side-handle').setAttribute('aria-label', title);
  $('side-handle').replaceChildren(icon(to));
  if (side.hidden) { side.replaceChildren(); redecorate(); return; }
  side.replaceChildren(h('h2', {}, PANELS[name][0], button({ icon: 'close', label: 'Close', onclick: () => showSide(null) })), PANELS[name][1]);
  if (name === 'pages') { column.sync(S.doc); column.show(S.view.current ?? 0); }
  if (name === 'comments') listComments();
  if (name === 'find') focusFind();
  FILLERS[name]?.();
  redecorate();
}
let last = 'pages';
export const toggleSide = () => { if (open) last = open; showSide(open ? null : last); };
$('side-handle').addEventListener('click', toggleSide);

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
