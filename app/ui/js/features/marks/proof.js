// Marks of proofreaders: insert this, replace this. And the eraser for drawings.
import { addKind, colorOf, newCard, put, setColor } from '../../comment.js';
import { clearSelection, measure, nearest, selectedAreas, selectionActions } from '../../text.js';
import { S, hint, numberBox, swatch } from '../../tools.js';
import { prefs, report, svg, toast } from '../../ui.js';
import { follow, pathOf, row, sheet } from './parts.js';

const tint = (k) => row('Colour', swatch('Colour', colorOf(k), (c) => setColor(k, c)));

function replaceSelection() {
  const areas = selectedAreas();
  if (!areas.length) return;
  if (areas.length > 1) return toast('Select text on one page only.', 'error');
  const [pv, rects] = areas[0];
  const words = getSelection().toString().trim();
  clearSelection();
  newCard(pv, rects.at(-1), {
    title: 'Replace with', by: `Instead of “${words.length > 60 ? `${words.slice(0, 60)}…` : words}”`, hint: 'What should stand there', ok: 'Suggest',
    submit: (text) => put(pv, 'suggest_replace', { rects, text, color: colorOf('replace') }),
  });
}
addKind('replace', {
  label: 'Replace', hint: 'Select the text that should be replaced.', icon: 'replace', text: true,
  selected: replaceSelection, bar: () => [tint('replace'), hint('Select the text that should be replaced. It is struck out, and the new words go into a comment.')],
});
selectionActions.push({ icon: 'replace', label: 'Suggest other words', more: true, run: replaceSelection });

addKind('caret', {
  label: 'Insert', hint: 'Click between two letters, where text is missing.', icon: 'caret', text: true,
  bar: () => [tint('caret'), hint('Click between two letters, where text is missing.')],
  press(pv, e) {
    const spot = nearest(e.clientX, e.clientY);
    const span = spot?.[0].parentElement;
    if (!span || !pv.text.contains(span)) return toast('There is no text here to add to.');
    const { cx, cy, length, height, angle } = span.box;
    const wide = (n) => measure(span.line, spot[0].data.slice(0, n)).width;
    const along = (wide(spot[1]) / wide(spot[0].length) - 0.5) * length;
    const down = height * 0.42;
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    const at = [cx + along * c - down * s, cy + along * s + down * c];
    const tall = span.line.size;
    newCard(pv, { x: at[0] - 4, y: at[1] - tall, w: 8, h: tall }, { title: 'Insert here', hint: 'What should be added', ok: 'Suggest', submit: (text) => put(pv, 'suggest_insert', { at, tall, text, color: colorOf('caret') }) });
  },
});

let size = prefs.get('eraser', 10);
addKind('eraser', {
  label: 'Eraser', hint: 'Rub over drawings of the pen to remove parts of them.', icon: 'eraser', cursor: 'crosshair',
  bar: () => [row('Size', numberBox('Size of the eraser', size, { min: 2, max: 100, step: 1 }, (v) => { size = v; prefs.set('eraser', v); })), hint('Rub over drawings of the pen to remove parts of them.')],
  press(pv, e, p) {
    e.preventDefault();
    const along = [[p.x, p.y]];
    const trail = svg('path', { class: 'rubber', 'stroke-width': size });
    const el = sheet(pv, trail);
    pv.live.append(el);
    const show = () => trail.setAttribute('d', `${pathOf(along)}l0.01 0`);
    show();
    follow((m) => {
      for (const c of m.getCoalescedEvents?.() ?? [m]) {
        const q = pv.toPoint(c.clientX, c.clientY);
        if (Math.hypot(q.x - along.at(-1)[0], q.y - along.at(-1)[1]) > 0.7) along.push([q.x, q.y]);
      }
      show();
    }, async () => {
      try {
        const ink = (await S.doc.get('annots', pv.i)).some((a) => a.kind === 'ink');
        if (!ink) toast('There are no drawings of the pen on this page.');
        // Nothing is changed when nothing was hit, so that there is no empty step to undo.
        else { await S.doc.run('erase_ink', { page: pv.i, along, radius: size / 2 }, { pages: [pv.i] }); await pv.painted(); }
      } catch (err) { report(err); } finally { el.remove(); }
    });
  },
});
