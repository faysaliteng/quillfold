// Editing a paragraph where it stands on the page. Every word keeps its look while the text changes around it.
// The browser only types: what the text is, where lines end and how it is undone is decided here.
import { call } from './host.js';
import { chain, finishChain } from './flow.js';
import { Layout, SIGNS, dress, family, known, loadFonts, look, plain, trimmed, widen, width } from './layout.js';
import { S, refreshBar, setUnfinished, tools } from './tools.js';
import { CANCELLED, clamp, h, mod, on, prefs, report, toast } from './ui.js';
import { paint, picture } from './view.js';

/** The editor that is open, if any. */
export let editor = null;
export const LINKED = 'The text of this box runs on in another one. Unlink them first, under “Link and join text”.';
export const newStyle = () => prefs.get('text-style', { family: 'Helvetica', size: 12, color: [0, 0, 0], bold: false, italic: false });
/** What was copied last, with its look. Used when the clipboard still holds the same words. */
let copied = null;

const words = new Intl.Segmenter(undefined, { granularity: 'word' });
const letters = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
const count = (s) => { let n = 0; for (const _ of s) n++; return n; };
/** The part of a UTF-16 string that holds the first `n` characters. */
const units = (s, n) => { let u = 0; for (const c of s) { if (!n--) break; u += c.length; } return u; };

// Where the baseline is in a line of the editor, for a text size of 1. Browsers round it for each size, so it is measured.
const bases = new Map();
/** Browsers put lines at whole pixels, so everything is laid out in whole numbers and the rest is a shift. */
const tallness = (big) => Math.max(1, Math.round(big * 1.3));
function baseline(pv, big) {
  if (!bases.has(big)) {
    const mark = h('i', { style: { display: 'inline-block', width: '1px', height: '0' } });
    const line = h('div', { class: 'ln', style: { position: 'absolute', visibility: 'hidden', fontSize: `${big}px`, height: `${tallness(big)}px`, lineHeight: `${tallness(big)}px` } }, mark);
    pv.live.append(line);
    const [top, foot] = [pv.toRect(line.getBoundingClientRect()), pv.toRect(mark.getBoundingClientRect())];
    bases.set(big, foot.y + foot.h - top.y);
    line.remove();
  }
  return bases.get(big);
}
const px = (v) => `${+v.toFixed(3)}px`;
/** Blanks at the end of a line that runs from right to left push it to the right. */
const tail = (r) => {
  if (!r.par.rtl) return 0;
  const end = r.line.chars.slice(trimmed(r.line.chars).length);
  return r.spread == null ? width(end) : width(end, true) + r.spread * end.length;
};
const colour = (c, a = 255) => (a === 255 ? `rgb(${c.slice(0, 3).join(' ')})` : `rgb(${c.slice(0, 3).join(' ')} / ${a / 255})`);

/** Everything that has to be there before a paragraph can be opened: its lines, its letters and the page without it. */
export async function prepare(pv, ids) {
  const [scale, full, clip] = [pv.wantScale, pv.fullScale, pv.sharpClip()];
  const [sheet, under, sharp] = await Promise.all([
    read(pv, ids),
    picture(S.doc, pv.i, scale, null, ids),
    clip && picture(S.doc, pv.i, full, clip, ids),
  ]);
  return { ids, sheet, under, scale, sharp: clip && { img: sharp, clip, full } };
}
/** The lines of paragraphs, with their letters. */
export const read = (pv, ids) => call('sheet', { doc: S.doc.id, page: pv.i, ids, have: known() }).then(async (s) => { await loadFonts(s.fonts); return s; });

export class Editor {
  /**
   * Edits paragraphs that `prepare` has read, or new text at a point: {at, width}.
   * `click` puts the caret under the mouse. `quiet` keeps the page as it looks until `finish`.
   */
  constructor(pv, { ids = [], sheet, under, scale, sharp, at, width: wide }, { click, all, quiet } = {}) {
    Object.assign(this, { pv, ids, sheet, shift: { x: 0, y: 0 }, turn: 0, angle: sheet?.angle ?? 0, past: [], future: [], next: null, quiet });
    this.origin = sheet ? { x: sheet.origin[0], y: sheet.origin[1] } : at;
    this.layout = sheet ? Layout.from(sheet) : Layout.empty(plain(newStyle()), wide ?? Math.max(pv.page.w - at.x - 12, 40), !!wide);
    // Several boxes that become one leave the boxes that they were linked with.
    if (ids.length > 1) this.layout.flows = null;
    this.saved = this.#state();
    this.ed = h('div', { class: 'ed', contentEditable: 'true', spellcheck: true, role: 'textbox', 'aria-multiline': 'true', 'aria-label': sheet ? 'Paragraph text' : 'New text' });
    this.marks = h('div', { class: 'ed-marks', 'aria-hidden': 'true' });
    this.frame = h('div', { class: 'ed-frame' },
      ['n', 'e', 's', 'w'].map((s) => h('i', { class: `grip ${s}`, dataset: { drag: 'move' } })),
      [['west', 'Drag to change the width'], ['east', 'Drag to change the width'], ['turn', 'Drag to turn the text']].map(([k, title]) => h('b', { class: `wknob ${k}`, title, dataset: { drag: k } })));
    this.box = h('div', { class: 'editor' }, this.marks, this.ed, this.frame);
    this.under = under && [h('canvas', { class: 'under' }), h('canvas', { class: 'under', hidden: true })];
    if (under) { paint(this.under[0], under); this.underScale = scale; }
    if (sharp) this.#sharp(sharp);
    this.divs = [];
    if (quiet) return;
    pv.live.append(...(this.under ?? []), this.box);
    this.#place();
    this.#draw();
    this.#listen();
    this.ed.focus({ preventScroll: true });
    if (all) this.select(0, this.layout.length); else this.#caret(click);
    editor = this;
    if (this.layout.flows) this.#linked();
    setUnfinished(() => this.finish());
    refreshBar();
  }

  /** Finds the boxes that this one is linked with, and shows where it ends. */
  #linked() {
    this.through = chain(this);
    this.through.then((c) => {
      if (!c || this.closed) return;
      const { h: tall } = c.boxes[c.me];
      this.foot = h('i', { class: 'ed-foot', title: c.me < c.boxes.length - 1 ? `What does not fit above this line goes on on page ${c.boxes[c.me + 1].page + 1}` : 'The end of the page' });
      this.room = tall;
      this.frame.append(this.foot);
      this.#draw();
    }, report);
  }

  // ---- What is shown

  #place() {
    if (this.quiet) return;
    const { x, y } = { x: this.origin.x + this.shift.x, y: this.origin.y + this.shift.y };
    const m = this.about;
    // It turns around its middle, not around the start of its first line.
    const turn = this.turn ? `translate(${m.x - this.origin.x}px, ${m.y - this.origin.y}px) rotate(${this.turn}deg) translate(${this.origin.x - m.x}px, ${this.origin.y - m.y}px) ` : '';
    this.box.style.transform = `translate(${px(x)}, ${px(y)}) ${turn}rotate(${this.angle}deg)`;
  }
  /** Brings the lines on screen up to date. Lines that already look right are left alone, so that nothing flickers. */
  #draw() {
    if (this.quiet) return;
    const rows = (this.rows = this.layout.place());
    while (this.divs.length > rows.length) this.divs.pop().remove();
    // A single line that runs to the left has room there, which is not part of the box yet.
    const open = this.layout.loose;
    const x0 = Math.min(open ? Infinity : this.layout.x, ...rows.map((r) => r.x));
    const left = Math.floor(x0);
    let bottom = null;
    rows.forEach((r, i) => {
      let div = this.divs[i];
      if (!div) { div = h('div', { class: 'ln' }); this.divs.push(div); this.ed.append(div); }
      const base = baseline(this.pv, r.big);
      const top = r.y - base;
      const tall = tallness(r.big);
      if (bottom === null) { bottom = Math.round(top); this.top = top; Object.assign(this.ed.style, { left: `${left}px`, top: `${bottom}px` }); }
      const gap = Math.round(top - bottom);
      const css = `font-size:${px(r.big)};height:${tall}px;line-height:${tall}px;margin-top:${gap}px;transform:translate(${px(r.x - left - tail(r))}, ${px(top - bottom - gap)});${r.par.rtl ? 'direction:rtl;' : ''}`;
      if (div.css !== css) { div.style.cssText = css; div.css = css; }
      const parts = this.#parts(r);
      if (!this.#shows(div, parts)) {
        div.replaceChildren(...(parts.length ? parts.map((p) => { const s = h('span', { style: p.style }, p.text); s.look = p.key; return s; }) : [h('br')]));
      }
      bottom += gap + tall;
      this.bottom = top + tall;
    });
    this.marks.replaceChildren(...rows.filter((r) => r.mark).map((r) => h('span', { style: { ...this.#style(r.mark.s, r.mark.s.ws), lineHeight: `${tallness(r.mark.s.size)}px`, direction: r.par.rtl ? 'rtl' : 'ltr', transform: `translate(${px(r.mark.x)}, ${px(r.y - baseline(this.pv, r.mark.s.size))})` } }, r.mark.text)));
    // Text that wraps has a box as wide as its lines may get, so that the frame keeps still while typing.
    const wraps = this.layout.fixed || this.layout.pars.some((p) => p.lines.length > 1);
    const right = Math.max(wraps ? this.layout.x + this.layout.w : 0, ...rows.map((r) => r.x + (r.fill ?? width(trimmed(r.line.chars)))), x0 + 14);
    this.edge = { x0, x1: right };
    Object.assign(this.frame.style, { left: px(x0 - 3), top: px(this.top - 1), width: px(right - x0 + 6), height: px(this.bottom - this.top + 2) });
    this.ed.style.minWidth = px(right - x0);
    if (this.foot) this.foot.style.top = px(this.room + 0.3 * (rows.at(-1)?.big ?? 12) - this.top + 1);
  }
  #style(l, ws) {
    const lines = [l.under && 'underline', l.strike && 'line-through'].filter(Boolean).join(' ');
    const rule = l.under ?? l.strike;
    return {
      fontFamily: family(l), fontSize: px(l.size), fontWeight: l.bold ? '700' : '400', fontStyle: l.italic ? 'italic' : 'normal', color: colour(l.color, l.alpha),
      letterSpacing: px(l.ls), wordSpacing: px(ws), ...(l.rise && { position: 'relative', top: px(-l.rise * l.size) }),
      ...(lines && { textDecoration: `${lines} ${colour(rule.color, rule.color[3])} ${px(rule.thick * l.size)}`, textUnderlineOffset: px((-rule.off - rule.thick / 2) * l.size) }),
    };
  }
  #parts(r) {
    const out = [];
    for (const c of r.line.chars) {
      const key = c.s.v + (r.spread ?? '');
      const last = out.at(-1);
      if (last?.key === key) last.text += c.c;
      else out.push({ key, text: c.c, style: this.#style(c.s, r.spread ?? c.s.ws) });
    }
    return out;
  }
  #shows(div, parts) {
    const kids = div.childNodes;
    if (!parts.length) return kids.length === 1 && kids[0].nodeName === 'BR';
    return kids.length === parts.length && parts.every((p, i) => kids[i].look === p.key && kids[i].childNodes.length === 1 && kids[i].firstChild.data === p.text);
  }
  /** Draws the page without this text again, as sharp as the page itself. */
  async sharpen() {
    if (!this.under || this.closed) return;
    const { pv } = this;
    const scale = pv.wantScale;
    const clip = pv.sharpClip();
    const now = `${scale} ${pv.fullScale} ${clip}`;
    if (this.sharpFor === now) return;
    this.sharpFor = now;
    if (Math.abs(this.underScale / scale - 1) > 0.001) {
      const img = await picture(S.doc, pv.i, scale, null, this.ids);
      if (this.closed || this.sharpFor !== now) return;
      paint(this.under[0], img);
      this.underScale = scale;
    }
    if (!clip) { this.under[1].hidden = true; return; }
    const img = await picture(S.doc, pv.i, pv.fullScale, clip, this.ids);
    if (this.closed || this.sharpFor !== now) return;
    this.#sharp({ img, clip, full: pv.fullScale });
  }
  #sharp({ img, clip, full }) {
    const c = this.under[1];
    paint(c, img);
    c.hidden = false;
    Object.assign(c.style, { left: px(clip[0] / full), top: px(clip[1] / full), width: px(clip[2] / full), height: px(clip[3] / full) });
  }

  // ---- The caret

  /** The place in the text of a point in the page's elements. */
  #pos(node, offset) {
    const rows = this.layout.rows();
    if (node === this.ed) return offset < rows.length ? rows[offset].start : this.layout.length;
    let div = node;
    while (div && div.parentNode !== this.ed) div = div.parentNode;
    const i = this.divs.indexOf(div);
    if (i < 0) return this.layout.length;
    const r = document.createRange();
    r.setStart(div, 0);
    r.setEnd(node, offset);
    return rows[i].start + count(r.toString());
  }
  #point(pos) {
    const rows = this.layout.rows();
    let i = rows.findIndex((r) => pos < r.start + r.line.chars.length + (r.last ? 1 : 0));
    if (i < 0) i = rows.length - 1;
    let left = pos - rows[i].start;
    for (const span of this.divs[i].childNodes) {
      const t = span.firstChild;
      if (!t) return [this.divs[i], 0];
      const n = count(t.data);
      if (left <= n) return [t, units(t.data, left)];
      left -= n;
    }
    return [this.divs[i], this.divs[i].childNodes.length];
  }
  /** The chosen places: from, to, and in which direction. */
  get range() {
    const sel = getSelection();
    if (this.quiet || !sel.rangeCount || !this.ed.contains(sel.anchorNode)) return this.kept ?? { a: 0, b: this.layout.length, from: 0, to: this.layout.length };
    const [from, to] = [this.#pos(sel.anchorNode, sel.anchorOffset), this.#pos(sel.focusNode, sel.focusOffset)];
    return (this.kept = { a: Math.min(from, to), b: Math.max(from, to), from, to });
  }
  select(from, to = from) {
    this.kept = { a: Math.min(from, to), b: Math.max(from, to), from, to };
    if (this.quiet) return;
    getSelection().setBaseAndExtent(...this.#point(from), ...this.#point(to));
    this.#reveal();
  }
  /** Scrolls so far that the caret can be seen. */
  #reveal() {
    const sel = getSelection();
    const range = document.createRange();
    range.setStart(sel.focusNode, sel.focusOffset);
    let r = range.getBoundingClientRect();
    if (!r.height) r = (sel.focusNode.nodeType === Node.TEXT_NODE ? sel.focusNode.parentNode : sel.focusNode).getBoundingClientRect();
    const { el } = this.pv.view;
    const v = el.getBoundingClientRect();
    const by = (a, b, c, d) => (a < c + 12 ? a - c - 40 : b > d - 24 ? b - d + 50 : 0);
    el.scrollTop += by(r.top, r.bottom, v.top, v.bottom);
    el.scrollLeft += by(r.left, r.left, v.left, v.right);
  }
  #caret(click) { this.select(click ? this.#at(click) : this.layout.length); }
  /** The place in the text of a point on screen. */
  #at(click) {
    const r = !this.#beside(click) && document.caretRangeFromPoint?.(click.x, click.y);
    return r && this.ed.contains(r.startContainer) ? this.#pos(r.startContainer, r.startOffset) : this.#nearest(click);
  }
  /** Which line is closest to a point on screen, where that is on the page, and where the words of the line are. */
  #line(at) {
    // On the page, so that it does not matter how the view is turned.
    const { x, y } = this.pv.toPoint(at.x, at.y);
    const rects = this.divs.map((d) => this.pv.toRect(d.getBoundingClientRect()));
    const far = (r) => Math.abs(r.y + r.h / 2 - y);
    const i = rects.reduce((best, r, k) => (far(r) < far(rects[best]) ? k : best), 0);
    const range = document.createRange();
    range.selectNodeContents(this.divs[i]);
    return { x, i, rect: rects[i], text: this.pv.toRect(range.getBoundingClientRect()), row: this.layout.rows()[i] };
  }
  /** Whether a point is next to the words of a line that runs to the left. The Mac's web view takes the wrong end there. */
  #beside(at) {
    const { x, text, row } = this.#line(at);
    return row.par.rtl && (x < text.x || x > text.x + text.w);
  }
  /** The place closest to a point on screen. */
  #nearest(at) {
    const { x, rect, text, row } = this.#line(at);
    const end = row.start + (row.last ? row.line.chars.length : trimmed(row.line.chars).length);
    return (row.par.rtl ? x > text.x + text.w / 2 : x < rect.x + 2 / this.pv.view.scale) ? row.start : end;
  }
  /** Chooses text with the mouse in a line that runs to the left. */
  #sweep(e) {
    if (e.button || e.detail !== 1 || e.shiftKey || !this.#line(e).row.par.rtl) return;
    e.preventDefault();
    this.ed.focus({ preventScroll: true });
    const from = this.#at(e);
    this.select(from);
    const move = (m) => this.select(from, this.#at(m));
    const up = () => { removeEventListener('mousemove', move); removeEventListener('mouseup', up); };
    addEventListener('mousemove', move);
    addEventListener('mouseup', up);
  }

  // ---- Changes, each of which can be undone

  #state() { return { layout: this.layout.copy(), range: this.kept, shift: { ...this.shift }, turn: this.turn, about: this.about }; }
  #restore(s) {
    Object.assign(this, { layout: s.layout.copy(), shift: { ...s.shift }, turn: s.turn, about: s.about, next: null });
    this.#place();
    this.#draw();
    this.select(s.range?.from ?? 0, s.range?.to ?? 0);
    refreshBar();
  }
  /** Remembers how it was. The letters of a word are taken back together: `word` tells that a new one begins. */
  #step(kind, word) {
    const now = performance.now();
    const again = kind && this.kind === kind && !word && now - this.when < 1500;
    Object.assign(this, { kind, when: now });
    if (again) return;
    this.past.push(this.#state());
    this.future = [];
    if (this.past.length > 300) this.past.shift();
  }
  history(cmd) {
    const [from, to] = cmd === 'undo' ? [this.past, this.future] : [this.future, this.past];
    const s = from.pop();
    if (!s) return;
    to.push(this.#state());
    this.kind = null;
    this.#restore(s);
  }
  get changed() {
    const a = this.saved;
    // Several boxes that become one are a change, whatever they say.
    return this.ids.length > 1 || JSON.stringify([a.layout.lines(), a.layout.fixed && a.layout.w]) !== JSON.stringify([this.layout.lines(), this.layout.fixed && this.layout.w]) || !!(this.shift.x || this.shift.y || this.turn);
  }

  #typed(text, pos) {
    const n = this.layout.near(pos);
    let s = n.s;
    if (this.next) s = this.next;
    const like = n.at ?? n.like;
    return [...text].map((c) => ({ c, s, like }));
  }
  /** Puts text in the place of what is selected. */
  insert(text, kind = null, range = this.range) {
    this.#step(kind, this.#newWord(text, range.a));
    text = text.replace(/\r\n?|[\u2028\u2029]/g, '\n').replace(/[\t\u00a0]/g, ' ').replace(/[\0-\x09\x0b-\x1f\x7f]/g, '');
    let { a, b } = range;
    const same = copied && copied.text === text && kind === 'paste' ? copied.chars : null;
    const parts = text.split('\n');
    const typed = same ? null : this.#typed(text, b > a ? a + 1 : a);
    let k = 0;
    parts.forEach((part, i) => {
      const n = count(part);
      this.layout.replace(a, i ? a : b, same ? same.slice(k, k + n) : typed.slice(k, k + n));
      a += n;
      k += same ? n : n + 1;
      if (i < parts.length - 1) { this.layout.split(a); a++; }
    });
    this.next = null;
    this.#draw();
    this.select(a);
    this.#tell();
  }
  /** Whether a letter begins a word: it follows a blank and is none itself. */
  #newWord(text, at) { return !!text.trim() && at > 0 && /\s/.test(this.layout.between(at - 1, at)[0]?.c ?? ' '); }
  /** The panel follows once the typing pauses, so that no letter has to wait for it. */
  #tell() {
    clearTimeout(this.soon);
    this.soon = setTimeout(() => {
      if (editor !== this) return;
      // A button that is being pressed must not be replaced by a new one, or its click is lost.
      if (document.querySelector('#props :active')) this.#tell(); else refreshBar();
    }, 90);
  }
  #erase(type) {
    let { a, b } = this.range;
    const back = !/Forward/.test(type);
    if (a === b) {
      const text = this.layout.text();
      const all = [...text];
      if (/Word/.test(type)) {
        if (back) while (a > 0 && all[a - 1] === ' ') a--; else while (b < all.length && all[b] === ' ') b++;
        const parts = [...words.segment(text)].map((s) => [count(text.slice(0, s.index)), count(s.segment)]);
        const w = parts.find(([i, n]) => (back ? i < a && i + n >= a : i <= b && i + n > b));
        if (w) { if (back) [a] = w; else b = w[0] + w[1]; }
      } else if (/Line/.test(type)) {
        const r = this.layout.spot(a);
        if (back) a = Math.min(a - (a ? 1 : 0), r.start); else b = r.start + r.line.chars.length;
      } else {
        const { par, i, col } = this.layout.spot(a);
        // At the start of a list entry, the bullet goes first.
        if (back && par.list && !i && !col) { this.#step(); this.layout.format(a, a, { list: null, num: undefined }); this.#draw(); this.select(a); return; }
        const near = back ? text.slice(0, units(text, a)) : text.slice(units(text, b));
        const parts = [...letters.segment(near.slice(back ? -40 : 0, back ? undefined : 40))];
        // Joined letters lose only their last part, as people who type them expect.
        const n = count((back ? parts.at(-1) : parts[0])?.segment ?? '');
        if (back) a -= /[\u0590-\u1cff]/.test(all[a - 1] ?? '') ? 1 : n; else b += n;
      }
    }
    if (a === b) return;
    this.#step(this.range.a === this.range.b ? 'erase' : null);
    this.layout.replace(a, b, []);
    this.#draw();
    this.select(a);
    this.#tell();
  }
  /** Reads what the browser itself has typed, and lays the lines out again. */
  #read() {
    const rows = this.layout.rows();
    const sel = getSelection();
    let at = this.ed.contains(sel.focusNode) ? sel : null;
    for (const [i, r] of rows.entries()) {
      const div = this.divs[i];
      const now = [...(div.textContent ?? '')].map((c) => (c === '\u00a0' ? ' ' : c));
      const was = r.line.chars;
      if (now.length === was.length && now.every((c, k) => c === was[k].c)) continue;
      const caret = at && div.contains(at.focusNode) ? this.#pos(at.focusNode, at.focusOffset) - r.start : now.length;
      let [x, y] = [0, 0];
      const most = Math.min(now.length, was.length);
      while (x < most && now[x] === was[x].c && x < caret) x++;
      while (y < most - x && now[now.length - 1 - y] === was[was.length - 1 - y].c) y++;
      const text = now.slice(x, now.length - y).join('');
      this.layout.replace(r.start + x, r.start + was.length - y, this.#typed(text, r.start + x));
      this.next = null;
      this.#draw();
      this.select(r.start + caret);
      return true;
    }
    return false;
  }

  /** Changes the look, or what a function makes of the present look, of the chosen words, of the word around the caret, or of what is typed next. */
  style(change) { return (this.styling = (this.styling ?? Promise.resolve()).then(() => this.#restyle(change))); }
  async #restyle(change) {
    if (typeof change === 'function') change = change(this.now);
    let { a, b, from, to } = this.range;
    if (a === b && !this.quiet) {
      const text = this.layout.text();
      const w = [...words.segment(text)].find((s) => s.isWordLike && count(text.slice(0, s.index)) < a && count(text.slice(0, s.index)) + count(s.segment) > a);
      if (!w) {
        this.next = await widen(dress(this.next ?? this.layout.near(a).s, change), this.pv.i, this.#from(this.layout.near(a)));
        if (!this.ids.length) this.#remember(change);
        this.focus();
        refreshBar();
        return;
      }
      a = count(text.slice(0, w.index));
      b = a + count(w.segment);
    }
    if (this.closed) return;
    // Letters of another width need a font of their own, which has to be there first.
    const made = new Map();
    for (const c of this.layout.between(a, b)) if (!made.has(c.s)) made.set(c.s, await widen(dress(c.s, change), this.pv.i, this.#from(c)));
    this.#step();
    this.layout.restyle(a, b, (s) => made.get(s) ?? dress(s, change));
    if (change.track) this.layout.noted = true;
    if (!this.ids.length) this.#remember(change);
    this.#draw();
    this.select(from, to);
    this.focus();
    refreshBar();
  }
  #from(c) { const at = c.at ?? c.like; return at && this.ids.length === 1 ? [this.ids[0], ...at] : null; }
  #remember(change) {
    const keep = Object.fromEntries(Object.entries(change).filter(([k]) => ['family', 'size', 'color', 'bold', 'italic'].includes(k)));
    prefs.set('text-style', { ...newStyle(), ...keep });
  }
  /** Changes whole paragraphs. */
  format(change) {
    const { a, b, from, to } = this.range;
    this.#step();
    this.layout.format(a, b, change);
    this.#draw();
    this.select(from, to);
    this.focus();
    refreshBar();
  }
  resize(w) {
    const { from, to } = this.range;
    this.layout.resize(w);
    this.#draw();
    this.select(from, to);
  }
  /** Turns the text to this angle, around its middle. */
  turnTo(deg) {
    this.#step();
    this.#pivot();
    this.turn = deg;
    this.#place();
    this.focus();
  }
  #pivot() {
    if (this.about) return;
    const rad = (this.angle * Math.PI) / 180;
    const [c, s] = [Math.cos(rad), Math.sin(rad)];
    if (this.quiet) { const r = this.rect; this.about = { x: r.x + r.w / 2, y: r.y + r.h / 2 }; return; }
    const [lx, ly] = [(this.edge.x0 + this.edge.x1) / 2, (this.top + this.bottom) / 2];
    this.about = { lx, ly, x: this.origin.x + lx * c - ly * s, y: this.origin.y + lx * s + ly * c };
  }
  /** Gives the text after the caret a box of its own, and ends the editing. */
  async splitBox() {
    const { a } = this.range;
    if (!a || a >= this.layout.length) return toast('Put the caret where the second box should start.');
    if (this.layout.flows) return toast(LINKED);
    this.#step();
    this.layout.cut(a);
    this.#draw();
    this.focus();
    return this.finish();
  }
  focus() { if (!this.quiet) this.ed.focus({ preventScroll: true }); }

  /** What the chosen words have in common. What differs is null. */
  get now() {
    const { a, b } = this.range;
    const { layout } = this;
    const list = a === b ? [this.next ?? layout.near(a).s] : [...new Set(layout.between(a, b).map((c) => c.s))];
    const pars = [...new Set(layout.rows().filter((r) => a < r.start + r.line.chars.length + 1 && b >= r.start).map((r) => r.par))];
    const one = (all, get) => { const v = all.map(get); return v.length && v.every((x) => String(x) === String(v[0])) ? v[0] : null; };
    if (!list.length) list.push(layout.near(a).s);
    const get = (k) => one(list, (l) => l[k]);
    const size = list[0].size;
    return {
      family: get('family'), size: one(list, (l) => +l.size.toFixed(1)), color: get('color'), bold: list.every((l) => l.bold), italic: list.every((l) => l.italic),
      under: list.every((l) => l.under), strike: list.every((l) => l.strike), raised: list.every((l) => l.rise > 0.1), lowered: list.every((l) => l.rise < -0.05),
      wide: one(list, (l) => Math.round(l.wide * 100)), track: one(list, (l) => +l.ls.toFixed(1)), space: one(list, (l) => +l.ws.toFixed(1)), textSize: size,
      align: one(pars, (p) => p.align), rtl: one(pars, (p) => !!p.rtl), list: one(pars, (p) => p.list), sign: one(pars, (p) => (p.list ? p.sign ?? Object.keys(SIGNS[p.list])[0] : null)), from: pars[0]?.list === 'number' ? layout.place().find((r) => r.par === pars[0])?.num : null, k: one(pars, (p) => +p.k.toFixed(2)), before: one(pars, (p) => +p.before.toFixed(1)), left: one(pars, (p) => +p.left.toFixed(1)), first: one(pars, (p) => +p.first.toFixed(1)),
    };
  }
  /** Raised and lowered text is smaller, and gets its old size back. */
  script(up) {
    const { now } = this;
    const on = up ? now.raised : now.lowered;
    const other = up ? now.lowered : now.raised;
    const big = on || other ? now.textSize / 0.62 : now.textSize;
    this.style(on ? { rise: 0, size: +big.toFixed(2) } : { rise: up ? 0.55 : -0.25, size: +(big * 0.62).toFixed(2) });
  }

  // ---- Input

  #listen() {
    const { ed } = this;
    // Coming back from the panel or a menu, the caret is where it was.
    let away = false;
    ed.addEventListener('blur', () => { away = true; });
    ed.addEventListener('mousedown', (e) => { away = false; this.#sweep(e); });
    ed.addEventListener('focus', () => { if (away && this.kept) this.select(this.kept.from, this.kept.to); away = false; });
    ed.addEventListener('beforeinput', (e) => this.#before(e));
    ed.addEventListener('input', () => { if (!this.composing) this.#read(); });
    ed.addEventListener('compositionstart', () => {
      const { a, b } = this.range;
      if (b > a) { this.#step(); this.layout.replace(a, b, []); this.#draw(); this.select(a); } else this.#step('type');
      this.composing = true;
    });
    ed.addEventListener('compositionend', () => { this.composing = false; this.#read(); });
    ed.addEventListener('keydown', (e) => this.#key(e));
    for (const type of ['copy', 'cut']) ed.addEventListener(type, (e) => {
      const { a, b } = this.range;
      e.preventDefault();
      if (a === b) return;
      const text = this.layout.text(a, b);
      // In another paragraph these characters have no old place.
      const chars = this.layout.between(a, b).map((c) => ({ c: c.c, s: this.#loose(c.s) }));
      copied = { text, chars };
      e.clipboardData.setData('text/plain', text);
      if (type === 'cut') this.#erase('delete');
    });
    ed.addEventListener('paste', (e) => { e.preventDefault(); this.insert(e.clipboardData.getData('text/plain'), 'paste'); this.kind = null; });
    ed.addEventListener('drop', (e) => e.preventDefault());
    ed.addEventListener('dragstart', (e) => e.preventDefault());
    this.watch = () => {
      if (editor !== this || !this.ed.contains(getSelection().anchorNode)) return;
      const was = this.kept;
      const { a, b } = this.range;
      if (was?.a === a && was?.b === b) return;
      if (!this.composing) { this.next = null; this.kind = this.kind === 'type' && a === b ? 'type' : null; }
      this.#tell();
    };
    document.addEventListener('selectionchange', this.watch);
    this.frame.addEventListener('pointerdown', (e) => this.#drag(e));
  }
  /** A look that says everything about itself, for text without an old place. */
  #loose(s) {
    const { family: f, size, color, bold, italic, rise, wide, ls, ws } = s;
    return look({ ...s, font: null, ls: s.d.track ?? 0, ws: s.d.space ?? 0, d: { family: f, size, color, bold, italic, ...(rise && { rise }), ...(wide !== 1 && { wide }), ...(s.under && { under: true }), ...(s.strike && { strike: true }), ...(s.d.track != null && { track: ls }), ...(s.d.space != null && { space: ws }) } });
  }
  #before(e) {
    if (e.isComposing || this.composing || /Composition/.test(e.inputType)) return;
    const { a, b } = this.range;
    const t = e.inputType;
    if (t === 'insertText') {
      const n = getSelection().focusNode;
      // Plain typing inside a word is left to the browser, which then also checks the spelling.
      if (a === b && !this.next && n.nodeType === Node.TEXT_NODE && getSelection().focusOffset > 0 && !/\n/.test(e.data ?? '')) { this.#step('type', this.#newWord(e.data ?? '', a)); return; }
    }
    e.preventDefault();
    if (t === 'insertText') this.insert(e.data ?? '', 'type');
    else if (t === 'insertReplacementText') {
      const r = e.getTargetRanges()[0];
      const [x, y] = [this.#pos(r.startContainer, r.startOffset), this.#pos(r.endContainer, r.endOffset)];
      this.insert(e.dataTransfer?.getData('text/plain') || e.data || '', null, { a: x, b: y });
    } else if (t === 'insertParagraph' || t === 'insertLineBreak') this.insert('\n');
    else if (t.startsWith('delete')) this.#erase(t);
    else if (t === 'historyUndo') this.history('undo');
    else if (t === 'historyRedo') this.history('redo');
    else if (t === 'formatBold') this.style({ bold: !this.now.bold });
    else if (t === 'formatItalic') this.style({ italic: !this.now.italic });
    else if (t === 'formatUnderline') this.style({ under: !this.now.under });
  }
  #key(e) {
    if (e.isComposing) return;
    const cmd = mod(e);
    const k = e.key.toLowerCase();
    if (e.key === 'Escape') this.close();
    else if (cmd && e.key === 'Enter') this.finish();
    else if ((e.key === 'Home' || e.key === 'End') && !e.altKey) {
      // On a Mac these keys would scroll the page instead.
      const { from, to } = this.range;
      const row = this.layout.spot(to);
      const line = row.line.chars;
      const pos = e.key === 'Home' ? (cmd ? 0 : row.start) : cmd ? this.layout.length : row.start + (row.last ? line.length : trimmed(line).length);
      this.select(e.shiftKey ? from : pos, pos);
    } else if (cmd && k === 'a') this.select(0, this.layout.length);
    else if (cmd && k === 'z') this.history(e.shiftKey ? 'redo' : 'undo');
    else if (cmd && k === 'y') this.history('redo');
    else if (cmd && k === 'b') this.style({ bold: !this.now.bold });
    else if (cmd && k === 'i') this.style({ italic: !this.now.italic });
    else if (cmd && k === 'u') this.style({ under: !this.now.under });
    else if (e.key === 'Tab') this.format((p) => ({ left: Math.max(0, p.left + (e.shiftKey ? -18 : 18)) }));
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  // ---- Moving, sizing and turning the box

  #drag(e) {
    const how = e.target.dataset.drag;
    if (!how || e.button) return;
    e.preventDefault();
    e.stopPropagation();
    const { loose } = this.layout;
    const start = { shift: { ...this.shift }, turn: this.turn, w: this.layout.fixed ? this.layout.w : this.edge.x1 - (loose ? this.edge.x0 : this.layout.x) };
    const rad = ((this.angle + this.turn) * Math.PI) / 180;
    let moved = false;
    if (how === 'turn') { if (!this.turn) this.about = null; this.#pivot(); }
    const move = (m) => {
      const [dx, dy] = this.pv.way(e, m);
      if (!moved && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return;
      if (!moved) { this.#step(); moved = true; if (loose && /east|west/.test(how)) this.layout.x = this.edge.x0; }
      if (how === 'move') { this.shift = { x: start.shift.x + dx, y: start.shift.y + dy }; this.#place(); } else if (how === 'turn') {
        const p = this.pv.toPoint(m.clientX, m.clientY);
        const mid = { x: this.about.x + this.shift.x, y: this.about.y + this.shift.y };
        let to = (Math.atan2(p.y - mid.y, p.x - mid.x) * 180) / Math.PI + 90 - this.angle;
        // Straight directions are easy to hit. Shift steps by 15 degrees.
        const step = m.shiftKey ? 15 : 90;
        const near = Math.round((to + this.angle) / step) * step - this.angle;
        if (m.shiftKey || Math.abs(near - to) < 2.5) to = near;
        this.turn = ((to + 540) % 360) - 180;
        this.#place();
      } else {
        const along = dx * Math.cos(rad) + dy * Math.sin(rad);
        const w = Math.max(20, start.w + (how === 'east' ? along : -along));
        if (how === 'west') { const by = start.w - w; this.shift = { x: start.shift.x + by * Math.cos(rad), y: start.shift.y + by * Math.sin(rad) }; this.#place(); }
        this.resize(w);
      }
    };
    const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); this.focus(); };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
    addEventListener('pointercancel', up);
  }

  // ---- The end

  /** Puts the changes into the document. Returns whether that worked; if not, the editor stays open. */
  finish() {
    return (this.finishing ??= this.#finish().finally(() => { this.finishing = null; }));
  }
  async #finish() {
    // A look that still waits for its font belongs to the text too.
    await this.styling;
    const { pv, ids, layout } = this;
    if (this.composing) { this.composing = false; this.#read(); }
    const empty = !layout.text().trim();
    if (ids.length ? !this.changed : empty) { this.close(); return true; }
    this.box.classList.add('busy');
    try {
      const page = pv.i;
      const turned = this.turn ? { turn: this.turn, about: [this.about.x, this.about.y] } : {};
      const lines = { origin: [this.origin.x, this.origin.y], lines: empty ? [] : layout.lines(), shift: [this.shift.x, this.shift.y], ...turned };
      const linked = layout.flows && !this.turn && Math.abs(this.angle) < 1 ? await (this.quiet ? chain(this) : this.through) : null;
      this.flow = linked?.flow;
      if (linked) this.beyond = await finishChain(this, linked);
      else await S.doc.run('set_lines', { page, ids, lines, join: this.join }, { pages: [page] });
      await pv.painted();
      this.close();
      this.after?.(this);
      return true;
    } catch (e) {
      if (this.quiet) { report(e); return false; }
      report(e === CANCELLED ? e : new Error(`${e.message} Your text is still open. Press Esc to leave the page as it was.`));
      this.box.classList.remove('busy');
      this.focus();
      return false;
    }
  }
  close() {
    this.closed = true;
    document.removeEventListener('selectionchange', this.watch);
    this.box.remove();
    this.under?.forEach((c) => c.remove());
    if (editor !== this) return;
    editor = null;
    setUnfinished(null);
    refreshBar();
  }
}

let later;
for (const name of ['zoom', 'scrolled', 'page']) on(name, () => { if (!editor) return; clearTimeout(later); later = setTimeout(() => editor?.sharpen().catch(report), 120); });

// A click anywhere outside applies the text.
document.addEventListener('pointerdown', (e) => {
  if (editor && !e.target.closest('.editor, #props, #props-handle, dialog, .menu, #toast, #quick, #ribbon-tabs, .zoom-slider, .zoom')) editor.finish();
}, true);

/** Undo while a text is open belongs to that text. Returns whether it did. */
export function textHistory(cmd) {
  if (!editor || !editor.ed.contains(document.activeElement) && document.activeElement !== document.body && !document.activeElement?.closest('#props')) return false;
  editor.history(cmd);
  return true;
}
