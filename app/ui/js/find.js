// Find and replace, with a list of what was found.
import { call } from './host.js';
import { goTo } from './features/marks/parts.js';
import { S, addDecorator, redecorate, setTool, settle } from './tools.js';
import { button, clamp, h, on, plural, prefs, safely, toast } from './ui.js';

const LISTED = 500;
let hits = [];
let at = -1;
/** What the hits belong to. */
let found = {};

const input = h('input', { type: 'search', placeholder: 'Find in document', 'aria-label': 'Find in document' });
const withText = h('input', { type: 'text', placeholder: 'Replace with', 'aria-label': 'Replace with' });
const count = h('span', { class: 'count', role: 'status' });
const list = h('div', { class: 'list', role: 'listbox', 'aria-label': 'Found text' });

/** Options that change what counts as a match. */
const OPTIONS = {
  case: ['Aa', 'Capital and small letters are different'],
  words: ['Words', 'Only whole words'],
  accents: ['é = e', 'Letters with and without accents are the same'],
  wild: ['* ?', 'Wildcards: * stands for any letters of a word, ? for one letter'],
  pattern: ['.*', 'Pattern: a regular expression. $1 in the new text stands for its first group'],
  comments: ['Comments', 'Look in comments too'],
  bookmarks: ['Bookmarks', 'Look in the names of bookmarks too'],
};
const usual = Object.fromEntries(Object.keys(OPTIONS).map((k) => [k, false]));
const opts = { ...usual, ...prefs.get('find-options', {}) };
const press = () => [...options.children].forEach((b) => b.setAttribute('aria-pressed', String(opts[b.dataset.option])));
const options = h('div', { class: 'tools', role: 'group', 'aria-label': 'Options' }, Object.entries(OPTIONS).map(([k, [text, title]]) => {
  const b = button({ text, title, pressed: opts[k], onclick: () => {
    opts[k] = !opts[k];
    // A pattern has its own wildcards.
    if (k === 'pattern' && opts.pattern) opts.wild = false;
    if (k === 'wild' && opts.wild) opts.pattern = false;
    press();
    prefs.set('find-options', opts);
    safely(search)(true);
  } });
  b.dataset.option = k;
  return b;
}));
const query = () => ({ text: input.value, case: opts.case, words: opts.words, wild: opts.wild, pattern: opts.pattern, accents: opts.accents });

export const panel = h('div', { class: 'panel' },
  h('div', { class: 'find' },
    input, options,
    h('div', { class: 'row' }, count, button({ icon: 'up', label: 'Previous match', onclick: () => step(-1) }), button({ icon: 'down', label: 'Next match', onclick: () => step(1) })),
    withText,
    h('div', { class: 'row' }, button({ text: 'Replace', onclick: safely(replaceOne) }), button({ text: 'Replace all', onclick: safely(replaceAll) }))),
  list);

let typing;
input.addEventListener('input', () => { clearTimeout(typing); typing = setTimeout(safely(() => search(true)), 250); });
panel.addEventListener('keydown', async (e) => {
  if (e.key !== 'Enter' || e.isComposing || (e.target !== input && e.target !== withText)) return;
  e.preventDefault();
  clearTimeout(typing);
  if (found.key !== JSON.stringify(query())) await safely(search)(true);
  else if (e.target === input) step(e.shiftKey ? -1 : 1);
  else safely(replaceOne)();
});

let turn = 0;
/** `near` chooses the match nearest to the page in view, `jump` also goes there. */
async function search(jump, near = jump) {
  const { doc, view } = S;
  if (!doc) return;
  const mine = ++turn;
  const q = query();
  const { rev } = doc.info;
  const key = JSON.stringify([q, opts.comments]);
  const stale = () => mine !== turn || doc !== S.doc || rev !== doc.info.rev;
  const n = q.text.trim() ? doc.pages.length : 0;
  const start = clamp(view.current ?? 0, 0, Math.max(0, n - 1));
  const result = [];
  let shown = null;
  let filled = 0;
  const take = (chosen) => {
    hits = result.filter((x) => x.rects.length || x.path).sort((a, b) => a.page - b.page);
    found = { doc, key: JSON.stringify(q), rev };
    at = hits.indexOf(chosen);
  };
  try {
    if (opts.bookmarks && n) result.push(...await bookmarks(doc, q));
    if (stale()) return;
    // From the page in view to the end, and then from the beginning. Pages that did not change since the last time are known.
    for (let done = 0; done < n && result.length < 5000;) {
      const from = (start + done) % n;
      const to = from < start ? start : n;
      let page = from;
      while (page < to && doc.pages[page].known.found?.key === key) page++;
      if (page === from) page = await look(doc, from, to, q, key);
      if (stale()) return;
      for (let i = from; i < page; i++) result.push(...doc.pages[i].known.found.hits.map((x) => Object.assign(x, { page: i })));
      done += page - from;
      // The first one is shown at once. The others follow.
      if (near && done < n && (shown || result.some((x) => x.rects.length && x.page >= start))) {
        take(shown ? hits[at] : null);
        if (!shown) {
          at = hits.findIndex((x) => x.page >= start);
          shown = hits[at];
          fill();
          show(jump);
          filled = performance.now();
        } else if (performance.now() - filled > 300) {
          fill();
          show(false);
          filled = performance.now();
        } else count.textContent = `${at + 1} of ${hits.length}`;
      }
    }
  } catch (e) {
    // A pattern that is still being typed.
    if (stale()) return;
    hits = [];
    at = -1;
    found = {};
    list.replaceChildren(h('p', { class: 'small' }, e.message));
    count.textContent = '';
    redecorate();
    return;
  }
  // Start from the page in view, or stay at the same place after a replacement.
  const was = at;
  take(shown ? hits[at] : null);
  if (!shown) at = near ? Math.max(0, hits.findIndex((x) => x.page >= start)) : clamp(was, 0, hits.length - 1);
  if (!hits.length) at = -1;
  fill();
  show(jump && !shown);
}
/** Searches some pages from `from` on and notes on each what was found. Returns the page to go on with. */
async function look(doc, from, to, q, key) {
  const known = doc.pages.map((p) => p.known);
  // Only for a short time, so that pages can be drawn in between.
  const { hits: some, next } = await call('find', { doc: doc.id, from, to, query: q, most: 30 });
  if (opts.comments) some.push(...await comments(doc, from, next, q));
  for (let i = from; i < next; i++) known[i].found = { key, hits: [] };
  for (const x of some) known[x.page].found.hits.push(x);
  return next;
}
/** A text of the same length without accents. */
const bare = (t) => [...t.normalize('NFC')].map((c) => { const b = PLAIN[c] ?? c.normalize('NFD').replace(/\p{M}/gu, ''); return b.length === c.length ? b : c; }).join('');
const PLAIN = { ø: 'o', Ø: 'O', đ: 'd', Đ: 'D', ł: 'l', Ł: 'L', ħ: 'h', Ħ: 'H', ı: 'i', ŧ: 't', Ŧ: 'T' };
/** A function that looks for the first match in a short text. */
function seeker(q) {
  const seen = q.accents ? bare : (t) => t;
  q = { ...q, text: seen(q.text) };
  const plain = q.text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\s+/g, '\\s+');
  const body = q.pattern ? q.text : q.wild ? plain.replace(/\\\*/g, '\\S*').replace(/\\\?/g, '\\S') : plain;
  const re = new RegExp(q.words ? `(?<![\\p{L}\\p{N}_])(?:${body})(?![\\p{L}\\p{N}_])` : body, q.case ? 'u' : 'iu');
  return (words) => {
    const text = (q.accents ? words?.normalize('NFC') : words) ?? '';
    const m = seen(text).match(re);
    if (!m?.[0]) return null;
    const end = m.index + m[0].length;
    return { before: text.slice(Math.max(0, m.index - 32), m.index), hit: text.slice(m.index, end), after: text.slice(end, end + 48) };
  };
}
/** Matches in the text of comments. */
async function comments(doc, from, to, q) {
  const look = seeker(q);
  const out = [];
  for (let page = from; page < to; page++) {
    for (const a of await doc.get('annots', page)) {
      const m = look(a.contents);
      if (m) out.push({ page, note: 'comment', rects: [a.rect], ...m });
    }
  }
  return out;
}
/** Matches in the names of bookmarks that lead to a page of this document. */
async function bookmarks(doc, q) {
  const look = seeker(q);
  const below = (list, up) => list.flatMap((b, i) => {
    const path = [...up, i];
    const m = b.page != null && look(b.title);
    return [...(m ? [{ page: b.page, note: 'bookmark', path, rects: [], ...m }] : []), ...below(b.kids, path)];
  });
  return below(await call('bookmarks', { doc: doc.id }), []);
}
function fill() {
  let page = -1;
  list.replaceChildren(...hits.slice(0, LISTED).flatMap((x) => {
    const row = h('button', { type: 'button', class: 'item', role: 'option', onclick: () => { at = hits.indexOf(x); show(true); } }, x.note && h('small', { class: 'said' }, `In a ${x.note}`), x.before, h('b', {}, x.hit), x.after);
    const head = x.page !== page && h('h3', {}, `Page ${x.page + 1}`);
    page = x.page;
    return [head, row].filter(Boolean);
  }), ...(hits.length > LISTED ? [h('p', { class: 'small' }, `The first ${LISTED} of ${hits.length} are listed.`)] : []));
}

function show(jump) {
  count.textContent = !input.value.trim() ? '' : hits.length ? `${at + 1} of ${hits.length}` : 'Nothing found';
  const rows = [...list.querySelectorAll('.item')];
  rows.forEach((row, i) => { row.setAttribute('aria-selected', String(i === at)); });
  if (jump && hits[at]) {
    if (S.tool === 'pages') setTool('select');
    if (hits[at].path) safely(toBookmark)(hits[at]);
    else S.view.goTo(hits[at].page, hits[at].rects[0]);
    rows[at]?.scrollIntoView({ block: 'nearest' });
  }
  redecorate();
}
async function toBookmark(x) {
  const to = await call('bookmark_place', { doc: S.doc.id, path: x.path });
  // Another match may have been chosen in the meantime.
  if (hits[at] === x) await goTo(to?.page ?? x.page, to?.y);
}
export function step(by) {
  if (!hits.length) return;
  at = (at + by + hits.length) % hits.length;
  show(true);
}
export function findText(text) {
  input.value = text;
  safely(search)(true);
}
export function focusFind() {
  const chosen = getSelection().toString().trim();
  const words = chosen && !chosen.includes('\n') && !panel.contains(document.activeElement);
  if (words) input.value = chosen;
  input.focus();
  input.select();
  // The words of the last time are only shown again. The page stays where it is.
  safely(search)(!!words, true);
}

addDecorator((pv) => {
  const mine = panel.isConnected && found.doc === S.doc && found.rev === S.doc.info.rev;
  pv.marks.replaceChildren(...(mine ? hits : []).flatMap((x, i) => (x.page !== pv.i ? [] : x.rects.map((r) =>
    h('i', { class: i === at ? 'hit now' : 'hit', style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })))));
});

const fresh = () => found.key === JSON.stringify(query()) && found.rev === S.doc.info.rev && found.doc === S.doc;
async function replaceOne() {
  if (!(await settle())) return;
  if (!fresh()) await search(true);
  const x = hits[at];
  if (!x) return;
  if (x.note) return toast(`Words in a ${x.note} are changed in the ${x.note} itself.`);
  if (!x.editable) return toast('This text cannot be edited.');
  await S.doc.run('replace_found', { query: query(), with: withText.value, only: [x.page, x.block, x.nth] }, { pages: [x.page] });
  await search(false);
  // What was just put in may match again.
  const same = (o) => o && o.page === x.page && o.block === x.block && o.nth === x.nth;
  if (same(hits[at]) && hits[at].hit === withText.value && hits.length > 1) at = (at + 1) % hits.length;
  show(true);
}
async function replaceAll() {
  if (!input.value.trim() || !(await settle())) return;
  const q = query();
  const { count: n } = await S.doc.run('replace_found', { query: q, with: withText.value, only: null });
  await search(false);
  const locked = hits.filter((x) => !x.note && !x.editable).length;
  const left = locked ? ` ${plural(locked, 'match', 'matches')} left, in text that cannot be edited.` : '';
  toast(n ? `${plural(n, 'match', 'matches')} replaced.${left}` : `Nothing was replaced.${left}`);
}

// All settings may have been put back.
on('settings', (key) => { if (!key) { Object.assign(opts, usual, prefs.get('find-options', {})); press(); } });
on('changed', (doc) => { if (panel.isConnected && doc === S.doc && doc.info.rev !== found.rev) safely(search)(false); });
on('active', () => { hits = []; at = -1; found = {}; list.replaceChildren(); count.textContent = ''; if (panel.isConnected && S.doc) safely(search)(false); });
