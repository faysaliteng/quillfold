// Stamps: words in a frame, own pictures, and small marks for checking.
import { put, usual } from '../../comment.js';
import { feature } from '../../features.js';
import { call, pickFiles } from '../../host.js';
import { S, css, hint, numberBox, refreshBar, setTool, swatch, tools } from '../../tools.js';
import { askForm, button, fileName, h, on, prefs, report, safely, svg } from '../../ui.js';
import { usualRows } from './looks.js';
import { check, row } from './parts.js';
import { askName } from './talk.js';

const DESIGNS = [
  { title: 'APPROVED', color: [34, 120, 60], look: 'frame' },
  { title: 'DRAFT', color: [95, 100, 105], look: 'double' },
  { title: 'CONFIDENTIAL', color: [185, 35, 35], look: 'solid' },
  { title: 'PAID', color: [20, 105, 130], look: 'double' },
  { title: 'FINAL', color: [40, 60, 140], look: 'solid' },
  { title: 'FOR REVIEW', color: [200, 100, 20], look: 'frame' },
];
let own = prefs.get('stamps', []);
let pictures = prefs.get('stamp-pictures', []);
/** What a click puts on the page: ['design' | 'own' | 'picture', number]. */
let chosen = ['design', 0];
let dated = prefs.get('stamp-date', true);
let named = prefs.get('stamp-name', false);
let wide = prefs.get('stamp-width', 120);
on('settings', () => { dated = prefs.get('stamp-date', true); named = prefs.get('stamp-name', false); });
const current = () => ({ design: DESIGNS, own, picture: pictures })[chosen[0]][chosen[1]] ?? DESIGNS[0];
const line = () => [named && prefs.get('author', ''), dated && new Date().toLocaleDateString(undefined, { dateStyle: 'medium' })].filter(Boolean).join(', ');

/** A stamp as it will look, for the choice in the panel. */
function preview(s) {
  if (s.data) return h('img', { src: `data:image/png;base64,${s.data}`, alt: '' });
  return h('span', { class: s.look === 'double' ? 'stamp-face double' : 'stamp-face', style: { color: s.look === 'solid' ? '#fff' : css(s.color), borderColor: css(s.color), background: s.look === 'solid' ? css(s.color) : '' } }, h('b', {}, s.title), line() && h('small', {}, line()));
}
const choice = (kind) => (s, i) => {
  const b = h('button', { type: 'button', class: 'stamp-pick', 'aria-label': s.title, title: s.title, 'aria-pressed': String(chosen[0] === kind && chosen[1] === i), onclick: () => { chosen = [kind, i]; refreshBar(); } }, preview(s));
  return kind === 'design' ? b : h('div', { class: 'stamp-own' }, b, button({ icon: 'close', label: `Remove ${s.title}`, onclick: () => {
    (kind === 'own' ? own : pictures).splice(i, 1);
    keep();
    chosen = ['design', 0];
    refreshBar();
  } }));
};
function keep() { prefs.set('stamps', own); prefs.set('stamp-pictures', pictures); }

const addOwn = safely(async () => {
  const v = await askForm({
    title: 'A stamp of your own', ok: 'Add', fields: [
      { id: 'title', label: 'Words', value: '', placeholder: 'RECEIVED' },
      { id: 'color', label: 'Colour', type: 'color', value: '#22783c' },
      { id: 'look', label: 'Look', type: 'select', value: 'frame', options: [['frame', 'Frame'], ['double', 'Double frame'], ['solid', 'Filled']] },
    ], check: (x) => (x.title.trim() ? null : 'Type the words of the stamp.'),
  });
  own.push({ title: v.title.trim().slice(0, 60), look: v.look, color: [1, 3, 5].map((i) => parseInt(v.color.slice(i, i + 2), 16)) });
  keep();
  chosen = ['own', own.length - 1];
  refreshBar();
});
const addPicture = safely(async () => {
  const [path] = await pickFiles('picture');
  if (!path) return;
  const { image, w, h: tall } = await call('stamp_picture', { doc: S.doc.id, path });
  pictures.push({ title: fileName(path), data: image, shape: w / tall });
  keep();
  chosen = ['picture', pictures.length - 1];
  refreshBar();
});

tools.stamp = {
  label: 'Stamp', icon: 'stamp', title: 'Puts a stamp such as Approved or Paid on the page', cursor: 'copy',
  panel: () => [
    ['Stamps', [h('div', { class: 'stamps' }, DESIGNS.map(choice('design')))]],
    ['Your own', [h('div', { class: 'stamps' }, own.map(choice('own')), pictures.map(choice('picture'))), button({ icon: 'plus', text: 'Words…', onclick: addOwn }), button({ icon: 'picture', text: 'Picture…', onclick: addPicture })]],
    ['On the stamp', [
      check('Today’s date', dated, (v) => { dated = v; prefs.set('stamp-date', v); refreshBar(); }),
      check('My name', named, safely(async (v) => {
        if (v && !prefs.get('author', '')) await askName();
        named = v && !!prefs.get('author', '');
        prefs.set('stamp-name', named);
        refreshBar();
      })),
      ...usualRows('stamp'),
      row('Width of pictures', numberBox('Width of picture stamps in points', wide, { min: 10, max: 600, step: 5 }, (v) => { wide = v; prefs.set('stamp-width', v); })),
      hint('Click where the stamp should go. With Select, stamps can be moved, resized and deleted.'),
    ]],
  ],
  async press(pv, e, { x, y }) {
    e.preventDefault();
    const s = current();
    try {
      if (s.data) await put(pv, 'add_picture_stamp', { at: [x, y], width: wide, data: s.data, dress: usual('stamp') });
      else await put(pv, 'add_stamp', { at: [x, y], stamp: { title: s.title, line: line(), color: s.color, look: s.look }, dress: usual('stamp') });
    } catch (err) { report(err); }
  },
};

// ---- Small marks. The engine draws the same strokes.

const TICKS = {
  check: ['Check', 'M3 11L8 16 17 4'], checks: ['Double check', 'M1.5 11L5.5 15.5 12.5 5M8.5 13L11 15.5 18.5 5'], cross: ['Cross', 'M4 4L16 16M16 4L4 16'],
  dot: ['Dot', 'M10 10h.01'], ring: ['Ring', 'M10 2.5a7.5 7.5 0 1 0 .01 0z'], dash: ['Dash', 'M3 10H17'], plus: ['Plus', 'M10 3V17M3 10H17'],
  triangle: ['Triangle', 'M10 3L17.5 16.5 2.5 16.5z'], star: ['Star', 'M10 2L12.3 7.3 18 7.8 13.7 11.6 15 17.2 10 14.2 5 17.2 6.3 11.6 2 7.8 7.7 7.3z'],
  question: ['Question mark', 'M6.5 6.5L7.5 4.2 10 3.2 12.7 4.2 13.5 6.5 12.5 8.7 10.5 10.3 10 12.5M10 16.5h.01'],
};
let tick = prefs.get('tick', 'check');
let ink = prefs.get('tick-color', [200, 40, 40]);
let size = prefs.get('tick-size', 18);
tools.tick = {
  label: 'Tick marks', icon: 'tick', title: 'Checks, crosses, dots and other small marks', cursor: 'copy',
  bar: () => [
    h('div', { class: 'ticks' }, Object.entries(TICKS).map(([k, [name, d]]) => h('button', { type: 'button', title: name, 'aria-label': name, 'aria-pressed': String(k === tick), onclick: () => { tick = k; prefs.set('tick', k); refreshBar(); } },
      svg('svg', { viewBox: '0 0 20 20', class: 'icon', 'aria-hidden': 'true' }, svg('path', { d, 'stroke-width': k === 'dot' ? 9 : 2.4, fill: k === 'star' ? 'currentColor' : 'none' }))))),
    row('Colour', swatch('Colour', ink, (c) => { ink = c; prefs.set('tick-color', c); })),
    row('Size', numberBox('Size in points', size, { min: 4, max: 200, step: 1 }, (v) => { size = v; prefs.set('tick-size', v); })),
    ...usualRows('tick'),
    hint('Click where the mark should go.'),
  ],
  async press(pv, e, { x, y }) {
    e.preventDefault();
    try { await put(pv, 'add_tick', { at: [x, y], tick, size, color: ink, dress: usual('tick') }); } catch (err) { report(err); }
  },
};
const as = (id) => () => setTool(id);
feature({ id: 'stamps', group: 'Comment and mark', title: 'Stamp', text: tools.stamp.title, icon: 'stamp', run: as('stamp'), on: () => S.tool === 'stamp' });
feature({ id: 'ticks', group: 'Comment and mark', title: 'Tick marks', text: tools.tick.title, icon: 'tick', run: as('tick'), on: () => S.tool === 'tick' });
