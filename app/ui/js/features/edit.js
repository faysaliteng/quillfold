// Drawing shapes, covering areas, and checking the spelling.
import { chooseLater, chosen, follow, hooks, pick, reachAlso } from '../arrange.js';
import { shapeSection, colours, nearest } from '../edit.js';
import { call } from '../host.js';
import { Editor, read } from '../rich.js';
import { addCommands } from '../ribbon.js';
import { snapPoint } from '../snap.js';
import { selection } from '../text.js';
import { S, addDecorator, css, hint, refreshBar, setTool, settle, tools } from '../tools.js';
import { button, clamp, dialog, h, on, plural, prefs, report, safely, svg, toast } from '../ui.js';

// ---- Shapes

const SHAPES = {
  line: ['Line', 'line', 'Drag to draw a line. Hold Shift for a straight one.'],
  arrow: ['Arrow', 'arrow', 'Drag towards what the arrow should point at.'],
  rect: ['Rectangle', 'square', 'Drag to draw a rectangle. Hold Shift for a square.'],
  rounded: ['Rounded', 'rounded', 'Drag to draw a rectangle with round corners.'],
  ellipse: ['Ellipse', 'circle', 'Drag to draw an ellipse. Hold Shift for a circle.'],
  polygon: ['Polygon', 'polygon', 'Click each corner. Click the first one again, double-click or press Enter to finish.'],
  polyline: ['Connected lines', 'polyline', 'Click each point. Double-click or press Enter to finish.'],
  curve: ['Free curve', 'curve', 'Draw while holding the button.'],
};
let kind = 'rect';
/** Chosen objects that wait for a shape to be clipped to: {page, items, before}. */
let waiting = null;
const BASE = { fill: [207, 230, 228], fill2: null, angle: 90, radial: false, more: [], border: [20, 102, 107], width: 1.5, dash: 'solid', radius: 10, start: false, end: false };
const looks = prefs.get('shape-looks', {});
const closed = () => ['rect', 'rounded', 'ellipse', 'polygon'].includes(kind);
const lookNow = () => (waiting ? { ...BASE, alpha: 1, fill: null, border: [217, 99, 42], width: 1, dash: 'dashed' } : { ...BASE, alpha: 1, ...(kind === 'arrow' && { end: true }), ...looks[kind] });
const real = () => ({ arrow: 'line', circle: 'ellipse' }[kind] ?? kind);
function setLook(c) {
  looks[kind] = { ...looks[kind], ...c };
  prefs.set('shape-looks', looks);
  refreshBar();
}
/** The shape as the engine takes it. */
function shapeOf(points) {
  const { alpha, ...s } = lookNow();
  return { ...s, kind: real(), points, cover: false, ...(!closed() && { fill: null, fill2: null, more: [], border: s.border ?? BASE.border }) };
}
async function add(pv, shape, alpha = 1) {
  if (waiting) return clipTo(pv, shape);
  const xs = shape.points.map((p) => p[0]);
  const ys = shape.points.map((p) => p[1]);
  if (Math.max(...xs) - Math.min(...xs) + Math.max(...ys) - Math.min(...ys) < 3) return;
  const before = (await S.doc.get('objects', pv.i)).length;
  await S.doc.run('add_shape', { page: pv.i, shape, alpha }, { pages: [pv.i] });
  if (shape.cover) return;
  // The new shape is chosen, so that its look can be changed at once.
  const made = (await S.doc.get('objects', pv.i)).slice(before);
  if (made.length) chooseLater(pv.page, made.map((o) => ({ kind: o.kind, rect: o.rect })));
  reachAlso('path');
  await setTool('edit');
}

// ---- Clipping: the same drawing, but the shape decides what can be seen of the chosen objects

hooks.clip = async (k) => {
  const { page, items } = pick;
  const own = items.filter((i) => i.kind !== 'text');
  if (!own.length || !(await settle())) return;
  waiting = { page, items: own, before: kind };
  kind = k;
  await setTool('shape');
};
function endWaiting() {
  if (!waiting) return;
  kind = waiting.before;
  waiting = null;
}
/** Back to the Edit tool, with the same things chosen. */
async function leaveClip(rects) {
  const { page, items } = waiting;
  stopClicks();
  chooseLater(page, items.map((i, n) => ({ kind: i.kind, id: i.id, rect: rects?.[n] ?? i.rect })));
  endWaiting();
  await setTool('edit');
}
async function clipTo(pv, shape) {
  const { items } = waiting;
  await S.doc.run('clip_objects', { page: pv.i, ids: items.map((i) => i.id), shape }, { pages: [pv.i] });
  const now = await S.doc.get('objects', pv.i);
  await leaveClip(items.map((i) => now.find((o) => o.id === i.id)?.rect));
}
addDecorator(async (pv) => {
  if (S.tool !== 'shape' || waiting?.page !== pv.page) return;
  pv.over.replaceChildren(...waiting.items.map(({ rect: r }) => h('div', { class: 'part', style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })));
});
const corners = (a, b) => { const [x0, x1] = [Math.min(a[0], b[0]), Math.max(a[0], b[0])]; const [y0, y1] = [Math.min(a[1], b[1]), Math.max(a[1], b[1])]; return [[x0, y0], [x1, y0], [x0, y1]]; };

/** A drawing of the shape while it is made. */
function sketch(pv) {
  const el = svg('path', { 'stroke-linecap': 'round', 'stroke-linejoin': 'round' });
  const sheet = svg('svg', { class: 'sheet', viewBox: `0 0 ${pv.page.w} ${pv.page.h}` }, el);
  pv.live.append(sheet);
  return {
    show(points, done) {
      const s = lookNow();
      el.setAttribute('fill', closed() && s.fill && done ? css(s.fill) : 'none');
      el.setAttribute('stroke', s.border ? css(s.border) : '#14666b');
      el.setAttribute('stroke-width', s.border ? s.width : 0.5);
      el.setAttribute('opacity', s.alpha);
      if (s.dash !== 'solid') el.setAttribute('stroke-dasharray', s.dash === 'dashed' ? `${s.width * 4} ${s.width * 3}` : `0 ${s.width * 2}`);
      const k = real();
      if (['rect', 'rounded', 'ellipse'].includes(k)) {
        const [[x, y], [x1], [, y1]] = points;
        const [w, hh] = [x1 - x, y1 - y];
        const r = k === 'ellipse' ? [w / 2, hh / 2] : k === 'rounded' ? [Math.min(s.radius, w / 2, hh / 2), Math.min(s.radius, w / 2, hh / 2)] : [0, 0];
        el.setAttribute('d', `M${x + r[0]} ${y}H${x1 - r[0]}A${r} 0 0 1 ${x1} ${y + r[1]}V${y1 - r[1]}A${r} 0 0 1 ${x1 - r[0]} ${y1}H${x + r[0]}A${r} 0 0 1 ${x} ${y1 - r[1]}V${y + r[1]}A${r} 0 0 1 ${x + r[0]} ${y}`);
      } else el.setAttribute('d', `M${points.map((p) => p.join(' ')).join('L')}${k === 'polygon' && done ? 'Z' : ''}`);
    },
    end: () => sheet.remove(),
  };
}
const straight = (a, b) => { const [dx, dy] = [b[0] - a[0], b[1] - a[1]]; const len = Math.hypot(dx, dy); const t = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4); return [a[0] + len * Math.cos(t), a[1] + len * Math.sin(t)]; };

/** The point under the mouse, on a near guide or the grid. What is drawn by hand stays as it was drawn. */
const spot = (pv, e, p = pv.toPoint(e.clientX, e.clientY)) => { const q = kind === 'curve' ? p : snapPoint(pv, p, e); return [q.x, q.y]; };
function drag(pv, e, a) {
  const s = sketch(pv);
  let points = null;
  follow(e, (m) => {
    const p = spot(pv, m);
    let b = [clamp(p[0], 0, pv.page.w), clamp(p[1], 0, pv.page.h)];
    if (kind === 'curve') {
      points ??= [a];
      const last = points.at(-1);
      if (Math.hypot(b[0] - last[0], b[1] - last[1]) > 1) points.push(b);
    } else if (real() === 'line') points = [a, m.shiftKey ? straight(a, b) : b];
    else {
      if (m.shiftKey || kind === 'circle') { const n = Math.min(Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])); b = [a[0] + n * Math.sign(b[0] - a[0]), a[1] + n * Math.sign(b[1] - a[1])]; }
      points = corners(a, b);
    }
    s.show(points, true);
  }, async () => {
    try {
      // A shaky hand draws many more points than a smooth curve needs.
      if (kind === 'curve') points = thin(points, 0.8);
      await add(pv, shapeOf(points), lookNow().alpha);
      await pv.painted();
    } catch (err) { report(err); } finally { s.end(); }
  }, () => s.end());
}
/** Leaves out points that hardly matter. */
function thin(p, off) {
  if (p.length < 3) return p;
  const [a, b] = [p[0], p.at(-1)];
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
  let [far, at] = [0, 0];
  for (let i = 1; i < p.length - 1; i++) {
    const d = len > 0.01 ? Math.abs((b[0] - a[0]) * (a[1] - p[i][1]) - (a[0] - p[i][0]) * (b[1] - a[1])) / len : Math.hypot(p[i][0] - a[0], p[i][1] - a[1]);
    if (d > far) [far, at] = [d, i];
  }
  return far <= off ? [a, b] : [...thin(p.slice(0, at + 1), off).slice(0, -1), ...thin(p.slice(at), off)];
}

const CLIP_HINTS = {
  circle: 'Drag a circle over the object.', ellipse: 'Drag an ellipse over the object.', rect: 'Drag a rectangle over the object.',
  polygon: 'Click each corner over the object. Click the first one again, double-click or press Enter to finish.',
  polyline: 'Click each point over the object. Double-click or press Enter to finish; the last point is joined to the first.',
  curve: 'Draw around the part to keep while holding the button. The ends are joined.',
};
/** Corners that have been clicked so far. */
let clicked = null;
function stopClicks() {
  if (!clicked) return;
  clicked.s.end();
  clicked = null;
}
async function endClicks() {
  if (!clicked) return;
  const { pv, points, s } = clicked;
  clicked = null;
  try {
    if (points.length > (kind === 'polygon' || waiting ? 2 : 1)) { await add(pv, shapeOf(points), lookNow().alpha); await pv.painted(); }
  } catch (e) { report(e); } finally { s.end(); }
}
function click(pv, e, p) {
  if (clicked && clicked.pv !== pv) stopClicks();
  clicked ??= { pv, points: [], s: sketch(pv) };
  const { points, s } = clicked;
  if (e.shiftKey && points.length) p = straight(points.at(-1), p);
  const near = (q) => q && Math.hypot(q[0] - p[0], q[1] - p[1]) < 6 / pv.view.scale;
  if (near(points.at(-1)) || (kind === 'polygon' && points.length > 2 && near(points[0]))) { if (points.length > 1) endClicks(); return; }
  points.push(p);
  s.show(points);
}
document.addEventListener('pointermove', (e) => {
  if (!clicked) return;
  let p = spot(clicked.pv, e);
  if (e.shiftKey) p = straight(clicked.points.at(-1), p);
  clicked.s.show([...clicked.points, p]);
});
document.addEventListener('keydown', (e) => {
  if (waiting && !clicked && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); leaveClip().catch(report); return; }
  if (!clicked || (e.key !== 'Enter' && e.key !== 'Escape' && e.key !== 'Backspace')) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === 'Enter') endClicks();
  else if (e.key === 'Escape' || clicked.points.length < 2) stopClicks();
  else { clicked.points.pop(); clicked.s.show(clicked.points); }
}, true);
on('tool', () => { if (S.tool !== 'shape') { stopClicks(); endWaiting(); } });
on('active', () => { stopClicks(); endWaiting(); });

tools.shape = {
  get label() { return waiting ? 'Clip' : SHAPES[kind][0]; }, icon: 'square', title: 'Draw lines and shapes', cursor: 'crosshair',
  panel() {
    if (waiting) return [['Clip', [
      h('p', { class: 'small' }, `${CLIP_HINTS[kind]} Only what lies inside can be seen then. The rest is hidden, not removed from the file.`),
      button({ text: 'Cancel', class: 'fill', title: 'Cancel (Escape)', onclick: safely(() => leaveClip()) }),
    ]], ['', [hint(CLIP_HINTS[kind])]]];
    const { alpha, ...s } = lookNow();
    return [shapeSection({ ...s, kind: real() }, alpha, setLook, (a) => setLook({ alpha: a })), ['', [hint(SHAPES[kind][2])]]];
  },
  press(pv, e, { x, y }) {
    e.preventDefault();
    if (waiting && waiting.page !== pv.page) return toast('Draw on the page with the chosen object.');
    const p = spot(pv, e, { x, y });
    if (kind === 'polygon' || kind === 'polyline') click(pv, e, p); else drag(pv, e, p);
  },
};
addCommands(Object.fromEntries(Object.entries(SHAPES).map(([k, [label, icon, title]]) => [`shape-${k}`, {
  icon, label, title, on: () => S.tool === 'shape' && !waiting && kind === k,
  run: safely(async () => { stopClicks(); endWaiting(); kind = k; if (await setTool('shape')) refreshBar(); }),
}])));
addCommands({ shapes: { icon: 'shapes', label: 'Add shapes', title: 'Draw lines and shapes', holds: Object.keys(SHAPES).map((k) => `shape-${k}`) } });

// ---- Covering an area

let cover = null;
tools.whiteout = {
  label: 'White-out', icon: 'whiteout', title: 'Cover an area with the colour of the paper', cursor: 'crosshair',
  panel: () => [['White-out', [
    colours('Colour', cover, (c) => { cover = c; refreshBar(); }, 'The colour of the page there'),
    h('p', { class: 'small' }, 'This only covers what is under it. The words are still in the file and can be found and copied. Use Redact to remove them.'),
    button({ icon: 'redact', text: 'Redact instead', class: 'fill', onclick: () => setTool('redact') }),
  ]], ['', [hint('Drag over what should be covered. It stays in the file; Redact removes it.')]]],
  press(pv, e, { x, y }) {
    e.preventDefault();
    const el = h('div', { class: 'cover-draft' });
    let r = null;
    let fill;
    follow(e, (m) => {
      const p = pv.toPoint(m.clientX, m.clientY);
      const [bx, by] = [clamp(p.x, 0, pv.page.w), clamp(p.y, 0, pv.page.h)];
      r = { x: Math.min(x, bx), y: Math.min(y, by), w: Math.abs(bx - x), h: Math.abs(by - y) };
      fill = cover ?? pv.background(r).match(/\d+/g)?.slice(0, 3).map(Number) ?? [255, 255, 255];
      Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px`, background: css(fill) });
      pv.live.append(el);
    }, async () => {
      try {
        await add(pv, { ...BASE, kind: 'rect', points: corners([r.x, r.y], [r.x + r.w, r.y + r.h]), fill, border: null, width: 0, radius: 0, cover: true });
        await pv.painted();
      } catch (err) { report(err); } finally { el.remove(); }
    });
  },
};

// ---- Spelling

const ignored = new Set();
/** Goes through the words that the system does not know, one after the other. */
async function spelling() {
  // With text or paragraphs chosen, only those are checked.
  const only = chosen('text').map((i) => ({ page: S.doc.pages.indexOf(pick.page), r: i.rect })).concat(selection().map((x) => ({ page: x.pv.i, r: x.rect })));
  if (!(await settle())) return;
  const { doc } = S;
  const start = S.view.current ?? 0;
  let changed = 0;
  let seen = 0;
  // From the page in view to the end, then from the first page.
  const order = doc.pages.map((_, i) => (start + i) % doc.pages.length);
  for (const i of order) {
    if (only.length && !only.some((o) => o.page === i)) continue;
    for (let id = 0; ; id++) {
      const blocks = await doc.get('blocks', i);
      if (doc !== S.doc) return;
      const b = blocks[id];
      if (!b) break;
      if (!b.editable || (only.length && !only.some((o) => o.page === i && meets(o.r, b.rect)))) continue;
      // Most paragraphs have no mistakes, so this quick look comes first.
      if (!(await call('check_spelling', { doc: doc.id, text: b.lines.map((l) => l.text).join('\n') })).length) continue;
      let sheet = await read({ i }, [b.id]);
      let e = new Editor({ i, page: doc.pages[i], painted: async () => {} }, { ids: [b.id], sheet }, { quiet: true });
      let after = 0;
      for (;;) {
        const text = e.layout.text();
        const wrong = (await call('check_spelling', { doc: doc.id, text })).find((w) => w.at >= after && !ignored.has(word(text, w)) && !/\d/.test(word(text, w)));
        if (!wrong) break;
        seen++;
        const bad = word(text, wrong);
        S.view.goTo(i, b.rect);
        const r = await question(text, wrong, bad, b, i);
        if (r.do === 'stop') return done(changed, seen, true);
        if (r.do === 'ignore') after = wrong.at + wrong.len;
        else if (r.do === 'all') ignored.add(bad);
        else if (r.do === 'learn') await call('learn_word', { doc: doc.id, word: bad });
        else {
          e.insert(r.with, null, { a: wrong.at, b: wrong.at + wrong.len });
          after = wrong.at + [...r.with].length;
          if (!(await e.finish())) return;
          changed++;
          const now = await doc.get('blocks', i);
          const me = nearest(now, b.rect);
          if (!me) break;
          id = me.id;
          sheet = await read({ i }, [me.id]);
          e = new Editor({ i, page: doc.pages[i], painted: async () => {} }, { ids: [me.id], sheet }, { quiet: true });
        }
      }
    }
  }
  done(changed, seen, false, only.length);
}
const meets = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const word = (text, w) => [...text].slice(w.at, w.at + w.len).join('');
function done(changed, seen, stopped, part) {
  toast(!seen ? 'No spelling mistakes found.' : `${stopped ? 'Stopped.' : part ? 'The chosen text is checked.' : 'The whole document is checked.'} ${changed ? `${plural(changed, 'word')} changed.` : 'Nothing was changed.'}`);
}
async function question(text, w, bad, b, page) {
  const all = [...text];
  const [before, behind] = [all.slice(Math.max(0, w.at - 60), w.at).join(''), all.slice(w.at + w.len, w.at + w.len + 60).join('')];
  const field = h('input', { type: 'text', value: w.guesses[0] ?? bad, 'aria-label': 'Change to', spellcheck: true });
  const list = h('div', { class: 'guesses', role: 'listbox', 'aria-label': 'Suggestions' }, w.guesses.slice(0, 6).map((g) => h('button', { type: 'button', role: 'option', 'aria-selected': String(g === field.value), onclick: () => { field.value = g; [...list.children].forEach((x) => x.setAttribute('aria-selected', String(x.textContent === g))); }, ondblclick: (e) => e.target.closest('dialog').querySelector('footer .primary').click() }, g)));
  const r = await dialog({
    title: 'Spelling', wide: true,
    body: [h('p', { class: 'spell-text' }, w.at > 60 ? '…' : '', before, h('b', {}, bad), behind, all.length > w.at + w.len + 60 ? '…' : ''), h('label', { class: 'field' }, h('span', {}, 'Change to'), field), w.guesses.length ? list : h('p', { class: 'small' }, 'There are no suggestions for this word.'), h('p', { class: 'small' }, `Page ${page + 1}`)],
    actions: [{ text: 'Learn', value: 'learn', apart: true }, { text: 'Ignore All', value: 'all' }, { text: 'Ignore', value: 'ignore' }, { text: 'Stop', value: 'stop' }, { text: 'Change', value: 'change', primary: true }],
  });
  if (r === 'change' && (!field.value.trim() || field.value === bad)) return { do: 'ignore' };
  return { do: r ?? 'stop', with: field.value };
}
addCommands({ spelling: { icon: 'spelling', label: 'Spelling', title: 'Check the spelling of the document', run: safely(spelling) } });
