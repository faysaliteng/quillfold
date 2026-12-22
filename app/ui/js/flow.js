// Text that runs on from one box into the next one, which may stand on another page. When one box changes, lines move on or come back.
import { call } from './host.js';
import { Layout, loadFonts, known, plain } from './layout.js';
import { S } from './tools.js';

/** Lines of different boxes are told apart by their numbers: each box has this many for itself. */
const EACH = 100000;
/** Room that stays free at the lower end of a page. */
export const FOOT = 36;
const number = () => crypto.getRandomValues(new Uint32Array(1))[0] >>> 1;

async function sheetOf(page, ids) {
  const s = await call('sheet', { doc: S.doc.id, page, ids, have: known() });
  await loadFonts(s.fonts);
  return s;
}
/** A box with its text. `layout` is given if it is open in the editor. */
async function fill(box, n, layout) {
  const sheet = box.ids.length ? box.sheet ?? await sheetOf(box.page, box.ids) : null;
  let l = layout;
  if (!l && sheet) l = Layout.from(sheet);
  if (!l) { l = Layout.empty(plain({}), box.w, true); l.pars = []; l.y = 0; }
  l = l.copy();
  l.shift(n * EACH);
  Object.assign(l, { id: box.id, noted: true, fixed: true, flows: [box.flow, n] });
  const at = sheet ? { x: sheet.origin[0], y: sheet.origin[1] } : { x: box.x, y: box.y };
  return Object.assign(box, { n, sheet, at, layout: l, rows: sheet?.lines.length ?? 0, angle: sheet?.angle ?? 0 });
}

/** The boxes that belong together with a text that is open, or null if it stands alone. */
export async function chain(e) {
  const { flows } = e.layout;
  if (!flows || e.ids.length !== 1) return null;
  const boxes = await call('flow_boxes', { doc: S.doc.id, flow: flows[0] });
  const me = boxes.findIndex((b) => b.page === e.pv.i && b.ids.includes(e.ids[0]));
  return me < 0 || boxes.length < 2 ? null : { flow: flows[0], boxes, me };
}

/** Lets text run through the boxes from one of them on. Boxes are read when they are needed. */
async function pour(boxes, k) {
  const get = async (i) => (boxes[i].layout ? boxes[i] : fill(boxes[i], i));
  const known = async (i) => { const b = await get(i); b.was ??= b.layout.print; return b; };
  for (; k < boxes.length - 1; k++) {
    const b = await known(k);
    const L = b.layout;
    const other = (o) => Math.abs(o.layout.w - L.w) > 0.5;
    // Whatever has room here comes from the boxes behind.
    let m = k + 1;
    for (; m < boxes.length && (!L.pars.length || L.place().at(-1).y <= b.h); m++) {
      const o = await known(m);
      if (!o.layout.pars.length) continue;
      L.add(o.layout.pars, other(o));
      o.layout.pars = [];
    }
    if (!k && L.pars.length) L.pars[0].cont = false;
    const rest = L.pars.length ? L.part(L.within(b.h)) : [];
    const next = await known(k + 1);
    if (rest.length) {
      const own = next.layout.pars;
      next.layout.pars = [];
      next.layout.add(rest, other(next));
      if (own.length) next.layout.add(own);
    }
    if (boxes.slice(k + 1).every((o) => !o.layout || o.layout.print === o.was)) break;
  }
}
/** What the engine has to write: the boxes that are not as they were. */
function steps(boxes) {
  return boxes.filter((b) => b.layout && (b.layout.print !== b.was || b.force)).map((b) => {
    const lines = b.layout.lines();
    const first = new Map(b.rows ? [[b.n, 0]] : []);
    let count = b.rows;
    const from = [];
    const to = (at) => {
      if (!at) return at;
      const n = Math.floor(at[0] / EACH);
      if (!first.has(n)) { const o = boxes[n]; first.set(n, count); count += o.rows; from.push([o.page, o.ids]); }
      return [first.get(n) + (at[0] % EACH), at[1]];
    };
    for (const l of lines) for (const p of [...l.pieces, ...l.mark]) Object.assign(p, { at: to(p.at), like: to(p.like) });
    return { page: b.page, ids: b.ids, lines: { origin: [b.at.x, b.at.y], lines, shift: [b.shift?.x ?? 0, b.shift?.y ?? 0] }, from };
  }).filter((s) => s.ids.length || s.lines.lines.length);
}
const places = (boxes) => boxes.map((b, nth) => {
  const at = b.layout ? { x: b.at.x + b.layout.x + (b.shift?.x ?? 0), y: b.at.y + (b.shift?.y ?? 0), w: b.layout.w } : { x: b.x, y: b.y, w: b.w };
  return { id: b.id, nth, page: b.page, h: b.h, ...at };
});
async function write(flow, boxes, more = {}) {
  const list = steps(boxes);
  const { add = null, ...args } = more;
  await S.doc.run('flow_text', { flow: { flow, add, steps: list, boxes: places(boxes) }, ...args }, add == null ? { pages: [...new Set(list.map((s) => s.page))] } : null);
  return list.map((s) => s.page);
}
/** Whether the text of the last box goes beyond the end of its page. */
const over = (b) => !!b.layout?.pars.length && b.layout.place().at(-1).y > b.h + 1;

/** Applies an open text and lets the boxes behind it follow. Returns where the last box was, if it has changed too. */
export async function finishChain(e, { flow, boxes, me }) {
  boxes[me].sheet = e.sheet;
  await fill(boxes[me], me, e.layout);
  // Without words there is not even an empty line.
  if (!e.layout.text().trim()) boxes[me].layout.pars = [];
  Object.assign(boxes[me], { shift: e.shift, force: true, was: '' });
  await pour(boxes, Math.max(0, me - 1));
  const last = boxes.at(-1);
  const was = me < boxes.length - 1 && last.ids.length ? (await S.doc.get('blocks', last.page))[last.ids[0]]?.rect : null;
  const pages = await write(flow, boxes, { join: e.join });
  return was && pages.includes(last.page) ? { i: last.page, was } : null;
}

/** Links boxes of different pages. What is in them stays where it is until something changes. */
export async function link(list) {
  const flow = number();
  const boxes = [];
  for (const [n, { page, ids, w }] of list.entries()) {
    const b = await fill({ flow, page, ids, id: number() }, n);
    b.layout.w = Math.max(b.layout.w, w ?? 0);
    if (Math.abs(b.angle) > 1) throw new Error('Only text that stands upright on the page can be linked.');
    const rows = b.layout.place();
    b.h = n === list.length - 1 ? roomBelow(S.doc.pages[page], b.at.y, rows.at(-1).y) : rows.at(-1).y;
    b.layout.pars.forEach((p) => Object.assign(p, { cont: false, more: false, auto: false }));
    boxes.push(Object.assign(b, { force: true }));
  }
  await write(flow, boxes);
}
/** Lets the boxes of a flow stand for themselves again. The words stay where they are. */
export async function unlink(flow) {
  const boxes = await call('flow_boxes', { doc: S.doc.id, flow });
  for (const [n, b] of boxes.entries()) {
    await fill(b, n);
    b.layout.flows = null;
    b.force = b.ids.length > 0;
  }
  const list = steps(boxes);
  await S.doc.run('flow_text', { flow: { flow, steps: list, boxes: [] } }, { pages: list.map((s) => s.page) });
}

const roomBelow = (page, y, least = 0) => Math.max(least, page.h - FOOT - y);
/**
 * Runs on over the end of a page, onto a new one. `texts` are the paragraphs, the first of them the last box of a flow or one that stood alone:
 * {id, lines, dy}, with how far each has to move down for the one before it. `end` is where the last line may be, and `top` where the first one of the new page is.
 */
export async function carryOn({ page, texts, flow, end, top }) {
  const boxes = flow ? await call('flow_boxes', { doc: S.doc.id, flow }) : [{ flow: number(), id: number(), page }];
  flow = boxes[0].flow;
  const n = boxes.length - 1;
  boxes[n].ids = texts.map((t) => t.id);
  const last = await fill(boxes[n], n);
  let row = 0;
  const starts = new Map(texts.map((t, i) => { const at = row; row += t.lines; return [at, t.dy - (texts[i - 1]?.dy ?? 0)]; }));
  row = 0;
  for (const p of last.layout.pars) { if (row && starts.has(row)) p.lines[0].dy += starts.get(row); row += p.lines.length; }
  last.force = true;
  last.h = Math.max(0, end - last.at.y);
  let added = 0;
  do {
    const p = S.doc.pages[page];
    const b = { flow, id: number(), page: page + ++added, ids: [], x: last.at.x + last.layout.x, y: top, w: last.layout.w, h: Math.max(0, p.h - FOOT - top), fresh: true };
    boxes.push(b);
    await fill(b, boxes.length - 1);
    await pour(boxes, boxes.length - 2);
  } while (over(boxes.at(-1)) && added < 50);
  for (const b of boxes) if (b.page > page && !b.fresh) b.page += added;
  await write(flow, boxes, { add: [page + 1, added], join: true });
  return page + 1;
}
