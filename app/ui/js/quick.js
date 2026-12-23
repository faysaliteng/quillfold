// The bar at the top left. People choose which buttons it has, and in which order.
import { feature } from './features.js';
import { everything, find } from './ribbon.js';
import { $, button, dialog, h, icon, on, popupMenu, prefs } from './ui.js';

const USUAL = ['open', 'save', 'print', 'undo', 'redo'];
/** More would leave no room for the search field in a small window. */
const ROOM = 12;
const chosen = () => prefs.get('quick', USUAL).filter(find).slice(0, ROOM);
function choose(ids) {
  prefs.set('quick', JSON.stringify(ids) === JSON.stringify(USUAL) ? undefined : ids);
  drawQuick();
}
const add = (id) => choose([...chosen(), id]);
const drop = (id) => choose(chosen().filter((x) => x !== id));

let drawn = '';
export function drawQuick() {
  const list = chosen().map((id) => [id, find(id)]);
  // Nothing is rebuilt while it would look the same, so that the focus stays.
  const state = JSON.stringify(list.map(([id, c]) => [id, c.icon, c.label, c.title, !!c.off, c.on]));
  if (state === drawn) return;
  drawn = state;
  const bar = $('quick');
  const focus = bar.contains(document.activeElement) && document.activeElement.dataset.id;
  bar.replaceChildren(...list.map(([id, c]) => {
    const b = button({ icon: c.icon, label: c.label, title: c.title ?? c.label, disabled: c.off, pressed: c.on, onclick: () => c.run(b) });
    b.dataset.id = id;
    return b;
  }));
  document.body.style.setProperty('--quick', list.length);
  if (focus) bar.querySelector(`[data-id="${CSS.escape(focus)}"]`)?.focus();
}
for (const name of ['tool', 'view', 'zoom', 'pick', 'settings']) on(name, drawQuick);

// A right click on a tool puts it into the bar, or takes it out.
for (const bar of ['quick', 'ribbon']) $(bar).addEventListener('contextmenu', (e) => {
  // A button that is switched off gets no events of its own in some systems, but the bar does.
  const b = document.elementsFromPoint(e.clientX, e.clientY).find((x) => x.dataset?.id);
  if (!b && bar === 'ribbon') return;
  e.preventDefault();
  const id = b?.dataset.id;
  const ids = chosen();
  popupMenu(b ?? $('quick'), [
    id && (ids.includes(id) ? { text: 'Take out of the quick bar', run: () => drop(id) } : { text: 'Put into the quick bar', disabled: ids.length >= ROOM, run: () => add(id) }),
    { text: 'Change the quick bar…', run: change },
  ].filter(Boolean));
});

async function change() {
  const now = h('div', { class: 'quick-now', role: 'list', 'aria-label': 'In the quick bar' });
  const full = h('p', { class: 'small', role: 'status' });
  const list = h('div', { class: 'gallery quick-all', 'aria-label': 'Tools to add' });
  const search = h('input', { type: 'search', placeholder: 'Search tools to add', 'aria-label': 'Search tools to add', autofocus: true, oninput: () => show() });
  const move = (id, by) => {
    const ids = chosen();
    const i = ids.indexOf(id);
    ids.splice(i + by, 0, ...ids.splice(i, 1));
    choose(ids);
    show();
    now.querySelector(`[data-id="${CSS.escape(id)}"] button[data-by="${by}"]:enabled`)?.focus();
  };
  const line = (id, i, ids) => {
    const c = find(id);
    const step = (by, ic, text) => { const b = button({ icon: ic, label: `${text}: ${c.label}`, disabled: !ids[i + by], onclick: () => move(id, by) }); b.dataset.by = by; return b; };
    return h('div', { role: 'listitem', dataset: { id } }, icon(c.icon), h('span', { class: 'name' }, c.label), step(-1, 'up', 'Further to the front'), step(1, 'down', 'Further back'),
      button({ icon: 'close', label: `Take out: ${c.label}`, onclick: () => { drop(id); show(); } }));
  };
  const show = () => {
    const ids = chosen();
    now.replaceChildren(...ids.map(line));
    full.textContent = ids.length < ROOM ? `There is room for ${ROOM - ids.length} more.` : 'The bar is full. Take a button out before you add one.';
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const known = new Set();
    const others = [...USUAL.map((id) => ({ ...find(id), id, tab: '' })), ...everything(true)].filter((c) => !ids.includes(c.id) && !known.has(c.id) && known.add(c.id) && words.every((w) => `${c.label} ${c.title ?? ''} ${c.tab}`.toLowerCase().includes(w)));
    list.replaceChildren(others.length
      ? h('div', { class: 'cards' }, others.map((c) => h('button', { type: 'button', disabled: ids.length >= ROOM, title: c.title, 'aria-label': `Add: ${c.label}`, onclick: () => { add(c.id); show(); } }, icon(c.icon), h('span', {}, h('b', {}, c.label), h('small', {}, c.tab)))))
      : h('p', { class: 'small' }, 'No tool has these words.'));
  };
  search.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); list.querySelector('button:enabled')?.click(); } });
  show();
  const usual = button({ text: 'Back to Normal', onclick: () => { choose(USUAL); show(); } });
  await dialog({ title: 'Quick bar', wide: 'gallery-box', body: [h('div', { class: 'quick-edit' }, h('div', {}, now, full, usual), h('div', {}, search, list))], actions: [{ text: 'Close', value: '', primary: true }] });
}
feature({ id: 'quick-bar', group: 'View', always: true, keeps: true, title: 'Quick bar', text: 'Choose the buttons at the top left.', icon: 'quickbar', run: change });
