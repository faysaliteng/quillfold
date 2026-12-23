// The ribbon: tabs with the tools in named groups. What does not fit in the window shrinks, then moves behind a button.
import { all, runFeature } from './features.js';
import { S, setTool, tools } from './tools.js';
import { $, button, emit, h, icon, on, popupMenu, prefs, safely } from './ui.js';

/**
 * Tabs: [id, name, groups]. Groups: [name, large, small]. Each entry is the id of a command, a tool or a feature.
 * Features that are not named here appear at the end of the tab that fits their group.
 */
const MARKS = ['mark-highlight mark-underline mark-strikeout', 'mark-note', 'mark-pen mark-line mark-arrow mark-square mark-circle'];
const TABS = [
  ['file', 'File', [
    ['Document', 'open save save-as', 'print close'],
    ['Cloud', 'cloud', ''],
    ['Make a PDF', 'from-files new-blank web-page', 'combine pictures from-clipboard portfolio-new'],
    ['Save in another form', 'to-word export-png save-archive', ''],
    ['Send', 'send-mail', 'portfolio-show'],
    ['Protect', 'password', ''],
    ['About the file', 'properties', 'word-count smaller'],
    ['Many files', 'batch print-files', ''],
  ], 'Share'],
  ['home', 'Home', [
    ['Use', 'hand select', 'snapshot marquee loupe'],
    ['View', 'zoom', 'fit-width fit-page zoom-100'],
    ['Change', 'edit-all text picture', ''],
    ['Mark', 'mark-highlight', 'mark-note mark-pen mark-arrow'],
    ['Pages', 'pages', 'insert-pdf rotate-right delete-pages'],
    ['Finish', 'sign redact', ''],
    ['Look for', 'find find-files', ''],
  ]],
  ['convert', 'Convert', [
    ['Scans', 'ocr ocr-quick ocr-check', ''],
    ['Save in another form', 'to-word to-excel to-slides', 'to-html to-markdown to-rtf to-text page-pictures all-pictures'],
    ['Keep', 'save-archive to-ofd', ''],
    ['Make a PDF', 'from-files web-page from-clipboard', 'combine pictures portfolio-new'],
    ['New', 'new-blank new-template', ''],
    ['Files', 'smaller batch', 'space'],
  ], 'Convert'],
  ['edit', 'Edit', [
    ['Use', 'hand select', ''],
    ['Change', 'edit-text edit-objects edit-join spelling find', ''],
    ['Add', 'text picture shapes article-draw', 'barcode'],
    ['Links and bookmarks', 'web-links link-add bookmark-add link-cross bookmark-headings', 'bookmark-sample bookmark-here link-refs'],
    ['Insert', 'insert', ''],
    ['Chosen object', '', 'object-order object-align object-turn object-clip object-outside'],
  ], 'Edit'],
  ['pages', 'Organise', [
    ['Use', 'hand select', ''],
    ['Arrange', 'pages', ''],
    ['Pages', 'insert-pdf insert-blank delete-pages extract-pages', ''],
    ['Turn', '', 'rotate-left rotate-right'],
    ['Order', 'split', 'duplicate replace-pages swap reverse interleave'],
    ['Size', 'crop resize', ''],
    ['Page marks', 'watermark header-footer bates background', 'number-pages unmark'],
  ], 'Pages'],
  ['comment', 'Comment', [
    ['Use', 'hand select', ''],
    ['Mark text', `${MARKS[0]} mark-area`, 'mark-squiggly mark-replace mark-caret'],
    ['Notes', `${MARKS[1]} mark-textbox mark-callout pin`, ''],
    ['Draw', MARKS[2], 'mark-polygon mark-cloud mark-polyline mark-eraser'],
    ['Stamp', 'stamps ticks', ''],
    ['Measure', 'measure-distance measure-path measure-area', 'calculator'],
    ['Look at', '', 'comments-hide notes-open'],
    ['Copies', '', 'comments-copy comments-paste comments-paste-same'],
    ['Manage', 'compare', 'comments-report comments-export comments-import comments-name keep-tool single-keys'],
  ], 'Comment and mark'],
  ['view', 'View', [
    ['Layout', 'one-page scrolled two-pages cover split-view', ''],
    ['Turn', '', 'view-left view-right'],
    ['Zoom', 'zoom', 'fit-width fit-page fit-visible zoom-100'],
    ['Look closer', 'marquee loupe', ''],
    ['Places', '', 'view-back view-forward'],
    ['Reading', 'speak autoscroll present', 'effect page-turns word-count article-read'],
    ['Paper', 'shade', 'ruler gridlines thin-lines snap-grid guides guides-clear'],
    ['Window', 'theme', 'sidebar format quick-bar'],
    ['Panels', 'layers panel-contents', 'panel-places panel-signatures panel-security panel-tags'],
  ]],
  ['forms', 'Form', [
    ['Use', 'hand select', ''],
    ['Design', 'form-fields form-find', ''],
    ['Add a field', 'field-text field-check field-radio field-combo', 'field-list field-date field-signature field-button field-picture field-barcode'],
    ['Arrange', 'form-order form-tips form-required', 'form-repeat'],
    ['Data', 'form-import form-export', 'form-merge form-reset form-filling form-scripts'],
  ], 'Forms'],
  ['protect', 'Protect', [
    ['Use', 'hand select', ''],
    ['Remove', 'redact find-private whiteout clean-up', 'redact-pages safety-check flatten'],
    ['Lock', 'password permissions encrypt-people', 'saved-protection'],
    ['Sign', 'sign sign-certificate certify', 'time-stamp digital-ids signature-looks'],
    ['Check', 'check-signatures lasting trusted-places', ''],
  ], 'Protect and sign'],
  ['share', 'Share', [
    ['Cloud', 'cloud cloud-save', ''],
    ['Send', 'send-mail', ''],
    ['Signatures from others', 'sign-send sign-sent', ''],
  ], 'Share'],
  ['check', 'Accessibility', [
    ['Check', 'access-setup access-check', ''],
    ['Tags', 'access-tag access-order access-pictures access-tables', ''],
    ['Document', 'check-file check-standard properties word-count', 'space'],
  ], 'Check'],
  ['assistant', 'Assistant', [
    ['Use', 'hand select', ''],
    ['Ask', 'assistant-open ai-summary ai-explain ai-points', ''],
    ['Other words', 'ai-change ai-translate', ''],
    ['Set up', 'ai-settings', ''],
  ], 'Assistant'],
  ['help', 'Help', [['Help', 'tools shortcuts settings about', '']]],
];

/**
 * Commands with a button: {name: {icon, label, title, off(), on(), menu, holds}}. `title` can be a function. `menu` opens a menu of its own;
 * `holds` names the tools and commands that are in the menu instead of having buttons.
 */
const commands = {
  'web-links': { icon: 'weblinks', label: 'Web links', title: 'Find, list and remove links', holds: ['link-find', 'link-list', 'link-remove'] },
  insert: { icon: 'insertmenu', label: 'Insert', title: 'Put something else into the document', holds: ['attach', 'media-add', 'insert-pdf', 'insert-blank', 'whiteout'] },
};
/** The menu of a button that holds others. */
const holding = (ids) => (el) => popupMenu(el, ids.map((id) => [id, find(id)]).filter((x) => x[1]).map(([id, c]) => ({ id, text: c.label, icon: c.icon, disabled: c.off, on: c.on || null, run: c.run })));
export const addCommands = (more) => Object.assign(commands, more);
/** Two tools with one id would hide each other. */
export function checkIds() {
  // An entry in the list of all tools may start the tool with the same id and name.
  const ids = [...Object.keys(commands), ...Object.keys(tools), ...all.filter((f) => tools[f.id]?.label !== f.title).map((f) => f.id)];
  for (const id of ids.filter((x, i) => ids.indexOf(x) !== i)) console.error(`Two tools are called ${id}.`);
}

/** What a button for this id looks like and does, or null if nothing has this id. */
export function find(id) {
  const c = commands[id];
  if (c?.holds) return { ...c, menu: holding(c.holds), off: c.off?.() ?? !S.doc, on: c.holds.some((x) => find(x)?.on), run: holding(c.holds) };
  if (c) return { ...c, title: typeof c.title === 'function' ? c.title() : c.title, off: c.off?.() ?? !S.doc, on: c.on?.(), run: (el) => (c.menu ? c.menu(el) : c.run ? c.run() : emit('command', id)) };
  const t = tools[id];
  if (t) return { ...t, off: !S.doc, on: !!S.doc && S.tool === id, run: safely(() => setTool(id)) };
  const f = all.find((x) => x.id === id);
  return f && { icon: f.icon, label: f.title, title: f.text, off: !S.doc && !f.always, on: f.on?.(), run: safely(() => runFeature(id)) };
}
const place = (id) => {
  const c = find(id);
  if (!c) return null;
  const b = button({ icon: c.icon, text: c.label, title: c.title, disabled: c.off, pressed: c.on, class: c.menu ? 'more' : null, onclick: (e) => c.run(e.currentTarget) });
  b.dataset.id = id;
  if (c.holds) b.dataset.holds = c.holds.join(' ');
  return b;
};

let shown = 'home';
let folded = prefs.get('ribbon-folded', false);
let filled = '';

function groupsOf([, , groups, rest]) {
  const list = groups.map(([name, large, small]) => [name, large.split(' ').filter(Boolean), small.split(' ').filter(Boolean)]);
  if (rest) {
    const placed = new Set(TABS.flatMap((t) => t[2].flatMap((g) => `${g[1]} ${g[2]}`.split(' '))).flatMap((id) => [id, ...(commands[id]?.holds ?? [])]));
    const others = all.filter((f) => f.group === rest && !placed.has(f.id)).map((f) => f.id);
    if (others.length) list.push([list.length ? 'More' : rest, others.slice(0, 5), others.slice(5)]);
  }
  return list;
}

function group([name, large, small]) {
  const kids = [...large.map(place)];
  const little = small.map(place).filter(Boolean);
  for (let i = 0; i < little.length; i += 3) kids.push(h('div', { class: 'stack' }, little.slice(i, i + 3)));
  const el = h('div', { class: 'ribbon-group', role: 'group', 'aria-label': name }, h('div', { class: 'ribbon-items' }, kids.filter(Boolean)), h('small', { 'aria-hidden': 'true' }, name));
  el.large = kids.filter((k) => k?.tagName === 'BUTTON');
  return el;
}
/** Turns the large buttons of a group into small ones, three in a column. */
function shrink(g) {
  if (g.large.length < 2) return;
  const items = g.firstChild;
  const rest = [...items.children].filter((k) => !g.large.includes(k)).flatMap((k) => [...k.children]);
  const little = [...g.large, ...rest];
  items.replaceChildren();
  for (let i = 0; i < little.length; i += 3) items.append(h('div', { class: 'stack' }, little.slice(i, i + 3)));
}
function fit() {
  const box = $('ribbon');
  if (!box.clientWidth) return;
  const over = () => box.scrollWidth > box.clientWidth + 1;
  const groups = [...box.children];
  // The group that a tab is about, its second one, keeps its large buttons the longest.
  for (const g of [...groups.slice(2).toReversed(), groups[0], groups[1]].filter(Boolean)) { if (!over()) return; shrink(g); }
  if (!over()) return;
  const pop = h('div', { class: 'menu ribbon-rest', popover: 'auto', id: 'ribbon-rest' });
  const more = h('button', { type: 'button', class: 'ribbon-more', title: 'More tools', popoverTargetElement: pop }, icon('down'), h('span', {}, 'More'));
  box.append(more, pop);
  pop.addEventListener('toggle', (e) => {
    if (e.newState !== 'open') return;
    const r = more.getBoundingClientRect();
    pop.style.top = `${r.bottom + 4}px`;
    pop.style.left = `${Math.max(6, r.right - pop.offsetWidth)}px`;
  });
  // A choice in it closes it.
  pop.addEventListener('click', (e) => { if (e.target.closest('button')) pop.hidePopover(); });
  for (const g of groups.toReversed()) { if (!over() || g === groups[0]) return; pop.prepend(g); }
}

function fill() {
  const box = $('ribbon');
  box.hidden = folded;
  if (folded) return;
  const tab = TABS.find((t) => t[0] === shown);
  const groups = groupsOf(tab);
  // Nothing is rebuilt while it would look the same, so that focus and open menus survive.
  const state = JSON.stringify([shown, box.clientWidth, groups.map((g) => g.slice(1).flat().map((id) => { const c = find(id); return c && [id, c.icon, c.label, c.title, c.off, c.on]; }))]);
  if (state === filled) return;
  filled = state;
  const focus = box.contains(document.activeElement) && document.activeElement.dataset.id;
  box.setAttribute('aria-label', tab[1]);
  box.replaceChildren(...groups.map(group).filter((g) => g.firstChild.childElementCount));
  fit();
  if (focus) box.querySelector(`[data-id="${CSS.escape(focus)}"]`)?.focus();
}
export function show(id) {
  if (folded) { folded = false; prefs.set('ribbon-folded', false); }
  shown = id;
  tabs();
  fill();
}
function fold() {
  folded = !folded;
  prefs.set('ribbon-folded', folded);
  tabs();
  filled = '';
  fill();
}
function tabs() {
  const list = TABS.filter((t) => groupsOf(t).some((g) => g[0] !== 'Use' && g.slice(1).flat().some(find)));
  $('ribbon-tabs').replaceChildren(...list.map(([id, name]) => h('button', {
    type: 'button', role: 'tab', id: `tab-${id}`, 'aria-selected': String(id === shown && !folded), 'aria-controls': 'ribbon', tabIndex: id === shown ? 0 : -1,
    onclick: () => (id === shown && !folded ? null : show(id)), ondblclick: fold,
    onkeydown: (e) => {
      const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!by) return;
      e.preventDefault();
      const to = list.at((list.findIndex((t) => t[0] === id) + by) % list.length)[0];
      show(to);
      $(`tab-${to}`).focus();
    },
  }, name)), button({ icon: folded ? 'down' : 'up', class: 'fold', label: folded ? 'Show the tools' : 'Hide the tools', onclick: fold }));
}

/** Every tool and command that has a button, for the search: [{id, label, title, icon, tab, off, run}]. Those that open a menu need a place for it: `run(el)`. */
export function everything(menus = false) {
  const seen = new Map();
  for (const t of TABS) for (const id of groupsOf(t).flatMap((g) => g.slice(1).flat()).flatMap((x) => [x, ...(commands[x]?.holds ?? [])])) {
    const c = find(id);
    if (c && (menus || !c.menu) && !seen.has(id)) seen.set(id, { ...c, id, tab: t[1] });
  }
  return [...seen.values()];
}

/** Draws the ribbon again if something in it changed. */
export function refreshRibbon() {
  if (!$('ribbon-tabs').childElementCount) tabs();
  fill();
}
new ResizeObserver(refreshRibbon).observe($('ribbon-tabs'));
on('view', refreshRibbon);
on('pick', refreshRibbon);
