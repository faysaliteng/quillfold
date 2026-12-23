// Shapes with corners: polygon, cloud and open shape. And the highlighted area.
import { addKind, colorOf, lineWidth, onUsual, put, setColor, usual } from '../../comment.js';
import { css, numberBox, swatch } from '../../tools.js';
import { prefs, report } from '../../ui.js';
import { corners } from './corners.js';
import { drag, maybeColor, pen, row } from './parts.js';

let width = prefs.get('shape-width', lineWidth());
let fill = prefs.get('shape-fill', null);
const shape = (k, label, told, closed) => addKind(k, {
  label, hint: told, icon: k,
  press: corners({
    closed: () => closed, need: () => (closed ? 3 : 2),
    look: () => pen(colorOf(k), width, closed && fill ? { fill: css(fill), 'fill-opacity': 0.5 } : {}),
    done: (pv, points) => put(pv, 'add_figure', { shape: { outline: k, points, color: colorOf(k), width, fill: closed ? fill : null }, dress: usual(k) }),
  }),
  bar: () => [
    row('Colour', swatch('Colour', colorOf(k), (c) => setColor(k, c))),
    row('Line width', numberBox('Line width', width, { min: 0.5, max: 30, step: 0.5 }, (w) => { width = w; prefs.set('shape-width', w); })),
    closed && maybeColor('Fill', fill, [255, 240, 170], (c) => { fill = c; prefs.set('shape-fill', c); }),
  ].filter(Boolean),
});
for (const k of ['polygon', 'cloud', 'polyline']) onUsual[k] = (l) => {
  setColor(k, l.color);
  width = l.width;
  prefs.set('shape-width', width);
  if (k !== 'polyline') { fill = l.fill; prefs.set('shape-fill', fill); }
};
const how = 'Click for each corner. A double click or Enter ends it, Backspace takes the last corner back.';
shape('polygon', 'Polygon', how, true);
shape('cloud', 'Cloud', how, true);
shape('polyline', 'Open shape', how, false);

addKind('area', {
  label: 'Area highlight', hint: 'Drag over an area to highlight it, also where there is no text.', icon: 'area',
  press: (pv, e, p) => drag(pv, e, p, (r) => { if (r) put(pv, 'add_annot', { annot: { kind: 'highlight', rects: [r], color: colorOf('highlight') }, dress: usual('highlight') }).catch(report); }, 'frame'),
  bar: () => [row('Colour', swatch('Colour', colorOf('highlight'), (c) => setColor('highlight', c)))],
});
