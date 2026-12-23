// Measuring lengths and areas with a scale. The result stays on the page as a comment.
import { onUsual, put, usual } from '../../comment.js';
import { feature } from '../../features.js';
import { call } from '../../host.js';
import { S, hint, numberBox, refreshBar, setTool, settle, swatch, tools } from '../../tools.js';
import { askForm, button, h, prefs, safely } from '../../ui.js';
import { corners } from './corners.js';
import { usualRows } from './looks.js';
import { pen, row } from './parts.js';

onUsual.measure = (l) => { color = l.color; width = l.width; prefs.set('measure-color', color); prefs.set('measure-width', width); };

const WAYS = {
  distance: ['Distance', 'Drag from one point to the other. Shift keeps to steps of 45 degrees.'],
  path: ['Path length', 'Click along the way. A double click or Enter ends it, Shift keeps to steps of 45 degrees.'],
  area: ['Area', 'Click for each corner. A double click or Enter ends it, Shift keeps to steps of 45 degrees.'],
};
const INCH = { in: 1, cm: 2.54, mm: 25.4, pt: 72 };
let way = 'distance';
let color = prefs.get('measure-color', [200, 40, 40]);
let width = prefs.get('measure-width', 1);
const metric = !/-(US|LR|MM)$/i.test(navigator.language);
let scale = prefs.get('scale', { paper: 1, paper_unit: metric ? 'cm' : 'in', real: 1, real_unit: metric ? 'cm' : 'in' });
let last = '';
/** Set while a known length is drawn to find the scale. */
let finding = false;

const setScale = (s) => { scale = { ...scale, ...s }; prefs.set('scale', scale); refreshBar(); };
const length = (p) => p.slice(1).reduce((n, b, i) => n + Math.hypot(b[0] - p[i][0], b[1] - p[i][1]), 0);
const surface = (p) => Math.abs(p.reduce((n, a, i) => { const b = p[(i + 1) % p.length]; return n + a[0] * b[1] - b[0] * a[1]; }, 0)) / 2;
/** How many points one unit of the page stands for, by page. */
const units = new WeakMap();
/** Reality for each point of the page. */
const factor = (page) => (INCH[scale.paper_unit] / 72) * (scale.real / scale.paper) * (units.get(page) ?? 1);
const say = (page, p) => (way === 'area' ? (p.length > 2 ? `${(surface(p) * factor(page) ** 2).toFixed(2)} ${scale.real_unit}²` : null) : p.length > 1 ? `${(length(p) * factor(page)).toFixed(2)} ${scale.real_unit}` : null);

let on = null;
const collect = corners({
  closed: () => way === 'area' && !finding, need: () => (way === 'area' && !finding ? 3 : 2), most: () => (way === 'distance' || finding ? 2 : Infinity),
  look: () => pen(finding ? [20, 102, 107] : color, width),
  tell: (p) => (finding ? null : say(on, p)),
  async done(pv, points) {
    if (finding) return known(pv, length(points));
    ({ said: last } = await put(pv, 'add_measurement', { measurement: { extent: way, points, color, width, scale }, dress: usual('measure') }));
    refreshBar();
  },
});
async function known(pv, long) {
  finding = false;
  refreshBar();
  const v = await askForm({
    title: 'How long is this line in reality?', ok: 'Use as Scale', fields: [
      { id: 'real', label: 'Length', type: 'number', min: 0, step: 'any', value: '' },
      { id: 'unit', label: 'Unit', value: scale.real_unit },
    ], check: (x) => (!(x.real > 0) ? 'Type a length that is more than zero.' : !x.unit.trim() || x.unit.trim().length > 12 ? 'Type a short unit, such as m or ft.' : null),
  });
  const paper = (long * (units.get(pv.page) ?? 1) * INCH[scale.paper_unit]) / 72;
  setScale({ paper: 1, real: +(v.real / paper).toPrecision(7), real_unit: v.unit.trim() });
}

tools.measure = {
  get label() { return S.tool === 'measure' ? WAYS[way][0] : 'Measure'; }, icon: 'distance', title: 'Measures lengths and areas', cursor: 'crosshair',
  leave: () => { finding = false; },
  panel: () => {
    const unit = (value, change) => h('select', { 'aria-label': 'Unit on paper', onchange: (e) => change(e.target.value) }, Object.keys(INCH).map((u) => h('option', { selected: u === value }, u)));
    const real = h('input', { type: 'text', class: 'unit', 'aria-label': 'Unit in reality', value: scale.real_unit, maxLength: 12, onchange: (e) => { if (e.target.value.trim()) setScale({ real_unit: e.target.value.trim() }); } });
    real.setAttribute('list', 'real-units');
    return [
      ['Scale', [
        h('div', { class: 'scale' }, exact('Length on paper', scale.paper, (v) => setScale({ paper: v })), unit(scale.paper_unit, (v) => setScale({ paper_unit: v })), h('span', {}, 'on paper is'),
          exact('Length in reality', scale.real, (v) => setScale({ real: v })), real, h('span', {}, 'in reality'), h('datalist', { id: 'real-units' }, ['mm', 'cm', 'm', 'km', 'in', 'ft', 'yd', 'mi'].map((u) => h('option', { value: u })))),
        button({ icon: 'scale', text: 'From a known length…', title: 'Draw a line whose real length you know', pressed: finding, onclick: () => { finding = !finding; refreshBar(); } }),
      ]],
      ['Line', [
        row('Colour', swatch('Colour', color, (c) => { color = c; prefs.set('measure-color', c); })),
        row('Line width', numberBox('Line width', width, { min: 0.5, max: 10, step: 0.5 }, (w) => { width = w; prefs.set('measure-width', w); })),
        ...usualRows('measure'),
        hint(finding ? 'Drag along something whose real length you know.' : WAYS[way][1]),
      ]],
      last && ['Last result', [h('output', { class: 'result' }, last)]],
    ].filter(Boolean);
  },
  async press(pv, e, p) {
    on = pv.page;
    e.preventDefault();
    if (!units.has(pv.page)) {
      units.set(pv.page, 1);
      call('page_unit', { doc: S.doc.id, page: pv.i }).then((u) => units.set(pv.page, u), () => {});
    }
    collect(pv, e, p);
  },
};
/** Like numberBox, but shows all digits of a scale. */
const exact = (label, value, change) => h('input', { type: 'number', class: 'number', 'aria-label': label, title: label, value, min: 0, step: 'any', onchange: (e) => { if (+e.target.value > 0) change(+e.target.value); } });

const as = (k) => safely(async () => { if (!(await settle())) return; way = k; finding = false; await setTool('measure'); });
for (const [k, [title]] of Object.entries(WAYS)) feature({ id: `measure-${k}`, group: 'Comment and mark', title, text: { distance: 'Measures the length of a straight line, with a scale.', path: 'Measures the length of a way with corners.', area: 'Measures the area of a shape.' }[k], icon: { distance: 'distance', path: 'pathlength', area: 'surface' }[k], run: as(k), on: () => S.tool === 'measure' && way === k });
