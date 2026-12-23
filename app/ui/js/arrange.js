// Choosing things on a page (paragraphs, pictures, drawings), and moving, sizing, turning and lining them up.
import { call } from './host.js';
import { snapArea, snapPoint } from './snap.js';
import { S, addDecorator, redecorate, refreshBar, tools } from './tools.js';
import { clamp, emit, h, mod, on, report, safely, svg, toast } from './ui.js';
import { editor } from './rich.js';

/**
 * What is chosen: {page, items: [{kind: 'text' | 'image' | 'path' | 'shading', id, rect, ...}]}, or null.
 * While text boxes are linked, `far` holds those of other pages: [{page, items}].
 */
export let pick = null;
/**
 * How the Edit tool works, and which things a click reaches (all, text, image, path or shading).
 * all: a click opens text and chooses the rest. text: only text answers. objects: a click chooses a text box as a whole too.
 * join: each click adds a text box or leaves it out.
 */
export const filter = { mode: 'all', now: 'all' };
const reaches = () => (filter.mode === 'text' || filter.mode === 'join' ? 'text' : filter.now);
/** Lets clicks reach things of this kind, for something that was just put on the page. */
export function reachAlso(kind) { if (reaches() !== 'all' && reaches() !== kind) Object.assign(filter, { mode: 'all', now: 'all' }); }
/** Lines, areas and shadings: without a frame until the mouse is over them. */
const drawn = (i) => i.kind === 'path' || i.kind === 'shading';
/** What a click on a paragraph and a finished crop do. Filled by the Edit tool. */
export const hooks = { openText: null };
/** After a change, whatever is at these places is chosen again. */
let wanted = null;

/** The panel and the ribbon show what fits what is chosen. */
function told() { refreshBar(); emit('pick'); }
const EDGE = 5;
export const union = (rs) => {
  const [x, y] = [Math.min(...rs.map((r) => r.x)), Math.min(...rs.map((r) => r.y))];
  return { x, y, w: Math.max(...rs.map((r) => r.x + r.w)) - x, h: Math.max(...rs.map((r) => r.y + r.h)) - y };
};
export const viewOf = (page) => [...(S.view?.mounted.values() ?? [])].find((pv) => pv.page === page);
const key = (i) => `${i.kind} ${i.id}`;
export const chosen = (kind) => (pick?.items ?? []).filter((i) => !kind || i.kind === kind);

export function choose(pv, items, quiet) {
  const old = pick?.far ?? [];
  pick = items.length ? { page: pv.page, items } : null;
  if (quiet) return;
  reframe([{ page: pv.page }, ...old]);
  told();
}
function reframe(list) { for (const { page } of list) { const pv = viewOf(page); if (pv) frame(pv); } }
export function clearPick() {
  if (!pick) return;
  const old = [pick, ...(pick.far ?? [])];
  pick = null;
  reframe(old);
  told();
}
/** Chooses text boxes of one page and keeps those of the others. */
function chooseHere(pv, items) {
  const all = [pick, ...(pick?.far ?? [])].filter((p) => p && p.page !== pv.page);
  const now = [{ page: pv.page, items }, ...all].filter((p) => p.items.length);
  pick = now.length ? { page: now[0].page, items: now[0].items, far: now.slice(1).map(({ page, items: its }) => ({ page, items: its })) } : null;
  reframe([{ page: pv.page }, ...all]);
  told();
}
/** What is chosen on a page. */
const picked = (page) => (pick?.page === page ? pick.items : pick?.far?.find((f) => f.page === page)?.items) ?? [];
/** Chooses things again by their places once the page has been drawn. */
export const chooseLater = (page, list) => { wanted = { page, list, ver: page.ver }; };

/** Everything on a page that can be chosen, the topmost last. */
export async function things(i) {
  const [blocks, objects] = await Promise.all([S.doc.get('blocks', i), S.doc.get('objects', i)]);
  return [
    ...objects.map((o) => ({ ...o })),
    ...blocks.map((b) => ({ kind: 'text', id: b.id, rect: b.rect, locked: !b.editable, block: b })),
  ];
}
const around = (r, x, y, d) => x >= r.x - d && y >= r.y - d && x <= r.x + r.w + d && y <= r.y + r.h + d;
/** The thing at a point: the smallest one, so that a frame does not hide what is in it. */
export function hit(pv, { x, y }) {
  const d = 3 / pv.view.scale;
  // Text under a white-out cannot be seen, so the white-out is meant.
  const cover = (pv.things ?? []).findLast((i) => i.over && i.shape?.cover && i.alpha === 1 && reach(pv, i) && around(i.rect, x, y, 0));
  if (cover) return cover;
  const size = (i) => (i.rect.w + 4) * (i.rect.h + 4) * (i.kind === 'text' ? 0.5 : 1);
  return (pv.things ?? []).filter((i) => reach(pv, i) && around(i.rect, x, y, d)).sort((a, b) => size(a) - size(b))[0];
}

const large = (pv, i) => i.rect.w * i.rect.h > 0.8 * pv.page.w * pv.page.h;
/** Whether a click can choose something. The paper itself is often a white rectangle, which is only reached when shapes are asked for. */
const reach = (pv, i) => (!i.away && (reaches() === 'all' ? !drawn(i) || !large(pv, i) : reaches() === i.kind));

// ---- Frames

const place = (el, r) => Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
addDecorator(async (pv, ok) => {
  if (S.tool !== 'edit') return;
  const all = await things(pv.i);
  if (!ok()) return;
  pv.things = all;
  if (wanted?.page === pv.page) {
    // A filled shape and its outline are often two things at almost the same place: the closest one is meant.
    const off = (a, b) => Math.max(...['x', 'y', 'w', 'h'].map((k) => Math.abs(a[k] - b[k])));
    const items = [];
    for (const w of wanted.list) {
      const close = all.filter((i) => i.kind === w.kind && off(i.rect, w.rect) < 3 && !items.includes(i));
      const far = (i) => off(i.rect, w.rect) + (i.id === w.id ? 0 : 0.01);
      if (close.length) items.push(close.reduce((a, b) => (far(b) <= far(a) ? b : a)));
    }
    // The page may still be as it was before the change that brings them.
    if (items.length || pv.page.ver !== wanted.ver) wanted = null;
    pick = items.length ? { page: pv.page, items } : null;
    told();
  } else if (picked(pv.page).length) {
    // After undo, numbers may belong to something else.
    const items = picked(pv.page).map((p) => all.find((i) => key(i) === key(p) && Math.abs(i.rect.x - p.rect.x) + Math.abs(i.rect.y - p.rect.y) + Math.abs(i.rect.w - p.rect.w) < 3)).filter(Boolean);
    if (pick.far?.length) return chooseHere(pv, items);
    pick = items.length ? { page: pv.page, items } : null;
    told();
  }
  frame(pv);
});

/** Draws the frames of a page: faint ones that can be reached with the keyboard, and the one around what is chosen. */
function frame(pv) {
  if (S.tool !== 'edit' || !pv.things) return;
  const had = pv.over.contains(document.activeElement);
  const mine = picked(pv.page);
  const spots = pv.things.filter((i) => !drawn(i) && reach(pv, i)).map((i) => {
    const start = i.block?.lines[0].text.slice(0, 60);
    const label = i.kind === 'image' ? 'Picture. Enter chooses it.' : i.locked ? 'Text that cannot be edited' : `Paragraph: ${start}. Enter edits it.`;
    const el = h('div', { class: `spot ${i.kind}${i.locked ? ' locked' : ''}`, tabIndex: 0, role: 'button', 'aria-label': label, title: i.locked ? 'This text cannot be edited: its font has no usable letters, or it is drawn as part of a graphic.' : null });
    el.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' || e.target !== el) return;
      e.preventDefault();
      e.stopPropagation();
      if (filter.mode === 'join') toggle(pv, i);
      else if (i.kind === 'text' && !i.locked && filter.mode !== 'objects') hooks.openText(pv, i.block, null);
      else choose(pv, [i]);
    });
    place(el, i.rect);
    return el;
  });
  const hover = h('div', { class: 'spot path hover', hidden: true });
  pv.hover = hover;
  const near = pick?.page === pv.page;
  const parts = mine.length > 1 || !near ? mine.map((i) => { const el = h('div', { class: 'part' }); place(el, i.rect); return el; }) : [];
  const box = near && mine.length ? [handles(pv, mine)] : [];
  pv.over.replaceChildren(...spots, hover, ...parts, ...box);
  if (box.length && (had || !document.activeElement?.closest('input, select, textarea, [contenteditable], #ribbon, #props'))) box[0].focus({ preventScroll: true });
}

function handles(pv, items) {
  const texts = items.some((i) => i.kind === 'text');
  const r = union(items.map((i) => i.rect));
  const long = (n) => n * pv.view.scale > 34;
  const el = h('div', { class: `pick${long(Math.min(r.w, r.h)) ? '' : ' small'}`, tabIndex: 0, role: 'group', 'aria-label': `${items.length === 1 ? 'Chosen object' : `${items.length} chosen objects`}. Arrow keys move, Delete removes.` });
  // What reaches far beyond the page does not make the window scroll there.
  const { w, h: hh } = pv.page;
  const [x, y] = [clamp(r.x, -40, w + 20), clamp(r.y, -40, hh + 20)];
  place(el, { x, y, w: clamp(r.x + r.w, x + 1, w + 40) - x, h: clamp(r.y + r.h, y + 1, hh + 40) - y });
  const line = items.length === 1 && ['line', 'polyline', 'polygon'].includes(items[0].shape?.kind) && items[0].shape.points.length <= 40 && items[0].shape;
  if (!texts) {
    // Between the corners of something small there is no room for more.
    if (!line || line.kind !== 'line') for (const c of ['nw', long(r.w) && 'n', 'ne', long(r.h) && 'e', 'se', long(r.w) && 's', 'sw', long(r.h) && 'w'].filter(Boolean)) el.append(h('b', { class: `corner ${c}`, dataset: { grab: c } }));
    el.append(h('b', { class: 'corner turn', title: 'Drag to turn', dataset: { grab: 'turn' } }));
  }
  if (line) line.points.forEach(([px, py], i) => el.append(h('b', { class: 'corner point', title: 'Drag to move this point', dataset: { grab: `point ${i}` }, style: { left: `calc(${px - x}px - 5 * var(--px))`, top: `calc(${py - y}px - 5 * var(--px))` } })));
  el.addEventListener('keydown', (e) => keys(pv, e));
  return el;
}

// ---- Changes. A matrix [a, b, c, d, e, f] moves (x, y) to (ax + cy + e, bx + dy + f), as in CSS.

const at = (m, x, y) => ({ x: m[0] * x + m[2] * y + m[4], y: m[1] * x + m[3] * y + m[5] });
export const slide = (dx, dy) => [1, 0, 0, 1, dx, dy];
const about = ([a, b, c, d], { x, y }) => [a, b, c, d, x - a * x - c * y, y - b * x - d * y];
const middle = (r) => ({ x: r.x + r.w / 2, y: r.y + r.h / 2 });
const moved = (m, r) => {
  const c = [at(m, r.x, r.y), at(m, r.x + r.w, r.y), at(m, r.x, r.y + r.h), at(m, r.x + r.w, r.y + r.h)];
  return union(c.map((p) => ({ ...p, w: 0, h: 0 })));
};
/** Moves each chosen thing by its own matrix, as one step. */
export async function apply(matrix, more = {}) {
  const pv = viewOf(pick.page);
  const { items } = pick;
  const list = items.map((i) => ({ i, m: matrix(i) })).filter(({ m }) => m.some((v, k) => Math.abs(v - [1, 0, 0, 1, 0, 0][k]) > 1e-4));
  if (!list.length) return;
  chooseLater(pick.page, items.map((i) => ({ kind: i.kind, id: i.id, rect: moved(list.find((l) => l.i === i)?.m ?? slide(0, 0), i.rect) })));
  const send = (texts) => list.filter(({ i }) => (i.kind === 'text') === texts).map(({ i, m }) => ({ id: i.id, m }));
  try {
    await S.doc.run('arrange', { page: pv.i, objects: send(false), moved_texts: send(true), ...more }, { pages: [pv.i] });
  } catch (e) { wanted = null; throw e; }
  // The box around something that was turned is not known beforehand.
  if (list.some(({ m }) => Math.abs(m[1]) + Math.abs(m[2]) > 1e-4)) {
    const now = await S.doc.get('objects', pv.i);
    chooseLater(pv.page, items.map((i) => ({ kind: i.kind, id: i.id, rect: now.find((o) => o.id === i.id)?.rect ?? i.rect })));
  }
  await pv.painted();
}
/** The same matrix for all, around the middle of what is chosen. */
export const turnAll = (abcd) => { const m = about(abcd, middle(union(pick.items.map((i) => i.rect)))); return apply(() => m); };
export const rotation = (deg) => { const a = (deg * Math.PI) / 180; return [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a)]; };

/** Lines things up with each other, or a single one with the page. */
export function align(how, toPage = pick.items.length === 1) {
  const page = { x: 0, y: 0, w: pick.page.w, h: pick.page.h };
  const box = toPage ? page : union(pick.items.map((i) => i.rect));
  const all = union(pick.items.map((i) => i.rect));
  return apply((i) => {
    // On the page, a group keeps its order.
    const r = toPage ? all : i.rect;
    return slide(...{
      left: [box.x - r.x, 0], center: [box.x + box.w / 2 - r.x - r.w / 2, 0], right: [box.x + box.w - r.x - r.w, 0],
      top: [0, box.y - r.y], middle: [0, box.y + box.h / 2 - r.y - r.h / 2], bottom: [0, box.y + box.h - r.y - r.h],
    }[how]);
  });
}
/** Leaves the same room between things. */
export function distribute(across) {
  const [p, s] = across ? ['x', 'w'] : ['y', 'h'];
  const list = [...pick.items].sort((a, b) => a.rect[p] - b.rect[p]);
  const box = union(list.map((i) => i.rect));
  const gap = (box[s] - list.reduce((n, i) => n + i.rect[s], 0)) / (list.length - 1);
  let next = box[p];
  const to = new Map(list.map((i) => { const d = next - i.rect[p]; next += i.rect[s] + gap; return [i, d]; }));
  return apply((i) => (across ? slide(to.get(i), 0) : slide(0, to.get(i))));
}
/** Gives what is chosen this place and size. */
export function setRect(to) {
  const r = union(pick.items.map((i) => i.rect));
  const n = { ...r, ...to };
  const [sx, sy] = [r.w > 0.1 ? n.w / r.w : 1, r.h > 0.1 ? n.h / r.h : 1];
  const m = [sx, 0, 0, sy, n.x - r.x * sx, n.y - r.y * sy];
  return apply(() => m);
}

export async function removePick() {
  const pv = viewOf(pick.page);
  const { items } = pick;
  if (items.some((i) => i.locked)) return toast('This text cannot be edited.');
  pick = null;
  await S.doc.run('delete_things', { page: pv.i, ids: items.filter((i) => i.kind !== 'text').map((i) => i.id), texts: items.filter((i) => i.kind === 'text').map((i) => i.id) }, { pages: [pv.i] });
  told();
}
const objects = () => chosen().filter((i) => i.kind !== 'text');
/** Copying and pasting go one after the other, as nobody waits for the end of one before asking for the next. */
let line = Promise.resolve();
const inTurn = (fn) => { const job = line.then(fn); line = job.catch(() => {}); return job; };
/** What was copied last: its place, its page, and how often it was pasted there. */
let copy = null;
const those = (list) => ({ ids: list.filter((i) => i.kind !== 'text').map((i) => i.id), texts: list.filter((i) => i.kind === 'text').map((i) => i.id) });
/** Other programs get the words. A picture has none, but a blank says that whatever was copied before is not the newest any more. */
const wordsOf = (list) => list.filter((i) => i.kind === 'text').flatMap((i) => i.block.lines.map((l) => l.text)).join('\n') || ' ';
const plain = (s) => s.replace(/\s+/g, ' ').trim();
/** Copies what is chosen, text boxes too. They are kept in here with their fonts and their look, to be pasted into any document. */
async function keep(cut) {
  const list = chosen();
  if (!list.length) return;
  if (list.some((i) => i.locked)) return toast('This text cannot be copied as a box.');
  const { doc } = S;
  const pv = viewOf(pick.page);
  const mine = copy = { rect: union(list.map((i) => i.rect)), from: pick.page, times: 0, failed: false };
  copyPick.has = list.map((i) => i.kind);
  copyPick.words = plain(wordsOf(list));
  await inTurn(async () => {
    try {
      await doc.last;
      await call('copy_objects', { doc: doc.id, page: pv.i, ...those(list) });
    } catch (e) {
      mine.failed = true;
      if (copy === mine) copyPick.has = null;
      throw e;
    } finally { emit('copied'); }
    if (cut) await removePick();
  });
}
/** Tells the clipboard of a copy made with a button or a menu, as the keys do. False if it does not listen. */
export function tellClipboard(words) {
  let told = false;
  const put = (e) => { e.preventDefault(); e.stopImmediatePropagation(); e.clipboardData.setData('text/plain', words); told = true; };
  // Without marked words, WebKit only copies for those who say beforehand that they have something.
  const ready = (e) => e.preventDefault();
  document.addEventListener('copy', put, true);
  document.addEventListener('beforecopy', ready, true);
  try { document.execCommand('copy'); } finally {
    document.removeEventListener('copy', put, true);
    document.removeEventListener('beforecopy', ready, true);
  }
  return told;
}
export function copyPick(cut) {
  if (!chosen().length) return;
  tellClipboard(wordsOf(chosen()));
  return keep(cut);
}
copyPick.has = null;
/** Runs a change that puts new things on a page, and chooses them. */
async function added(pv, cmd, args) {
  const before = (await S.doc.get('objects', pv.i)).length;
  const old = new Set((await S.doc.get('blocks', pv.i)).map((b) => b.own));
  await S.doc.run(cmd, { page: pv.i, ...args }, { pages: [pv.i] });
  const now = await S.doc.get('objects', pv.i);
  chooseLater(pv.page, [...now.slice(before).map((o) => ({ kind: o.kind, rect: o.rect })), ...(await S.doc.get('blocks', pv.i)).filter((b) => b.own != null && !old.has(b.own)).map((b) => ({ kind: 'text', id: b.id, rect: b.rect }))]);
  await pv.painted();
}
/** `same`: exactly where the original is, also on another page. */
export async function pastePick(same = false) {
  if (!copyPick.has) return;
  const mine = copy;
  return inTurn(() => !mine.failed && pasteNow(mine, same));
}
async function pasteNow(mine, same) {
  const { pv, x, y } = S.view.middle();
  // Next to the original on the same page, otherwise in the middle of what is on screen.
  const r = mine.rect;
  if (!same) mine.times++;
  const near = pv.page === mine.from;
  const [dx, dy] = same ? [0, 0] : near ? [12 * mine.times, 12 * mine.times] : [clamp(x - r.w / 2, 0, Math.max(0, pv.page.w - r.w)) - r.x, clamp(y - r.h / 2, 0, Math.max(0, pv.page.h - r.h)) - r.y];
  await added(pv, 'paste', { dx, dy });
}
export async function duplicate() {
  const list = chosen();
  if (!list.length) return;
  if (list.some((i) => i.locked)) return toast('This text cannot be copied as a box.');
  await S.doc.last;
  await added(viewOf(pick.page), 'duplicate', { ...those(list), dx: 12, dy: 12 });
}
/** To the front or back of everything, or only past the next thing that overlaps. */
export async function reorder(front, step = false) {
  const list = objects();
  const pv = viewOf(pick.page);
  if (!list.length) return toast('Text always stays where it is. Choose a picture or a drawing.');
  const { items, page } = pick;
  const { ids } = await S.doc.run(step ? 'step_order' : 'order', { page: pv.i, ids: list.map((i) => i.id), front }, { pages: [pv.i] });
  chooseLater(page, items.map((i) => ({ kind: i.kind, rect: i.rect, id: i.kind === 'text' ? i.id : ids?.[list.indexOf(i)] })));
}

// ---- Keys

let nudge = null;
function keys(pv, e) {
  if (e.target !== document.body && !e.target.classList.contains('pick')) return;
  const arrow = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const run = (fn) => Promise.resolve(fn()).catch(report);
  if (arrow && !mod(e)) {
    const step = e.shiftKey ? 10 : 1;
    // Several presses in a row are one step.
    nudge ??= { d: [0, 0], show: ghost(pv, pick.items) };
    // As it looks on the screen, even if the view is turned.
    const by = step * pv.view.scale;
    const [dx, dy] = pv.way({ clientX: 0, clientY: 0 }, { clientX: arrow[0] * by, clientY: arrow[1] * by }).map(Math.round);
    nudge.d = [nudge.d[0] + dx, nudge.d[1] + dy];
    nudge.show(slide(...nudge.d));
    clearTimeout(nudge.timer);
    nudge.timer = setTimeout(async () => {
      const n = nudge;
      nudge = null;
      await run(() => apply(() => slide(...n.d)));
      n.show.end();
    }, 500);
  } else if (e.key === 'Delete' || e.key === 'Backspace') run(removePick);
  else if (e.key === 'Escape') clearPick();
  else if (e.key === 'Enter' && pick.items.length === 1 && pick.items[0].kind === 'text' && !pick.items[0].locked) hooks.openText(pv, pick.items[0].block, null);
  else if (mod(e) && e.key.toLowerCase() === 'd') run(duplicate);
  else if (mod(e) && e.key.toLowerCase() === 'a') choose(pv, pv.things.filter((i) => reach(pv, i)));
  else return;
  e.preventDefault();
  e.stopPropagation();
}
// After a button of the panel or a menu was used, nothing has the focus. The keys still belong to what is chosen.
document.addEventListener('keydown', (e) => {
  if (e.target !== document.body || !pick || editor || S.tool !== 'edit' || hooks.busy?.() || document.querySelector('dialog[open], :popover-open')) return;
  const pv = viewOf(pick.page);
  if (pv) keys(pv, e);
}, true);
const free = (e) => S.doc && S.tool === 'edit' && !editor && !e.target.closest?.('input, textarea, [contenteditable]');
// The browser would take this for an ordinary paste.
document.addEventListener('keydown', (e) => {
  if (!mod(e) || !e.shiftKey || e.key.toLowerCase() !== 'v' || !free(e) || !copyPick.has || document.querySelector('dialog[open]')) return;
  e.preventDefault();
  pastePick(true).catch(report);
});
for (const type of ['copy', 'cut']) document.addEventListener(type, (e) => {
  if (!free(e) || !pick) return;
  e.preventDefault();
  e.clipboardData.setData('text/plain', wordsOf(chosen()));
  keep(type === 'cut').catch(report);
});
document.addEventListener('paste', (e) => {
  if (!free(e)) return;
  const files = [...(e.clipboardData?.files ?? [])];
  const file = files.find((f) => /^image\/(png|jpeg)$/.test(f.type));
  const words = plain(e.clipboardData?.getData('text/plain') ?? '');
  // Other words than those of the copy in here are newer. They are for whoever asks what to do with them.
  if (!file && (!copyPick.has || files.length || (words && words !== copyPick.words))) return;
  e.preventDefault();
  if (file) hooks.pasteFile(file).catch(report); else pastePick().catch(report);
});

// ---- The mouse

/** Shows a copy of things while they are dragged. Returns a function that takes the matrix. */
function ghost(pv, items) {
  // Only what is on the page has to be shown.
  const all = union(items.map((i) => i.rect));
  const [x, y] = [clamp(all.x, 0, pv.page.w - 1), clamp(all.y, 0, pv.page.h - 1)];
  const r = { x, y, w: clamp(all.x + all.w, x + 1, pv.page.w) - x, h: clamp(all.y + all.h, y + 1, pv.page.h) - y };
  const el = pv.snapshot({ x: r.x, y: r.y, w: Math.max(r.w, 1), h: Math.max(r.h, 1) });
  place(el, { ...r, w: Math.max(r.w, 1), h: Math.max(r.h, 1) });
  el.style.transformOrigin = `${-r.x}px ${-r.y}px`;
  const show = (m) => {
    if (!el.isConnected) pv.live.append(el);
    el.style.transform = `matrix(${m.join(',')})`;
    const f = pv.over.querySelector('.pick');
    if (f) { f.style.transformOrigin = `${-r.x}px ${-r.y}px`; f.style.transform = `matrix(${m.join(',')})`; }
  };
  show.end = () => { el.remove(); const f = pv.over.querySelector('.pick'); if (f) f.style.transform = ''; };
  return show;
}
/** Follows the mouse until the button is let go. `move` returns nothing; `done` runs only after a real drag. */
export function follow(e, move, done, click) {
  let far = false;
  const drag = (m) => {
    if (!far && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 4) return;
    far = true;
    move(m);
  };
  const stop = (u) => {
    removeEventListener('pointermove', drag);
    removeEventListener('pointerup', stop);
    removeEventListener('pointercancel', stop);
    if (far) done(u); else if (u.type === 'pointerup') click?.(u);
  };
  addEventListener('pointermove', drag);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}

function dragPick(pv, e, click) {
  const { items } = pick;
  const show = ghost(pv, items);
  let m = null;
  follow(e, (p) => {
    let [dx, dy] = pv.way(e, p);
    if (p.shiftKey) if (Math.abs(dx) > Math.abs(dy)) dy = 0; else dx = 0;
    const r = union(items.map((i) => i.rect));
    // Something always stays on the page, so that it can be dragged back.
    dx = clamp(dx, 6 - r.x - r.w, pv.page.w - 6 - r.x);
    dy = clamp(dy, 6 - r.y - r.h, pv.page.h - 6 - r.y);
    const [sx, sy] = snapArea(pv, { ...r, x: r.x + dx, y: r.y + dy }, p);
    // Shift keeps to one direction.
    if (!p.shiftKey || dx) dx += sx;
    if (!p.shiftKey || dy) dy += sy;
    m = slide(dx, dy);
    show(m);
  }, async () => { try { await apply(() => m); } catch (err) { report(err); } finally { show.end(); } }, click);
}
function grab(pv, e, how) {
  const { items } = pick;
  const r = union(items.map((i) => i.rect));
  if (how.startsWith('point')) return grabPoint(pv, e, +how.slice(6));
  const show = ghost(pv, items);
  let m = null;
  follow(e, (p) => {
    const q = pv.toPoint(p.clientX, p.clientY);
    if (how === 'turn') {
      const c = middle(r);
      let deg = (Math.atan2(q.y - c.y, q.x - c.x) * 180) / Math.PI + 90;
      const step = p.shiftKey ? 15 : 90;
      if (p.shiftKey || Math.abs(Math.round(deg / step) * step - deg) < 2.5) deg = Math.round(deg / step) * step;
      m = about(rotation(deg), c);
    } else {
      Object.assign(q, snapPoint(pv, q, p));
      const [left, up] = [how.includes('w'), how.includes('n')];
      const [across, down] = [/[ew]/.test(how), /[ns]/.test(how)];
      let sx = across && r.w > 0.1 ? Math.max(4, left ? r.x + r.w - q.x : q.x - r.x) / r.w : 1;
      let sy = down && r.h > 0.1 ? Math.max(4, up ? r.y + r.h - q.y : q.y - r.y) / r.h : 1;
      // Corners keep the proportions unless Shift is held.
      if (across && down && !p.shiftKey) sx = sy = Math.max(sx, sy);
      const [fx, fy] = [left ? r.x + r.w : r.x, up ? r.y + r.h : r.y];
      m = [sx, 0, 0, sy, fx - fx * sx, fy - fy * sy];
    }
    show(m);
  }, async () => { try { await apply(() => m); } catch (err) { report(err); } finally { show.end(); } });
}
function grabPoint(pv, e, n) {
  const [item] = pick.items;
  const points = item.shape.points.map((p) => [...p]);
  const line = svg(item.shape.kind === 'polygon' ? 'polygon' : 'polyline', { class: 'draft', points: points.join(' ') });
  const sheet = svg('svg', { class: 'sheet', viewBox: `0 0 ${pv.page.w} ${pv.page.h}` }, line);
  follow(e, (p) => {
    if (!sheet.isConnected) pv.live.append(sheet);
    const q = snapPoint(pv, pv.toPoint(p.clientX, p.clientY), p);
    const o = points[n ? n - 1 : 1];
    if (p.shiftKey) if (Math.abs(q.x - o[0]) > Math.abs(q.y - o[1])) q.y = o[1]; else q.x = o[0];
    points[n] = [q.x, q.y];
    line.setAttribute('points', points.join(' '));
  }, async () => { try { await setShape({ points }); } catch (err) { report(err); } finally { sheet.remove(); } });
}
/** Changes the chosen shape. */
export async function setShape(change, alpha) {
  const [item] = pick.items;
  const pv = viewOf(pick.page);
  await S.doc.run('set_shape', { page: pv.i, id: item.id, shape: { ...item.shape, ...change }, alpha: alpha ?? item.alpha }, { pages: [pv.i] });
  const now = (await S.doc.get('objects', pv.i)).find((o) => o.id === item.id);
  if (now) chooseLater(pv.page, [{ kind: now.kind, id: now.id, rect: now.rect }]);
  await pv.painted();
}

/** Drags a frame open and chooses everything in it. */
function rubber(pv, e, keep, click) {
  const a = pv.toPoint(e.clientX, e.clientY);
  const el = h('div', { class: 'frame' });
  let r = null;
  follow(e, (p) => {
    const b = pv.toPoint(p.clientX, p.clientY);
    r = { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
    place(el, r);
    pv.live.append(el);
  }, () => {
    el.remove();
    const inside = pv.things.filter((i) => reach(pv, i) && i.rect.x >= r.x && i.rect.y >= r.y && i.rect.x + i.rect.w <= r.x + r.w && i.rect.y + i.rect.h <= r.y + r.h);
    (filter.mode === 'join' ? chooseHere : choose)(pv, [...keep, ...inside.filter((i) => !keep.some((k) => key(k) === key(i)))]);
  }, click ?? (() => { if (!keep.length) clearPick(); }));
}

document.addEventListener('pointerdown', (e) => {
  if (S.tool !== 'edit' || e.button || hooks.busy?.()) return;
  const el = e.target.closest?.('.page');
  const pv = el && [...S.view.mounted.values()].find((p) => p.el === el);
  if (!pv?.things || e.target.closest('.live > *')) return;
  if (editor) return after(pv, e);
  e.preventDefault();
  e.stopPropagation();
  const { grab: how } = e.target.dataset;
  if (how) return grab(pv, e, how);
  const point = pv.toPoint(e.clientX, e.clientY);
  const item = hit(pv, point);
  const mine = pick?.page === pv.page ? pick.items : [];
  if (filter.mode === 'join') return item ? follow(e, () => {}, () => {}, () => toggle(pv, item)) : rubber(pv, e, picked(pv.page), () => clearPick());
  const has = item && mine.some((i) => key(i) === key(item));
  if (e.shiftKey && item) {
    // A drag with Shift moves straight, a click with Shift takes away what was chosen.
    if (!has) choose(pv, [...mine, item]);
    return pick.items.some((i) => i.locked) ? follow(e, () => {}, () => {}, () => { if (has) toggle(pv, item); }) : dragPick(pv, e, () => { if (has) choose(pv, pick.items.filter((i) => key(i) !== key(item))); });
  }
  // Inside what is chosen, a drag moves all of it.
  if (mine.length > 1 && has) return dragPick(pv, e, () => choose(pv, [item]));
  if (!item) return rubber(pv, e, e.shiftKey ? mine : []);
  if (item.kind === 'text' && !item.locked) {
    const d = EDGE / pv.view.scale;
    const { x, y } = point;
    const r = item.rect;
    const border = x < r.x + d * 0.3 || y < r.y + d * 0.3 || x > r.x + r.w - d * 0.3 || y > r.y + r.h - d * 0.3;
    const open = (u) => hooks.openText(pv, item.block, u);
    // What is chosen already keeps its frame: a new one would swallow the double click.
    if (filter.mode === 'objects') { if (!has) choose(pv, [item]); return dragPick(pv, e); }
    if (!border && !has) return follow(e, () => {}, () => open(e), open);
    choose(pv, [item]);
    return dragPick(pv, e, border ? null : open);
  }
  // A picture of the whole page is only dragged once it is chosen, so that a frame can be drawn on it.
  if (large(pv, item) && !has) return rubber(pv, e, [], () => choose(pv, [item]));
  choose(pv, [item]);
  if (!item.locked) dragPick(pv, e);
  else toast('This text cannot be edited: its font has no usable letters, or it is drawn as part of a graphic.');
}, true);
/** Adds a text box to what is chosen, or leaves it out. */
function toggle(pv, item) {
  if (item.locked) return toast('This text cannot be edited.');
  const mine = picked(pv.page);
  const has = mine.some((i) => key(i) === key(item));
  (filter.mode === 'join' ? chooseHere : choose)(pv, has ? mine.filter((i) => key(i) !== key(item)) : [...mine, item]);
}
/** A click next to an open text applies that, and then opens what was clicked. */
async function after(pv, e) {
  e.preventDefault();
  if (!(await editor.finish())) return;
  pv.things = await things(pv.i);
  const i = hit(pv, pv.toPoint(e.clientX, e.clientY));
  if (i?.kind === 'text' && !i.locked) hooks.openText(pv, i.block, e);
}
document.addEventListener('pointermove', (e) => {
  if (S.tool !== 'edit' || editor || e.buttons) return;
  const el = e.target.closest?.('.page');
  const pv = el && [...S.view.mounted.values()].find((p) => p.el === el);
  if (!pv?.things || !pv.hover) return;
  const i = hooks.busy?.() ? null : hit(pv, pv.toPoint(e.clientX, e.clientY));
  if (pv.hovered === i) return;
  pv.hovered = i;
  pv.hover.hidden = !i;
  pv.hover.className = `spot hover ${i?.kind ?? ''}${i?.locked ? ' locked' : ''}`;
  if (i) place(pv.hover, i.rect);
});
document.addEventListener('dblclick', (e) => {
  const [i] = chosen();
  if (S.tool === 'edit' && filter.mode !== 'join' && !editor && chosen().length === 1 && i.kind === 'text' && !i.locked && e.target.closest?.('.page')) hooks.openText(viewOf(pick.page), i.block, e);
});
on('tool', () => { if (S.tool !== 'edit') { pick = null; emit('pick'); for (const pv of S.view?.mounted.values() ?? []) pv.things = null; } });
on('active', () => { pick = null; wanted = null; });
