// Barcodes: the settings of a barcode field, and the tool that draws a plain barcode on a page.
import { feature } from '../features.js';
import { S, hint, refreshBar, setTool, tools } from '../tools.js';
import { clamp, h, prefs, safely } from '../ui.js';
import { follow, setRect } from './forms-kit.js';

export const CODES = [['qr', 'QR code'], ['pdf417', 'PDF417'], ['datamatrix', 'Data Matrix'], ['code128', 'Code 128'], ['code39', 'Code 39'], ['ean13', 'EAN-13']];
/** What goes into each kind. */
const TAKES = {
  qr: 'Takes any text, up to about 2,900 letters. Phones read it.',
  pdf417: 'Takes any text, up to about 1,000 letters. Often used on forms and tickets.',
  datamatrix: 'Takes any text, up to about 1,500 letters. Good for very small labels.',
  code128: 'Takes plain letters, digits and signs without accents. Good for short numbers.',
  code39: 'Takes capital letters, digits, spaces and - . $ / + %.',
  ean13: 'Takes 12 or 13 digits, as on goods in shops. The last one is a check digit.',
};
const LEVELS = { qr: ['Low, 7%', 'Medium, 15%', 'High, 25%', 'Highest, 30%'], pdf417: [...Array(9).keys()].map((i) => `Level ${i}`) };
const ROWS = ['code128', 'code39', 'ean13'];
export const START = { code: 'qr', from: 'text', text: 'https://example.com', of: [], layout: 'lines', ecc: null, words: true };

/** The rows that say what a barcode is. `save` gets the changed parts. */
function kindRows(b, save, { row, choice }) {
  return [
    row('Kind', choice('bar-code', CODES, b.code, (v) => save({ code: v, ecc: null }))),
    LEVELS[b.code] && row('Damage it stands', choice('bar-ecc', [['', 'Chosen by itself'], ...LEVELS[b.code].map((t, i) => [String(i), t])], b.ecc == null ? '' : String(b.ecc), (v) => save({ ecc: v === '' ? null : +v }))),
    ROWS.includes(b.code) && h('label', { class: 'prop check' }, h('input', { type: 'checkbox', dataset: { id: 'bar-words' }, checked: b.words, onchange: (e) => save({ words: e.target.checked }) }), h('span', {}, 'Show the text below the bars')),
    h('p', { class: 'small' }, TAKES[b.code]),
  ].filter(Boolean);
}
/** The settings of a barcode field. `names` are the fields that it can show. */
export function barcodePart(f, names, set, { part, row, wide, area, choice }) {
  const b = f.barcode;
  if (b.from === 'other') return part('Barcode', h('p', { class: 'small' }, 'Another program made this barcode. It is shown as it was made, and does not change when the form is filled in here.'));
  const save = (what) => set({ barcode: { ...b, ...what } });
  const out = [
    ...kindRows(b, save, { row, choice }),
    row('Holds', choice('bar-from', [['text', 'A text'], ['fields', 'What is in fields']], b.from, (v) => save({ from: v }))),
  ];
  if (b.from === 'text') out.push(wide('Text', area('bar-text', b.text, (v) => save({ text: v }), { rows: 3 })));
  else {
    if (!names.length) out.push(h('p', { class: 'small' }, 'There are no other fields yet.'));
    out.push(h('div', { class: 'picks' }, names.map((n) => h('label', { class: 'prop check' }, h('input', { type: 'checkbox', dataset: { id: `bar ${n}` }, checked: b.of.includes(n), onchange: (e) => save({ of: e.target.checked ? [...b.of, n] : b.of.filter((x) => x !== n) }) }), h('span', {}, n)))));
    if (b.of.length > 1) {
      out.push(row('Written as', choice('bar-layout', [['lines', 'One line for each'], ['named', 'Name: value'], ['table', 'A table with tabs']], b.layout, (v) => save({ layout: v }))),
        h('p', { class: 'small' }, `In this order: ${b.of.join(', ')}.`));
    }
    out.push(h('p', { class: 'small' }, 'It changes while the form is filled in with Quillfold. Other programs show it as it was last saved, but do not change it.'));
  }
  if (b.problem) out.push(h('p', { class: 'trouble', role: 'status' }, b.problem));
  return part('Barcode', out);
}

// ---- Plain barcodes on a page

const T = { ...START, ...prefs.get('barcode', {}), from: 'text', of: [] };
const SHAPE = { qr: 1, datamatrix: 1, pdf417: 3, code128: 3, code39: 4, ean13: 1.5 };

tools.barcode = {
  label: 'Barcode', icon: 'fieldBarcode', title: 'Draw a barcode on the page',
  panel: () => {
    const save = (what) => { Object.assign(T, what); const { code, text, ecc, words } = T; prefs.set('barcode', { code, text, ecc, words }); refreshBar(); };
    const row = (label, el) => h('label', { class: 'prop' }, h('span', {}, label), el);
    const choice = (id, options, value, change) => h('select', { dataset: { id }, 'aria-label': id === 'bar-code' ? 'Kind of barcode' : 'Damage it stands', onchange: (e) => change(e.target.value) }, options.map(([v, t]) => h('option', { value: v, selected: v === value }, t)));
    return [['Barcode', [h('div', { class: 'barcode-tool' }, h('label', { class: 'prop tall' }, h('span', {}, 'Text'), h('textarea', { rows: 3, 'aria-label': 'Text of the barcode', value: T.text, onchange: (e) => save({ text: e.target.value }) })), ...kindRows(T, save, { row, choice }),
      h('p', { class: 'small' }, 'It becomes part of the page and always says the same. For one that follows what is filled in, add a barcode field on the Form tab.')),
    hint('Drag a frame where the barcode should go, or click for one of the usual size.')]]];
  },
  press(pv, e, a) {
    e.preventDefault();
    document.activeElement?.blur();
    const el = h('div', { class: 'draft-field' });
    pv.live.append(el);
    let r = null;
    follow((m) => {
      const b = pv.toPoint(m.clientX, m.clientY);
      const [x, y] = [clamp(b.x, 0, pv.page.w), clamp(b.y, 0, pv.page.h)];
      r = { x: Math.min(a.x, x), y: Math.min(a.y, y), w: Math.abs(x - a.x), h: Math.abs(y - a.y) };
      setRect(el, r);
    }, safely(async (u) => {
      el.remove();
      if (u.type !== 'pointerup') return;
      if (!r || r.w * pv.view.scale < 6 || r.h * pv.view.scale < 6) {
        const [w, hh] = SHAPE[T.code] === 1 ? [110, 110] : [70 * SHAPE[T.code], 70];
        r = { x: clamp(a.x, 0, Math.max(0, pv.page.w - w)), y: clamp(a.y, 0, Math.max(0, pv.page.h - hh)), w, h: hh };
      }
      await S.doc.run('add_barcode', { page: pv.i, rect: r, barcode: { ...T }, ink: [0, 0, 0] }, { pages: [pv.i] });
    }));
  },
};
feature({ id: 'barcode', group: 'Edit', title: 'Barcode', text: 'Draws a QR code or another barcode on the page.', icon: 'fieldBarcode', run: () => setTool('barcode'), on: () => S.tool === 'barcode' });
