// Find and replace, with a list of what was found.
import { call } from './host.js';
import { S, addDecorator, redecorate, setTool, settle } from './tools.js';
import { button, clamp, h, on, plural, safely, toast } from './ui.js';

const LISTED = 500;
let hits = [];
let at = -1;
/** What the hits belong to. */
let found = {};

const input = h('input', { type: 'search', placeholder: 'Find in document', 'aria-label': 'Find in document' });
const withText = h('input', { type: 'text', placeholder: 'Replace with', 'aria-label': 'Replace with' });
const count = h('span', { class: 'count', role: 'status' });
const list = h('div', { class: 'list', role: 'listbox', 'aria-label': 'Found text' });

export const panel = h('div', { class: 'panel' },
  h('div', { class: 'find' },
    input,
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
  if (found.text !== input.value) await safely(search)(true);
  else if (e.target === input) step(e.shiftKey ? -1 : 1);
  else safely(replaceOne)();
});

async function search(jump) {
  const { doc, view } = S;
  if (!doc) return;
  const text = input.value;
  const { rev } = doc.info;
  const result = [];
  // A long document is searched in steps, so that pages can be drawn in between.
  for (let from = 0; text.trim() && from < doc.pages.length && result.length < 5000; from += 40) {
    result.push(...await call('search', { doc: doc.id, text, from, to: from + 40 }));
    if (doc !== S.doc || text !== input.value || rev !== doc.info.rev) return;
  }
  hits = result.filter((x) => x.rects.length);
  found = { doc, text, rev };
  // Start from the page in view, or stay at the same place after a replacement.
  at = jump ? Math.max(0, hits.findIndex((x) => x.page >= (view.current ?? 0))) : clamp(at, 0, hits.length - 1);
  if (!hits.length) at = -1;
  fill();
  show(jump);
}
function fill() {
  let page = -1;
  list.replaceChildren(...hits.slice(0, LISTED).flatMap((x, i) => {
    const row = h('button', { type: 'button', class: 'item', role: 'option', onclick: () => { at = i; show(true); } }, '…');
    row.hit = x;
    const head = x.page !== page && h('h3', {}, `Page ${x.page + 1}`);
    page = x.page;
    lines.observe(row);
    return [head, row].filter(Boolean);
  }), ...(hits.length > LISTED ? [h('p', { class: 'small' }, `The first ${LISTED} of ${hits.length} are listed.`)] : []));
}
// The line around a match is read only once its row comes into view.
const lines = new IntersectionObserver((entries) => {
  for (const { isIntersecting, target } of entries) {
    if (!isIntersecting) continue;
    lines.unobserve(target);
    lineOf(target.hit).then((w) => target.replaceChildren(...excerpt(w?.line.text ?? '')), () => {});
  }
}, { root: list });

/** The words around the match, with the match itself in bold. */
function excerpt(line) {
  const n = found.text.length;
  const pos = line.toLowerCase().indexOf(found.text.toLowerCase());
  if (pos < 0) return [line || found.text];
  const from = pos > 30 ? line.indexOf(' ', pos - 25) + 1 : 0;
  return [(from ? '…' : '') + line.slice(from, pos), h('b', {}, line.slice(pos, pos + n)), line.slice(pos + n, pos + n + 40)];
}

/** The paragraph and line that contain the start of a match. */
async function lineOf(x) {
  const r = x.rects[0];
  const [cx, cy] = [r.x + r.w / 2, r.y + r.h / 2];
  const near = (b) => cx >= b.x - 1 && cx <= b.x + b.w + 1 && cy >= b.y - 1 && cy <= b.y + b.h + 1;
  for (const block of await S.doc.get('blocks', x.page)) {
    const i = block.lines.findIndex((l) => near(l.rect));
    if (i >= 0) return { block, i, line: block.lines[i] };
  }
  return null;
}

function show(jump) {
  count.textContent = !input.value.trim() ? '' : hits.length ? `${at + 1} of ${hits.length}` : 'Nothing found';
  const rows = [...list.querySelectorAll('.item')];
  rows.forEach((row, i) => { row.setAttribute('aria-selected', String(i === at)); });
  if (jump && hits[at]) {
    if (S.tool === 'pages') setTool('select');
    S.view.goTo(hits[at].page, hits[at].rects[0]);
    rows[at]?.scrollIntoView({ block: 'nearest' });
  }
  redecorate();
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
  if (chosen && !chosen.includes('\n') && !panel.contains(document.activeElement)) input.value = chosen;
  input.focus();
  input.select();
  safely(search)(true);
}

addDecorator((pv) => {
  const mine = panel.isConnected && found.doc === S.doc && found.rev === S.doc.info.rev;
  pv.marks.replaceChildren(...(mine ? hits : []).flatMap((x, i) => (x.page !== pv.i ? [] : x.rects.map((r) =>
    h('i', { class: i === at ? 'hit now' : 'hit', style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })))));
});

async function replaceOne() {
  if (!(await settle())) return;
  if (found.text !== input.value || found.rev !== S.doc.info.rev) await search(true);
  const x = hits[at];
  if (!x) return;
  const place = await lineOf(x);
  if (x.rects.length > 1 || !place) return toast('This match runs over more than one line. Change it with the Edit tool.');
  if (!place.block.editable) return toast('This text cannot be edited.');
  // Which of the matches on this line it is, counted from the left.
  const mine = place.line.rect;
  const nth = hits.filter((o) => o.page === x.page && Math.abs(o.rects[0].y - x.rects[0].y) < mine.h / 2 && o.rects[0].x >= mine.x - 1 && o.rects[0].x < x.rects[0].x - 0.1).length;
  const [low, needle] = [place.line.text.toLowerCase(), found.text.toLowerCase()];
  let pos = -1;
  for (let k = 0; k <= nth; k++) pos = low.indexOf(needle, pos + 1);
  if (pos < 0) return toast('This match could not be replaced on its own. Change it with the Edit tool.');
  const text = place.block.lines.map((l, i) => (i === place.i ? l.text.slice(0, pos) + withText.value + l.text.slice(pos + needle.length) : l.text)).join('\n');
  await S.doc.run('edit_block', { page: x.page, id: place.block.id, text, style: {} }, { pages: [x.page] });
  await search(false);
  show(true);
}
async function replaceAll() {
  if (!input.value || !(await settle())) return;
  const { count: n } = await S.doc.run('replace_all', { text: input.value, with: withText.value });
  await search(false);
  const left = hits.length && input.value.toLowerCase() !== withText.value.toLowerCase() ? ` ${plural(hits.length, 'match', 'matches')} left: that text runs over two lines or cannot be edited.` : '';
  toast(n ? `${plural(n, 'match', 'matches')} replaced.${left}` : `Nothing was replaced.${left}`);
}

on('changed', (doc) => { if (panel.isConnected && doc === S.doc && doc.info.rev !== found.rev) safely(search)(false); });
on('active', () => { hits = []; at = -1; found = {}; list.replaceChildren(); count.textContent = ''; if (panel.isConnected && S.doc) safely(search)(false); });
