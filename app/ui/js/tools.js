// What is active right now, and the frame that the tools plug into.
import { $, clamp, emit, h, icon, on, prefs } from './ui.js';

/** The active document, its page view and the active tool. */
export const S = { doc: null, view: null, tool: 'select', /** All open documents. */ docs: [] };

/**
 * Tools by id: {label, icon, title, bar(), text, enter(), again() for a second press, leave(), press(pv, event, point)}.
 * `bar` returns the controls for the options bar, `text` says whether page text can be selected.
 */
export const tools = {};

/** Work in progress, such as an open text editor. Returns false if it could not be finished. */
let unfinished = null;
export const setUnfinished = (fn) => { unfinished = fn; };
export const settle = async () => (unfinished ? unfinished() : true);

export async function setTool(id) {
  if (!S.doc || !(await settle())) return false;
  if (id !== S.tool) {
    tools[S.tool].leave?.();
    for (const pv of S.view.mounted.values()) pv.over.replaceChildren();
    S.tool = id;
    tools[id].enter?.();
  } else tools[id].again?.();
  emit('tool');
  redecorate();
  return true;
}

// ---- Page layers. Each decorator fills its own layer and checks `ok` after every wait.

const decorators = [];
export const addDecorator = (fn) => decorators.push(fn);
async function decorate(pv) {
  const { tool } = S;
  const { ver } = pv.page;
  const ok = () => S.tool === tool && pv.page.ver === ver && pv.el.isConnected;
  try { await Promise.all(decorators.map((d) => d(pv, ok))); } catch (e) {
    if (S.docs.includes(pv.view.doc)) throw e; // Closed in the meantime: nothing is missing.
  }
}
on('decorate', decorate);
/** Fills the layers of all pages on screen again. */
export function redecorate() {
  for (const pv of S.view?.mounted.values() ?? []) if (pv.have.ver === pv.page.ver) decorate(pv);
}

// ---- The Format panel on the right, and the hint in the status bar

/**
 * Shows the controls of the active tool. `panel()` returns sections [[title, nodes], ...]; without it `bar()` is one section.
 * Tools with `quiet` have no controls, so the panel stays away. Hints go to the status bar.
 */
export function refreshBar() {
  const tool = tools[S.tool];
  const sections = !S.doc ? [] : (tool.panel?.() ?? [[tool.label, tool.bar?.() ?? []]]);
  const hints = [];
  const kept = sections.map(([title, nodes]) => [title, [nodes].flat(3).filter((n) => {
    const said = n?.classList?.contains('hint');
    if (said) hints.push(n);
    return n && !said;
  })]);
  $('hint').textContent = hints.map((n) => n.textContent).join(' ');
  const none = !S.doc || tool.quiet;
  $('props-handle').hidden = !!none;
  $('props').hidden = none || prefs.get('props-folded', false);
  const [label, name] = $('props').hidden ? ['Show the Format panel', 'left-fold'] : ['Hide the Format panel', 'right-fold'];
  const handle = $('props-handle');
  handle.title = label;
  handle.setAttribute('aria-label', label);
  handle.replaceChildren(icon(name));
  if ($('props').hidden) return;
  const full = kept.filter(([, nodes]) => nodes.length);
  // The panel is made anew, but whoever has scrolled it down stays there as long as it is about the same.
  const about = [S.tool, ...full.map(([title]) => title)].join('|');
  const was = about === shown ? $('props').querySelector('.props-list')?.scrollTop : 0;
  shown = about;
  $('props').replaceChildren(h('h2', {}, 'Format'), h('div', { class: 'props-list' }, full.length
    ? full.map(([title, nodes]) => h('details', { open: !shut.has(title), ontoggle: (e) => shut[e.target.open ? 'delete' : 'add'](title) }, h('summary', {}, title), h('div', { class: 'props-items' }, nodes)))
    : h('p', { class: 'small' }, hints.map((n) => n.textContent).join(' '))));
  if (was) $('props').querySelector('.props-list').scrollTop = was;
}
let shown = '';
const shut = new Set();
$('props-handle').addEventListener('click', () => { prefs.set('props-folded', !prefs.get('props-folded', false)); refreshBar(); });
export const hint = (text) => h('span', { class: 'hint' }, text);
export const separator = () => h('span', { class: 'sep' });

export function swatch(label, value, change) {
  return h('label', { class: 'swatch', title: label }, h('input', { type: 'color', 'aria-label': label, value: toHex(value), onchange: (e) => change(fromHex(e.target.value)) }));
}
const toHex = (c) => '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');
const fromHex = (s) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));
export const css = (c) => `rgb(${c.join(' ')})`;

export function numberBox(label, value, { min, max, step = 1 }, change) {
  return h('input', { type: 'number', class: 'number', 'aria-label': label, title: label, value: +value.toFixed(1), min, max, step, onchange: (e) => {
    // The field shows the number that is used, also after one that is too large or none at all.
    if (e.target.value) change(value = clamp(+e.target.value, min, max));
    e.target.value = +value.toFixed(1);
  } });
}

// ---- Panels that float next to something on a page

const floats = new Set();
/** Shows `node` next to a place on a page. Returns a function that removes it. */
export function floatAt(pv, rect, node, below = false) {
  const f = { pv, rect, node, below };
  floats.add(f);
  $('floats').append(node);
  position(f);
  return () => { floats.delete(f); node.remove(); };
}
function position({ pv, rect, node, below }) {
  const page = pv.el.getBoundingClientRect();
  const stage = $('views').getBoundingClientRect();
  const s = pv.view.scale;
  rect = pv.view.placeOf(pv.i, rect);
  const [top, bottom] = [page.top + rect.y * s, page.top + (rect.y + rect.h) * s];
  const tall = node.offsetHeight;
  const under = below ? bottom + 8 + tall < stage.bottom : top - 8 - tall < stage.top;
  const y = under ? bottom + 8 : top - 8 - tall;
  const wide = node.offsetWidth;
  let x = page.left + (rect.x + rect.w / 2) * s - wide / 2;
  // What fits neither above nor below stands beside it, so that it does not cover what it is about.
  if (below && !under && y < stage.top) {
    const [left, right] = [page.left + rect.x * s - 16 - wide, page.left + (rect.x + rect.w) * s + 16];
    if (right + wide + 8 < stage.right) x = right; else if (left > stage.left + 8) x = left;
  }
  node.style.left = `${clamp(x, stage.left + 8, stage.right - wide - 8)}px`;
  node.style.top = `${clamp(y, stage.top + 8, stage.bottom - tall - 8)}px`;
  node.hidden = bottom < stage.top || top > stage.bottom || !pv.el.isConnected;
}
on('scrolled', () => floats.forEach(position));
