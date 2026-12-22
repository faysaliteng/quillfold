// Redaction: areas are marked first, then their content is removed for good.
import { makeBox } from './box.js';
import { clearSelection, selectedAreas, selectionActions } from './text.js';
import { S, addDecorator, hint, redecorate, refreshBar, setTool, tools } from './tools.js';
import { button, dialog, h, plural, safely, toast } from './ui.js';

/** Marked areas, kept with the page they belong to. */
const marks = new WeakMap();
const marked = () => S.doc.pages.map((p, i) => [i, marks.get(p) ?? []]).filter(([, r]) => r.length);
export function mark(page, rects) {
  marks.set(page, [...(marks.get(page) ?? []), ...rects]);
  redecorate();
  refreshBar();
}

selectionActions.push({ icon: 'redact', label: 'Redact', run: async () => {
  for (const [pv, rects] of selectedAreas()) mark(pv.page, rects);
  clearSelection();
  await setTool('redact');
} });

addDecorator((pv) => {
  if (S.tool !== 'redact') return;
  pv.over.replaceChildren(...(marks.get(pv.page) ?? []).map((rect) => {
    const change = (to) => { marks.set(pv.page, marks.get(pv.page).flatMap((r) => (r === rect ? to : r))); redecorate(); refreshBar(); };
    return makeBox(pv, rect, { class: 'redaction', label: 'Area to redact. Delete removes the mark.', resize: true, move: async (to) => change([to]), remove: () => change([]) });
  }));
});

const plain = (text) => text.replace(/\s+/g, '');
const touch = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
/** The upright lines of a page that none of the areas touch, to check that redaction leaves them alone. */
const linesOutside = async (page, rects) => (await S.doc.get('blocks', page)).filter((b) => !b.angle).flatMap((b) => b.lines).filter((l) => !rects.some((r) => touch(r, l.rect))).map((l) => l.text);

const apply = safely(async () => {
  const all = marked();
  const n = all.reduce((k, [, r]) => k + r.length, 0);
  const ok = await dialog({
    title: `Remove what is under ${plural(n, 'marked area')}?`,
    body: ['The text and pictures under the marked areas are taken out of the document and replaced by black boxes. After you save, nobody can get them back from the saved file.', 'You can undo this until you close the document. Copies you saved earlier are not changed. The document’s title, bookmarks and attachments are not checked.'],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Remove Permanently', value: 'ok', danger: true }],
  });
  if (!ok) return;
  const before = await Promise.all(all.map(([i, rects]) => linesOutside(i, rects)));
  await S.doc.run('redact', { marks: Object.fromEntries(all) }, { pages: all.map(([i]) => i) });
  clear();
  const after = await Promise.all(all.map(async ([i]) => plain((await linesOutside(i, [])).join(''))));
  const lost = before.flatMap((lines, k) => lines.filter((t) => !after[k].includes(plain(t))));
  if (lost.length) toast(`Text that was not marked is gone too, for example “${lost[0].trim().slice(0, 60)}”. Undo brings it back.`, 'error');
  else toast('Redacted. Save the document to make it final.');
});
function clear() {
  for (const p of S.doc.pages) marks.delete(p);
  redecorate();
  refreshBar();
}

tools.redact = {
  label: 'Redact', icon: 'redact', title: 'Remove content for good', cursor: 'crosshair',
  bar: () => {
    const n = marked().reduce((k, [, r]) => k + r.length, 0);
    return [
      button({ text: 'Apply redaction…', class: 'danger', disabled: !n, onclick: apply }),
      button({ text: 'Clear marks', disabled: !n, onclick: clear }),
      hint(n ? `${plural(n, 'area')} marked. Nothing is removed until you apply.` : 'Drag over what should be removed. Nothing is removed until you apply.'),
    ];
  },
  press(pv, e, a) {
    e.preventDefault();
    const el = h('div', { class: 'redaction draft' });
    pv.live.append(el);
    let r = null;
    const move = (m) => {
      const b = pv.toPoint(m.clientX, m.clientY);
      r = { x: Math.max(0, Math.min(a.x, b.x)), y: Math.max(0, Math.min(a.y, b.y)) };
      r.w = Math.min(pv.page.w, Math.max(a.x, b.x)) - r.x;
      r.h = Math.min(pv.page.h, Math.max(a.y, b.y)) - r.y;
      Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', () => {
      removeEventListener('pointermove', move);
      el.remove();
      if (r && r.w > 2 && r.h > 2) mark(pv.page, [r]);
    }, { once: true });
  },
};
