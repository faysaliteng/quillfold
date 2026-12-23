// The bookmarks panel: a tree to go by, and to change.
import { call } from '../../host.js';
import { feature } from '../../features.js';
import { addPanel, showSide } from '../../side.js';
import { clearSelection, selection, selectionActions } from '../../text.js';
import { S, settle } from '../../tools.js';
import { button, dialog, h, icon, on, plural, popupMenu, prefs, progress, safely, toast } from '../../ui.js';
import { check, follow, goTo, place } from './parts.js';
import { openWeb } from './links.js';

const list = h('div', { class: 'list tree', role: 'tree', 'aria-label': 'Bookmarks', tabIndex: -1 });
const bar = h('div', { class: 'panel-bar' });
/** Only bookmarks with these words are listed while there are any. */
let words = '';
const search = h('input', { type: 'search', placeholder: 'Find a bookmark', 'aria-label': 'Find a bookmark', oninput: () => { words = search.value.trim().toLowerCase(); draw(); }, onkeydown: (e) => {
  if (e.key !== 'Enter' && e.key !== 'ArrowDown') return;
  e.preventDefault();
  const first = list.querySelector('.leaf');
  if (e.key === 'Enter') first?.click(); else first?.focus();
} });
const panel = h('div', { class: 'panel' }, bar, h('div', { class: 'panel-bar filters' }, search), list);

let all = [];
/** The document that they belong to. */
let owner = null;
/** The path of the chosen bookmark, as text such as 0.2.1 */
let chosen = null;
/** Whether a name is being typed. The list is not drawn again until that has ended. */
let typing = false;
/** Bookmarks that were opened or folded by hand, by document. */
const flipped = new WeakMap();
const keyOf = (b) => `${b.title}|${b.page}`;
const flips = () => { if (!flipped.has(S.doc)) flipped.set(S.doc, new Set()); return flipped.get(S.doc); };
const isOpen = (b) => b.open !== flips().has(keyOf(b));
const numbers = (path) => (path ? path.split('.').map(Number) : []);
const run = (cmd, args) => S.doc.run(cmd, args, { pages: [] });

async function go(path, b) {
  if (b.url) return openWeb(b.url);
  if (b.page == null) return toast('This bookmark does not lead to a page of this document.');
  const to = await call('bookmark_place', { doc: S.doc.id, path: numbers(path) });
  await goTo(to?.page ?? b.page, to?.y);
}

/** Every bookmark that shows, from top to bottom: [{b, path, depth}]. */
function shown(marks = all, up = '', depth = 0) {
  return marks.flatMap((b, i) => {
    const path = up ? `${up}.${i}` : String(i);
    if (words) return [...(b.title.toLowerCase().includes(words) ? [{ b, path, depth: 0, above: titlesAbove(path) }] : []), ...shown(b.kids, path)];
    return [{ b, path, depth }, ...(isOpen(b) ? shown(b.kids, path, depth + 1) : [])];
  });
}
const titlesAbove = (path) => numbers(path).slice(0, -1).map((_, i, up) => find(up.slice(0, i + 1).join('.')).title).join(' › ');
const find = (path) => numbers(path).reduce((b, i) => (b ? b.kids : all)[i], null);

function draw() {
  if (typing) return;
  const rows = shown();
  if (!rows.some((r) => r.path === chosen)) chosen = null;
  list.replaceChildren(...(rows.length ? rows.map(line) : [h('p', { class: 'small' }, words ? 'No bookmark has these words.' : 'No bookmarks yet. Add one for this page, or make them from the headings.')]));
}
function line({ b, path, depth, above }) {
  const fold = h('span', { class: 'twist', onclick: (e) => { e.stopPropagation(); if (!words) flip(b); } }, b.kids.length && !words ? icon(isOpen(b) ? 'down' : 'forward') : '');
  const el = h('div', {
    class: 'leaf', role: 'treeitem', tabIndex: path === (chosen ?? '0') ? 0 : -1, dataset: { path }, title: above ? `${above} › ${b.title}` : b.title, 'aria-level': depth + 1, 'aria-selected': String(path === chosen), 'aria-expanded': b.kids.length ? String(isOpen(b)) : null,
    style: { paddingLeft: `${4 + depth * 14}px` },
    onclick: safely(async () => { choose(path); await go(path, b); }), ondblclick: () => rename(path), onkeydown: keys, onpointerdown: (e) => move(e, path),
    oncontextmenu: (e) => { e.preventDefault(); choose(path); menu(el, path, b); },
  }, fold, h('span', { class: 'name' }, b.title), h('small', {}, b.page == null ? '' : b.page + 1),
  button({ icon: 'more', label: `Change ${b.title}`, class: 'dots', onclick: (e) => { e.stopPropagation(); choose(path); menu(e.currentTarget, path, b); } }));
  return el;
}
function flip(b) { const f = flips(); if (!f.delete(keyOf(b))) f.add(keyOf(b)); draw(); }
/** Opens a bookmark that gets one more below it. One that had none is opened by the engine. */
const unfold = (b) => { if (b.kids.length && !isOpen(b)) flip(b); };
function choose(path) {
  chosen = path;
  for (const el of list.querySelectorAll('.leaf')) {
    el.setAttribute('aria-selected', String(el.dataset.path === path));
    el.tabIndex = el.dataset.path === path ? 0 : -1;
  }
}
const lineAt = (path) => list.querySelector(`[data-path="${path}"]`);

function keys(e) {
  if (e.target !== e.currentTarget) return;
  const rows = shown();
  const at = rows.findIndex((r) => r.path === e.currentTarget.dataset.path);
  const { b, path } = rows[at];
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[e.key];
  if (to != null) { if (rows[to]) { choose(rows[to].path); lineAt(chosen).focus(); } }
  else if (e.key === 'ArrowRight' && b.kids.length && !isOpen(b)) { flip(b); lineAt(path).focus(); }
  else if (e.key === 'ArrowLeft' && b.kids.length && isOpen(b)) { flip(b); lineAt(path).focus(); }
  else if (e.key === 'Enter') e.currentTarget.click();
  else if (e.key === 'F2') rename(path);
  else if (e.key === 'Delete' || e.key === 'Backspace') remove(path, b);
  else return;
  e.preventDefault();
  e.stopPropagation();
}

/** Turns the name into a text field. */
function rename(path) {
  const el = lineAt(path);
  const name = el?.querySelector('.name');
  if (!name) return;
  const old = find(path).title;
  let done = false;
  const end = safely(async (keep) => {
    if (done) return;
    done = true;
    typing = false;
    const text = input.value.trim();
    if (keep && text && text !== old) await run('rename_bookmark', { path: numbers(path), text });
    else draw();
    lineAt(path)?.focus();
  });
  const input = h('input', { type: 'text', value: old, 'aria-label': 'Name of the bookmark', onblur: () => end(true), onclick: (e) => e.stopPropagation(), ondblclick: (e) => e.stopPropagation(), onkeydown: (e) => {
    if (e.key === 'Enter') end(true);
    else if (e.key === 'Escape') end(false);
    else return;
    e.preventDefault();
    e.stopPropagation();
  } });
  typing = true;
  name.replaceWith(input);
  input.focus();
  input.select();
}

const remove = safely(async (path, b) => {
  let below = false;
  if (b.kids.length) {
    const r = await dialog({ title: `Delete “${b.title}”?`, body: `There ${b.kids.length === 1 ? 'is a bookmark' : 'are bookmarks'} below it.`, actions: [{ text: 'Cancel', value: '' }, { text: 'Delete All of Them', value: 'all' }, { text: 'Delete Only This One', value: 'one', primary: true }] });
    if (!r) return;
    below = r === 'all';
  }
  await run('delete_bookmark', { path: numbers(path), all: below });
});

function menu(anchor, path, b) {
  const at = numbers(path);
  const i = at.at(-1);
  const up = at.slice(0, -1);
  const near = up.length ? find(up.join('.')).kids : all;
  const to = (parent, n) => safely(async () => { await run('move_bookmark', { path: at, up: parent, at: n }); choose([...parent, n].join('.')); });
  popupMenu(anchor, [
    { text: 'Rename', run: () => rename(path) },
    { text: 'Point to what is on screen', run: safely(async () => { await run('aim_bookmark', { path: at, to: place() }); toast('The bookmark leads to this place now.'); }) },
    { text: 'Add one below it', run: () => add(at, b.kids.length) }, null,
    { text: 'Move up', disabled: i === 0, run: to(up, i - 1) },
    { text: 'Move down', disabled: i === near.length - 1, run: to(up, i + 1) },
    { text: 'Move in, below the one before', disabled: i === 0, run: () => { const p = [...up, i - 1]; unfold(near[i - 1]); to(p, near[i - 1].kids.length)(); } },
    { text: 'Move out', disabled: !up.length, run: to(up.slice(0, -1), (up.at(-1) ?? 0) + 1) }, null,
    { text: 'Delete', run: () => remove(path, b) },
  ]);
}

/** Dragging: near the edge of a line it goes before or after that one, in the middle below it. */
function move(e, path) {
  if (words || e.button || e.target.closest('button, input, .twist')) return;
  let goal = null;
  let tag = null;
  const clear = () => list.querySelectorAll('.before, .after, .into').forEach((el) => el.classList.remove('before', 'after', 'into'));
  follow((m) => {
    if (!tag && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 5) return;
    if (!tag) { tag = h('div', { class: 'drag-tag' }, find(path).title); document.body.append(tag); }
    Object.assign(tag.style, { left: `${m.clientX + 12}px`, top: `${m.clientY + 8}px` });
    clear();
    const el = document.elementFromPoint(m.clientX, m.clientY)?.closest?.('.leaf');
    const to = el?.dataset.path;
    goal = null;
    if (!to || to === path || to.startsWith(`${path}.`)) return;
    const r = el.getBoundingClientRect();
    const part = (m.clientY - r.top) / r.height;
    const how = part < 0.3 ? 'before' : part > 0.7 ? 'after' : 'into';
    el.classList.add(how);
    goal = [to, how];
  }, safely(async () => {
    clear();
    if (!tag) return;
    tag.remove();
    if (!goal) return;
    const [from, to] = [numbers(path), numbers(goal[0])];
    const into = goal[1] === 'into';
    const up = into ? to : to.slice(0, -1);
    let at = into ? find(goal[0]).kids.length : to.at(-1) + (goal[1] === 'after');
    // The place is counted without the one that moves.
    const same = from.slice(0, -1).join('.') === up.join('.');
    if (same && at > from.at(-1)) at--;
    if (same && at === from.at(-1)) return;
    if (into) unfold(find(goal[0]));
    await run('move_bookmark', { path: from, up, at });
  }));
}

/** Adds a bookmark for the selected text, or for what is on screen, and lets the person name it. */
const add = safely(async (up, at) => {
  if (!(await settle())) return;
  const parts = selection();
  const to = parts.length ? { page: parts[0].pv.i, y: Math.max(0, parts[0].rect.y - 4) } : place();
  const text = parts.map((p) => p.text.trim()).join(' ').replace(/\s+/g, ' ').slice(0, 120).trim() || `Page ${to.page + 1}`;
  if (!up) {
    await load();
    // After the chosen one, or at the end.
    const near = numbers(chosen);
    [up, at] = near.length ? [near.slice(0, -1), near.at(-1) + 1] : [[], all.length];
  } else if (up.length) unfold(find(up.join('.')));
  clearSelection();
  await run('add_bookmark', { up, at, text, to });
  showSide('bookmarks');
  await load();
  choose([...up, at].join('.'));
  lineAt(chosen)?.scrollIntoView({ block: 'nearest' });
  if (!parts.length) rename(chosen);
});

/** The headings that the size and weight of the letters give away. */
export async function findHeadings() {
  const { doc } = S;
  return progress('Looking for headings', async (step, stopped) => {
    const passages = [];
    for (let i = 0; i < doc.pages.length; i++) {
      if (stopped()) return null;
      step(i, doc.pages.length, `Page ${i + 1} of ${doc.pages.length}`);
      passages.push(...(await call('passages', { doc: doc.id, page: i })));
    }
    return call('headings', { doc: doc.id, all: passages });
  });
}
const fromHeadings = safely(async () => {
  const found = await findHeadings();
  if (!found) return;
  if (!found.length) return toast('No headings were found. They are told apart by larger or bolder letters.');
  const picks = found.map((f) => h('input', { type: 'checkbox', checked: true, 'aria-label': f.title }));
  let replace = false;
  const r = await dialog({
    title: 'Make bookmarks from headings', wide: true,
    body: [`${plural(found.length, 'heading')} found by the size and weight of the letters. Untick what should be left out.`,
      h('div', { class: 'pick-list' }, found.map((f, i) => h('label', { style: { paddingLeft: `${8 + f.level * 18}px` } }, picks[i], h('span', {}, f.title), h('small', {}, f.page + 1)))),
      all.length > 0 && check('Instead of the bookmarks that are there', false, (v) => { replace = v; })].filter(Boolean),
    actions: [{ text: 'Cancel', value: '' }, { text: 'Make Bookmarks', value: 'ok', primary: true }],
  });
  const items = found.filter((_, i) => picks[i].checked);
  if (!r || !items.length) return;
  await run('make_bookmarks', { items, replace });
  showSide('bookmarks');
  toast(`${plural(items.length, 'bookmark')} made.`);
});

/** Opens the list at the bookmark that the place on the screen belongs to: the last one before it. */
const findHere = safely(async () => {
  if (!(await settle())) return;
  showSide('bookmarks');
  await load();
  search.value = words = '';
  // What begins in the uppermost part of the window counts as reached.
  const { page, y } = place();
  const slack = S.view.turned ? 0 : (S.view.el.clientHeight / S.view.scale) * 0.2;
  const reach = (y ?? 0) + slack;
  let best = null;
  const walk = async (marks, up) => {
    for (const [i, b] of marks.entries()) {
      const path = [...up, i];
      if (b.page != null && b.page <= page && (!best || b.page >= best.page)) {
        const at = b.page === page ? (await call('bookmark_place', { doc: S.doc.id, path }))?.y ?? 0 : 0;
        // Of two on one page the lower one, of two in one place the deeper one.
        if ((b.page < page || at <= reach) && (!best || b.page > best.page || b.page < page || at >= best.at)) best = { page: b.page, at, path };
      }
      await walk(b.kids, path);
    }
  };
  await walk(all, []);
  if (!best) { draw(); return toast(all.length ? 'No bookmark comes before this place.' : 'This document has no bookmarks yet.'); }
  for (let n = 1; n < best.path.length; n++) { const b = find(best.path.slice(0, n).join('.')); if (!isOpen(b)) flip(b); }
  draw();
  choose(best.path.join('.'));
  lineAt(chosen).scrollIntoView({ block: 'nearest' });
  lineAt(chosen).focus();
});

// ---- Bookmarks from a sample

/** Samples that were taken so far: [{text, size, bold, family, color}]. The first is the highest level. */
let samples = [];
const fromSample = safely(async () => {
  if (!(await settle())) return;
  const parts = selection();
  if (!parts.length && !samples.length) return toast('Select some words of a heading first. All text that looks like it becomes a bookmark.');
  const { doc } = S;
  const passages = await progress('Reading the text', async (step, stopped) => {
    const out = [];
    for (let i = 0; i < doc.pages.length; i++) {
      if (stopped()) return null;
      step(i, doc.pages.length, `Page ${i + 1} of ${doc.pages.length}`);
      out.push(...(await call('passages', { doc: doc.id, page: i })));
    }
    return out;
  });
  if (!passages) return;
  if (parts.length) {
    const { pv, rect, text } = parts[0];
    const middle = rect.y + rect.h / 2;
    const near = passages.filter((p) => p.page === pv.i).map((p) => ({ p, d: (p.text.replace(/\s+/g, ' ').includes(text.trim()) ? 0 : 1000) + Math.abs(p.y - middle) })).sort((a, b) => a.d - b.d)[0]?.p;
    if (!near) throw new Error('This text could not be read. Try another heading.');
    const same = (s) => s.bold === near.bold && s.family === near.family && Math.abs(s.size - near.size) < 0.25 && String(s.color) === String(near.color);
    if (!samples.some(same)) samples.push({ text: near.text, size: near.size, bold: near.bold, family: near.family, color: near.color });
    clearSelection();
  }
  let found = [];
  let replace = false;
  let without = '';
  const list2 = h('div', { class: 'pick-list' });
  const said = h('p', { role: 'status' });
  const levels = h('ol', { class: 'samples' });
  const again = safely(async () => {
    levels.replaceChildren(...samples.map((s, i) => h('li', {}, h('span', {}, `“${s.text.slice(0, 60)}”`, h('small', {}, ` ${s.family || 'Unknown font'}, ${+s.size.toFixed(1)}${s.bold ? ', bold' : ''}`)),
      button({ icon: 'up', label: 'One level higher', disabled: !i, onclick: () => { samples.splice(i - 1, 2, samples[i], samples[i - 1]); again(); } }),
      button({ icon: 'close', label: 'Leave this sample out', disabled: samples.length < 2, onclick: () => { samples.splice(i, 1); again(); } }))));
    found = await call('like_samples', { doc: doc.id, all: passages, samples: samples.map(({ text, ...s }, level) => ({ ...s, level })), without: without.split(',').map((w) => w.trim()).filter(Boolean) });
    said.textContent = found.length ? `${plural(found.length, 'bookmark')} will be made.` : 'No text is left over. Change the words to leave out.';
    list2.replaceChildren(...found.map((f) => h('label', { style: { paddingLeft: `${8 + f.level * 18}px` } }, h('span', {}, f.title), h('small', {}, f.page + 1))));
  });
  await again();
  const r = await dialog({
    title: 'Bookmarks like this text', wide: true,
    body: ['All text with the same font, size, weight and colour becomes a bookmark. Each sample is a level of its own.', levels,
      h('label', { class: 'field' }, h('span', {}, 'Leave out text with these words, separated by commas'), h('input', { type: 'text', 'aria-label': 'Words to leave out', oninput: (e) => { without = e.target.value; again(); } })),
      said, list2, all.length > 0 && check('Instead of the bookmarks that are there', false, (v) => { replace = v; })].filter(Boolean),
    actions: [{ text: 'Cancel', value: '' }, { text: 'Add Another Sample', value: 'more' }, { text: 'Make Bookmarks', value: 'ok', primary: true }],
  });
  if (r === 'more') return toast('Select words of the next level, and choose “Bookmarks like this” again.');
  samples = [];
  if (!r || !found.length) return;
  await run('make_bookmarks', { items: found, replace });
  showSide('bookmarks');
  toast(`${plural(found.length, 'bookmark')} made.`);
});
on('active', () => { samples = []; });

async function load() {
  const { doc } = S;
  const marks = await call('bookmarks', { doc: doc.id });
  if (doc !== S.doc) return;
  // A place in the list of one document means nothing in another.
  if (owner !== doc) chosen = null;
  owner = doc;
  all = marks;
  draw();
}
// How large the letters of the list are, in dots.
const SIZES = [11, 12, 13, 15, 17, 20, 24];
const lettersNow = () => { const n = SIZES.indexOf(prefs.get('bookmark-size', 13)); return n < 0 ? 2 : n; };
const less = button({ icon: 'lettersdown', label: 'Smaller letters', onclick: () => letters(-1) });
const more = button({ icon: 'lettersup', label: 'Bigger letters', onclick: () => letters(1) });
function letters(by = 0) {
  const n = Math.min(Math.max(lettersNow() + by, 0), SIZES.length - 1);
  if (by) prefs.set('bookmark-size', SIZES[n]);
  list.style.fontSize = `${SIZES[n]}px`;
  less.disabled = n === 0;
  more.disabled = n === SIZES.length - 1;
}
letters();
on('settings', () => letters());
search.after(less, more);
bar.append(
  button({ icon: 'plus', label: 'Add a bookmark here', onclick: () => add() }),
  button({ icon: 'headings', label: 'Make bookmarks from headings', onclick: fromHeadings }),
  button({ icon: 'findhere', label: 'Find the bookmark for this place', onclick: findHere }),
  h('span', { class: 'space' }),
  button({ icon: 'unfold', label: 'Open all', onclick: () => { spread(true); } }),
  button({ icon: 'fold', label: 'Fold all', onclick: () => { spread(false); } }),
);
function spread(open) {
  const each = (marks) => marks.forEach((b) => { if (b.kids.length && isOpen(b) !== open) { const f = flips(); if (!f.delete(keyOf(b))) f.add(keyOf(b)); } each(b.kids); });
  each(all);
  draw();
}

addPanel('bookmarks', 'Bookmarks', panel, load, 'bookmark');
feature({ id: 'bookmark-add', group: 'Edit', title: 'Bookmark', text: 'Adds a bookmark for the selected text or for what is on screen.', icon: 'bookmark', run: () => add() });
feature({ id: 'bookmark-headings', group: 'Edit', title: 'From headings', text: 'Makes bookmarks from the headings of the document.', icon: 'headings', run: fromHeadings });
feature({ id: 'bookmark-here', group: 'Edit', title: 'Bookmark of this place', text: 'Shows which bookmark the place on the screen belongs to.', icon: 'findhere', run: findHere });
feature({ id: 'bookmark-sample', group: 'Edit', title: 'Like a sample', text: 'Makes bookmarks from all text that looks like the selected text.', icon: 'sample', run: fromSample });
selectionActions.push({ icon: 'bookmark', label: 'Bookmark', more: true, run: () => add() }, { icon: 'sample', label: 'Bookmarks like this', more: true, run: fromSample });
