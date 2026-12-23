// Signatures: drawn or typed, kept on this computer, and placed on the page.
import { makeBox } from './box.js';
import { S, css, floatAt, hint, refreshBar, setTool, setUnfinished, tools } from './tools.js';
import { button, clamp, dialog, h, prefs, report, safely, svg } from './ui.js';

const INK = [20, 30, 90];
const FONT = '"Snell Roundhand", "Apple Chancery", "Segoe Script", cursive';
const PAD = { w: 460, h: 170 };
/** A stroke as a line that can be seen: a dot is drawn as a very short one. */
const visible = (s) => (s.length === 1 ? [s[0], [s[0][0] + 0.1, s[0][1]]] : s);
const line = (s) => `M${visible(s).map((p) => p.join(' ')).join('L')}`;

/** The strokes moved to the origin, with their size. */
function trim(strokes) {
  const xs = strokes.flat().map((p) => p[0]);
  const ys = strokes.flat().map((p) => p[1]);
  const [x, y] = [Math.min(...xs), Math.min(...ys)];
  return { strokes: strokes.map((s) => s.map((p) => [p[0] - x, p[1] - y])), w: Math.max(...xs) - x || 1, h: Math.max(...ys) - y || 1 };
}
export function typed(text) {
  const size = 200;
  const c = h('canvas');
  const ctx = c.getContext('2d');
  ctx.font = `${size}px ${FONT}`;
  const m = ctx.measureText(text);
  const [left, up] = [m.actualBoundingBoxLeft, m.actualBoundingBoxAscent];
  c.width = Math.ceil(left + m.actualBoundingBoxRight) + 8;
  c.height = Math.ceil(up + m.actualBoundingBoxDescent) + 8;
  ctx.font = `${size}px ${FONT}`;
  ctx.fillStyle = css(INK);
  ctx.fillText(text, left + 4, up + 4);
  return { image: c.toDataURL('image/png'), w: c.width, h: c.height };
}
const preview = (s) => (s.image
  ? h('img', { src: s.image, alt: '', draggable: false })
  : svg('svg', { viewBox: `-2 -2 ${s.w + 4} ${s.h + 4}`, preserveAspectRatio: 'none' }, svg('path', { d: s.strokes.map(line).join(''), fill: 'none', stroke: css(INK), 'stroke-width': 2.5, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' })));

/** The signature as a PNG, without the beginning of its address. */
export function asPicture(s) {
  if (s.image) return s.image.split(',')[1];
  const k = Math.min(4, 1200 / s.w);
  const c = h('canvas', { width: Math.ceil((s.w + 8) * k), height: Math.ceil((s.h + 8) * k) });
  const ctx = c.getContext('2d');
  Object.assign(ctx, { lineWidth: 2.5 * k, lineCap: 'round', lineJoin: 'round', strokeStyle: css(INK) });
  for (const l of s.strokes) {
    ctx.beginPath();
    visible(l).forEach(([x, y], i) => ctx[i ? 'lineTo' : 'moveTo']((x + 4) * k, (y + 4) * k));
    ctx.stroke();
  }
  return c.toDataURL('image/png').split(',')[1];
}

/** A place to draw on. `drawn` gives the signature, or null when there is none, and `clear` empties it. */
export function drawingPad() {
  const strokes = [];
  const path = svg('path', { fill: 'none', stroke: css(INK), 'stroke-width': 2.5, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' });
  const pad = svg('svg', { class: 'pad', viewBox: `0 0 ${PAD.w} ${PAD.h}`, role: 'img', 'aria-label': 'Draw your signature here' }, svg('path', { class: 'rule', d: `M20 ${PAD.h - 40}H${PAD.w - 20}` }), path);
  const show = () => path.setAttribute('d', strokes.map(line).join(''));
  // Which pointer draws. Whether a button is held is not asked, as not every device says so.
  let held = null;
  pad.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    held = e.pointerId;
    pad.setPointerCapture(e.pointerId);
    strokes.push([]);
    add(e);
  });
  const add = (e) => {
    const r = pad.getBoundingClientRect();
    for (const c of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) strokes.at(-1).push([((c.clientX - r.left) / r.width) * PAD.w, ((c.clientY - r.top) / r.height) * PAD.h]);
    show();
  };
  pad.addEventListener('pointermove', (e) => { if (e.pointerId === held && strokes.length) add(e); });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) pad.addEventListener(type, (e) => { if (e.pointerId === held) held = null; });
  // A click alone is no signature.
  const drawn = () => { const s = strokes.length ? trim(strokes) : null; return s && Math.max(s.w, s.h) > 3 ? s : null; };
  return { pad, clear: () => { strokes.length = 0; show(); }, drawn };
}

/** Asks for a new signature and remembers it. */
async function create() {
  const { pad, clear, drawn } = drawingPad();
  const name = h('input', { type: 'text', class: 'signature-name', placeholder: 'Or type your name', 'aria-label': 'Type your name', oninput: clear });
  const r = await dialog({
    title: 'New signature', wide: true,
    body: [pad, h('div', { class: 'row' }, name, button({ text: 'Clear', onclick: () => { name.value = ''; clear(); } })), h('p', { class: 'small' }, 'Kept only on this computer. This is a picture of your signature, not a certificate-based digital signature.')],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Use Signature', value: 'ok', primary: true }],
  });
  if (!r) return null;
  const s = drawn() ?? (name.value.trim() ? typed(name.value.trim()) : null);
  if (s) prefs.set('signature', s);
  return s;
}

/** Shows the signature on the page, to be dragged and resized until it is placed. */
function placeSignature(s) {
  const { pv, x, y } = S.view.middle();
  const w = Math.min(160, pv.page.w * 0.6);
  let at = { w, h: (w * s.h) / s.w };
  Object.assign(at, { x: clamp(x - at.w / 2, 0, Math.max(0, pv.page.w - at.w)), y: clamp(y - at.h / 2, 0, Math.max(0, pv.page.h - at.h)) });
  let closeBar;
  let mine = true;
  const close = () => {
    mine = false;
    box.remove();
    closeBar();
    setUnfinished(null);
  };
  const put = safely(async () => {
    box.classList.add('busy');
    const [kx, ky] = [at.w / s.w, at.h / s.h];
    const page = pv.i;
    try {
      if (s.image) await S.doc.run('add_image', { page, data: s.image.split(',')[1], at }, { pages: [page] });
      else await S.doc.run('add_annot', { page, annot: { kind: 'ink', strokes: s.strokes.map((l) => l.map(([a, b]) => [at.x + a * kx, at.y + b * ky])), color: INK, width: Math.max(0.6, 2.5 * Math.min(kx, ky)) } }, { pages: [page] });
      await pv.painted();
      if (!mine) return; // Someone went on to something else already.
      close();
      setTool('select');
    } catch (e) { box.classList.remove('busy'); report(e); }
  });
  const bar = () => floatAt(pv, at, h('div', { class: 'selection-bar' }, button({ icon: 'check', text: 'Place here', class: 'primary', onclick: put }), button({ text: 'Cancel', onclick: () => { close(); setTool('select'); } })), true);
  const box = makeBox(pv, at, { class: 'signature', label: 'Signature. Arrow keys move it, Enter places it.', resize: true, open: (e) => { if (!e) put(); }, follow: (to) => { at = to; }, move: async () => { if (!box.isConnected) return; closeBar(); closeBar = bar(); } });
  box.prepend(preview(s));
  pv.live.append(box);
  closeBar = bar();
  // Choosing another tool drops a signature that was not placed.
  setUnfinished(async () => { close(); return true; });
  box.focus({ preventScroll: true });
}

let fresh = false;
const start = safely(async () => {
  const s = (!fresh && prefs.get('signature')) || (await create());
  if (s) placeSignature(s);
  refreshBar();
});

tools.sign = {
  label: 'Sign', icon: 'sign', title: 'Place your signature',
  enter: () => start(),
  again: () => start(),
  bar: () => [
    prefs.get('signature') && button({ text: 'Place signature', onclick: () => setTool('sign') }),
    button({ text: 'New signature…', onclick: async () => { fresh = true; await setTool('sign'); fresh = false; } }),
    prefs.get('signature') && button({ text: 'Forget signature', onclick: async () => { prefs.set('signature', null); setTool('select'); } }),
    hint('Drag the signature into place and pull a corner to resize it.'),
  ].filter(Boolean),
};
