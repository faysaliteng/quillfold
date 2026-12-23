// Measures in the window how long a person waits. Times are in milliseconds, from the first cause to the picture on the screen.
import { emit } from '/js/ui.js';
import { S, setTool } from '/js/tools.js';
import { showSide } from '/js/side.js';
import { findText } from '/js/find.js';

const frame = () => new Promise((r) => requestAnimationFrame(r));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
/** Waits until something is true in a frame that has been drawn, and tells how long that took. */
async function until(what, get, from = performance.now(), most = 60000) {
  while (!get()) {
    if (performance.now() - from > most) throw new Error(`waited in vain for ${what}`);
    await frame();
  }
  // What was painted in one frame is seen with the next one.
  await frame();
  return performance.now() - from;
}
/** The pages that are in the window now. */
function seen() {
  const v = S.view.el.getBoundingClientRect();
  return [...S.view.mounted.values()].filter((pv) => { const r = pv.el.getBoundingClientRect(); return r.bottom > v.top + 1 && r.top < v.bottom - 1 && r.right > v.left && r.left < v.right; });
}
const shown = () => { const all = seen(); return all.length > 0 && all.every((pv) => pv.have.ver === pv.page.ver); };
/** Every line in the window is as fine as the screen: the page itself, or a picture of the visible part on top of it. */
const isSharp = () => shown() && !S.view.zooming && seen().every((pv) => (pv.sharpClip() ? !pv.blurry() : !pv.loading && !pv.stale()));
/** No picture is being made or wanted any more. */
const calm = () => until('the pictures', () => isSharp() && !seen().some((pv) => pv.stale()) && !S.view.nextPicture() && ![...S.view.mounted.values()].some((pv) => pv.loading)).then(() => pause(150));

/** Watches the frames while something moves. `empty` is the share of frames in which a page in the window had no picture yet. */
async function watch(move) {
  const gaps = [];
  let [on, last, empty, soft, n] = [true, performance.now(), 0, 0, 0];
  const look = () => {
    const now = performance.now();
    gaps.push(now - last);
    last = now;
    n++;
    if (!shown()) empty++;
    else if (!isSharp()) soft++;
    if (on) requestAnimationFrame(look);
  };
  await frame();
  last = performance.now();
  requestAnimationFrame(look);
  await move();
  on = false;
  await frame();
  return { longest: Math.max(...gaps), dropped: gaps.reduce((k, g) => k + Math.max(0, Math.round(g / (1000 / 60)) - 1), 0), empty: Math.round((100 * empty) / n), soft: Math.round((100 * soft) / n) };
}

let ticket = 0;
const works = new Map();
window.robotDone = (id) => { works.get(id)(); works.delete(id); };
const robot = (list) => new Promise((r) => { works.set(++ticket, r); window.robot(JSON.stringify({ id: ticket, list })); });
/** Turns the mouse wheel over the middle of the pages, sixty times a second. */
const wheel = (times, by, held = 0) => {
  const r = S.view.el.getBoundingClientRect();
  return robot(Array.from({ length: times }, () => [['wheel', r.left + r.width / 2, r.top + r.height / 2, by, held], ['wait', 16]]).flat());
};

/** All measures of one file. `copy` is where it is saved. */
export async function measure({ path, copy, word, side = true }) {
  const out = {};
  showSide(null);
  await pause(300);

  // Opening, with the page panel closed.
  const old = S.doc;
  let from = performance.now();
  emit('open-files', [path]);
  out.open = await until('the first page', () => S.doc && S.doc !== old && S.view?.tops && shown(), from);
  await calm();
  const last = S.doc.pages.length - 1;

  // Far away, to a page that nobody has seen.
  if (last > 5) {
    const jumps = [];
    for (const part of [0.5, 0.9, 0.2, 0.7, 0.35]) {
      from = performance.now();
      S.view.goTo(Math.round(last * part));
      jumps.push(await until('the page', isSharp, from));
      await calm();
    }
    out.jump = middle(jumps);
    out.jumpWorst = Math.max(...jumps);
    // Back to where one just was.
    from = performance.now();
    S.view.goTo(Math.round(last * 0.7));
    out.back = await until('the page', isSharp, from);
    await calm();
  }

  // Closer, to the end of the zooming and until every line is sharp.
  const base = S.view.scale;
  for (const [name, to] of [['zoom', 1.5], ['zoomFar', 6]]) {
    from = performance.now();
    S.view.zoomTo(base * to);
    out[name] = await until('the sharp page', isSharp, from);
    await calm();
  }
  if (S.view.el.scrollHeight > S.view.el.clientHeight * 2) {
    const r = await watch(() => wheel(60, 40));
    out.panLongest = r.longest;
    out.panSoft = r.soft;
  }
  S.view.zoomTo(base);
  await calm();

  if (last > 5) {
    S.view.goTo(0);
    await calm();
    const r = await watch(() => wheel(180, 120));
    Object.assign(out, { scrollLongest: r.longest, scrollDropped: r.dropped, scrollEmpty: r.empty });
    from = performance.now();
    out.scrollSharp = await until('the end of scrolling', isSharp, from);
    await calm();
  }
  const z = await watch(async () => { await wheel(30, -10, 2); await wheel(30, 10, 2); });
  Object.assign(out, { zoomLongest: z.longest, zoomDropped: z.dropped });
  await calm();

  if (side && last > 5) {
    from = performance.now();
    showSide('pages');
    const first = () => { const box = document.querySelector('.thumbs').getBoundingClientRect(); return [...document.querySelectorAll('#side .thumb')].slice(0, 400).filter((t) => { const r = t.getBoundingClientRect(); return r.top < box.bottom && r.bottom > box.top; }); };
    out.panel = await until('the small pages', () => { const all = first(); return all.length > 0 && all.every((t) => t.item.ver >= 0); }, from);
    showSide(null);
    await calm();
  }

  if (word) {
    showSide('find');
    await pause(100);
    const said = () => document.querySelector('#side .count').textContent;
    // All pages, for words that are not there, and again for others. The work of the engine is measured by itself as well:
    // the second time it is so short that the rest is only the drawing of the window, which takes long on some computers.
    for (const [name, text] of [['find', 'qqqqq'], ['findAgain', 'zzzzz']]) {
      findText('');
      await until('an empty search', () => !said());
      performance.clearResourceTimings();
      from = performance.now();
      findText(text);
      out[name] = await until('the end of the search', () => /Nothing/.test(said()), from);
      const asked = performance.getEntriesByType('resource').filter((e) => e.name.endsWith('/api/find'));
      if (!asked.length) throw new Error('the engine was not asked');
      out[`${name}Work`] = asked.reduce((n, e) => n + e.duration, 0);
      await calm();
    }
    showSide(null);
    await calm();
  }

  // A small change, and saving it.
  const at = S.view.current ?? 0;
  const pv = () => S.view.mounted.get(S.doc.pages[at]);
  const edits = [];
  for (let n = 0; n < 3; n++) {
    from = performance.now();
    await S.doc.run('add_annot', { page: at, annot: { kind: 'highlight', rects: [{ x: 60, y: 60 + 20 * n, w: 120, h: 14 }], color: [255, 226, 110], text: '' } }, { pages: [at] });
    edits.push(await until('the change', () => pv().have.ver === pv().page.ver, from));
    await calm();
  }
  out.edit = middle(edits);
  if (word) {
    // The text has changed, so it is read again. This is how long it takes to see the first of what was found.
    showSide('find');
    await pause(100);
    from = performance.now();
    findText(word);
    out.findFirst = await until('what was found', () => / of /.test(document.querySelector('#side .count').textContent), from);
    await until('all', () => new RegExp(` of ${Math.floor((last + 1) / 50)}$`).test(document.querySelector('#side .count').textContent));
    showSide(null);
    await calm();
  }
  from = performance.now();
  await S.doc.save(copy);
  out.save = performance.now() - from;
  await calm();
  return out;
}
const middle = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];

/** Closes the file without asking. */
export async function shut() {
  await setTool('select');
  S.doc.info.dirty = false;
  const { doc } = S;
  emit('command', 'close');
  await until('the file to close', () => S.doc !== doc);
}
