// Comparing the open document with another one: words by paragraph, and how the pages look.
import { withPassword } from '../../doc.js';
import { feature } from '../../features.js';
import { call, pickFiles, pickSave } from '../../host.js';
import { S, settle } from '../../tools.js';
import { askForm, button, dialog, fileName, h, icon, pageList, plural, prefs, progress, safely, toast } from '../../ui.js';
import { FULL_SIZE, paint, picture } from '../../view.js';

const NAMES = { added: 'Added', removed: 'Removed', changed: 'Changed', look: 'Looks different' };

const start = safely(async () => {
  if (!(await settle())) return;
  const [path] = await pickFiles('pdf');
  if (!path) return;
  const { doc } = S;
  const other = await withPassword('open', { path });
  try {
    const mine = { id: doc.id, name: doc.info.name, pages: doc.info.pages };
    const theirs = { id: other.id, name: other.name, pages: other.pages };
    const some = (d, id) => ({ id, label: `Pages of “${d.name}” (1 to ${d.pages.length})`, value: '', placeholder: 'All, or for example 1, 3-5' });
    const chosen = (d, text) => (text.trim() ? pageList(text, d.pages.length) : d.pages.map((_, i) => i));
    const v = await askForm({
      title: 'Compare', ok: 'Compare', note: `“${mine.name}” and “${theirs.name}”`, fields: [
        { id: 'older', label: 'Which one is the older one?', type: 'select', value: 'other', options: [['other', theirs.name], ['this', mine.name]] },
        some(mine, 'mine'), some(theirs, 'theirs'),
        { id: 'looks', label: 'Also compare how the pages look', type: 'check', value: true, note: 'Finds changed pictures, colours and places. Takes longer.' },
      ],
      check: (x) => [[mine, x.mine], [theirs, x.theirs]].filter(([d, t]) => !chosen(d, t)).map(([d]) => `Type page numbers of “${d.name}” from 1 to ${d.pages.length}, for example 1, 3-5.`)[0],
    });
    mine.some = chosen(mine, v.mine);
    theirs.some = chosen(theirs, v.theirs);
    [mine.which, theirs.which] = [v.mine.trim(), v.theirs.trim()];
    let [a, b] = v.older === 'this' ? [mine, theirs] : [theirs, mine];
    let found = await read(a, b, v.looks);
    while (found && await show(a, b, found) === 'swap') [a, b, found] = [b, a, swapped(found)];
  } finally { await call('close', { doc: other.id }); }
});

async function read(a, b, looks) {
  return progress('Comparing', async (step, stopped) => {
    const total = a.some.length + b.some.length + (looks ? Math.max(a.some.length, b.some.length) : 0);
    let done = 0;
    const texts = [];
    for (const d of [a, b]) {
      const all = [];
      for (const [n, i] of d.some.entries()) {
        if (stopped()) return null;
        step(done++, total, `Reading page ${i + 1} of ${d.name}`);
        // The engine counts only the chosen pages.
        all.push(...(await call('paragraphs', { doc: d.id, page: i })).map((p) => ({ ...p, page: n })));
      }
      texts.push(all);
    }
    const result = await call('compare_paragraphs', { doc: a.id, old: texts[0], new: texts[1], sizes: [a.some.length, b.some.length] });
    // From here on pages have their own numbers again.
    result.pages = result.pages.map(([p, q]) => [p == null ? null : a.some[p], q == null ? null : b.some[q]]);
    for (const d of result.differences) { if (d.old) d.old.page = a.some[d.old.page]; if (d.new) d.new.page = b.some[d.new.page]; }
    const areas = new Map();
    if (looks) {
      for (const [p, q] of result.pages) {
        if (p == null || q == null) continue;
        if (stopped()) return null;
        step(done++, total, `Looking at page ${q + 1}`);
        const r = await call('compare_looks', { doc: a.id, other: b.id, page: p, other_page: q });
        if (r.length) areas.set(`${p}|${q}`, r);
      }
    }
    return { result, areas };
  });
}

/** The same differences, seen from the other document. */
function swapped({ result, areas }) {
  const words = (all) => {
    const out = all.map(([t, text]) => [-t, text]);
    // What was taken away stands before what came instead.
    for (let i = 1; i < out.length; i++) if (out[i - 1][0] === 1 && out[i][0] === -1) [out[i - 1], out[i]] = [out[i], out[i - 1]];
    return out;
  };
  const kind = { added: 'removed', removed: 'added' };
  return {
    result: { pages: result.pages.map(([p, q]) => [q, p]), differences: result.differences.map((d) => ({ kind: kind[d.kind] ?? d.kind, old: d.new, new: d.old, words: words(d.words) })) },
    areas: new Map([...areas].map(([key, r]) => [key.split('|').reverse().join('|'), r])),
  };
}
const COLOURS = { added: '#2c8a4b', removed: '#c8362b', changed: '#c98a10', look: '#6a5acd' };
const colours = () => ({ ...COLOURS, ...prefs.get('compare-colors', {}) });
const paintKinds = (el) => { for (const [k, c] of Object.entries(colours())) el.style.setProperty(`--c-${k}`, c); };
const askColours = (el) => safely(async () => {
  const now = colours();
  const v = await askForm({ title: 'Colours of the differences', ok: 'Use Colours', fields: [
    ...Object.keys(NAMES).map((k) => ({ id: k, label: NAMES[k], type: 'color', value: now[k], when: (x) => !x.usual })), { id: 'usual', label: 'The usual colours', type: 'check', value: false }] });
  const { usual, ...own } = v;
  prefs.set('compare-colors', usual ? undefined : own);
  paintKinds(el);
});

/** The differences in the order of the pages: [{kind, p, q, old, new, words, rects}]. */
function steps({ result, areas }) {
  const partner = (page, side) => result.pages.find((x) => x[side] === page)?.[1 - side] ?? null;
  const list = result.differences.map((d) => ({ ...d, p: d.old?.page ?? null, q: d.new?.page ?? null }));
  for (const d of list) { d.p ??= partner(d.q, 1); d.q ??= partner(d.p, 0); }
  const meet = (a, b) => a.x < b.x + b.w + 3 && b.x < a.x + a.w + 3 && a.y < b.y + b.h + 3 && b.y < a.y + a.h + 3;
  // An area is listed only if changed words do not explain it.
  for (const [key, rects] of areas) {
    const [p, q] = key.split('|').map(Number);
    const near = list.filter((d) => (d.old?.page === p || d.new?.page === q));
    const rest = rects.filter((r) => !near.some((d) => (d.old?.page === p && meet(d.old.rect, r)) || (d.new?.page === q && meet(d.new.rect, r))));
    if (rest.length) list.push({ kind: 'look', p, q, rects: rest, words: [] });
  }
  const at = (d) => result.pages.findIndex((x) => x[0] === d.p && x[1] === d.q) * 1e5 + (d.new ?? d.old)?.rect.y + (d.kind === 'look' ? 5e4 : 0);
  return list.map((d) => [Number.isNaN(at(d)) ? result.pages.findIndex((x) => x[0] === d.p && x[1] === d.q) * 1e5 + 5e4 : at(d), d]).sort((x, y) => x[0] - y[0]).map((x) => x[1]);
}

async function show(a, b, found) {
  const list = steps(found);
  let at = -1;
  const sides = [a, b].map((d, k) => {
    const canvas = h('canvas');
    const marks = h('div', { class: 'marks-over' });
    const sheet = h('div', { class: 'compare-page' }, canvas, marks);
    const room = h('div', { class: 'compare-room' }, sheet, h('p', { class: 'small' }));
    const title = h('span', {});
    return { d, k, canvas, marks, sheet, room, none: room.lastChild, title, page: undefined, el: h('section', { 'aria-label': k ? 'Newer' : 'Older' }, h('h3', {}, h('small', {}, k ? 'Newer' : 'Older'), h('b', {}, d.name), title), room) };
  });
  // Both sides scroll together.
  let leading = null;
  for (const s of sides) s.room.addEventListener('scroll', () => {
    if (leading && leading !== s) return;
    leading = s;
    const t = sides[1 - s.k].room;
    t.scrollTop = s.room.scrollTop;
    clearTimeout(s.wait);
    s.wait = setTimeout(() => { leading = null; }, 120);
  });
  const draw = async (s, page) => {
    s.title.textContent = page == null ? '' : `page ${page + 1} of ${s.d.pages.length}`;
    s.none.textContent = page != null ? '' : s.d.which ? 'None of the chosen pages belongs to this one.' : 'This page is not in this document.';
    s.sheet.hidden = page == null;
    if (page == null || s.page === page) { s.page = page; return; }
    s.page = page;
    const [w, tall] = s.d.pages[page];
    s.k1 = Math.min(1.6 * FULL_SIZE, (s.room.clientWidth - 24) / w);
    Object.assign(s.sheet.style, { width: `${w * s.k1}px`, height: `${tall * s.k1}px` });
    const img = await picture(s.d, page, Math.min(s.k1 * devicePixelRatio, 4000 / Math.max(w, tall)));
    if (s.page === page) paint(s.canvas, img);
  };
  const rows = list.map((d, i) => h('button', { type: 'button', class: `item change ${d.kind}`, onclick: safely(() => go(i)) }, h('b', {}, NAMES[d.kind], h('small', {}, `  ${[d.p != null && d.kind !== 'added' ? `page ${d.p + 1}` : '', d.q != null && d.kind !== 'removed' ? `page ${d.q + 1}` : ''].filter(Boolean).filter((x, j, all) => all.indexOf(x) === j).join(' → ')}`)),
    h('span', { class: 'said' }, d.kind === 'changed' ? d.words.map(([t, text], j) => (t ? [d.words[j - 1]?.[0] === -1 && ' ', h(t < 0 ? 'del' : 'ins', {}, text)] : clip(text))) : d.kind === 'look' ? plural(d.rects.length, 'area') : (d.new ?? d.old).text.slice(0, 160))));
  const count = h('span', { class: 'small', 'aria-live': 'polite' });
  async function go(i) {
    at = i;
    const d = list[i];
    rows.forEach((r, j) => r.setAttribute('aria-selected', String(j === i)));
    rows[i].scrollIntoView({ block: 'nearest' });
    count.textContent = `${i + 1} of ${list.length}`;
    await Promise.all([draw(sides[0], d.p), draw(sides[1], d.q)]);
    if (at !== i) return;
    for (const s of sides) {
      // Everything on this page is marked, and the chosen difference more strongly.
      const boxes = list.flatMap((x) => {
        const part = s.k ? x.new : x.old;
        const page = s.k ? x.q : x.p;
        if (page !== s.page) return [];
        return (x.kind === 'look' ? x.rects : part ? [part.rect] : []).map((r) => h('i', { class: `${x.kind}${x === d ? ' now' : ''}`, style: { left: `${r.x * s.k1}px`, top: `${r.y * s.k1}px`, width: `${r.w * s.k1}px`, height: `${r.h * s.k1}px` } }));
      });
      s.marks.replaceChildren(...boxes);
    }
    const main = sides.find((s) => s.marks.querySelector('.now')) ?? sides[1];
    const mark = main.marks.querySelector('.now');
    if (mark) { leading = null; main.room.scrollTop = Math.max(0, mark.offsetTop - main.room.clientHeight / 3); }
  }
  const step = (by) => safely(() => go((at + by + list.length) % list.length));
  const saveReport = safely(async () => {
    const v = await askForm({ title: 'Report of the differences', ok: 'Continue…', fields: [{ id: 'format', label: 'Save as', type: 'select', value: 'pdf', options: [['pdf', 'PDF'], ['markdown', 'Markdown'], ['text', 'Text']] }] });
    const path = await pickSave(v.format, `Differences.${{ pdf: 'pdf', markdown: 'md', text: 'txt' }[v.format]}`);
    if (!path) return;
    const looks = [...found.areas].map(([key, r]) => [Number(key.split('|')[1]), r.length]);
    await call('save_comparison', { doc: a.id, names: [a, b].map((d) => (d.which ? `${d.name} (pages ${d.which})` : d.name)), result: found.result, looks, format: v.format, path });
    toast(`Saved as ${fileName(path)}.`);
  });
  const n = (k) => list.filter((d) => d.kind === k).length;
  const sum = Object.keys(NAMES).filter(n).map((k) => h('span', { class: `chip ${k}` }, `${n(k)} ${NAMES[k].toLowerCase()}`));
  const all = h('div', { class: 'compare' });
  paintKinds(all);
  all.append(h('nav', {}, h('div', { class: 'chips' }, sum), list.length ? h('div', { class: 'row' }, button({ icon: 'up', label: 'Previous difference', onclick: step(-1) }), button({ icon: 'down', label: 'Next difference', onclick: step(1) }), count, h('span', { class: 'space' }), button({ icon: 'report', text: 'Report…', onclick: saveReport })) : h('p', { class: 'same' }, icon('check'), 'No differences were found.'), h('div', { class: 'list' }, rows)), ...sides.map((s) => s.el));
  return dialog({
    title: 'Compare', wide: 'compare-box', body: all,
    actions: [{ text: 'Swap Older and Newer', value: 'swap', apart: true }, { text: 'Colours…', value: 'colours' }, { text: 'Close', value: '', primary: true }],
    setup: (d) => {
      d.querySelector('footer button[value=colours]').addEventListener('click', (e) => { e.preventDefault(); askColours(all)(); });
      requestAnimationFrame(safely(async () => { if (list.length) await go(0); else await Promise.all(sides.map((s) => draw(s, s.d.some[0]))); d.querySelector('.item')?.focus(); }));
    },
  });
}
/** Unchanged words around a change, without the long part in the middle. */
const clip = (t) => (t.length > 60 ? `${t.slice(0, t.lastIndexOf(' ', 25) + 1 || 25)}… ${t.slice(t.indexOf(' ', t.length - 25) + 1 || -25)}` : t);

feature({ id: 'compare', group: 'Comment and mark', title: 'Compare', text: 'Shows what is different between this document and another PDF.', icon: 'compare', run: start });
