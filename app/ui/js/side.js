// The sidebar: page thumbnails, find, and the panels that tools add.
import { focusFind, panel as findPanel } from './find.js';
import { column } from './pages.js';
import { S, redecorate } from './tools.js';
import { $, button, h, icon, on, prefs, safely } from './ui.js';

/** Panels by id: [name, element, icon]. */
const PANELS = { pages: ['Pages', column.el, 'pages'], find: ['Find and replace', findPanel, 'find'] };
const ORDER = ['bookmarks', 'refs', 'pages', 'comments', 'attachments', 'layers', 'contents', 'places', 'signatures', 'security', 'tags', 'findfiles'];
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
  if (name === 'find') focusFind();
  FILLERS[name]?.();
  redecorate();
}
let last = 'pages';
export const toggleSide = () => { if (open) last = open; showSide(open ? null : last); };
$('side-handle').addEventListener('click', toggleSide);

on('changed', (doc) => { if (doc === S.doc) FILLERS[open]?.(); });
on('active', () => showSide(S.doc ? open ?? prefs.get('side', 'pages') : open));
