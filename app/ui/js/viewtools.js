// Ways of looking at a document: layout, paper colour, ruler, grid, hand, magnifier, area zoom, snapshot, slow scrolling and full screen.
import { fullScreen } from './host.js';
import { addCommands } from './ribbon.js';
import { METRIC as metric, clearGuides, gridStep, hasGuides, pull } from './snap.js';
import { S, hint, setTool, settle, tools } from './tools.js';
import { $, button, clamp, emit, h, on, popupMenu, prefs, safely, toast } from './ui.js';
import { View, addSource, picture } from './view.js';

// ---- Layout

const layout = () => ({ spread: 'one', paged: false, ...prefs.get('layout', {}) });
const arrange = (change) => async () => {
  if (!(await settle())) return;
  prefs.set('layout', { ...now(), ...change });
  // Other documents take it on when they are shown.
  for (const d of S.docs) d.view.asks = null;
  S.view?.arrange(layout());
  emit('view');
};
on('active', () => {
  // A file may ask for a layout of its own, which holds until somebody chooses another.
  const l = S.view?.asks ?? layout();
  if (S.view?.tops && (S.view.spread !== l.spread || S.view.paged !== l.paged)) S.view.arrange(l);
});
const spread = (name) => ({ on: () => !!S.doc && (S.view.asks ?? layout()).spread === name });
const now = () => S.view?.asks ?? layout();
const LAYOUTS = {
  'one-page': [{ paged: true }, { icon: 'onepage', label: 'One at a time', title: 'Shows one page at a time instead of a long strip', on: () => !!S.doc && now().paged }],
  scrolled: [{ paged: false }, { icon: 'scrolled', label: 'Scrolling', title: 'Shows the pages as a long strip', on: () => !!S.doc && !now().paged }],
  'two-pages': [() => ({ spread: now().spread === 'two' ? 'one' : 'two' }), { icon: 'twopages', label: 'Two pages', title: 'Puts two pages side by side', ...spread('two') }],
  cover: [() => ({ spread: now().spread === 'cover' ? 'one' : 'cover' }), { icon: 'cover', label: 'Book', title: 'Two pages side by side, with the first page alone like a cover', ...spread('cover') }],
};

// ---- Paper colour, ruler and grid

const PAPERS = [['', 'As it is'], ['cream', 'Cream'], ['green', 'Soft green'], ['grey', 'Grey'], ['night', 'Night']];
let thin = prefs.get('thin-lines', false);
const look = () => {
  if (thin !== prefs.get('thin-lines', false)) {
    thin = !thin;
    // Every page is drawn again.
    for (const d of S.docs) for (const p of d.pages) p.ver++;
    S.view?.update();
    for (const p of panes) p.view.update();
  }
  document.body.dataset.paper = prefs.get('paper', '');
  document.body.classList.toggle('form-tint', prefs.get('form-tint', false));
  document.body.style.setProperty('--grid', `${gridStep()}px`);
  document.body.classList.toggle('gridded', prefs.get('gridlines', false));
  document.body.classList.toggle('ruled', prefs.get('ruler', false) && !!S.doc && S.tool !== 'pages');
  document.documentElement.style.colorScheme = prefs.get('theme', '') || '';
  rulers();
};
on('settings', () => { look(); const l = S.view?.asks ?? layout(); if (S.view?.tops && (S.view.spread !== l.spread || S.view.paged !== l.paged)) S.view.arrange(l); emit('view'); });
const flip = (name) => () => { prefs.set(name, !prefs.get(name, false)); look(); emit('view'); };
const choice = (name, list) => (el) => popupMenu(el, list.map(([v, text]) => ({ text: `${prefs.get(name, '') === v ? '✓ ' : '    '}${text}`, run: () => { prefs.set(name, v); look(); emit('view'); } })));

/** Marks along an edge: points for each mark, marks for each number. */
const TICKS = metric ? { step: 72 / 2.54 / 10, big: 10, middle: 5 } : { step: 72 / 16, big: 16, middle: 8 };
const [across, down] = ['across', 'down'].map((c) => h('canvas', { class: `ruler ${c}`, 'aria-hidden': 'true', title: 'Drag a guide onto the page', onpointerdown: (e) => pull(e, c === 'across'), onwheel: (e) => S.view.el.scrollBy(e.deltaX, e.deltaY) }));
function ruler(c, wide, start, scale, size) {
  const k = devicePixelRatio;
  const long = wide ? $('views').clientWidth : $('views').clientHeight;
  [c.width, c.height] = (wide ? [long, 18] : [18, long]).map((v) => Math.round(v * k));
  const g = c.getContext('2d');
  const style = getComputedStyle(c);
  g.scale(k, k);
  if (!wide) { g.rotate(Math.PI / 2); g.translate(0, -18); }
  g.fillStyle = style.backgroundColor;
  g.fillRect(start, 0, size * scale, 18);
  g.fillStyle = g.strokeStyle = style.color;
  g.font = '9px system-ui';
  const gap = TICKS.step * scale;
  const every = [1, TICKS.middle, TICKS.big].find((n) => gap * n >= 4) ?? TICKS.big;
  g.beginPath();
  for (let n = 0; n * TICKS.step <= size; n += every) {
    const at = start + n * gap;
    if (at < 18 || at > long) continue;
    const big = n % TICKS.big === 0;
    g.moveTo(at, 18);
    g.lineTo(at, big ? 8 : n % TICKS.middle ? 14 : 11);
    if (big && gap * TICKS.big > 16) g.fillText(n / TICKS.big, at + 2, 9);
  }
  g.stroke();
}
function rulers() {
  const v = S.view;
  if (!document.body.classList.contains('ruled') || !v?.tops) { across.remove(); down.remove(); return; }
  if (!across.isConnected) $('views').append(across, down);
  const i = v.current ?? 0;
  const p = S.doc.pages[i] && v.size(i);
  if (!p || v.tops[i] == null) return;
  ruler(across, true, v.lefts[i] - v.el.scrollLeft, v.scale, p.w);
  ruler(down, false, v.tops[i] - v.el.scrollTop, v.scale, p.h);
}
let drawing = 0;
const soon = () => { cancelAnimationFrame(drawing); drawing = requestAnimationFrame(rulers); };
for (const name of ['scrolled', 'zoom', 'page', 'changed']) on(name, soon);
for (const name of ['tool', 'active']) on(name, look);
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', soon);

// ---- Hand, area zoom and snapshot

/** Follows the pointer until it is let go. */
function follow(e, move, done) {
  e.preventDefault();
  const stop = (up) => { removeEventListener('pointermove', move); removeEventListener('pointerup', stop); removeEventListener('pointercancel', stop); done?.(up); };
  addEventListener('pointermove', move);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}
function grab(e, { el } = S.view) {
  const from = [el.scrollLeft + e.clientX, el.scrollTop + e.clientY];
  document.body.classList.add('grabbing');
  follow(e, (m) => { [el.scrollLeft, el.scrollTop] = [from[0] - m.clientX, from[1] - m.clientY]; }, () => document.body.classList.remove('grabbing'));
}
tools.hand = {
  quiet: true,
  label: 'Hand', icon: 'hand', title: 'Drag the page to move it. Holding the space bar does the same in every tool.', cursor: 'grab',
  bar: () => hint('Drag the page to move it.'),
  press: (pv, e) => grab(e),
};
let spaced = false;
const free = () => S.doc && !document.activeElement?.closest('input, textarea, select, button, [contenteditable]') && !document.querySelector('dialog[open], :popover-open');
addEventListener('keydown', (e) => {
  if (e.key !== ' ' || !free() || document.body.classList.contains('present')) return;
  e.preventDefault();
  spaced = true;
  document.body.classList.add('spaced');
});
const unspace = () => { spaced = false; document.body.classList.remove('spaced'); };
addEventListener('keyup', (e) => { if (e.key === ' ') unspace(); });
addEventListener('blur', unspace);
// Before any tool sees the press.
document.addEventListener('pointerdown', (e) => { if (spaced && !e.button && S.view?.el.contains(e.target)) { e.stopPropagation(); grab(e); } }, true);

/** Lets the person draw a frame on a page. Calls done(pv, frame in points). */
const frame = (done) => (pv, e, from) => {
  const el = h('div', { class: 'frame' });
  pv.over.append(el);
  let r = null;
  follow(e, (m) => {
    const to = pv.toPoint(m.clientX, m.clientY);
    const [x, y] = [clamp(to.x, 0, pv.page.w), clamp(to.y, 0, pv.page.h)];
    r = { x: Math.min(x, from.x), y: Math.min(y, from.y), w: Math.abs(x - from.x), h: Math.abs(y - from.y) };
    Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
  }, (up) => { el.remove(); if (up.type === 'pointerup' && r?.w > 3 && r.h > 3) done(pv, r); });
};
tools.marquee = {
  quiet: true,
  label: 'Zoom to area', icon: 'marquee', title: 'Draw a frame around what you want to see large', cursor: 'zoom-in',
  bar: () => hint('Draw a frame around what you want to see large.'),
  press: frame((pv, r) => {
    const { view } = pv;
    const i = pv.i;
    r = view.placeOf(i, r);
    emit('jump', view);
    view.zoomTo(Math.min(view.el.clientWidth / r.w, view.el.clientHeight / r.h) * 0.95);
    view.el.scrollLeft = view.lefts[i] + (r.x + r.w / 2) * view.scale - view.el.clientWidth / 2;
    view.el.scrollTop = view.tops[i] + (r.y + r.h / 2) * view.scale - view.el.clientHeight / 2;
  }),
};
tools.snapshot = {
  quiet: true,
  label: 'Snapshot', icon: 'snapshot', title: 'Copies a part of the page as a picture', cursor: 'crosshair',
  bar: () => hint('Draw a frame. What is inside is copied as a picture.'),
  press: frame(safely(async (pv, r) => {
    const scale = Math.min(300 / 72, Math.sqrt(16e6 / (r.w * r.h)));
    const make = async () => {
      const img = await picture(pv.view.doc, pv.i, scale, [r.x, r.y, r.w, r.h].map((v) => Math.round(v * scale)));
      const c = h('canvas', { width: img.width, height: img.height });
      c.getContext('2d').putImageData(img, 0, 0);
      return new Promise((f) => c.toBlob(f, 'image/png'));
    };
    // The promise goes in as it is: WebKit only allows copying right after the click.
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': make() })]);
    toast('Copied as a picture. Paste it where you need it.');
  })),
};

// ---- Magnifier

const glass = h('canvas', { class: 'glass', 'aria-hidden': 'true' });
const GLASS = { w: 300, h: 190, times: 2.5 };
let magnify = false;
let crisp = 0;
function peer(e) {
  const pv = S.view && [...S.view.mounted.values()].find((p) => p.el.contains(e.target));
  glass.hidden = !pv;
  if (!pv) return;
  const k = devicePixelRatio;
  const at = pv.toPoint(e.clientX, e.clientY);
  const [w, hh] = [GLASS.w * k, GLASS.h * k];
  if (glass.width !== w) [glass.width, glass.height] = [w, hh];
  const g = glass.getContext('2d');
  const scale = pv.view.scale * GLASS.times * k;
  const { turned } = pv.view;
  const [cw, ch] = turned % 2 ? [hh, w] : [w, hh];
  const from = [at.x * scale - cw / 2, at.y * scale - ch / 2].map(Math.round);
  g.fillStyle = '#888';
  g.fillRect(0, 0, w, hh);
  const draw = (img, x, y, ...size) => {
    g.save();
    g.translate(w / 2, hh / 2);
    g.rotate((turned * Math.PI) / 2);
    g.drawImage(img, x - cw / 2, y - ch / 2, ...size);
    g.restore();
  };
  draw(pv.base, -from[0], -from[1], pv.page.w * scale, pv.page.h * scale);
  const [x, y] = [e.clientX + 24, e.clientY + 24];
  glass.style.left = `${x + GLASS.w > innerWidth ? e.clientX - 24 - GLASS.w : x}px`;
  glass.style.top = `${y + GLASS.h > innerHeight ? e.clientY - 24 - GLASS.h : y}px`;
  // A sharp picture follows as soon as the pointer rests.
  clearTimeout(crisp);
  const { ver } = pv.page;
  crisp = setTimeout(async () => {
    const mine = crisp;
    const img = await picture(pv.view.doc, pv.i, scale, [...from, cw, ch].map(Math.round)).catch(() => null);
    if (img && mine === crisp && ver === pv.page.ver) draw(await createImageBitmap(img), 0, 0);
  }, 90);
}
function setGlass(yes) {
  magnify = yes;
  clearTimeout(crisp);
  document[yes ? 'addEventListener' : 'removeEventListener']('pointermove', peer);
  if (yes) { glass.hidden = true; document.body.append(glass); } else glass.remove();
  emit('view');
}
on('active', () => { if (magnify && !S.doc) setGlass(false); });

// ---- Slow scrolling

let gliding = 0;
function glide(yes) {
  cancelAnimationFrame(gliding);
  gliding = 0;
  if (yes) {
    const { el } = S.view;
    let y = el.scrollTop;
    let before = performance.now();
    const go = (now) => {
      if (Math.abs(el.scrollTop - y) > 3) y = el.scrollTop; // The person scrolled.
      y += ((now - before) / 1000) * prefs.get('glide', 40);
      before = now;
      el.scrollTop = y;
      if (S.view?.el !== el || y > el.scrollHeight - el.clientHeight + 1) return glide(false);
      gliding = requestAnimationFrame(go);
    };
    gliding = requestAnimationFrame(go);
  }
  emit('view');
}

// ---- Several places at once: panes that only show, next to the view that is worked in

const SPLITS = [['', 'Not split'], ['side', 'Side by side'], ['stack', 'One above the other'], ['four', 'Into four']];
/** How the window is split, and the document of the second pane, or null for the one in front. */
let split = null;
/** The panes: {view, el, row, column}. The view that is worked in has row 0 and column 0. */
let panes = [];
const divider = h('div', { class: 'divider', onpointerdown: part });
const lower = h('div', { class: 'divider lower', onpointerdown: part });
/** Moves the divider that was taken, or both where they cross. */
function part(e) {
  const held = [divider, lower].filter((d) => { const r = d.getBoundingClientRect(); return e.clientX >= r.left - 2 && e.clientX <= r.right + 2 && e.clientY >= r.top - 2 && e.clientY <= r.bottom + 2; });
  follow(e, (m) => {
    const r = $('views').getBoundingClientRect();
    const [x, y] = [(m.clientX - r.left) / r.width, (m.clientY - r.top) / r.height].map((v) => `${clamp(100 * v, 15, 85)}%`);
    if (held.includes(divider)) $('views').style.setProperty('--at', split.lies === 'stack' ? y : x);
    if (held.includes(lower)) $('views').style.setProperty('--down', y);
  });
}
async function splitView(lies, doc = null) {
  // Common rows and columns need all pages in one strip.
  if (lies === 'four' && S.view.paged) await arrange({ paged: false })();
  split = lies ? { lies, doc } : null;
  showSplit();
  emit('view');
}
function endSplit() {
  for (const p of panes) p.el.remove();
  divider.remove();
  lower.remove();
  panes = [];
}
function showSplit() {
  const doc = split?.doc ?? S.doc;
  if (!S.doc || (split?.doc && !S.docs.includes(split.doc)) || (split?.lies === 'four' && S.view.paged)) split = null;
  $('views').dataset.split = split?.lies ?? '';
  if (!split) return endSplit();
  const four = split.lies === 'four';
  if (panes[0]?.view.doc !== doc || panes.length !== (four ? 3 : 1)) {
    endSplit();
    panes = (four ? [[0, 1], [1, 0], [1, 1]] : [[0, 1]]).map(([row, column]) => {
      const view = new View(doc, true);
      const zoom = (ic, label, by) => button({ icon: ic, label, onclick: () => view.zoomTo(view.scale * by) });
      const bar = row === 0 && h('div', { class: 'pane-bar' }, !four && [h('span', {}, doc.info.name), zoom('minus', 'Zoom the second view out', 1 / 1.25), zoom('plus', 'Zoom the second view in', 1.25)],
        button({ icon: 'close', label: four ? 'Close the other views' : 'Close the second view', onclick: () => splitView('') }));
      view.el.addEventListener('pointerdown', (e) => { if (!e.button && e.target.closest('.page')) grab(e, view); });
      view.el.addEventListener('scroll', () => follows(view), { passive: true });
      return { view, row, column, el: h('div', { class: `pane at-${row}${column}`, 'aria-label': four ? ['', 'Top right', 'Bottom left', 'Bottom right'][2 * row + column] : 'Second view' }, view.el, bar) };
    });
  }
  $('views').append(...panes.map((p) => p.el), divider, ...(four ? [lower] : []));
  if (four) sameLook(S.view);
}
const quad = () => (split?.lies === 'four' && panes.length === 3 ? [{ view: S.view, row: 0, column: 0 }, ...panes] : []);
/** Where a pane was put by another one. Its own report of that is not passed on. */
const put = new WeakMap();
/** Panes in one row have the same height in the document, those in one column the same left edge. */
function follows(view) {
  const me = quad().find((p) => p.view === view);
  const { scrollLeft, scrollTop } = view.el;
  const was = put.get(view.el);
  put.delete(view.el);
  if (!me || (was && was[0] === scrollLeft && was[1] === scrollTop)) return;
  for (const p of quad()) {
    if (p === me) continue;
    const { el } = p.view;
    const old = [el.scrollLeft, el.scrollTop];
    if (p.row === me.row) el.scrollTop = scrollTop;
    if (p.column === me.column) el.scrollLeft = scrollLeft;
    if (el.scrollLeft !== old[0] || el.scrollTop !== old[1]) put.set(el, [el.scrollLeft, el.scrollTop]);
  }
}
let alike = false;
/** All four show the pages in the same way and size. */
function sameLook(view) {
  if (alike || !quad().some((p) => p.view === view)) return;
  alike = true;
  for (const { view: v } of quad()) {
    if (v === view || !v.tops && !v.el.clientWidth) continue;
    v.fit = null;
    if (v.turned !== S.view.turned || v.spread !== S.view.spread) { Object.assign(v, { turned: S.view.turned, spread: S.view.spread }); v.layout(); }
    if (v.scale !== view.scale) v.zoomTo(view.scale);
  }
  alike = false;
}
on('zoom', sameLook);
on('view', () => { if (split?.lies === 'four') { if (S.view?.paged) showSplit(); else if (S.view) sameLook(S.view); } });
// The view that is worked in is another one for each document.
document.addEventListener('scroll', (e) => { if (S.view && e.target === S.view.el) follows(S.view); }, { capture: true, passive: true });
for (const p of [0, 1, 2]) addSource(() => panes[p]?.view.nextPicture());
for (const name of ['active', 'tool']) on(name, showSplit);
on('changed', (doc) => { for (const { view } of panes) if (view.doc === doc && view.tops) view.layout(); });
const splitMenu = (el) => popupMenu(el, [
  ...SPLITS.map(([v, text]) => ({ text: `${(split?.lies ?? '') === v && !split?.doc ? '✓ ' : '    '}${text}`, run: () => splitView(v) })),
  ...S.docs.filter((d) => d !== S.doc).flatMap((d, i) => [!i && null, { text: `${split?.doc === d ? '✓ ' : '    '}Beside ${d.info.name}`, run: () => splitView('side', d) }]).filter((x) => x !== false),
]);

// ---- Full screen

const EFFECTS = [['', 'None'], ['fade', 'Fade'], ['slide', 'Slide'], ['rise', 'Rise'], ['wipe', 'Wipe'], ['grow', 'Grow']];

let before = null;
async function present(yes) {
  if (yes === !!before || !(await settle())) return;
  const v = S.view;
  if (yes) {
    if (S.tool !== 'select') await setTool('select');
    before = { view: v, spread: v.spread, paged: v.paged, fit: v.fit, scale: v.scale };
    document.body.classList.add('present');
    document.body.dataset.effect = prefs.get('effect', '');
    document.body.style.setProperty('--around', `rgb(${prefs.get('present-back', [0, 0, 0]).join(' ')})`);
    v.arrange({ spread: 'one', paged: true });
    await fullScreen(true);
    v.applyFit('page');
    v.el.focus();
    emit('present', true);
    toast('Click or use the arrow keys to turn the page. Esc ends it.');
  } else {
    const b = before;
    before = null;
    document.body.classList.remove('present');
    emit('present', false);
    await fullScreen(false);
    const at = b.view.current;
    $('toast').className = 'off';
    b.view.arrange({ spread: b.spread, paged: b.paged });
    if (b.fit) b.view.applyFit(b.fit); else b.view.zoomTo(b.scale);
    b.view.goTo(at, null, true);
  }
}
addEventListener('keydown', (e) => {
  if (!before) return;
  const by = { ArrowRight: 1, ArrowDown: 1, PageDown: 1, ' ': 1, Enter: 1, ArrowLeft: -1, ArrowUp: -1, PageUp: -1 }[e.key];
  if (e.key === 'Escape') safely(present)(false); else if (by) before.view.turn(by); else return;
  e.preventDefault();
  e.stopPropagation();
}, true);
document.addEventListener('pointerdown', (e) => {
  if (!before || !before.view.el.contains(e.target)) return;
  e.preventDefault();
  e.stopPropagation();
  before.view.turn(e.button ? -1 : 1);
}, true);
document.addEventListener('contextmenu', (e) => { if (before) e.preventDefault(); });
document.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && before) safely(present)(false); });

// ---- Commands and buttons

export const VIEW_COMMANDS = {
  ...Object.fromEntries(Object.entries(LAYOUTS).map(([id, [change]]) => [id, () => arrange(typeof change === 'function' ? change() : change)()])),
  ruler: flip('ruler'), gridlines: flip('gridlines'), 'thin-lines': flip('thin-lines'), 'snap-grid': flip('snap-grid'),
  guides: () => { prefs.set('guides', !prefs.get('guides', true)); emit('settings', 'guides'); },
  'guides-clear': clearGuides,
  loupe: () => setGlass(!magnify),
  autoscroll: () => glide(!gliding),
  present: () => present(true),
  'view-left': () => { S.view.turnView(-1); emit('view'); },
  'view-right': () => { S.view.turnView(1); emit('view'); },
};
addCommands({
  ...Object.fromEntries(Object.entries(LAYOUTS).map(([id, [, face]]) => [id, face])),
  shade: { icon: 'shade', label: 'Paper colour', title: 'Colours the paper on screen only. The file stays as it is.', menu: choice('paper', PAPERS) },
  theme: { icon: 'theme', label: 'Light or dark', title: 'How the window looks', off: () => false, menu: choice('theme', [['', 'Like the computer'], ['light', 'Light'], ['dark', 'Dark']]) },
  ruler: { icon: 'ruler', label: 'Ruler', title: `Shows a ruler in ${metric ? 'centimetres' : 'inches'}`, on: () => prefs.get('ruler', false) },
  gridlines: { icon: 'gridlines', label: 'Grid', title: 'Lays a grid over the pages on screen. The settings say how fine.', on: () => prefs.get('gridlines', false) },
  'thin-lines': { icon: 'thinlines', label: 'Thin lines', title: 'Shows every line of drawings as thin as the screen can, so that details do not run together. Only for looking.', on: () => prefs.get('thin-lines', false) },
  'snap-grid': { icon: 'snapgrid', label: 'Snap to grid', title: 'What you draw, move or resize jumps to the lines of the grid. Hold Alt to go without.', on: () => prefs.get('snap-grid', false) },
  guides: { icon: 'guides', label: 'Guides', title: 'Shows the guides that you dragged out of the ruler, and lets things snap to them', on: () => prefs.get('guides', true) },
  'guides-clear': { icon: 'trash', label: 'Remove guides', title: 'Removes all guides of this document', off: () => !hasGuides() },
  loupe: { icon: 'loupe', label: 'Magnifier', title: 'Shows what is under the pointer larger', on: () => magnify },
  autoscroll: { icon: 'autoscroll', label: 'Auto scroll', title: 'Scrolls slowly by itself. Click again to stop.', on: () => !!gliding },
  'view-left': { icon: 'left', label: 'Turn view left', title: 'Turns what you see. The file stays as it is.', on: () => S.view?.turned === 3 },
  'view-right': { icon: 'right', label: 'Turn view right', title: 'Turns what you see. The file stays as it is.', on: () => S.view?.turned === 1 },
  'split-view': { icon: 'split-view', label: 'Split view', title: 'Shows two places of a document, or two documents, at once', on: () => !!split, menu: splitMenu },
  effect: { icon: 'effect', label: 'Page change', title: 'How pages change in full screen', menu: choice('effect', EFFECTS) },
  present: { icon: 'present', label: 'Full screen', title: 'Shows one page after the other on the whole screen' },
});
look();

/** The buttons for the status bar. */
export const layoutButtons = () => Object.entries(LAYOUTS).map(([id, [, face]]) => button({ icon: face.icon, label: face.label, title: face.label, pressed: face.on(), disabled: !S.doc, onclick: () => emit('command', id) }));
