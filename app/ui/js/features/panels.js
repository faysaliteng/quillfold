// Panels for named places, signatures, security and tags.
import { call } from '../host.js';
import { feature, runFeature } from '../features.js';
import { addPanel, showSide } from '../side.js';
import { S } from '../tools.js';
import { ask, askForm, button, emit, h, icon, on, popupMenu, safely, toast } from '../ui.js';
import { follow, goTo, place } from './marks/parts.js';
import { RIGHTS, VERDICTS, intact, known, tone, trusted } from './secure.js';

const run = (cmd, args) => S.doc.run(cmd, args, { pages: [] });
/** Asks for something about the document in front. Nothing, if another one has come to the front meanwhile. */
async function tell(cmd, more = {}) {
  const { doc } = S;
  const v = await call(cmd, { doc: doc.id, ...more });
  return doc === S.doc ? v : undefined;
}
/** Moves through the lines of a list with the arrow keys. `act` gets the other keys. */
const keys = (act) => (e) => {
  if (e.target !== e.currentTarget) return;
  const lines = [...e.currentTarget.parentElement.querySelectorAll('.leaf')];
  const n = lines.indexOf(e.currentTarget);
  const to = { ArrowDown: n + 1, ArrowUp: n - 1, Home: 0, End: lines.length - 1 }[e.key];
  if (to != null) lines[to]?.focus();
  else if (e.key === 'Enter') e.currentTarget.click();
  else if (!act?.[e.key]) return;
  else act[e.key]();
  e.preventDefault();
  e.stopPropagation();
};
const choose = (el) => { for (const x of el.parentElement.querySelectorAll('.leaf')) x.setAttribute('aria-selected', String(x === el)); };

// ---- Named places

const places = h('div', { class: 'list', role: 'listbox', 'aria-label': 'Named places' });
const named = h('div', { class: 'panel' }, h('div', { class: 'panel-bar' }, button({ icon: 'plus', label: 'Give this place a name', onclick: safely(addPlace) })), places);
async function addPlace() {
  const to = place();
  const name = await ask({ title: 'Name this place', label: 'Name', value: `Page ${to.page + 1}`, ok: 'Add', note: 'Links and other documents can lead to it by its name.' });
  if (name) await run('add_place', { name, to });
}
async function fillPlaces() {
  const all = await tell('places');
  if (!all) return;
  places.replaceChildren(...(all.length ? all.map((p) => {
    const go = safely(() => (p.page == null ? toast('This name does not lead to a page of this document.') : goTo(p.page, p.y)));
    const rename = safely(async () => { const name = await ask({ title: 'Rename place', label: 'Name', value: p.name, ok: 'Rename' }); if (name && name !== p.name) await run('rename_place', { id: p.id, name }); });
    const remove = safely(async () => { await run('delete_place', { id: p.id }); toast('The name is gone. Links that used it still lead there.'); });
    const menu = (el) => popupMenu(el, [
      { text: 'Rename…', run: rename },
      { text: 'Point to what is on screen', run: safely(async () => { await run('aim_place', { id: p.id, to: place() }); toast('The name leads to this place now.'); }) }, null,
      { text: 'Delete', run: remove },
    ]);
    return h('div', { class: 'leaf', role: 'option', tabIndex: 0, title: p.name, onclick: (e) => { choose(e.currentTarget); go(); }, onkeydown: keys({ F2: rename, Delete: remove, Backspace: remove }), oncontextmenu: (e) => { e.preventDefault(); menu(e.currentTarget); } },
      h('span', { class: 'name' }, p.name), h('small', {}, p.page == null ? '' : p.page + 1),
      button({ icon: 'more', label: `Change ${p.name}`, class: 'dots', onclick: (e) => { e.stopPropagation(); menu(e.currentTarget); } }));
  }) : [h('p', { class: 'small' }, 'No named places yet. Links from other documents can lead to a place by its name.')]));
}

// ---- Signatures

const signatures = h('div', { class: 'panel' });
async function fillSignatures() {
  const [all, empty] = await Promise.all([tell('signatures', { trusted: trusted().map((t) => t.data) }), tell('signature_fields')]);
  if (!all || !empty) return;
  const item = (name, note, at, cls, open) => h('button', { type: 'button', class: `item signed ${cls}`, disabled: !at, onclick: safely(open ?? (() => S.view.goTo(...at))) }, h('b', {}, name), h('small', {}, note));
  signatures.replaceChildren(
    h('div', { class: 'panel-bar' }, button({ icon: 'verify', text: 'Details…', disabled: !all.length, onclick: safely(() => runFeature('check-signatures')) }), button({ icon: 'certificate', text: 'Sign…', onclick: safely(() => runFeature('sign-certificate')) })),
    h('div', { class: 'list' },
      ...all.map((s) => item(s.stamp ? `Time stamp${s.person ? ` from ${s.person.name}` : ''}` : s.person?.name ?? 'Unknown signer', `${VERDICTS[s.state]}${intact(s) && !known(s) && !s.stamp ? ', name not confirmed' : ''}${s.at ? `. Page ${s.at[0] + 1}` : '. Not on a page'}`, s.at, tone(s))),
      ...empty.map((f) => item(f.name, `Waits for a signature${f.at ? `. Page ${f.at[0] + 1}` : '. Not on a page'}`, f.at, 'empty')),
      !all.length && !empty.length && h('p', { class: 'small' }, 'This document has no signatures, and no field for one.')));
}

// ---- Security

const security = h('div', { class: 'panel facts-panel' });
async function fillSecurity() {
  const p = await tell('protection');
  if (!p) return;
  const { info } = S.doc;
  const line = (ic, title, text) => h('div', { class: 'fact' }, icon(ic), h('div', {}, h('b', {}, title), h('small', {}, text)));
  const may = RIGHTS.filter(([k]) => p.rights[k]);
  const not = RIGHTS.filter(([k]) => !p.rights[k]);
  security.replaceChildren(
    line('lock', p.method ? 'Protected' : 'Not protected', !p.method ? 'Everybody can open this file and do everything with it.' : `${p.method}. ${p.people ? 'Only chosen people can open it.' : p.password ? 'A password is needed to open it.' : 'Everybody can open it.'}`),
    p.method ? line('key', p.owner ? 'You may change everything' : 'You are a reader', p.owner ? 'You opened it with the rights of its owner.' : 'The owner’s password is needed for more.') : '',
    p.method ? h('ul', { class: 'rights' }, may.map(([, t]) => h('li', {}, icon('tick'), `${p.owner ? 'Readers may' : 'You may'} ${t}`)), not.map(([, t]) => h('li', { class: 'no' }, icon('close'), `${p.owner ? 'Readers may not' : 'You may not'} ${t}`))) : '',
    line('rosette', info.signed ? 'Signed' : 'Not signed', info.signed ? 'The panel Signatures shows by whom.' : 'No certificate vouches for its contents.'),
    h('div', { class: 'row wrap' },
      button({ text: 'Permissions…', onclick: safely(() => runFeature('permissions')) }),
      button({ text: 'Password…', disabled: !p.owner, onclick: () => emit('command', 'password') }),
      button({ text: 'Safety check…', onclick: safely(() => runFeature('safety-check')) })));
}

// ---- Tags

const tree = h('div', { class: 'list tree', role: 'tree', 'aria-label': 'Tags' });
const tags = h('div', { class: 'panel' }, tree);
let T = { doc: null, tags: [], kinds: [], kids: [], open: new Set(), text: new Map(), read: new Set(), at: null };
const NAMES = { Document: 'Document', Part: 'Part', Sect: 'Section', Div: 'Group', Art: 'Article', P: 'Paragraph', H: 'Heading', L: 'List', LI: 'List entry', Lbl: 'Number or bullet', LBody: 'Text of a list entry', Table: 'Table', TR: 'Row', TH: 'Heading cell', TD: 'Cell', THead: 'Head of a table', TBody: 'Body of a table', TFoot: 'Foot of a table', Figure: 'Picture', Caption: 'Caption', Link: 'Link', Span: 'Words', Form: 'Form field', TOC: 'Contents', TOCI: 'Line of the contents', Note: 'Note', Formula: 'Formula', BlockQuote: 'Quotation', Quote: 'Quoted words', Code: 'Program text', Title: 'Title', Index: 'Index', Reference: 'Reference', NonStruct: 'No meaning', Aside: 'Aside' };
const nameOf = (k) => NAMES[k] ?? (/^H\d$/.test(k) ? `Heading ${k[1]}` : k);

async function fillTags() {
  const { doc } = S;
  const got = await tell('tag_tree');
  if (!got) return;
  const same = T.doc === doc;
  T = { ...T, doc, tags: got.tags, kinds: got.kinds, text: new Map(), read: new Set(), at: same ? T.at : null, open: same ? T.open : new Set() };
  T.kids = T.tags.map(() => []);
  T.top = [];
  T.tags.forEach((t, i) => (t.up == null ? T.top : T.kids[t.up]).push(i));
  // At the start, two levels show.
  if (!same) T.tags.forEach((t) => { if (t.up == null) T.open.add(t.id); });
  drawTags();
}
const seen = new IntersectionObserver(safely(async (all) => {
  for (const e of all) if (e.isIntersecting) await words(+e.target.dataset.page);
}));
/** Reads the words of a page once, for the lines that show. */
async function words(page) {
  if (!Number.isInteger(page) || T.read.has(page)) return;
  T.read.add(page);
  const mine = T;
  const list = await tell('tag_page', { page });
  if (!list || mine.text !== T.text) return;
  for (const x of list) T.text.set(x.id, [...(T.text.get(x.id) ?? []), { page, ...x }]);
  for (const el of tree.querySelectorAll('.leaf')) {
    const t = T.text.get(+el.dataset.tag);
    if (t) el.querySelector('.said').textContent = t.map((x) => x.text).join(' ').slice(0, 80);
  }
}
function drawTags() {
  const had = tree.contains(document.activeElement);
  seen.disconnect();
  const lines = [];
  const go = (list, depth) => { for (const i of list) { lines.push([i, depth]); if (T.open.has(T.tags[i].id)) go(T.kids[i], depth + 1); } };
  go(T.top, 0);
  if (!lines.some(([i]) => T.tags[i].id === T.at)) T.at = null;
  tree.replaceChildren(...(lines.length ? lines.map(([i, depth]) => tagLine(i, depth)) : [
    h('p', { class: 'small' }, 'This document has no tags. Screen readers and phones need them to read a document in the right order.'),
    button({ text: 'Tag this document…', onclick: safely(() => runFeature('access-tag')) })]));
  for (const el of tree.querySelectorAll('[data-page]')) seen.observe(el);
  if (had) tree.querySelector('[aria-selected=true]')?.focus();
}
function tagLine(i, depth) {
  const t = T.tags[i];
  const kids = T.kids[i].length;
  const isOpen = T.open.has(t.id);
  const fold = () => { if (!T.open.delete(t.id)) T.open.add(t.id); T.at = t.id; drawTags(); };
  const near = t.up == null ? T.top : T.kids[t.up];
  const n = near.indexOf(i);
  const upId = t.up == null ? null : T.tags[t.up].id;
  const move = (up, at) => safely(async () => { T.at = t.id; if (up != null) T.open.add(up); await S.doc.run('move_tag', { tag: t.id, up, at }, { pages: [] }); });
  const above = t.up == null ? null : T.tags[t.up];
  const menu = (el) => popupMenu(el, [
    { text: 'Kind, title and spoken text…', run: () => change(t) }, null,
    { text: 'Read it earlier', disabled: n === 0, run: move(upId, n - 1) },
    { text: 'Read it later', disabled: n === near.length - 1, run: move(upId, n + 1) },
    { text: 'Move into the one before', disabled: n === 0, run: () => move(T.tags[near[n - 1]].id, T.kids[near[n - 1]].length)() },
    { text: 'Move out', disabled: t.up == null || above.up == null, run: () => move(T.tags[above.up].id, T.kids[above.up].indexOf(t.up) + 1)() },
  ]);
  const said = T.text.get(t.id)?.map((x) => x.text).join(' ').slice(0, 80) ?? '';
  return h('div', {
    class: 'leaf tag', role: 'treeitem', tabIndex: 0, 'aria-level': depth + 1, 'aria-selected': String(t.id === T.at), 'aria-expanded': kids ? String(isOpen) : null, dataset: { tag: t.id, ...(t.page == null ? {} : { page: t.page }) }, style: { paddingLeft: `${4 + depth * 12}px` },
    title: [nameOf(t.kind), t.own_kind && `named ${t.own_kind}`, t.title, t.alt && `read out as “${t.alt}”`].filter(Boolean).join(', '),
    onclick: (e) => { T.at = t.id; choose(e.currentTarget); safely(showTag)(i); }, oncontextmenu: (e) => { e.preventDefault(); menu(e.currentTarget); },
    onpointerdown: (e) => dragTag(e, i),
    onkeydown: keys({ ...(kids && !isOpen ? { ArrowRight: fold } : {}), ...(kids && isOpen ? { ArrowLeft: fold } : {}), F2: () => change(t) }),
  },
  h('span', { class: 'twist', onclick: (e) => { e.stopPropagation(); fold(); } }, kids ? icon(isOpen ? 'down' : 'forward') : ''),
  h('span', { class: 'sort' }, nameOf(t.kind)), h('span', { class: 'name said' }, said || t.title || t.alt),
  button({ icon: 'more', label: `Change ${nameOf(t.kind)}`, class: 'dots', onclick: (e) => { e.stopPropagation(); menu(e.currentTarget); } }));
}
const change = safely(async (t) => {
  const v = await askForm({
    title: 'Tag', wide: false,
    fields: [
      { id: 'kind', label: 'Kind', type: 'select', options: [...(T.kinds.includes(t.kind) ? [] : [[t.kind, t.kind]]), ...T.kinds.map((k) => [k, nameOf(k)])], value: t.kind },
      { id: 'title', label: 'Title', value: t.title },
      { id: 'alt', label: 'Read out instead', value: t.alt, placeholder: 'What a picture shows, for example' },
    ],
    ok: 'Save',
  });
  const c = Object.fromEntries(['kind', 'title', 'alt'].filter((k) => v[k] !== t[k]).map((k) => [k, v[k]]));
  if (Object.keys(c).length) await S.doc.run('set_tag', { tag: t.id, change: c }, { pages: [] });
});
/** Drags a tag: near the edge of a line it goes before or after that one, in the middle into it. */
function dragTag(e, i) {
  if (e.button || e.target.closest('button, .twist')) return;
  let [goal, tag] = [null, null];
  const clear = () => tree.querySelectorAll('.before, .after, .into').forEach((el) => el.classList.remove('before', 'after', 'into'));
  const inside = (k) => { for (; k != null; k = T.tags[k].up) if (k === i) return true; return false; };
  follow((m) => {
    if (!tag && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 5) return;
    if (!tag) { tag = h('div', { class: 'drag-tag' }, nameOf(T.tags[i].kind)); document.body.append(tag); }
    Object.assign(tag.style, { left: `${m.clientX + 12}px`, top: `${m.clientY + 8}px` });
    clear();
    goal = null;
    const el = document.elementFromPoint(m.clientX, m.clientY)?.closest?.('.leaf.tag');
    const k = el ? T.tags.findIndex((t) => t.id === +el.dataset.tag) : -1;
    if (k < 0 || inside(k)) return;
    const r = el.getBoundingClientRect();
    const part = (m.clientY - r.top) / r.height;
    const how = T.tags[k].up == null || (part >= 0.3 && part <= 0.7) ? 'into' : part < 0.3 ? 'before' : 'after';
    el.classList.add(how);
    goal = [k, how];
  }, safely(async () => {
    clear();
    tag?.remove();
    if (!goal) return;
    const [k, how] = goal;
    const { up } = T.tags[k];
    const list = (how === 'into' ? T.kids[k] : T.kids[up]).filter((x) => x !== i);
    const at = how === 'into' ? list.length : list.indexOf(k) + (how === 'after');
    const into = T.tags[how === 'into' ? k : up].id;
    T.at = T.tags[i].id;
    T.open.add(into);
    await S.doc.run('move_tag', { tag: T.at, up: into, at }, { pages: [] });
  }));
}
/** Goes to what a tag holds, and puts a frame around it for a moment. */
async function showTag(i) {
  const all = [i];
  for (let n = 0; n < all.length; n++) all.push(...T.kids[all[n]]);
  const { page } = T.tags[i];
  if (page == null) return;
  await words(page);
  const rects = all.flatMap((k) => T.text.get(T.tags[k].id) ?? []).filter((x) => x.page === page).map((x) => x.rect);
  if (!rects.length) return S.view.goTo(page);
  const [x, y] = [Math.min(...rects.map((r) => r.x)), Math.min(...rects.map((r) => r.y))];
  const r = { x, y, w: Math.max(...rects.map((q) => q.x + q.w)) - x, h: Math.max(...rects.map((q) => q.y + q.h)) - y };
  S.view.goTo(page, r);
  lit?.remove();
  const pv = [...S.view.mounted.values()].find((p) => p.i === page);
  await pv?.painted();
  lit = h('i', { class: 'tag-spot', style: { left: `${r.x - 2}px`, top: `${r.y - 2}px`, width: `${r.w + 4}px`, height: `${r.h + 4}px` } });
  pv?.marks.append(lit);
}
let lit = null;
for (const name of ['active', 'changed']) on(name, () => { lit?.remove(); lit = null; });

addPanel('places', 'Named places', named, fillPlaces, 'flag');
addPanel('signatures', 'Signatures', signatures, fillSignatures, 'rosette');
addPanel('security', 'Security', security, fillSecurity, 'shield');
addPanel('tags', 'Tags', tags, fillTags, 'tag');
feature({ id: 'panel-places', group: 'View', title: 'Named places', text: 'Lists places of the document that have a name.', icon: 'flag', run: () => showSide('places') });
feature({ id: 'panel-signatures', group: 'View', title: 'Signatures panel', text: 'Lists the signatures and the fields that wait for one.', icon: 'rosette', run: () => showSide('signatures') });
feature({ id: 'panel-security', group: 'View', title: 'Security panel', text: 'Shows how the file is protected and what you may do with it.', icon: 'shield', run: () => showSide('security') });
feature({ id: 'panel-tags', group: 'View', title: 'Tags panel', text: 'Shows what screen readers go by, and changes kinds and order.', icon: 'tag', run: () => showSide('tags') });
