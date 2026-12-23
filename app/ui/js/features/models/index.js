// 3D models on a page: the picture stays until it is clicked, then the model can be turned, moved and enlarged.
import { call } from '../../host.js';
import { S, addDecorator } from '../../tools.js';
import { button, h, icon, on, safely, toast } from '../../ui.js';
import { makeScene, unpack } from './draw.js';

const MODES = [['solid', 'Solid'], ['wire', 'Lines only'], ['both', 'Solid with lines']];
const sentence = (all) => (all.length > 1 ? `${all.slice(0, -1).join(', ')} and ${all.at(-1)}` : all[0]);
const area = (r) => ({ left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });

/** The model that is open: {doc, box, scene}. Only one at a time. */
let shown = null;
function close() {
  if (!shown) return;
  const old = shown;
  shown = null;
  old.scene?.close();
  old.box.remove();
}

async function open(pv, m) {
  if (m.closed) return toast(m.closed);
  close();
  const canvas = h('canvas', { tabIndex: 0, role: 'img', 'aria-label': `${m.about || '3D model'}. The arrow keys turn it, with Shift they move it, plus and minus enlarge it, and Home shows it as at first.` });
  const wait = h('p', { class: 'model-wait' }, 'Opening the 3D model…');
  const box = h('div', { class: 'player model', style: area(m.rect), onpointerdown: (e) => e.stopPropagation() }, canvas, wait);
  const now = { doc: S.doc, box, scene: null };
  shown = now;
  pv.over.append(box);
  try {
    const data = unpack(await call('model', { doc: now.doc.id, page: pv.i, id: m.id }));
    if (shown !== now) return;
    const scene = await makeScene(canvas, data, m.rect.w);
    if (shown !== now) return scene?.close();
    if (!scene) throw new Error('This window cannot draw 3D models on this computer. The picture stays on the page.');
    now.scene = scene;
    wait.remove();
    // The bar is wider than a small model, and must not leave the page.
    box.classList.toggle('left', (m.rect.x + m.rect.w) * S.view.scale < 400);
    controls(now, canvas, data);
  } catch (e) {
    if (shown === now) close();
    throw e;
  }
}

function controls(now, canvas, data) {
  const { scene, box } = now;
  let view = data.views[data.first] ?? null;
  let moves = false;
  const mode = h('select', { 'aria-label': 'How it is drawn', title: 'How it is drawn', onchange: (e) => { scene.mode = e.target.value; } }, MODES.map(([v, t]) => h('option', { value: v }, t)));
  const look = (v) => {
    view = v;
    scene.look(v);
    mode.value = scene.mode;
  };
  const drags = [['turn3d', 'Turn', false], ['move3d', 'Move', true]].map(([i, label, v]) => button({ icon: i, label: `${label} it by dragging`, onclick: () => { moves = v; tell(); } }));
  const tell = () => drags.forEach((b, i) => b.setAttribute('aria-pressed', String(moves === !!i)));
  tell();
  const bar = h('div', { class: 'player-bar model-bar' },
    data.views.length > 1 && h('select', { class: 'model-views', 'aria-label': 'View', title: 'The views that are stored with the model', onchange: (e) => { look(data.views[e.target.value]); if (view.less.length) toast(`This view is shown without ${sentence(view.less)}.`); } }, data.views.map((v, i) => h('option', { value: i, selected: v === view }, v.name || `View ${i + 1}`))),
    mode, ...drags,
    button({ icon: 'plus', label: 'Nearer', onclick: () => scene.zoom(0.8) }),
    button({ icon: 'minus', label: 'Farther away', onclick: () => scene.zoom(1.25) }),
    button({ icon: 'reset3d', label: 'Show it as at first', onclick: () => look(view) }),
    button({ icon: 'close', label: 'Close the 3D model', onclick: close }));
  box.append(bar);
  bar.scrollIntoView({ block: 'nearest' });

  const held = new Map();
  canvas.addEventListener('pointerdown', (e) => {
    canvas.setPointerCapture(e.pointerId);
    held.set(e.pointerId, [e.clientX, e.clientY]);
    canvas.focus({ preventScroll: true });
    e.preventDefault();
  });
  canvas.addEventListener('pointermove', (e) => {
    const from = held.get(e.pointerId);
    if (!from) return;
    const to = [e.clientX, e.clientY];
    const other = [...held].find(([id]) => id !== e.pointerId)?.[1];
    held.set(e.pointerId, to);
    // Two fingers move it, and enlarge it by their distance.
    if (other) scene.zoom(Math.max(1, Math.hypot(from[0] - other[0], from[1] - other[1])) / Math.max(1, Math.hypot(to[0] - other[0], to[1] - other[1])));
    const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
    if (other || moves !== e.shiftKey || e.buttons & 6) scene.move(dx, dy); else scene.turn(dx, dy);
  });
  for (const end of ['pointerup', 'pointercancel']) canvas.addEventListener(end, (e) => held.delete(e.pointerId));
  canvas.addEventListener('contextmenu', (e) => e.preventDefault());
  canvas.addEventListener('wheel', (e) => {
    e.preventDefault();
    e.stopPropagation();
    scene.zoom(Math.exp(Math.max(-120, Math.min(120, e.deltaY * (e.deltaMode ? 16 : 1))) * 0.002));
  }, { passive: false });
  const keys = { ArrowLeft: [-20, 0], ArrowRight: [20, 0], ArrowUp: [0, -20], ArrowDown: [0, 20] };
  canvas.addEventListener('keydown', (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (keys[e.key]) scene[e.shiftKey ? 'move' : 'turn'](...keys[e.key]);
    else if (e.key === '+' || e.key === '=') scene.zoom(0.8);
    else if (e.key === '-') scene.zoom(1.25);
    else if (e.key === 'Home') look(view);
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  canvas.addEventListener('webglcontextlost', () => { if (shown === now) { close(); toast('The 3D model was closed, because the computer needed its graphics memory.'); } });
  canvas.focus({ preventScroll: true });
  look(view);
  const less = [...data.missing, ...(view?.less ?? [])];
  if (less.length) toast(`This 3D model is shown without ${sentence(less)}.`);
}

addDecorator(async (pv, ok) => {
  if (!['select', 'hand'].includes(S.tool)) return;
  const all = await S.doc.get('models', pv.i);
  if (!ok()) return;
  const old = [...pv.over.querySelectorAll('.model-spot')];
  const held = old.indexOf(document.activeElement);
  old.forEach((el) => el.remove());
  const mine = all.map((m) => h('button', { type: 'button', class: 'media-spot model-spot', 'aria-label': `Open the 3D model${m.about ? `: ${m.about}` : ''}`, title: m.closed ? 'A 3D model that cannot be opened here' : 'A 3D model. Click it to turn it.', style: area(m.rect), onpointerdown: (e) => e.stopPropagation(), onclick: safely(() => open(pv, m)) }, h('span', {}, icon('model3d'), '3D')));
  pv.over.prepend(...mine);
  if (held >= 0) mine[held]?.focus({ preventScroll: true });
});

addEventListener('keydown', (e) => {
  if (e.key !== 'Escape' || !shown || document.querySelector('dialog[open], :popover-open')) return;
  e.preventDefault();
  close();
}, true);
on('active', close);
on('tool', close);
on('changed', (doc) => { if (shown?.doc === doc) close(); });
// It is drawn again as sharp as the page is large now.
on('zoom', () => shown?.scene?.draw());
