// Text boxes and callouts: words in a frame on the page that stay a comment, and can be changed later.
import { makeBox } from '../../box.js';
import { addKind, cardActions, onUsual, put, resizers, setKind, unpick, usual } from '../../comment.js';
import { call } from '../../host.js';
import { S, css, numberBox, refreshBar, setTool, setUnfinished, swatch } from '../../tools.js';
import { clamp, h, mod, on, prefs, report, safely, svg } from '../../ui.js';
import { FAMILIES } from './looks.js';
import { check, choose, drag, follow, maybeColor, pathOf, pen, row, sheet } from './parts.js';

/** How the next one looks. */
let look = { size: 12, color: [30, 30, 30], family: null, bold: false, border: [210, 45, 45], width: 1, fill: null, ...prefs.get('textbox', {}) };
let open = null;

/** Changes the look of the open box, and of those that follow. */
function set(change) {
  look = { ...look, ...change };
  prefs.set('textbox', look);
  open?.show();
}

/** Where the line of a callout leaves the box: tip, bend and end, as the engine draws it. */
function arm(b, [x, y]) {
  const [cx, cy] = [b.x + b.w / 2, b.y + b.h / 2];
  const [dx, dy] = [Math.max(b.x - x, x - b.x - b.w), Math.max(b.y - y, y - b.y - b.h)];
  if (dx <= 0 && dy <= 0) return [];
  if (dx >= dy) {
    const s = x < cx ? -1 : 1;
    const end = cx + (s * b.w) / 2;
    return [[x, y], [end + s * Math.min(18, dx), cy], [end, cy]];
  }
  const s = y < cy ? -1 : 1;
  const end = cy + (s * b.h) / 2;
  return [[x, y], [cx, end + s * Math.min(18, dy)], [cx, end]];
}

/** Opens the editor on a page. `a` is the comment that is changed, if it is not a new one. With `reselect`, Select is taken up again afterwards. */
function edit(pv, t, a = null, reselect = false) {
  unpick();
  const area = h('textarea', { class: 'box-text', 'aria-label': 'Text of the box', value: t.text, spellcheck: false, placeholder: 'Type here' });
  const line = svg('path', {});
  const back = sheet(pv, line);
  const knob = t.tip && h('b', { class: 'knob', title: 'Drag to what this is about' });
  let { rect, tip } = t;
  let box = null;
  const frame = () => {
    box?.remove();
    box = makeBox(pv, rect, { class: 'writing', label: 'Text box', border: true, resize: true, sides: true, free: true, move: async (r) => { rect = r; frame(); draw(); } });
    // Escape and shortcuts belong to the text.
    box.append(area);
    pv.live.append(box);
  };
  const grow = () => {
    // The box gets as tall as its words need.
    area.style.height = '0';
    const need = area.scrollHeight + 6 + 2 * (look.border ? look.width : 0);
    area.style.height = '';
    if (need > rect.h) { rect = { ...rect, h: need }; box.style.height = `${need}px`; }
  };
  const draw = () => {
    const width = look.border ? look.width : 0;
    Object.assign(area.style, { fontSize: `${look.size}px`, color: css(look.color), fontFamily: `"${look.family ?? 'Helvetica'}", Arial, sans-serif`, fontWeight: look.bold ? 700 : 400, padding: `${3 + width}px`, background: look.fill ? css(look.fill) : a ? pv.background(a.rect) : 'transparent', border: `${width}px solid ${css(look.border ?? [0, 0, 0])}` });
    if (tip) {
      Object.entries({ ...pen(look.border ?? look.color, look.border ? look.width : 1), d: pathOf(arm(rect, tip)) }).forEach(([k, v]) => line.setAttribute(k, v));
      Object.assign(knob.style, { left: `${tip[0]}px`, top: `${tip[1]}px` });
    }
  };
  const close = () => { box.remove(); back.remove(); knob?.remove(); cover?.remove(); open = null; setUnfinished(null); };
  /** The picture of the old text is hidden while it is changed. */
  const cover = a && h('div', { class: 'cover', style: { left: `${a.rect.x}px`, top: `${a.rect.y}px`, width: `${a.rect.w}px`, height: `${a.rect.h}px`, background: pv.background(a.rect) } });
  let job = null;
  const finish = () => (job ??= (async () => {
    try {
      if (!area.value.trim()) { if (a) await S.doc.run('delete_annot', { page: pv.i, id: a.id }, { pages: [pv.i] }); close(); return true; }
      const now = { rect, text: area.value, tip: tip ?? null, ...look };
      if (a) await S.doc.run('set_textbox', { page: pv.i, id: a.id, box: now }, { pages: [pv.i] });
      else { setUnfinished(null); await put(pv, 'add_textbox', { box: now, dress: usual('freetext') }); }
      await pv.painted();
      close();
      if (reselect) await setTool('select');
      return true;
    } catch (e) {
      report(e);
      setUnfinished(finish);
      return false;
    } finally { job = null; }
  })());
  if (cover) pv.live.append(cover);
  pv.live.append(back);
  if (knob) {
    pv.live.append(knob);
    knob.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      e.stopPropagation();
      follow((m) => { const p = pv.toPoint(m.clientX, m.clientY); tip = [clamp(p.x, 0, pv.page.w), clamp(p.y, 0, pv.page.h)]; draw(); }, () => area.focus());
    });
  }
  frame();
  area.addEventListener('input', grow);
  area.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') close();
    else if (e.key === 'Enter' && mod(e)) finish();
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  open = { pv, finish, close, show: () => { draw(); grow(); } };
  draw();
  setUnfinished(finish);
  refreshBar();
  area.focus();
}
document.addEventListener('pointerdown', (e) => {
  if (open && !e.target.closest('.writing, .knob, #props, #props-handle, dialog, .menu')) { open.finish(); e.stopPropagation(); }
}, true);
on('active', () => open?.close());

onUsual.freetext = ({ size, color, family, bold, border, width, fill }) => set({ size, color, family: family || null, bold, border, width, fill });

const controls = () => [
  choose('Font', FAMILIES, look.family ?? '', (v) => set({ family: v || null })),
  row('Size', numberBox('Size of the letters', look.size, { min: 4, max: 200, step: 1 }, (size) => set({ size }))),
  row('Colour', swatch('Colour of the letters', look.color, (color) => set({ color }))),
  check('Bold', look.bold, (bold) => set({ bold })),
  maybeColor('Frame', look.border, [210, 45, 45], (border) => set({ border })),
  row('Frame width', numberBox('Width of the frame', look.width, { min: 0.5, max: 12, step: 0.5 }, (width) => set({ width }))),
  maybeColor('Background', look.fill, [255, 250, 205], (fill) => set({ fill })),
];
const fresh = (rect, tip) => ({ rect, text: '', tip });
const within = (pv, r) => ({ ...r, x: clamp(r.x, 0, Math.max(0, pv.page.w - r.w)), y: clamp(r.y, 0, Math.max(0, pv.page.h - r.h)) });

addKind('textbox', {
  label: 'Text box', hint: 'Click or drag where the text should go. Click outside of the box when you are done.', icon: 'textbox', cursor: 'crosshair',
  press: (pv, e, p) => drag(pv, e, p, (r) => edit(pv, fresh(within(pv, r ?? { x: p.x, y: p.y, w: 160, h: look.size * 1.3 + 8 })))),
  bar: controls,
});
addKind('callout', {
  label: 'Callout', hint: 'Press on what it is about, and drag to where the text should go.', icon: 'callout', cursor: 'crosshair',
  press(pv, e, p) {
    e.preventDefault();
    const line = svg('path', pen(look.border ?? look.color, look.width));
    const back = sheet(pv, line);
    pv.live.append(back);
    let to = null;
    const box = () => within(pv, { x: to.x - (to.x < p.x ? 150 : 0), y: to.y - 12, w: 150, h: look.size * 1.3 + 8 });
    follow((m) => { to = pv.toPoint(m.clientX, m.clientY); const b = box(); line.setAttribute('d', `${pathOf(arm(b, [p.x, p.y]))}M${b.x} ${b.y}h${b.w}v${b.h}h${-b.w}z`); }, () => {
      back.remove();
      if (!to || Math.hypot(to.x - p.x, to.y - p.y) < 8) to = { x: p.x + 40, y: p.y - 40 };
      edit(pv, fresh(box(), [p.x, p.y]));
    });
  },
  bar: controls,
});

const read = (pv, a) => call('textbox', { doc: S.doc.id, page: pv.i, id: a.id });
async function change(pv, a) {
  const { rect, text, tip, ...rest } = await read(pv, a);
  const reselect = S.tool === 'select';
  await setKind(a.variant === 'callout' ? 'callout' : 'textbox');
  look = { ...look, ...rest };
  edit(pv, { rect, text, tip }, a, reselect);
}
cardActions.push((pv, a) => a.kind === 'freetext' && { icon: 'edit', text: 'Edit text', run: () => change(pv, a) });
// A text box that gets a new size arranges its words again, instead of stretching them.
resizers.freetext = async (pv, a, to) => S.doc.run('set_textbox', { page: pv.i, id: a.id, box: { ...(await read(pv, a)), rect: to } }, { pages: [pv.i] });
// A double click goes straight to the words.
document.addEventListener('dblclick', safely(async (e) => {
  const page = e.target.closest?.('.page');
  if (!page || S.tool !== 'select' || open) return;
  const pv = [...S.view.mounted.values()].find((p) => p.el === page);
  const { x, y } = pv.toPoint(e.clientX, e.clientY);
  const a = (await S.doc.get('annots', pv.i)).findLast((b) => b.kind === 'freetext' && x >= b.rect.x && y >= b.rect.y && x <= b.rect.x + b.rect.w && y <= b.rect.y + b.rect.h);
  if (a) { getSelection().removeAllRanges(); await change(pv, a); }
}));
