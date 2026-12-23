// The panel of cross references: every link that leads to a place in this document, sorted as people like.
import { feature } from '../../features.js';
import { call } from '../../host.js';
import { addPanel, showSide } from '../../side.js';
import { S, setTool, settle } from '../../tools.js';
import { askForm, button, h, plural, prefs, safely, toast } from '../../ui.js';
import { begin, changeLink, frameFields, frameOf, refLook } from './links.js';
import { goTo } from './parts.js';

const SORTS = { place: ['By place', (a, b) => a.page - b.page || a.rect.y - b.rect.y || a.rect.x - b.rect.x], goal: ['By goal', (a, b) => a.to.page - b.to.page || (a.to.y ?? 0) - (b.to.y ?? 0) || a.page - b.page || a.rect.y - b.rect.y], text: ['By words', (a, b) => a.text.localeCompare(b.text, undefined, { numeric: true, sensitivity: 'base' }) || a.page - b.page || a.rect.y - b.rect.y] };
let all = [];
let words = '';
let turn = 0;
const list = h('div', { class: 'list', 'aria-label': 'Cross references' });
const said = h('p', { class: 'small refs-said', role: 'status' });
const search = h('input', { type: 'search', placeholder: 'Filter', 'aria-label': 'Only references with these words', oninput: () => { words = search.value.trim().toLowerCase(); draw(); } });
const sort = h('select', { 'aria-label': 'Order of the references', onchange: () => { prefs.set('ref-order', sort.value); draw(); } }, Object.entries(SORTS).map(([k, [name]]) => h('option', { value: k }, name)));

const show = async (r) => { if (await setTool('link')) S.view.goTo(r.page, r.rect); };
const remove = async (r) => { if (await settle()) await S.doc.run('delete_link', { page: r.page, id: r.id }, { pages: [r.page] }); };
function draw() {
  sort.value = prefs.get('ref-order', 'place');
  const some = all.filter((r) => !words || `${r.text} ${r.toward}`.toLowerCase().includes(words)).sort((SORTS[sort.value] ?? SORTS.place)[1]);
  said.textContent = all.length ? (some.length < all.length ? `${some.length} of ${all.length}` : plural(all.length, 'reference')) : 'No cross references yet. They are links that lead to a heading or a page of this document.';
  list.replaceChildren(...some.map((r) => {
    const name = r.text || 'An area without words';
    return h('div', { class: 'item file ref' },
      h('button', { type: 'button', class: 'name', title: 'Show it on its page', onclick: safely(() => show(r)) }, h('b', {}, name), h('small', {}, `Page ${r.page + 1} to page ${r.to.page + 1}${r.toward ? `: ${r.toward}` : ''}`)),
      button({ icon: 'forward', label: `Go where ${name} leads`, onclick: safely(() => goTo(r.to.page, r.to.y)) }),
      button({ icon: 'link', label: `Change ${name}`, onclick: safely(async () => { if (await settle()) await changeLink(r.page, r); }) }),
      button({ icon: 'trash', label: `Remove ${name}`, onclick: safely(() => remove(r)) }));
  }));
}
async function load() {
  const mine = ++turn;
  const { doc } = S;
  if (list.owner !== doc) { all = []; list.owner = doc; list.replaceChildren(); said.textContent = 'Looking for references'; }
  const found = [];
  for (let page = 0; page < doc.pages.length; page++) {
    const got = await call('cross_refs', { doc: doc.id, page });
    // Something was changed meanwhile, or another document is in front. Then a newer search is on its way.
    if (mine !== turn || doc !== S.doc) return;
    found.push(...got.map((r) => ({ ...r, page })));
  }
  all = found;
  draw();
}
/** Gives all of them one frame. New ones get it as well. */
const looks = safely(async () => {
  if (!(await settle())) return;
  const v = await askForm({ title: 'Look of all cross references', ok: all.length ? 'Change All' : 'Keep for New Ones', note: 'The frame is part of the document, and new cross references get it as well.', fields: frameFields(refLook()), check: (x) => (x.frame !== 'none' && !x.width ? 'Type a width for the frame.' : null) });
  const frame = frameOf(v);
  prefs.set('ref-look', frame);
  let join = false;
  for (const page of new Set(all.map((r) => r.page))) {
    await S.doc.run('set_link_frame', { page, ids: all.filter((r) => r.page === page).map((r) => r.id), frame, join }, { pages: [page] });
    join = true;
  }
  if (all.length) toast(`${plural(all.length, 'cross reference')} changed.`);
});
const panel = h('div', { class: 'panel' }, h('div', { class: 'panel-bar' },
  button({ icon: 'plus', label: 'Add a cross reference', onclick: begin(true) }), button({ icon: 'frame', label: 'Look of all cross references', onclick: looks }), sort),
h('div', { class: 'panel-bar filters' }, search), said, list);
addPanel('refs', 'Cross references', panel, load, 'crossref');
feature({ id: 'link-refs', group: 'Edit', title: 'List of references', text: 'Lists the links that lead to a place in this document, to sort, change and remove them.', icon: 'list', run: () => showSide('refs') });
