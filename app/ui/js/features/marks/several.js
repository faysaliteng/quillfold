// Several comments at once: lining up, groups, copies. And looking at all of them, or at none.
import { tellClipboard } from '../../arrange.js';
import { byLine, cardParts, groupOf, keep, nameOf, pick, picked, threadOf } from '../../comment.js';
import { feature } from '../../features.js';
import { call } from '../../host.js';
import { S, addDecorator, css, redecorate, setTool, settle } from '../../tools.js';
import { button, clamp, emit, h, mod, on, plural, report, safely, toast } from '../../ui.js';

// ---- Lining up

const LINES = {
  left: ['alignl', 'Left sides in line'], center: ['alignc', 'Middles in line, one above the other'], right: ['alignr', 'Right sides in line'],
  top: ['alignt', 'Tops in line'], middle: ['alignm', 'Middles in line, side by side'], bottom: ['alignb', 'Bottoms in line'],
};
/** New places for frames, by what should be in line. The first that was chosen stays where it is. */
function aligned(how, [first, ...rest]) {
  const move = {
    left: (r) => ({ x: first.x }), right: (r) => ({ x: first.x + first.w - r.w }), center: (r) => ({ x: first.x + (first.w - r.w) / 2 }),
    top: (r) => ({ y: first.y }), bottom: (r) => ({ y: first.y + first.h - r.h }), middle: (r) => ({ y: first.y + (first.h - r.h) / 2 }),
    width: (r) => ({ w: first.w }), height: (r) => ({ h: first.h }), both: (r) => ({ w: first.w, h: first.h }),
  }[how];
  return [first, ...rest.map((r) => ({ ...r, ...move(r) }))];
}
/** The same room between frames. The outer two stay. */
function spread(rects, across) {
  const [p, s] = across ? ['x', 'w'] : ['y', 'h'];
  const list = rects.map((r, i) => ({ r, i })).sort((a, b) => a.r[p] - b.r[p] || a.r[s] - b.r[s]);
  const [start, end] = [list[0].r[p], Math.max(...list.map(({ r }) => r[p] + r[s]))];
  const gap = (end - start - list.reduce((n, { r }) => n + r[s], 0)) / (list.length - 1);
  const out = [];
  let next = start;
  for (const { r, i } of list) { out[i] = { ...r, [p]: next }; next += r[s] + gap; }
  return out;
}
/** Kinds that cannot take another size. */
const FIXED = ['note', 'file', 'caret'];

cardParts.push((pv, list, { ids, group }) => {
  if (list.length < 2) return null;
  const free = list.filter((a) => a.movable);
  const run = (cmd, args) => keep(pv, ids, () => S.doc.run(cmd, { page: pv.i, ...args }, { pages: [pv.i] })).catch(report);
  const move = (label, rects, of = free) => run('move_annots', { all: of.map((a, i) => ({ id: a.id, to: rects[i] })), label });
  const same = (how) => { const of = free.filter((a) => !FIXED.includes(a.kind)); return move('Same size', aligned(how, of.map((a) => a.rect)), of); };
  const sizes = free.filter((a) => !FIXED.includes(a.kind)).length > 1;
  const act = (icon, label, onclick, disabled = free.length < 2) => button({ icon, label, onclick, disabled });
  return h('div', { class: 'several' },
    h('div', { class: 'row' }, Object.entries(LINES).map(([how, [icon, label]]) => act(icon, label, () => move('Align comments', aligned(how, free.map((a) => a.rect)))))),
    h('div', { class: 'row' },
      act('spreadx', 'Same room between them, side by side', () => move('Spread comments', spread(free.map((a) => a.rect), true)), free.length < 3),
      act('spready', 'Same room between them, one above the other', () => move('Spread comments', spread(free.map((a) => a.rect), false)), free.length < 3),
      act('samewidth', 'As wide as the first one', () => same('width'), !sizes), act('sameheight', 'As high as the first one', () => same('height'), !sizes), act('samesize', 'As large as the first one', () => same('both'), !sizes),
      h('span', { class: 'space' }),
      group ? button({ icon: 'ungroup', text: 'Ungroup', onclick: () => run('ungroup_annots', { id: ids[0] }) })
        : button({ icon: 'group', text: 'Group', disabled: list.some((a) => a.variant === 'replace' || a.kind === 'caret'), onclick: () => run('group_annots', { ids }) })));
});
// All comments of the page, while one is chosen.
document.addEventListener('keydown', safely(async (e) => {
  const now = picked();
  if (!now || !mod(e) || e.shiftKey || e.key.toLowerCase() !== 'a' || !document.activeElement?.closest('.picked')) return;
  e.preventDefault();
  e.stopPropagation();
  const all = (await S.doc.get('annots', now.pv.i)).filter((a) => a.reply_to == null || a.variant === 'part');
  pick(now.pv, all.filter((a) => groupOf(a, all).includes(a)), false);
}), true);

// ---- Copying. The copies are kept in the app, not on the clipboard of the computer.

/** Where the last copies came from, and how often they were pasted there. */
let copied = null;
/** Copying that is still going on. */
let busy = null;
/** Whether the clipboard of the computer knows of the last copy. Then words or pictures on it are newer. */
let told = false;
/** Comments have no words for other programs. A blank says that whatever was copied before is not the newest any more. */
const BLANK = ' ';
const copy = (cut, known = !!picked() && tellClipboard(BLANK)) => {
  if (picked()) told = known;
  return (busy = (async () => { try { await copyNow(cut); } finally { busy = null; } })());
};
const copyNow = async (cut = false) => {
  const now = picked();
  if (!now) return toast('Click the comment that should be copied first. With Shift held, clicks choose several.');
  const { pv, list } = now;
  const ids = list.map((a) => a.id);
  await keep(pv, ids, async () => {
    const { count } = await call('copy_annots', { doc: S.doc.id, page: pv.i, ids });
    copied = { page: pv.page, times: 0, count };
  });
  if (cut) await S.doc.run('delete_annots', { page: pv.i, ids }, { pages: [pv.i] });
  toast(`${plural(copied.count, 'comment')} ${cut ? 'cut' : 'copied'}.`);
};
async function paste(same) {
  await busy?.catch(() => {});
  if (!S.doc || !(await settle())) return;
  const { count, area } = await call('copied_annots', { doc: S.doc.id });
  if (!count) return toast('Nothing was copied yet. Choose a comment and copy it first.');
  const { pv, x, y } = S.view.middle();
  const near = copied?.page === pv.page;
  if (near && !same) copied.times++;
  // Next to the original on the same page, otherwise in the middle of what is on the screen.
  const by = (at, size, most) => clamp(at - size / 2, 0, Math.max(0, most - size));
  const [dx, dy] = same ? [0, 0] : near ? [12 * copied.times, 12 * copied.times] : [by(x, area.w, pv.page.w) - area.x, by(y, area.h, pv.page.h) - area.y];
  if (!['select', 'comment'].includes(S.tool) && !(await setTool('select'))) return;
  pv.view.showNotes(true);
  const { ids } = await S.doc.run('paste_annots', { page: pv.i, dx, dy }, { pages: [pv.i] });
  const all = await S.doc.get('annots', pv.i);
  if (pv.el.isConnected) pick(pv, ids.map((i) => all.find((a) => a.id === i)).filter((a) => a && (a.reply_to == null || a.variant === 'part')), false);
}
on('copy-comments', safely(() => copy()));

/** Whether the keys for copying mean comments now, and not words. */
const ours = (e) => S.doc && ['select', 'comment'].includes(S.tool) && getSelection().isCollapsed && !e.target.closest?.('input, textarea, [contenteditable]') && !document.querySelector('dialog[open], :popover-open');
for (const type of ['copy', 'cut']) document.addEventListener(type, (e) => {
  if (!ours(e) || !picked()) return;
  e.preventDefault();
  e.clipboardData.setData('text/plain', BLANK);
  copy(type === 'cut', true).catch(report);
});
document.addEventListener('paste', (e) => {
  if (!(copied || busy) || !ours(e)) return;
  const d = e.clipboardData;
  if (told && (d?.files.length || d?.getData('text/plain').trim() || d?.getData('text/html'))) return;
  e.preventDefault();
  paste(false).catch(report);
});
document.addEventListener('keydown', (e) => {
  if (!copied || !mod(e) || !e.shiftKey || e.altKey || e.key.toLowerCase() !== 'v' || !ours(e)) return;
  e.preventDefault();
  paste(true).catch(report);
});

// ---- Looking at all comments, or at none

let papers = false;
addDecorator(async (pv, ok) => {
  const shown = papers && !pv.view.bare && ['select', 'hand', 'comment'].includes(S.tool);
  const all = shown ? await S.doc.get('annots', pv.i) : [];
  if (!ok()) return;
  pv.over.querySelectorAll('.note-paper').forEach((el) => el.remove());
  const down = [];
  for (const a of all.filter((b) => b.reply_to == null).sort((p, q) => p.rect.y - q.rect.y)) {
    const { answers } = threadOf(a, all);
    if ((!a.contents && !answers.length) || a.kind === 'freetext') continue;
    const el = h('button', {
      type: 'button', class: 'note-paper', title: 'Open this comment', style: { '--ink': css(a.color) },
      onpointerdown: (e) => e.stopPropagation(), onmousedown: (e) => e.stopPropagation(),
      onclick: safely(async () => { if (S.tool === 'select' || (await setTool('select'))) pick(pv, groupOf(a, all)); }),
    }, h('small', {}, byLine(a) || nameOf(a)), a.contents && h('span', {}, a.contents), answers.map((r) => h('span', { class: 'said' }, h('small', {}, r.author || 'Answer'), ' ', r.contents)));
    pv.over.append(el);
    const [w, tall] = [el.offsetWidth, el.offsetHeight];
    const x = clamp(a.rect.x + a.rect.w + 6, 2, Math.max(2, pv.page.w - w - 2));
    let y = clamp(a.rect.y, 2, Math.max(2, pv.page.h - tall - 2));
    // Not on top of the one before.
    for (const r of down) if (x < r.x + r.w && r.x < x + w && y < r.y + r.h + 3 && r.y < y + tall) y = r.y + r.h + 3;
    down.push({ x, y, w, h: tall });
    Object.assign(el.style, { left: `${x}px`, top: `${y}px` });
  }
});
const openAll = () => {
  papers = !papers;
  if (papers) S.view.showNotes(true);
  redecorate();
  emit('tool');
  toast(papers ? 'All notes are open. This is only for looking, and changes nothing in the file.' : 'The notes are closed again.');
};
const showAll = safely(async () => {
  if (!(await settle())) return;
  const to = !!S.view.bare;
  S.view.showNotes(to);
  toast(to ? 'Comments are shown again.' : 'Comments are hidden here. They stay in the file, and are printed.');
});
on('notes-shown', () => emit('tool'));

const group = 'Comment and mark';
feature({ id: 'comments-copy', group, title: 'Copy comments', text: 'Copies the chosen comments. With Shift held, clicks choose several.', icon: 'copy', keeps: true, run: () => copy() });
feature({ id: 'comments-paste', group, title: 'Paste comments', text: 'Puts copied comments next to the original, or in the middle of another page.', icon: 'pasteon', run: () => paste(false) });
feature({ id: 'comments-paste-same', group, title: 'Paste in the same place', text: 'Puts copied comments where they were, on the page that is on the screen.', icon: 'pastesame', run: () => paste(true) });
feature({ id: 'comments-hide', group, title: 'Hide comments', text: 'Shows the pages without comments, until they are shown again.', icon: 'hidenotes', on: () => !!S.view?.bare, run: showAll });
feature({ id: 'notes-open', group, title: 'Open all notes', text: 'Shows the words of all comments next to them.', icon: 'opennotes', on: () => papers, run: openAll });
