// The list of bigger tools. Each file in features/ adds its own with `feature`; the All tools window shows them.
import { S, settle } from './tools.js';
import { dialog, h, icon, safely } from './ui.js';

export const GROUPS = ['View', 'Edit', 'Pages', 'Comment and mark', 'Forms', 'Convert', 'Share', 'Protect and sign', 'Check', 'Assistant'];
/** All tools, for the ribbon and the search. */
export const all = [];

/**
 * Adds a tool: {id, group, title, text, icon, run, always}.
 * `text` is one short sentence. `always` means that it also works without an open document.
 * `keeps` means that it works with what is open, so that is not finished first.
 */
export const feature = (f) => all.push(f);

export async function runFeature(id) {
  const f = all.find((x) => x.id === id);
  if (!f || (!S.doc && !f.always) || (S.doc && !f.keeps && !(await settle()))) return;
  await f.run();
}

/** Shows all tools with a search box. */
export async function allTools() {
  let picked = null;
  const list = h('div', { class: 'gallery' });
  const search = h('input', { type: 'search', placeholder: 'Search tools', 'aria-label': 'Search tools', autofocus: true, oninput: () => show() });
  const close = (id) => { picked = id; list.closest('dialog').close(); };
  const show = () => {
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const fits = (f) => words.every((w) => `${f.title} ${f.text} ${f.group}`.toLowerCase().includes(w));
    const found = GROUPS.map((g) => [g, all.filter((f) => f.group === g && fits(f))]).filter(([, fs]) => fs.length);
    list.replaceChildren(...(found.length ? found.map(([g, fs]) => h('section', {}, h('h3', {}, g), h('div', { class: 'cards' }, fs.map((f) => h('button', { type: 'button', disabled: !S.doc && !f.always, onclick: () => close(f.id) }, icon(f.icon), h('span', {}, h('b', {}, f.title), h('small', {}, f.text))))))) : [h('p', {}, 'No tool has that name.')]));
  };
  search.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    e.stopPropagation();
    list.querySelector('button:enabled')?.click();
  });
  show();
  await dialog({ title: 'All tools', body: [search, list], wide: 'gallery-box', actions: [{ text: 'Close', value: '' }] });
  if (picked) await runFeature(picked);
}

/** A button that runs a tool, for menus and bars. */
export const featureItem = (id) => { const f = all.find((x) => x.id === id); return { text: f.title, disabled: !S.doc && !f.always, run: safely(() => runFeature(id)) }; };
