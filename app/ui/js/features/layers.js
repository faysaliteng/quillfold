// The panel for the layers of a document: what shows, what is printed, and changing them.
import { call } from '../host.js';
import { chosen, pick } from '../arrange.js';
import { feature } from '../features.js';
import { addPanel, showSide } from '../side.js';
import { S, redecorate } from '../tools.js';
import { ask, button, dialog, h, icon, plural, popupMenu, safely, toast } from '../ui.js';
import { check, choose } from './marks/parts.js';

const list = h('div', { class: 'list tree', role: 'tree', 'aria-label': 'Layers', tabIndex: -1 });
const bar = h('div', { class: 'panel-bar' });
const panel = h('div', { class: 'panel' }, bar, list);

/** What is chosen on the page and can go on a layer: pictures, drawings and shadings. */
const things = () => chosen().filter((i) => i.kind !== 'text');

let all = [];
/** The layer that the keyboard is on. */
let at = null;
/** All layers in the order of the list, with their depth. Headings have no id. */
const rows = (from = all, depth = 0) => from.flatMap((l) => [{ l, depth }, ...rows(l.kids, depth + 1)]);
const real = () => rows().map((r) => r.l).filter((l) => l.id != null);
const run = (cmd, args) => S.doc.run(cmd, args);

/** Every page is drawn again, although the document is the same. */
function repaint() {
  for (const p of S.doc.pages) p.ver++;
  S.view.update();
}
const show = safely(async (layers, on) => {
  all = await call('show_layers', { doc: S.doc.id, layers: layers.map((l) => l.id), on });
  draw();
  repaint();
});
const below = (l) => [l, ...l.kids.flatMap(below)].filter((x) => x.id != null);

function draw() {
  const lines = rows();
  if (!lines.some(({ l }) => l.id === at)) at = null;
  bar.replaceChildren(
    button({ icon: 'plus', label: 'Add a layer', onclick: add }),
    button({ icon: 'eye', label: 'Show all layers', disabled: !all.length, onclick: () => show(real().filter((l) => !l.locked), true) }),
    button({ icon: 'eye-off', label: 'Hide all layers', disabled: !all.length, onclick: () => show(real().filter((l) => !l.locked), false) }),
    h('span', { class: 'space' }),
    button({ icon: 'more', label: 'More for all layers', disabled: !all.length, onclick: (e) => popupMenu(e.currentTarget, [
      { text: 'Show them as when the file is opened', run: reset },
      { text: 'Open the file as it is shown now', run: keepShown }, null,
      { text: 'Merge layers…', disabled: real().length < 2, run: merge },
      { text: 'Flatten to one…', run: flatten },
    ]) }),
  );
  list.replaceChildren(...(lines.length ? lines.map(line) : [h('p', { class: 'small' }, 'This document has no layers. Add one, then put drawings and pictures on it.')]));
}
function line({ l, depth }) {
  const under = below(l);
  const on = l.id == null ? under.some((x) => x.on) : l.on;
  const note = [l.locked && 'locked', l.print === false && 'not printed', l.print && 'always printed', l.export === false && 'not exported', l.export && 'always exported', l.id != null && l.on !== l.opens && (l.opens ? 'shown at opening' : 'hidden at opening')].filter(Boolean);
  return h('div', {
    class: `leaf layer${on ? '' : ' off'}`, role: 'treeitem', dataset: { layer: l.id ?? '' }, tabIndex: l === (rows().find((r) => r.l.id === at) ?? rows()[0]).l ? 0 : -1,
    'aria-level': depth + 1, title: [l.name, ...note].join(', '), style: { paddingLeft: `${4 + depth * 14}px` },
    onkeydown: keys, onfocus: () => { at = l.id; }, oncontextmenu: (e) => { e.preventDefault(); if (l.id != null) menu(e.currentTarget, l); },
  },
  button({ icon: on ? 'eye' : 'eye-off', label: `${on ? 'Hide' : 'Show'} ${l.name}`, class: 'see', disabled: l.locked || !under.length, onclick: () => show(l.id == null ? under.filter((x) => !x.locked) : [l], !on) }),
  h('span', { class: 'name' }, l.id == null ? h('b', {}, l.name) : l.name),
  l.locked && icon('lock'),
  note.length > (l.locked ? 1 : 0) && h('small', {}, note.filter((n) => n !== 'locked')[0]),
  l.id != null && button({ icon: 'more', label: `Change ${l.name}`, class: 'dots', onclick: (e) => menu(e.currentTarget, l) }));
}
function keys(e) {
  if (e.target !== e.currentTarget) return;
  const lines = [...list.querySelectorAll('.leaf')];
  const n = lines.indexOf(e.currentTarget);
  const to = { ArrowDown: n + 1, ArrowUp: n - 1, Home: 0, End: lines.length - 1 }[e.key];
  if (to != null) lines[to]?.focus();
  else if (e.key === ' ' || e.key === 'Enter') e.currentTarget.querySelector('.see').click();
  else return;
  e.preventDefault();
  e.stopPropagation();
}

const add = safely(async () => {
  const name = await ask({ title: 'Add a layer', label: 'Name', value: `Layer ${real().length + 1}`, ok: 'Add' });
  if (name) await run('add_layer', { name });
});
const rename = safely(async (l) => {
  const name = await ask({ title: 'Rename layer', label: 'Name', value: l.name, ok: 'Rename' });
  if (name && name !== l.name) await run('set_layer', { layer: l.id, change: { name } });
});
const settings = safely(async (l) => {
  const word = (v) => (v == null ? 'shown' : v ? 'yes' : 'no');
  const now = { opens: l.opens, locked: l.locked, print: word(l.print), export: word(l.export) };
  const to = { ...now };
  const ways = [['shown', 'When it shows'], ['yes', 'Always'], ['no', 'Never']];
  const r = await dialog({
    title: `Layer “${l.name}”`,
    body: [
      check('Shows when the file is opened', now.opens, (v) => { to.opens = v; }),
      check('Locked, so that nobody switches it by mistake', now.locked, (v) => { to.locked = v; }),
      choose('Is printed', ways, now.print, (v) => { to.print = v; }),
      choose('Is exported', ways, now.export, (v) => { to.export = v; }),
      h('p', { class: 'small' }, 'These are wishes in the file. PDF programs that know layers go by them.'),
    ],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Save', value: 'ok', primary: true }],
  });
  const change = Object.fromEntries(Object.entries(to).filter(([k, v]) => v !== now[k]));
  if (r && Object.keys(change).length) await run('set_layer', { layer: l.id, change });
});
const remove = safely(async (l) => {
  const r = await dialog({ title: `Delete the layer “${l.name}”?`, body: 'What is on it can go with it, or stay on the page and always show.', actions: [{ text: 'Cancel', value: '' }, { text: 'Delete with What Is on It', value: 'all' }, { text: 'Keep What Is on It', value: 'keep', primary: true }] });
  if (r) await run('delete_layer', { layer: l.id, content: r === 'all' });
});
const put = safely(async (l) => {
  const items = things();
  await run('put_on_layer', { page: S.doc.pages.indexOf(pick.page), ids: items.map((i) => i.id), layer: l.id });
  toast(`${plural(items.length, 'object')} put on “${l.name}”.`);
});
const reset = safely(async () => {
  all = await call('reset_layers', { doc: S.doc.id });
  draw();
  repaint();
});
const keepShown = safely(async () => {
  for (const l of real().filter((x) => x.on !== x.opens)) await run('set_layer', { layer: l.id, change: { opens: l.on } });
  toast('The file opens with these layers now.');
});
const merge = safely(async () => {
  const layers = real();
  const ticks = layers.map((l) => h('input', { type: 'checkbox', 'aria-label': l.name, onchange: () => fill() }));
  const into = h('select', { 'aria-label': 'Into' });
  const fill = () => {
    const now = into.value;
    into.replaceChildren(...layers.filter((_, i) => ticks[i].checked).map((l) => h('option', { value: l.id }, l.name)));
    if ([...into.options].some((o) => o.value === now)) into.value = now;
  };
  const r = await dialog({
    title: 'Merge layers',
    body: ['What is on the ticked layers comes together on one of them.', h('div', { class: 'pick-list' }, layers.map((l, i) => h('label', {}, ticks[i], h('span', {}, l.name)))), h('label', { class: 'opt' }, h('span', {}, 'Into'), into)],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Merge', value: 'ok', primary: true }],
  });
  const ids = layers.filter((_, i) => ticks[i].checked).map((l) => l.id);
  if (!r) return;
  if (ids.length < 2) return toast('Tick two layers or more.');
  await run('merge_layers', { layers: ids, into: Number(into.value) });
});
const flatten = safely(async () => {
  const off = real().filter((l) => !l.on);
  const r = await dialog({ title: 'Flatten the layers?', body: `What shows now becomes part of the pages. ${off.length ? `What is on ${plural(off.length, 'hidden layer')} is taken out of the document.` : 'No layer is hidden, so nothing is taken out.'}`, actions: [{ text: 'Cancel', value: '' }, { text: 'Flatten', value: 'ok', primary: true }] });
  if (r) await run('flatten_layers');
});

function menu(anchor, l) {
  popupMenu(anchor, [
    { text: 'Rename…', run: () => rename(l) },
    { text: 'Printing, export and opening…', run: () => settings(l) },
    { text: l.locked ? 'Unlock' : 'Lock', run: safely(() => run('set_layer', { layer: l.id, change: { locked: !l.locked } })) },
    { text: 'Show only this one', disabled: l.locked, run: safely(async () => { await show(real().filter((x) => x !== l && !x.locked), false); await show([l], true); }) }, null,
    { text: 'Put the chosen objects on it', disabled: !things().length, run: () => put(l) }, null,
    { text: 'Delete…', run: () => remove(l) },
  ]);
}

/** Documents whose pages were drawn before it was known that the file asks for other layers. */
const asked = new WeakSet();
async function load() {
  const { doc } = S;
  if (!doc) return;
  const got = await call('layers', { doc: doc.id });
  if (doc !== S.doc) return;
  all = got.layers;
  draw();
  if (got.odd && !asked.has(doc)) { asked.add(doc); repaint(); }
}

addPanel('layers', 'Layers', panel, load);
feature({ id: 'layers', group: 'View', title: 'Layers', text: 'Shows, hides and changes the layers of the document.', icon: 'layers', run: () => { showSide('layers'); redecorate(); } });
