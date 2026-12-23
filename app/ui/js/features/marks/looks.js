// How comments look: colour, fill, opacity, lines, ends, letters and note pictures, for those that are there and for new ones.
import { cardParts, dots, keep, moreBar, onUsual, setColor, setLineWidth, setUsual, usual } from '../../comment.js';
import { call } from '../../host.js';
import { S, numberBox, refreshBar, swatch } from '../../tools.js';
import { button, emit, h, prefs, report, toast } from '../../ui.js';
import { check, choose, maybeColor, row } from './parts.js';

const DASHES = [['solid', 'Solid'], ['dashed', 'Dashed'], ['long', 'Long dashes'], ['dotted', 'Dotted'], ['mixed', 'Dash and dot'], ['cloud', 'Cloud']];
const TIPS = [['None', 'Nothing'], ['OpenArrow', 'Open arrow'], ['ClosedArrow', 'Full arrow'], ['ROpenArrow', 'Open arrow, turned round'], ['RClosedArrow', 'Full arrow, turned round'], ['Butt', 'Bar'], ['Slash', 'Slanted bar'], ['Square', 'Square'], ['Circle', 'Circle'], ['Diamond', 'Diamond']];
const PICTURES = [['Note', 'Page'], ['Comment', 'Speech bubble'], ['Help', 'Question'], ['Key', 'Key'], ['Insert', 'Arrowhead'], ['NewParagraph', 'New paragraph'], ['Paragraph', 'Paragraph'], ['Check', 'Check mark'], ['Cross', 'Cross'], ['Star', 'Star']];
export const FAMILIES = [['', 'Helvetica'], ['Times New Roman', 'Times'], ['Courier New', 'Courier'], ['Arial', 'Arial'], ['Georgia', 'Georgia'], ['Verdana', 'Verdana']];

/** The controls for the parts of a look that are there. `change` gets the part that was changed. */
function controls(now, change, cloud) {
  const has = (k) => now[k] !== undefined;
  const families = has('family') && !FAMILIES.some(([v]) => v === now.family) ? [...FAMILIES, [now.family, now.family]] : FAMILIES;
  return [
    has('family') && choose('Font', families, now.family, (family) => change({ family })),
    has('size') && row('Size', numberBox('Size of the letters', now.size, { min: 4, max: 200, step: 1 }, (size) => change({ size }))),
    has('bold') && check('Bold', now.bold, (bold) => change({ bold })),
    has('border') && maybeColor('Frame', now.border, [210, 45, 45], (border) => change({ border })),
    has('fill') && maybeColor('Fill', now.fill, [255, 240, 170], (fill) => change({ fill })),
    has('width') && row('Line width', numberBox('Line width', now.width, { min: 0.5, max: 30, step: 0.5 }, (width) => change({ width }))),
    has('dash') && choose('Line', DASHES.filter(([v]) => cloud || v !== 'cloud' || now.dash === v), now.dash, (dash) => change({ dash })),
    has('start') && choose('Start', TIPS, now.start, (start) => change({ start })),
    has('end') && choose('End', TIPS, now.end, (end) => change({ end })),
    has('opacity') && opacityRow(now.opacity, (opacity) => change({ opacity })),
    has('icon') && h('div', { class: 'note-pictures', role: 'group', 'aria-label': 'Picture of the note' }, PICTURES.map(([v, text]) => button({ icon: `note${v}`, label: text, pressed: v === now.icon, onclick: () => change({ icon: v }) }))),
  ].filter(Boolean);
}
const opacityRow = (v, change) => row('Opacity, %', numberBox('Opacity in percent', v * 100, { min: 5, max: 100, step: 5 }, (n) => change(n / 100)));

// ---- Comments that are there

const CLOSED = ['square', 'circle', 'polygon'];
/** The tool that makes comments like this one. */
const toolOf = (a, l) => ({ callout: 'freetext', cloud: 'cloud', polyline: 'polyline', distance: 'measure', path: 'measure', area: 'measure', replace: 'replace' }[a.variant]
  ?? { ink: 'pen', line: [l.start, l.end].some((t) => t && t !== 'None') ? 'arrow' : 'line' }[a.kind] ?? a.kind);
/** What is left out of what is remembered, because new comments look like that anyway. */
const PLAIN = { opacity: 1, dash: 'solid', fill: null, icon: 'Note' };
const spare = (o) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, v === PLAIN[k] ? undefined : v]));

cardParts.push((pv, list, { ids }) => {
  const el = h('div', { class: 'looks' });
  fill(el, pv, list, ids).catch((e) => { if (el.isConnected) report(e); });
  return el;
});
async function fill(el, pv, list, ids) {
  const all = await S.doc.get('annots', pv.i);
  // The second mark of a suggestion to replace words goes along.
  const mine = all.filter((b) => ids.includes(b.id) || (b.variant === 'part' && ids.includes(b.reply_to)));
  const looks = await call('looks', { doc: S.doc.id, page: pv.i, ids: mine.map((b) => b.id) });
  const now = {};
  for (const l of looks) for (const [k, v] of Object.entries(l)) if (!(k in now)) now[k] = v;
  const change = (look) => keep(pv, ids, () => S.doc.run('set_looks', { page: pv.i, ids: mine.map((b) => b.id), look }, { pages: [pv.i] })).catch(report);
  const more = controls(now, change, list.every((b) => CLOSED.includes(b.kind) && b.variant !== 'polyline'));
  const remember = () => {
    for (const [i, a] of mine.entries()) if (a.variant !== 'part') makeUsual(toolOf(a, looks[i]), looks[i]);
    refreshBar();
    toast('New comments of this kind look like this from now on.');
  };
  el.replaceChildren(
    h('div', { class: 'row' }, now.color && [dots(list[0].kind, now.color, (color) => change({ color })), swatch('Another colour', now.color, (color) => change({ color }))], h('span', { class: 'space' }), button({ icon: 'copy', label: 'Copy', onclick: () => emit('copy-comments', false) })),
    h('details', { open: prefs.get('look-open', false), ontoggle: (e) => { prefs.set('look-open', e.target.open); emit('scrolled'); } }, h('summary', {}, 'Look'), h('div', { class: 'props-items' }, more,
      !list.some((a) => a.kind === 'file' || a.kind === 'stamp') && button({ icon: 'keep', text: 'Make this the usual look', onclick: remember }))),
  );
  emit('scrolled');
}
function makeUsual(k, l) {
  if (onUsual[k]) onUsual[k](l, k);
  else {
    setColor(k, l.color);
    if (l.width != null) setLineWidth(l.width);
  }
  const { opacity, dash, start, end, fill, icon } = l;
  const own = ['polygon', 'cloud', 'freetext', 'measure', 'polyline'].includes(k);
  if (k !== 'replace') setUsual(k, spare({ opacity, dash: k === 'cloud' || k === 'measure' ? undefined : dash, start, end, icon, ...(!own && { fill }) }));
}

// ---- New ones

const SAME = { textbox: 'freetext', callout: 'freetext', area: 'highlight' };
const LINES = ['pen', 'line', 'arrow', 'square', 'circle', 'polygon', 'polyline', 'freetext'];
/** The controls for what new comments of a kind look like, below those that a tool has of its own. */
export function usualRows(kind) {
  const k = SAME[kind] ?? kind;
  if (['eraser', 'replace'].includes(k)) return [];
  const is = usual(k) ?? {};
  const now = { opacity: is.opacity ?? 1 };
  if (LINES.includes(k)) now.dash = is.dash ?? 'solid';
  if (['line', 'arrow', 'polyline'].includes(k)) Object.assign(now, { start: is.start ?? 'None', end: is.end ?? (k === 'arrow' ? 'OpenArrow' : 'None') });
  if (['square', 'circle'].includes(k)) now.fill = is.fill ?? null;
  if (k === 'note') now.icon = is.icon ?? 'Note';
  return controls(now, (look) => { setUsual(k, spare(look)); if (look.icon) refreshBar(); }, CLOSED.includes(k));
}
moreBar.push(usualRows);
