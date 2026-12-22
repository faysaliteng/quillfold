// Articles: boxes that are read one after the other. Drawing them, their panel, and reading along them.
import { makeBox } from '../../box.js';
import { feature } from '../../features.js';
import { call } from '../../host.js';
import { refreshRibbon } from '../../ribbon.js';
import { addPanel, showSide } from '../../side.js';
import { S, addDecorator, hint, redecorate, refreshBar, setTool, settle, tools } from '../../tools.js';
import { $, button, h, on, plural, popupMenu, safely, toast } from '../../ui.js';
import { drag, goTo } from './parts.js';

const WORDS = { title: 'Title', subject: 'Subject', author: 'Author', keywords: 'Keywords' };
/** The articles as they were last read, and what they belong to. */
let known = [];
let of = {};
/** The chosen box: {id, n}. The next box is drawn after it. Without one, a new article begins. */
let chosen = null;

async function load() {
  const { doc } = S;
  const { rev } = doc.info;
  if (of.doc !== doc) chosen = null;
  if (of.doc !== doc || of.rev !== rev) {
    const all = await call('articles', { doc: doc.id });
    if (doc !== S.doc || doc.info.rev !== rev) return known;
    [known, of] = [all, { doc, rev }];
  }
  const mine = known.find((a) => a.id === chosen?.id);
  chosen = mine ? { id: mine.id, n: Math.min(chosen.n, mine.boxes.length - 1) } : null;
  return known;
}
const nameOf = (a) => a.title || `Article ${known.indexOf(a) + 1}`;
const mine = () => known.find((a) => a.id === chosen?.id);
/** Shows the choice everywhere. */
function refresh() {
  fill();
  if (S.tool !== 'article') return;
  // A field that has the keyboard keeps it.
  const at = document.activeElement?.closest('#props') && document.activeElement.ariaLabel;
  refreshBar();
  if (at) document.querySelector(`#props [aria-label="${at}"]`)?.focus();
  redecorate();
}
const choose = (id, n = 0) => { chosen = id == null ? null : { id, n }; refresh(); };
const run = (cmd, args) => S.doc.run(cmd, args, { pages: [] });

async function add(page, rect) {
  const box = { page, rect };
  if (!chosen) {
    const { id } = await run('add_article', { first: box, words: { title: '', subject: '', author: '', keywords: '' } });
    chosen = { id, n: 0 };
  } else {
    const at = chosen.n + 1;
    await run('add_article_box', { id: chosen.id, at, box });
    chosen.n = at;
  }
  await load();
  refresh();
}
const removeBox = (id, n) => run('delete_article_box', { id, n });
const remove = (id) => run('delete_article', { id });
async function order(id, n, to) {
  await run('order_article_box', { id, n, to });
  await load();
  choose(id, to);
}

tools.article = {
  label: 'Article boxes', icon: 'article', title: 'Draws boxes that are read one after the other', cursor: 'crosshair',
  enter: safely(async () => { await load(); refresh(); }),
  leave: () => { chosen = null; fill(); },
  press: (pv, e, a) => drag(pv, e, a, safely(async (r) => { if (r) await add(pv.i, r); })),
  panel: () => {
    const a = mine();
    if (!a) return [['Article', [hint('Drag the first box of a new article, or click a box to go on with its article.'), h('p', { class: 'small' }, 'Drag boxes over a text in the order in which it should be read. They can be on different pages.')]]];
    return [[`${nameOf(a)}, ${plural(a.boxes.length, 'box', 'boxes')}`, [
      hint(`Drag the next box. It is read after box ${chosen.n + 1}.`),
      ...Object.entries(WORDS).map(([k, label]) => h('label', { class: 'opt tall' }, h('span', {}, label), h('input', { type: 'text', 'aria-label': label, value: a[k], onchange: safely((e) => run('set_article', { id: a.id, words: { ...Object.fromEntries(Object.keys(WORDS).map((w) => [w, a[w]])), [k]: e.target.value } })) }))),
      button({ icon: 'plus', text: 'New article', title: 'The next box begins another article', onclick: () => choose(null) }),
      button({ icon: 'play', text: 'Read it', title: 'Goes from box to box', onclick: () => read(a.id) }),
      button({ icon: 'trash', text: 'Remove box', title: `Removes box ${chosen.n + 1}. The text stays.`, onclick: safely(() => removeBox(a.id, chosen.n)) }),
      button({ icon: 'trash', text: 'Remove article', title: 'Removes all its boxes. The text stays.', onclick: safely(() => remove(a.id)) }),
    ]]];
  },
};

addDecorator(async (pv, ok) => {
  if (S.tool !== 'article') return;
  await load();
  if (!ok()) return;
  const boxes = known.flatMap((a) => a.boxes.map((b, n) => [a, b, n])).filter(([, b]) => b.page === pv.i).map(([a, b, n]) => {
    const now = a.id === chosen?.id;
    const el = makeBox(pv, b.rect, {
      class: `bead${now ? ' mine' : ''}${now && n === chosen.n ? ' now' : ''}`, label: `${nameOf(a)}, box ${n + 1}. Enter chooses it, Delete removes it.`, title: `${nameOf(a)}, box ${n + 1}`, resize: true, free: true,
      open: () => choose(a.id, n),
      move: async (rect) => { await run('move_article_box', { id: a.id, n, to: { page: pv.i, rect } }); choose(a.id, n); },
      remove: () => removeBox(a.id, n),
    });
    el.append(h('em', {}, `${nameOf(a)} · ${n + 1}`));
    return el;
  });
  const old = [...pv.over.querySelectorAll('.bead')];
  const held = old.indexOf(document.activeElement);
  old.forEach((el) => el.remove());
  pv.over.append(...boxes);
  if (held >= 0) boxes[held]?.focus({ preventScroll: true });
});
on('changed', safely(async (doc) => {
  if (doc !== S.doc || S.tool !== 'article') return;
  await load();
  refresh();
}));

// ---- The panel

const list = h('div', { class: 'list', 'aria-label': 'Articles' });
const panel = h('div', { class: 'panel' }, h('div', { class: 'panel-bar' }, button({ icon: 'article', text: 'Draw boxes', title: 'Makes an article, or changes one', onclick: safely(() => setTool('article')) })), list);
/** The article whose boxes are listed. */
let open = null;

const show = safely(async (a, n) => {
  if (!(await settle())) return;
  open = a.id;
  if (S.tool === 'article') choose(a.id, n); else fill();
  const b = a.boxes[n];
  await goTo(b.page, b.rect.y);
});
function fill() {
  if (of.doc !== S.doc) return;
  if (chosen) open = chosen.id;
  list.replaceChildren(...(known.length ? known.flatMap((a) => [
    h('div', { class: 'item file' }, h('button', { type: 'button', class: 'name', 'aria-expanded': String(a.id === open), title: 'Go to its first box', onclick: () => show(a, 0) }, h('b', {}, nameOf(a)), h('small', {}, [plural(a.boxes.length, 'box', 'boxes'), a.author].filter(Boolean).join(', '))),
      button({ icon: 'play', label: `Read ${nameOf(a)}`, onclick: () => read(a.id) }), button({ icon: 'trash', label: `Remove ${nameOf(a)}`, onclick: safely(() => remove(a.id)) })),
    ...(a.id !== open ? [] : a.boxes.map((b, n) => h('div', { class: 'item file bead-row', 'aria-current': String(chosen?.id === a.id && chosen.n === n) },
      h('button', { type: 'button', class: 'name', onclick: () => show(a, n) }, h('span', {}, `Box ${n + 1}, page ${b.page + 1}`)),
      button({ icon: 'up', label: `Read box ${n + 1} earlier`, disabled: !n, onclick: safely(() => order(a.id, n, n - 1)) }),
      button({ icon: 'down', label: `Read box ${n + 1} later`, disabled: n + 1 === a.boxes.length, onclick: safely(() => order(a.id, n, n + 1)) }),
      button({ icon: 'trash', label: `Remove box ${n + 1}`, onclick: safely(() => removeBox(a.id, n)) })))),
  ]) : [h('p', { class: 'small' }, 'No articles yet. An article leads the reader through columns and pages, box after box.')]));
}
addPanel('articles', 'Articles', panel, async () => { await load(); fill(); }, 'article');

// ---- Reading

/** What is being read: {doc, boxes, name, n, part, bar, was}. A box taller than the window is read in parts. */
let job = null;
const EDGE = 24;
/** How a box fits into the window at the zoom that its width asks for. */
function fit({ page, rect }) {
  const { view } = S;
  const r = view.placeOf(page, rect);
  const [wide, tall] = [view.el.clientWidth - 2 * EDGE, view.el.clientHeight - 2 * EDGE - 56];
  // Narrow columns do not get letters as large as a hand.
  const scale = Math.min(wide / r.w, 3);
  const over = r.h * scale - tall;
  return { r, scale, step: tall * 0.9, over, parts: over > 1 ? 1 + Math.ceil(over / (tall * 0.9)) : 1 };
}
function look() {
  const box = job.boxes[job.n];
  const { view } = S;
  let f = fit(box);
  view.zoomTo(f.scale);
  // Very long documents cannot be shown as large.
  if (view.scale < f.scale) f = { ...f, scale: view.scale, over: 0, parts: 1 };
  job.parts = f.parts;
  job.part = job.part < 0 ? f.parts - 1 : Math.min(job.part, f.parts - 1);
  view.goTo(box.page);
  view.el.scrollTop = view.tops[box.page] + f.r.y * f.scale - EDGE + Math.max(0, Math.min(job.part * f.step, f.over));
  view.el.scrollLeft = view.lefts[box.page] + (f.r.x + f.r.w / 2) * f.scale - view.el.clientWidth / 2;
  view.update();
  job.bar.replaceChildren(
    button({ icon: 'back', label: 'Back', disabled: !job.n && !job.part, onclick: () => step(-1) }),
    h('span', { 'aria-live': 'polite' }, `${job.name}, box ${job.n + 1} of ${job.boxes.length}`),
    button({ icon: 'forward', label: 'Read on', class: 'primary', onclick: () => step(1) }),
    button({ icon: 'stop', label: 'Stop reading', onclick: stop }),
  );
  redecorate();
}
function step(by) {
  if (job.part + by >= 0 && job.part + by < job.parts) job.part += by;
  else if (job.n + by >= job.boxes.length) { const { name } = job; stop(); return toast(`That was the end of “${name}”.`); }
  else if (job.n + by < 0) return;
  else { job.n += by; job.part = by < 0 ? -1 : 0; }
  look();
}
function stop() {
  if (!job) return;
  const old = job;
  job = null;
  old.bar.remove();
  document.querySelectorAll('.bead-read').forEach((el) => el.remove());
  refreshRibbon();
  if (S.doc !== old.doc) return;
  const b = old.boxes[old.n];
  if (old.was.fit) S.view.applyFit(old.was.fit); else S.view.zoomTo(old.was.scale);
  if (b && b.page < old.doc.pages.length) S.view.goTo(b.page, b.rect);
}
const read = safely(async (id) => {
  if (!(await settle())) return;
  stop();
  const a = (await load()).find((x) => x.id === id);
  if (!a || !(await setTool('hand'))) return;
  job = { doc: S.doc, boxes: a.boxes, name: nameOf(a), n: 0, part: 0, was: { scale: S.view.scale, fit: S.view.fit }, bar: h('div', { class: 'speaker', role: 'toolbar', 'aria-label': 'Reading an article' }) };
  $('views').append(job.bar);
  refreshRibbon();
  look();
});
addEventListener('keydown', (e) => {
  if (!job || document.activeElement?.closest('input, select, textarea, [contenteditable]') || e.metaKey || e.ctrlKey || e.altKey || document.querySelector('dialog[open], :popover-open')) return;
  const onButton = e.target.closest?.('button') && (e.key === ' ' || e.key === 'Enter');
  const by = { ' ': e.shiftKey ? -1 : 1, Enter: 1, ArrowRight: 1, PageDown: 1, ArrowLeft: -1, PageUp: -1 }[e.key];
  if (onButton || (!by && e.key !== 'Escape')) return;
  e.preventDefault();
  e.stopPropagation();
  if (by) step(by); else stop();
}, true);
addDecorator((pv) => {
  pv.over.querySelector('.bead-read')?.remove();
  const b = job?.doc === S.doc && job.boxes[job.n];
  if (b && b.page === pv.i) pv.over.append(h('div', { class: 'bead-read', style: { left: `${b.rect.x}px`, top: `${b.rect.y}px`, width: `${b.rect.w}px`, height: `${b.rect.h}px` } }));
});
on('active', stop);
on('changed', (doc) => { if (job?.doc === doc) stop(); });

feature({ id: 'article-draw', group: 'Edit', title: 'Article boxes', text: 'Leads the reader through columns and pages, box after box.', icon: 'article', run: safely(async () => { if (await setTool('article')) showSide('articles'); }), on: () => S.tool === 'article' });
feature({ id: 'article-read', group: 'View', title: 'Read article', text: 'Goes along the boxes of an article, large enough to read.', icon: 'article', on: () => !!job, run: safely(async () => {
  if (job) return stop();
  const all = await load();
  if (!all.length) return toast('This document has no articles. Make one with Article boxes in the Edit tab.');
  if (all.length === 1) return read(all[0].id);
  const at = document.querySelector('#ribbon [data-id="article-read"]') ?? $('ribbon');
  popupMenu(at, all.map((a) => ({ text: nameOf(a), run: () => read(a.id) })));
}) });
