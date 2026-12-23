// The scrolling page view. Only pages near the visible part exist, and pictures come from the engine by priority.
import { call } from './host.js';
import { clamp, emit, h, mod, prefs } from './ui.js';

const GAP = 14;
/** The space between two pages side by side. */
const BETWEEN = 6;
const PAD = 24;
/** Larger pages are drawn coarser, with a sharp picture of the visible part on top. */
const MAX_PIXELS = 16e6;
/** Pictures of pages that took longer than this to draw are kept for some time after the page has left the window. */
const SLOW = 80;
const KEPT_PIXELS = 24e6;
/** Browsers cannot lay out boxes much taller than this. */
const MAX_HEIGHT = 3e7;
export const FULL_SIZE = 96 / 72;

// ---- Pictures of pages. Every free slot asks again what matters most, so nothing outdated is ever queued.

const sources = [];
let busy = 0;
/** Adds a function that returns the next picture to make (as an async function), or nothing. */
export const addSource = (next) => sources.push(next);
export function pump() {
  while (busy < 2) {
    let job;
    for (const next of sources) if ((job = next())) break;
    // What is not in the window yet leaves room for what may come into it.
    if (!job || (busy && job.ahead)) return;
    busy++;
    job().finally(() => { busy--; pump(); });
  }
}

/** `without` lists paragraphs that are left out, `bare` leaves out all comments. */
export async function picture(doc, page, scale, clip = null, without = null, bare = false) {
  const buf = await call('render', { doc: doc.id, page, scale, clip, without, ...(bare && { bare }), ...(prefs.get('thin-lines', false) && { thin: true }) });
  const n = buf.byteLength - 8;
  const size = new DataView(buf, n);
  return new ImageData(new Uint8ClampedArray(buf, 0, n), size.getUint32(0, true), size.getUint32(4, true));
}
export function paint(canvas, img) {
  canvas.width = img.width;
  canvas.height = img.height;
  canvas.getContext('2d').putImageData(img, 0, 0);
}

// ---- One page on screen

class PageView {
  constructor(view, page) {
    this.view = view;
    this.page = page;
    this.base = h('canvas', { class: 'base' });
    this.sharp = h('canvas', { class: 'sharp', hidden: true });
    // Everything in `pt` is laid out in points and scaled as a whole, so zooming only changes one number.
    this.text = h('div', { class: 'text' });
    this.marks = h('div', { class: 'marks' });
    this.form = h('div', { class: 'form' });
    this.over = h('div', { class: 'over' });
    /** Things being worked on. They stay until whoever put them there takes them away. */
    this.live = h('div', { class: 'live' });
    this.pt = h('div', { class: 'pt' }, this.text, this.marks, this.form, this.over, this.live);
    this.el = h('div', { class: 'page' }, this.base, this.sharp, this.pt);
    this.waiting = [];
    this.have = { ver: -1, scale: 0 };
  }
  get i() { return this.view.doc.pages.indexOf(this.page); }

  /** Shows the picture that was kept when the page was last here, if it still is right. */
  recall() {
    const old = this.view.kept.get(this.page);
    if (!old) return;
    this.view.kept.delete(this.page);
    if (old.have.ver !== this.page.ver) return;
    this.base.replaceWith(old.base);
    Object.assign(this, old);
    if (!this.view.plain) emit('decorate', this);
  }
  place(left, top) {
    const { w, h: hh } = this.page;
    const s = this.view.scale;
    const { turned } = this.view;
    // A turned page turns about its middle, so one that lies on its side starts elsewhere.
    const off = turned % 2 ? ((hh - w) * s) / 2 : 0;
    Object.assign(this.el.style, { left: `${left + off}px`, top: `${top - off}px`, width: `${w * s}px`, height: `${hh * s}px`, transform: turned ? `rotate(${turned * 90}deg)` : '' });
    Object.assign(this.pt.style, { width: `${w}px`, height: `${hh}px` });
  }
  /** The point of the page under a place on the screen. */
  toPoint(clientX, clientY) {
    const r = this.el.getBoundingClientRect();
    const [x, y] = [(clientX - r.left) / this.view.scale, (clientY - r.top) / this.view.scale];
    const { w, h: hh } = this.page;
    return [{ x, y }, { x: y, y: hh - x }, { x: w - x, y: hh - y }, { x: w - y, y: x }][this.view.turned];
  }
  /** Where a point of the page is on the screen. */
  toScreen(px, py) {
    const r = this.el.getBoundingClientRect();
    const { x, y } = this.view.placeOf(this.i, { x: px, y: py, w: 0, h: 0 });
    return { x: r.left + x * this.view.scale, y: r.top + y * this.view.scale };
  }
  /** The part of the page under a part of the screen. */
  toRect(r) {
    const a = this.toPoint(r.left, r.top);
    const b = this.toPoint(r.left + r.width, r.top + r.height);
    return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
  }
  /** How far the pointer went on the page between two events. */
  way(from, to) {
    const [a, b] = [this.toPoint(from.clientX, from.clientY), this.toPoint(to.clientX, to.clientY)];
    return [b.x - a.x, b.y - a.y];
  }

  get fullScale() { return this.view.scale * (window.devicePixelRatio || 1); }
  get wantScale() { return Math.min(this.fullScale, Math.sqrt(MAX_PIXELS / (this.page.w * this.page.h))); }
  stale() {
    if (this.loading || this.failed === this.page.ver) return false;
    if (this.have.ver !== this.page.ver) return true;
    return !this.view.zooming && Math.abs(this.have.scale / this.wantScale - 1) > 0.001;
  }
  async render() {
    const { page } = this;
    const { ver } = page;
    const scale = this.wantScale;
    const began = performance.now();
    this.loading = true;
    try {
      const img = await picture(this.view.doc, this.i, scale, null, null, this.view.bare);
      if (!this.el.isConnected || ver !== page.ver) return;
      paint(this.base, img);
      this.slow = performance.now() - began > SLOW;
      const changed = this.have.ver !== ver;
      this.have = { ver, scale };
      if (changed) {
        this.sharp.hidden = true;
        if (!this.view.plain) emit('decorate', this);
        this.waiting.splice(0).forEach((f) => f());
      }
    } catch (e) {
      this.failed = ver;
      this.el.dataset.error = e.message;
      this.waiting.splice(0).forEach((f) => f());
    } finally {
      this.loading = false;
    }
  }
  /** Resolves once the page shows its latest revision (or is no longer on screen). */
  painted() {
    return this.have.ver === this.page.ver || !this.el.isConnected ? Promise.resolve() : new Promise((f) => this.waiting.push(f));
  }

  /** The visible part in pixels of the full-size page, if the whole page is too big to be drawn sharp. */
  sharpClip() {
    const s = this.fullScale;
    if (s <= this.wantScale * 1.001) return null;
    const v = this.view.el.getBoundingClientRect();
    const r = this.el.getBoundingClientRect();
    const [left, top, right, bottom] = [Math.max(v.left, r.left), Math.max(v.top, r.top), Math.min(v.right, r.right), Math.min(v.bottom, r.bottom)];
    if (right <= left || bottom <= top) return null;
    const c = this.toRect({ left, top, width: right - left, height: bottom - top });
    return [Math.floor(c.x * s), Math.floor(c.y * s), Math.ceil(c.w * s), Math.ceil(c.h * s)];
  }
  blurry() {
    const c = this.sharpClip();
    if (!c) { this.sharp.hidden = true; return false; }
    const b = this.sharpHave;
    return !(b && !this.sharp.hidden && b.ver === this.page.ver && b.scale === this.fullScale && c[0] >= b.clip[0] && c[1] >= b.clip[1] && c[0] + c[2] <= b.clip[0] + b.clip[2] && c[1] + c[3] <= b.clip[1] + b.clip[3]);
  }
  async renderSharp() {
    const { page } = this;
    const { ver } = page;
    const scale = this.fullScale;
    const [x, y, w, hh] = this.sharpClip();
    // Some room around it, so that small movements need no new picture.
    const [mx, my] = [Math.round(w * 0.15), Math.round(hh * 0.15)];
    const clip = [x - mx, y - my, w + 2 * mx, hh + 2 * my];
    this.loading = true;
    try {
      const img = await picture(this.view.doc, this.i, scale, clip, null, this.view.bare);
      if (ver !== page.ver || scale !== this.fullScale) return;
      paint(this.sharp, img);
      const pc = (v, of) => `${(v / (of * scale)) * 100}%`;
      Object.assign(this.sharp.style, { left: pc(clip[0], page.w), top: pc(clip[1], page.h), width: pc(clip[2], page.w), height: pc(clip[3], page.h) });
      this.sharp.hidden = false;
      this.sharpHave = { ver, scale, clip };
    } catch (e) {
      console.error(e);
      this.failed = ver;
    } finally {
      this.loading = false;
    }
  }

  /** The most common colour just outside `rect`. */
  background(rect) {
    const k = this.base.width / this.page.w;
    const [x, y, w, hh] = [rect.x - 2, rect.y - 2, rect.w + 4, rect.h + 4].map((v) => Math.round(v * k));
    const ctx = h('canvas', { width: w, height: hh }).getContext('2d', { willReadFrequently: true });
    ctx.drawImage(this.base, -x, -y);
    const count = new Map();
    for (const [a, b, c, d] of [[0, 0, w, 1], [0, hh - 1, w, 1], [0, 0, 1, hh], [w - 1, 0, 1, hh]]) {
      const px = ctx.getImageData(a, b, c, d).data;
      for (let i = 0; i < px.length; i += 4) {
        if (!px[i + 3]) continue;
        const c = `rgb(${px[i]}, ${px[i + 1]}, ${px[i + 2]})`;
        count.set(c, (count.get(c) ?? 0) + 1);
      }
    }
    return [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? '#fff';
  }
  /** A copy of part of the page picture, to drag around. */
  snapshot(r) {
    const k = this.base.width / this.page.w;
    const c = h('canvas', { class: 'snapshot', width: Math.max(1, Math.round(r.w * k)), height: Math.max(1, Math.round(r.h * k)) });
    c.getContext('2d').drawImage(this.base, -Math.round(r.x * k), -Math.round(r.y * k));
    return c;
  }
}

// ---- The scrolling area of one document

export class View {
  /** A `plain` view only shows the pages: no text to select, no fields, no tools. */
  constructor(doc, plain = false) {
    this.doc = doc;
    this.plain = plain;
    /** Quarter turns to the right, for looking only. */
    this.turned = 0;
    this.scale = FULL_SIZE;
    const fit = plain ? 'width' : prefs.get('open-fit', 'width');
    this.fit = fit === 'full' ? null : fit;
    Object.assign(this, { spread: 'one', paged: false }, plain ? {} : prefs.get('layout', {}));
    this.mounted = new Map();
    this.kept = new Map();
    this.body = h('div', { class: 'body' });
    this.el = h('div', { class: 'view', tabIndex: 0, 'aria-label': 'Pages' }, this.body);
    this.el.addEventListener('scroll', () => this.queue(), { passive: true });
    this.el.addEventListener('wheel', (e) => this.#wheel(e), { passive: false });
    this.el.addEventListener('keydown', (e) => {
      const by = { ArrowRight: 1, PageDown: 1, ArrowLeft: -1, PageUp: -1 }[e.key];
      if (!by || !this.paged || e.target !== this.el || mod(e)) return;
      e.preventDefault();
      this.turn(by);
    });
    // WebKit reports a trackpad pinch this way, other browsers as a wheel with ctrl.
    this.el.addEventListener('gesturestart', (e) => { e.preventDefault(); this.pinch = this.scale; });
    this.el.addEventListener('gesturechange', (e) => { e.preventDefault(); this.zoomTo(this.pinch * e.scale, e.clientX, e.clientY); });
    this.el.addEventListener('gestureend', (e) => e.preventDefault());
    new ResizeObserver(() => this.el.clientWidth && (this.fit ? this.applyFit() : this.layout())).observe(this.el);
  }
  #wheel(e) {
    if (!e.ctrlKey) {
      // One page at a time: scrolling past the end turns the page, once for each push.
      const { scrollTop, clientHeight, scrollHeight } = this.el;
      const past = e.deltaY > 0 ? scrollTop + clientHeight >= scrollHeight - 1 : scrollTop <= 0;
      const still = e.timeStamp - (this.pushed ?? 0) > 250;
      this.pushed = e.timeStamp;
      if (!this.paged || !past || !still || Math.abs(e.deltaY) < 4) return;
      e.preventDefault();
      if (this.turn(Math.sign(e.deltaY)) && e.deltaY < 0) this.el.scrollTop = this.el.scrollHeight;
      return;
    }
    e.preventDefault();
    this.zoomTo(this.scale * Math.exp(-clamp(e.deltaY, -25, 25) * 0.01), e.clientX, e.clientY);
  }

  /** The pages in rows of one or two, as lists of page numbers. */
  #rows() {
    const rows = [];
    const n = this.doc.pages.length;
    for (let i = 0; i < n; i += rows.at(-1).length) rows.push(this.spread === 'one' || i + 1 === n || (this.spread === 'cover' && !i) ? [i] : [i, i + 1]);
    return rows;
  }
  /** The size of a page as it is shown, in points. */
  size(i) {
    const { w, h: hh } = this.doc.pages[i];
    return this.turned % 2 ? { w: hh, h: w } : { w, h: hh };
  }
  /** Where a part of a page is on the page as it is shown. */
  placeOf(i, { x, y, w, h: hh }) {
    const p = this.doc.pages[i];
    return [{ x, y, w, h: hh }, { x: p.h - y - hh, y: x, w: hh, h: w }, { x: p.w - x - w, y: p.h - y - hh, w, h: hh }, { x: y, y: p.w - x - w, w: hh, h: w }][this.turned];
  }
  /** Shows the comments, or the pages without them. Only for looking: the document stays as it is. */
  showNotes(yes) {
    if (!this.bare === yes) return;
    this.bare = !yes;
    for (const p of this.doc.pages) p.ver++;
    this.update();
    emit('notes-shown', yes);
  }
  /** Turns what is shown, and leaves the document alone. */
  turnView(by) {
    const now = this.current ?? 0;
    this.turned = (this.turned + by + 4) % 4;
    this.layout();
    if (this.fit) this.applyFit();
    this.goTo(now, null, true);
  }
  #width(row) { return row.reduce((n, i) => n + this.size(i).w, 0); }
  /** Changes how pages are laid out: `spread` is one, two or cover, `paged` shows one row at a time. */
  arrange({ spread = this.spread, paged = this.paged }) {
    const now = this.current ?? 0;
    Object.assign(this, { spread, paged });
    this.layout();
    if (this.fit) this.applyFit();
    this.goTo(now, null, true);
  }

  layout() {
    const s = this.scale;
    const { pages } = this.doc;
    this.rows = this.#rows();
    if (this.paged) this.rows = [this.rows.find((r) => r.includes(clamp(this.current ?? 0, 0, pages.length - 1)))];
    const wide = (r) => this.#width(r) * s + (r.length - 1) * BETWEEN;
    const tall = (r) => Math.max(...r.map((i) => this.size(i).h)) * s;
    const width = Math.max(this.el.clientWidth, Math.max(...this.rows.map(wide)) + 2 * PAD);
    let y = this.paged ? Math.max(GAP, (this.el.clientHeight - tall(this.rows[0])) / 2) : GAP;
    this.tops = [];
    this.lefts = [];
    this.rowTops = this.rows.map((r) => {
      let x = (width - wide(r)) / 2;
      // A cover stands on the right, where it opens.
      if (this.spread === 'cover' && r[0] === 0) x = Math.max(PAD, (width + BETWEEN) / 2);
      for (const i of r) { this.tops[i] = y; this.lefts[i] = x; x += this.size(i).w * s + BETWEEN; }
      const top = y;
      y += tall(r) + GAP;
      return top;
    });
    Object.assign(this.body.style, { width: `${width}px`, height: `${y}px` });
    this.el.style.setProperty('--s', s);
    for (const [page, pv] of this.mounted) {
      const i = pages.indexOf(page);
      if (this.tops[i] == null) this.#unmount(page, pv);
      else pv.place(this.lefts[i], this.tops[i]);
    }
    this.queue();
  }
  #unmount(page, pv) {
    pv.el.remove();
    pv.waiting.splice(0).forEach((f) => f());
    this.mounted.delete(page);
    if (!pv.slow || pv.have.ver !== page.ver) return;
    this.kept.set(page, { base: pv.base, have: pv.have, slow: true });
    let room = KEPT_PIXELS;
    for (const [old, { base }] of [...this.kept].reverse()) if ((room -= base.width * base.height) < 0) this.kept.delete(old);
  }
  /** The number of the last row that starts above `y`. */
  #rowAt(y) {
    let [lo, hi] = [0, this.rowTops.length - 1];
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (this.rowTops[mid] <= y) lo = mid; else hi = mid - 1;
    }
    return lo;
  }
  /** The page at a place of the scrolling area. */
  pageAt(y, x = 0) {
    const row = this.rows[this.#rowAt(y)];
    return row.findLast((i) => this.lefts[i] <= x) ?? row[0];
  }

  queue() {
    this.frame ??= requestAnimationFrame(() => { this.frame = null; this.update(); });
  }
  update() {
    const { scrollTop: top, clientHeight: height } = this.el;
    if (!height || !this.tops) return;
    if (top !== this.wasAt) this.way = Math.sign(top - (this.wasAt ?? 0));
    this.wasAt = top;
    const { pages } = this.doc;
    const [first, last] = [this.rows[this.#rowAt(top - height)][0], this.rows[this.#rowAt(top + 2 * height)].at(-1)];
    const sel = getSelection();
    const inUse = (pv) => pv.live.childElementCount || pv.el.contains(document.activeElement) || (!sel.isCollapsed && sel.containsNode(pv.el, true));
    for (const [page, pv] of this.mounted) {
      const i = pages.indexOf(page);
      if ((i < first || i > last) && !inUse(pv)) this.#unmount(page, pv);
    }
    for (let i = first; i <= last; i++) {
      if (this.mounted.has(pages[i])) continue;
      const pv = new PageView(this, pages[i]);
      this.mounted.set(pages[i], pv);
      pv.el.setAttribute('aria-label', `Page ${i + 1}`);
      pv.place(this.lefts[i], this.tops[i]);
      this.body.append(pv.el);
      pv.recall();
    }
    // Of two pages side by side, the one that was asked for counts.
    const row = this.rows[this.#rowAt(top + height / 3)];
    const now = row.includes(this.asked) ? this.asked : row[0];
    if (now !== this.current) { this.current = now; emit('page', this); }
    emit('scrolled');
    pump();
  }
  nextPicture() {
    const { scrollTop: top, clientHeight: height } = this.el;
    const mid = top + height / 2;
    // The distance from the middle. What lies behind when scrolling counts as further away.
    const far = (pv) => {
      const [above, below] = [mid - pv.el.offsetTop - pv.el.offsetHeight, pv.el.offsetTop - mid];
      return Math.max(above * (this.way > 0 ? 3 : 1), below * (this.way < 0 ? 3 : 1), 0);
    };
    const inside = (pv) => pv.el.offsetTop < top + height && pv.el.offsetTop + pv.el.offsetHeight > top;
    const near = [...this.mounted.values()].map((pv) => [far(pv), pv]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
    const blurry = !this.zooming && near.find((pv) => !pv.loading && pv.failed !== pv.page.ver && pv.blurry());
    // A page that is only too coarse is made sharp first where it can be seen.
    if (blurry && blurry.have.ver === blurry.page.ver) return () => blurry.renderSharp();
    const stale = near.find((pv) => pv.stale());
    if (stale) return Object.assign(() => stale.render(), { ahead: !inside(stale) });
    return blurry && (() => blurry.renderSharp());
  }

  /** Zooms while keeping the point at (x, y) on screen where it is. */
  zoomTo(scale, x, y, fit = null) {
    const r = this.el.getBoundingClientRect();
    x ??= r.left + r.width / 2;
    y ??= r.top + r.height / 2;
    const [ox, oy] = [x - r.left, y - r.top];
    const total = this.doc.pages.reduce((n, p, k) => n + this.size(k).h, 0);
    const old = this.scale;
    const i = this.tops ? this.pageAt(this.el.scrollTop + oy, this.el.scrollLeft + ox) : 0;
    const at = this.tops && { x: (this.el.scrollLeft + ox - this.lefts[i]) / old, y: (this.el.scrollTop + oy - this.tops[i]) / old };
    this.fit = fit;
    this.scale = clamp(scale, 0.1 * FULL_SIZE, Math.min(64 * FULL_SIZE, MAX_HEIGHT / total));
    this.layout();
    if (at) {
      this.el.scrollLeft = this.lefts[i] + at.x * this.scale - ox;
      this.el.scrollTop = this.tops[i] + at.y * this.scale - oy;
    }
    // Old pictures are stretched until the zooming stops.
    clearTimeout(this.zooming);
    this.zooming = setTimeout(() => { this.zooming = null; pump(); }, 140);
    emit('zoom', this);
  }
  applyFit(fit = this.fit) {
    const rows = this.#rows();
    const room = this.el.clientWidth - 2 * PAD - (this.spread === 'one' ? 0 : BETWEEN);
    const row = rows.find((r) => r.includes(this.current ?? 0)) ?? rows[0];
    const byWidth = room / Math.max(...rows.map((r) => this.#width(r)));
    const scale = fit === 'width' ? Math.min(byWidth, 2.5 * FULL_SIZE) : Math.min((this.el.clientHeight - 2 * GAP) / Math.max(...row.map((i) => this.size(i).h)), room / this.#width(row));
    const top = this.tops && this.el.scrollTop < 2 * GAP;
    this.zoomTo(scale, undefined, undefined, fit);
    if (top) this.el.scrollTop = 0;
    if (fit === 'page' && this.current != null) this.goTo(this.current, null, true);
  }

  /** Scrolls to the top of a page, or just far enough to show a part of it. `quiet`: this is no jump that somebody may want to take back. */
  goTo(i, rect, quiet) {
    if (!quiet) emit('jump', this);
    const s = this.scale;
    const { el } = this;
    this.asked = i;
    if (!this.tops) this.layout();
    if (this.tops[i] == null) { this.current = i; this.layout(); el.scrollTop = 0; emit('page', this); }
    if (!rect) { el.scrollTop = this.tops[i] - GAP; return this.update(); }
    rect = this.placeOf(i, rect);
    const [x, y] = [this.lefts[i] + rect.x * s, this.tops[i] + rect.y * s];
    if (y < el.scrollTop + 60 || y + rect.h * s > el.scrollTop + el.clientHeight - 60) el.scrollTop = y - el.clientHeight / 3;
    if (x < el.scrollLeft + 20 || x + rect.w * s > el.scrollLeft + el.clientWidth - 20) el.scrollLeft = x - el.clientWidth / 3;
    this.update();
  }
  /** Goes to the next or the previous row of pages. */
  turn(by) {
    // Unfinished work would be lost with its page.
    if (this.paged && [...this.mounted.values()].some((pv) => pv.live.childElementCount)) return false;
    const rows = this.#rows();
    const to = rows[rows.findIndex((r) => r.includes(this.current ?? 0)) + by];
    this.el.dataset.way = by < 0 ? 'back' : 'on';
    if (to) this.goTo(to[0], null, true);
    return !!to;
  }
  /** The page in the middle of the screen, and the point of it that is in the middle. */
  middle() {
    const r = this.el.getBoundingClientRect();
    const i = this.pageAt(this.el.scrollTop + r.height / 2, this.el.scrollLeft + r.width / 2);
    const pv = this.mounted.get(this.doc.pages[i]);
    const { x, y } = pv.toPoint(r.left + r.width / 2, r.top + r.height / 2);
    return { pv, x: clamp(x, 0, pv.page.w), y: clamp(y, 0, pv.page.h) };
  }
}
