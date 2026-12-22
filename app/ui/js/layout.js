// Paragraphs as the editor holds them: characters with a look, put into lines the way the page has them.
// Lines that were not touched keep their places and spaces exactly.
import { call } from './host.js';
import { S } from './tools.js';
import { clamp } from './ui.js';

// ---- Looks. Two characters with the same look share one object.

const looks = new Map();
const VISIBLE = ['font', 'family', 'serif', 'mono', 'bold', 'italic', 'size', 'color', 'alpha', 'rise', 'wide', 'ls', 'ws', 'under', 'strike'];
/** `d` holds what was changed about the look, in the words of the engine. `v` tells looks apart. */
export function look(l) {
  const v = JSON.stringify(VISIBLE.map((k) => l[k]));
  const key = v + JSON.stringify(l.d);
  if (!looks.has(key)) looks.set(key, { ...l, v });
  return looks.get(key);
}
export const plain = (style) => look({ font: null, family: 'Helvetica', serif: false, mono: false, bold: false, italic: false, size: 12, color: [0, 0, 0], alpha: 255, rise: 0, wide: 1, ls: 0, ws: 0, under: null, strike: null, ...style, d: { family: 'Helvetica', size: 12, color: [0, 0, 0], ...style } });

const RULES = { under: { off: -0.13, thick: 0.06 }, strike: { off: 0.26, thick: 0.055 } };
/** The look after a change such as {bold: true} or {track: 2}. */
export function dress(l, change) {
  const n = { ...l, ...change, d: { ...l.d, ...change } };
  delete n.track;
  delete n.space;
  if ('family' in change || 'bold' in change || 'italic' in change) Object.assign(n, { font: null, ls: change.track ?? l.d.track ?? 0, ws: change.space ?? l.d.space ?? 0 });
  if ('wide' in change) {
    n.font = null;
    // Between very narrow letters a space would be too thin for other programs to tell the words apart. The engine does the same.
    const least = (w) => Math.max(0, (0.11 - 0.25 * w) * n.size);
    n.ws = Math.max(n.ws - least(l.wide), least(n.wide));
  }
  if ('size' in change) for (const [k, to] of [['ls', 'track'], ['ws', 'space']]) if (l.d[to] == null) n[k] = (n[k] * change.size) / l.size;
  if ('track' in change) n.ls = change.track;
  if ('space' in change) n.ws = change.space;
  // Words that come closer than this could no longer be told apart. The engine has the same limit.
  if (n.d.track != null || n.d.space != null) n.ws = Math.max(n.ws, -0.06 * n.size - 2 * Math.min(n.ls, 0));
  for (const k of ['under', 'strike']) {
    if (k in change) n[k] = change[k] ? l[k] ?? { ...RULES[k], color: [...n.color, 255] } : null;
    else if (n[k] && 'color' in change && String(n[k].color.slice(0, 3)) === String(l.color)) n[k] = { ...n[k], color: [...change.color, 255] };
  }
  return look(n);
}

// ---- Fonts made from the letters of the document

const loaded = new Set();
export const known = () => [...loaded];
export async function loadFonts(list) {
  await Promise.all(list.map(async ([name, data]) => {
    if (loaded.has(name)) return;
    // It stands for every weight, so that nothing is thickened, while letters that it lacks come from the bold system font.
    const f = new FontFace(name, Uint8Array.from(atob(data), (c) => c.charCodeAt(0)).buffer, { weight: '1 1000' });
    await f.load();
    document.fonts.add(f);
    loaded.add(name);
  }));
}
const stretched = new Map();
/** Finds a font with letters as wide as a look asks for. Returns the look with that font. */
export async function widen(l, page, from) {
  if (l.font || Math.abs(l.wide - 1) < 0.005) return l;
  const own = !('family' in l.d || 'bold' in l.d || 'italic' in l.d);
  const style = own ? {} : { family: l.family, bold: l.bold, italic: l.italic };
  const key = JSON.stringify([S.doc.id, own ? [page, from] : style, l.wide]);
  if (!stretched.has(key)) stretched.set(key, call('wide_font', { doc: S.doc.id, page, from: own ? from : null, style, wide: l.wide }).then(async (f) => { await loadFonts([f]); return f[0]; }));
  return look({ ...l, font: await stretched.get(key) });
}

const quote = (s) => `"${(s ?? '').replace(/["\\]/g, '')}"`;
const generic = (l) => (l.mono ? '"Courier New", monospace' : l.serif ? '"Times New Roman", serif' : 'Helvetica, Arial, sans-serif');
export const family = (l) => `${l.font ? `${quote(l.font)}, ` : ''}${quote(l.family)}, ${generic(l)}`;

// ---- Measuring

const ctx = document.createElement('canvas').getContext('2d');
const widths = new Map();
/** Width of characters. With `natural`, spaces are as wide as the font has them. */
export function width(chars, natural = false) {
  let sum = 0;
  for (let i = 0; i < chars.length;) {
    const l = chars[i].s;
    let j = i;
    let text = '';
    let blanks = 0;
    for (; j < chars.length && chars[j].s.v === l.v; j++) { text += chars[j].c; if (chars[j].c === ' ') blanks++; }
    const key = `${l.font}|${l.family}|${l.bold}|${l.italic}|${l.serif}|${l.mono}\n${text}`;
    let w = widths.get(key);
    if (w === undefined) {
      ctx.font = `${l.italic ? 'italic ' : ''}${l.bold ? 700 : 400} 100px ${family(l)}`;
      w = ctx.measureText(text).width / 100;
      if (widths.size > 20000) widths.clear();
      widths.set(key, w);
    }
    sum += w * l.size + l.ls * (j - i) + (natural ? 0 : l.ws * blanks);
    i = j;
  }
  return sum;
}
export const trimmed = (chars) => {
  let n = chars.length;
  while (n && chars[n - 1].c === ' ') n--;
  return n === chars.length ? chars : chars.slice(0, n);
};
const wideScript = (c) => /[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uff60]/.test(c ?? '');
/** The places where a line may end: after each of these numbers of characters. */
function breaks(chars) {
  const out = [];
  for (let i = 1; i < chars.length; i++) {
    const [a, b] = [chars[i - 1].c, chars[i].c];
    if ((a === ' ' && b !== ' ') || (/[-–—]/.test(a) && i > 1 && /[\p{L}]/u.test(b) && /[\p{L}]/u.test(chars[i - 2].c)) || (b !== ' ' && (wideScript(a) || wideScript(b)))) out.push(i);
  }
  out.push(chars.length);
  return out;
}
const RTL = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/;
const biggest = (chars) => chars.reduce((m, c) => Math.max(m, c.s.size), 0);
const median = (v) => v.slice().sort((a, b) => a - b)[v.length >> 1];

// ---- The paragraphs of a box

const STEP = 18;
const roman = (n) => [[1000, 'm'], [900, 'cm'], [500, 'd'], [400, 'cd'], [100, 'c'], [90, 'xc'], [50, 'l'], [40, 'xl'], [10, 'x'], [9, 'ix'], [5, 'v'], [4, 'iv'], [1, 'i']].reduce((s, [v, t]) => { for (; n >= v; n -= v) s += t; return s; }, '');
/** After z comes aa. */
const abc = (n) => { let s = ''; for (; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(97 + ((n - 1) % 26)) + s; return s; };
/** What stands in front of the paragraphs of a list. The first of each kind is the usual one. */
export const SIGNS = {
  bullet: { dot: '•', ring: '◦', square: '▪', dash: '–', arrow: '›' },
  number: { one: (n) => `${n}.`, paren: (n) => `${n})`, both: (n) => `(${n})`, a: (n) => `${abc(n)}.`, A: (n) => `${abc(n).toUpperCase()}.`, i: (n) => `${roman(n)}.`, I: (n) => `${roman(n).toUpperCase()}.` },
};
export function signOf(list, sign, n = 1) { const all = SIGNS[list]; const s = all[sign] ?? Object.values(all)[0]; return typeof s === 'function' ? s(n) : s; }
/** The number of a paragraph after one with number `n`. Another kind of number starts again. */
const counted = (p, last, n) => (p.list !== 'number' ? 0 : p.num ?? (last?.list === 'number' && (last.sign ?? 'one') === (p.sign ?? 'one') ? n + 1 : 1));
export class Layout {
  /** From what the engine tells about a paragraph. */
  static from(sheet) {
    const me = new Layout();
    me.old = sheet.lines.map((l) => ({ x: l.x, y: l.y, w: l.w, n: [...l.runs.map((r) => r.text).join('')].length }));
    const told = sheet.lines.map((l) => { try { return JSON.parse(l.note); } catch { return null; } });
    // Text that was pasted only has the number of its box. How it is set shows in its lines.
    const notes = told.map((n) => (n?.p == null ? null : n));
    const lines = sheet.lines.map((l, i) => {
      const chars = l.runs.flatMap((r) => {
        const s = look({ ...r, color: r.color.slice(0, 3), alpha: r.color[3], d: {} });
        return [...r.text].map((c, k) => ({ c, s, at: [i, r.at[1] + k] }));
      });
      return { chars, dy: i ? l.y - sheet.lines[i - 1].y : 0, big: biggest(chars) };
    });
    const same = (i) => (notes[i] && notes[i + 1] ? notes[i].b === notes[i + 1].b && notes[i].p === notes[i + 1].p : sheet.lines[i].soft && !notes[i + 1]);
    const noted = notes.find(Boolean);
    // Pieces that stand far apart would become several boxes without a note that they belong together.
    // Which way a paragraph runs is noted too, as its letters do not always tell.
    me.noted = told.some(Boolean) || sheet.lines.some((l) => l.rtl) || sheet.lines.some((l) => l.runs.some((r) => r.ws > 0.4 * r.size));
    me.id = told.find(Boolean)?.b ?? fresh();
    // The left edge of the box, which no line may touch, for example when all are centred.
    const x0 = noted ? sheet.lines[notes.indexOf(noted)].x - noted.o : sheet.left;
    me.x = x0;
    me.room = sheet.room - x0;
    me.w = noted ? noted.w ?? noted.e ?? me.room : sheet.right - x0;
    me.fixed = !!noted?.w;
    /** The flow that the box belongs to, and its place there. Its text runs on in the next box. */
    me.flows = noted?.c ?? null;
    let par = null;
    lines.forEach((l, i) => {
      if (!par) {
        const n = notes[i];
        const text = l.chars;
        par = { align: n?.a ?? sheet.align, was: n?.a ?? sheet.align, left: n?.l ?? 0, first: n?.f ?? 0, rtl: sheet.lines[i].rtl, list: n?.m ?? null, num: n?.n, sign: n?.y, k: n?.k, before: n?.s ?? 0, cont: !!n?.j, more: !!n?.g, auto: !!n?.u, lines: [], note: !!n, mark: text[0]?.s };
        me.pars.push(par);
      }
      par.lines.push(l);
      if (i + 1 < lines.length && same(i)) {
        const last = l.chars.at(-1);
        if (last && last.c !== ' ' && !/[-–—]/.test(last.c) && !wideScript(last.c)) l.chars = [...l.chars, { c: ' ', s: last.s, like: last.at }];
      } else par = null;
    });
    let row = 0;
    for (const p of me.pars) {
      // The indent is on the side where lines begin.
      const xs = p.lines.map((_, i) => me.old[row + i]).map((o) => (p.rtl ? x0 + me.w - o.x - o.w : o.x - x0));
      if (!p.note && p.align !== 'center' && p.align !== (p.rtl ? 'left' : 'right')) {
        p.left = Math.min(...(xs.length > 1 ? xs.slice(1) : xs));
        p.first = Math.abs(xs[0] - p.left) < 1.5 ? 0 : xs[0] - p.left;
      }
      row += xs.length;
    }
    const leads = me.pars.flatMap((p) => p.lines.slice(1).map((l) => l.dy / l.big));
    me.tall = lines[0]?.big;
    const usual = leads.length ? median(leads) : 1.2;
    me.pars.forEach((p, i) => {
      const own = p.lines.slice(1).map((l) => l.dy / l.big);
      p.k ??= own.length ? median(own) : usual;
      if (i && !p.note) p.before = p.lines[0].dy - p.k * p.lines[0].big;
    });
    return me;
  }
  /** An empty box for new text. */
  static empty(s, w, fixed) {
    const me = new Layout();
    Object.assign(me, { id: fresh(), noted: true, w, room: w, fixed });
    me.pars = [{ align: 'left', left: 0, first: 0, list: null, k: 1.2, before: 0, lines: [{ chars: [], dy: 0, big: s.size }], mark: s }];
    return me;
  }
  constructor() { Object.assign(this, { pars: [], old: [], x: 0, w: 0, noted: false, fixed: false, flows: null }); }

  copy() {
    return Object.assign(new Layout(), this, { pars: this.pars.map((p) => ({ ...p, lines: p.lines.map((l) => ({ ...l })) })) });
  }

  // ---- Places are counted over the whole text. The end of a paragraph counts as one character.

  rows() {
    const out = [];
    let start = 0;
    this.pars.forEach((par, p) => par.lines.forEach((line, i) => {
      const last = i === par.lines.length - 1;
      out.push({ par, p, line, i, start, last });
      start += line.chars.length + (last ? 1 : 0);
    }));
    return out;
  }
  /** One line that begins on the right and may still grow to the left. */
  get loose() { return !this.fixed && this.pars.length > 0 && this.pars.every((p) => p.rtl && p.align === 'right' && p.lines.length === 1); }
  get length() { return this.pars.reduce((n, p) => n + p.lines.reduce((m, l) => m + l.chars.length, 1), -1); }
  /** The line with this place, and the place in it. */
  spot(pos, rows = this.rows()) {
    const r = rows.find((r) => pos < r.start + r.line.chars.length + (r.last ? 1 : 0)) ?? rows.at(-1);
    return { ...r, col: clamp(pos - r.start, 0, r.line.chars.length) };
  }
  /** Characters between two places, without the ends of paragraphs. */
  between(a, b) { return this.rows().flatMap((r) => r.line.chars.slice(Math.max(0, a - r.start), Math.max(0, b - r.start))); }
  text(a = 0, b = Infinity) {
    let out = '';
    for (const r of this.rows()) {
      out += r.line.chars.slice(Math.max(0, a - r.start), Math.max(0, b - r.start)).map((c) => c.c).join('');
      const end = r.start + r.line.chars.length;
      if (r.last && end >= a && end < b && r.p < this.pars.length - 1) out += '\n';
    }
    return out;
  }
  /** The character that decides the look of what is typed at a place. */
  near(pos) {
    const { line, col, par } = this.spot(pos);
    const all = par.lines.flatMap((l) => l.chars);
    return line.chars[col - 1] ?? line.chars[col] ?? all[0] ?? { s: par.mark };
  }

  // ---- Changes

  /** Puts characters in the place of those from `a` to `b`. */
  replace(a, b, chars) {
    const rows = this.rows();
    const [from, to] = [this.spot(a, rows), this.spot(b, rows)];
    const head = from.par;
    // The first letter of a new box says which way it runs, until that is chosen.
    if (!this.old.length && !head.told && !this.pars.some((p) => p.lines.some((l) => l.chars.length))) head.rtl = RTL.test(chars.find((c) => /\p{L}/u.test(c.c))?.c ?? '');
    const line = { ...from.line, chars: [...from.line.chars.slice(0, from.col), ...chars, ...to.line.chars.slice(to.col)] };
    if (!line.chars.length) head.mark = (from.line.chars[from.col] ?? from.line.chars[0])?.s ?? head.mark;
    if (from.par === to.par) head.lines.splice(from.i, to.i - from.i + 1, line);
    else {
      head.lines.splice(from.i, Infinity, line, ...to.par.lines.slice(to.i + 1));
      this.pars.splice(from.p + 1, to.p - from.p);
    }
    this.flow(head, from.i);
  }
  /** Ends a paragraph here. */
  split(pos) {
    const { par, p, line, i, col } = this.spot(pos);
    const at = line.chars[col - 1]?.s ?? line.chars[col]?.s ?? par.mark;
    const rest = { ...par, num: undefined, before: p ? par.before : 0, mark: at, lines: [{ chars: line.chars.slice(col), dy: null, big: line.big }, ...par.lines.splice(i + 1)] };
    par.lines[i] = { ...line, chars: line.chars.slice(0, col) };
    this.pars.splice(p + 1, 0, rest);
    this.flow(par, i);
    this.flow(rest, 0);
  }
  restyle(a, b, fn) {
    for (const r of this.rows()) {
      const [from, to] = [Math.max(0, a - r.start), Math.min(r.line.chars.length, b - r.start)];
      if (to > from) r.line.chars = r.line.chars.map((c, k) => (k >= from && k < to ? { ...c, s: fn(c.s, c) } : c));
      if (r.i === 0 && a <= r.start) r.par.mark = fn(r.par.mark ?? r.line.chars[0]?.s, r.line.chars[0] ?? {});
    }
    for (const p of new Set(this.rows().filter((r) => a < r.start + r.line.chars.length + 1 && b >= r.start).map((r) => r.par))) {
      const old = p.lines.findIndex((l) => this.same(l) < 0);
      // From the first changed line on, words may move.
      for (let i = Math.max(old, 0); i < p.lines.length; i++) this.flow(p, i);
    }
  }
  /** Changes paragraphs that touch the places from `a` to `b`. */
  format(a, b, change) {
    const rows = this.rows();
    const [from, to] = [this.spot(a, rows).p, this.spot(b, rows).p];
    this.noted = true;
    for (const [i, p] of this.pars.entries()) {
      if (i < from || i > to) continue;
      const c = typeof change === 'function' ? change(p) : change;
      if ('list' in c && !!c.list !== !!p.list) p.left = Math.max(0, p.left + (c.list ? STEP : -STEP));
      Object.assign(p, c);
      if ('list' in c && c.list) p.first = 0;
      if ('k' in c) p.lines.forEach((l, j) => { if (j || i) l.dy = null; });
      if ('before' in c && i) p.lines[0].dy = null;
      if ('left' in c || 'first' in c || 'list' in c) p.moved = true;
      if ('rtl' in c) p.told = true;
      if (p.moved || 'align' in c || 'rtl' in c) this.wrap(p);
    }
  }
  /** Makes one paragraph of all. */
  unite() {
    for (let i = this.pars.length - 1; i > 0; i--) {
      const end = this.rows().find((r) => r.p === i).start - 1;
      const s = this.near(end).s;
      this.replace(end, end + 1, this.text(end - 1, end) === ' ' ? [] : [{ c: ' ', s }]);
    }
    this.noted = true;
  }
  /** Gives the text after a place a box of its own. */
  cut(pos) {
    const { par, i, col } = this.spot(pos);
    if (i || col) this.split(pos);
    const from = this.pars.indexOf(par) + (i || col ? 1 : 0);
    const box = fresh();
    this.pars.forEach((p, k) => { if (k >= from) p.box = box; });
    this.noted = true;
  }
  /** Gives each paragraph a box of its own, or with `lines` even each line. Everything stays where it is. */
  apart(lines) {
    if (lines) this.pars = this.pars.flatMap((p) => p.lines.map((l, i) => (i ? { ...p, num: undefined, list: null, first: 0, before: 0, mark: l.chars[0]?.s ?? p.mark, lines: [l] } : { ...p, lines: [l] })));
    this.pars.forEach((p, k) => { if (k) p.box = fresh(); });
    this.noted = true;
  }
  resize(w) {
    Object.assign(this, { w: Math.max(w, 10), fixed: true, noted: true });
    this.pars.forEach((p) => this.wrap(p));
  }
  /** Breaks a whole paragraph into lines again. */
  wrap(p) {
    const lines = p.lines;
    const chars = lines.flatMap((l) => l.chars);
    p.lines = [{ ...lines[0], chars }];
    this.flow(p, 0, true);
    const lead = lines[1];
    p.lines.forEach((l, i) => { if (i) Object.assign(l, lead && lead.dy != null ? { dy: lead.dy, big: lead.big } : { dy: null }); });
  }

  /** How much further in than the others a line begins. What goes on from another box has no first line here. */
  lead(p, i) { return i || p.cont ? 0 : p.first; }
  limit(p, i) { return this.w - p.left - this.lead(p, i); }
  /** Whether a line is one that the page has, unchanged. Returns its number, or -1. */
  same(line) {
    const cs = line.chars;
    const row = cs[0]?.at?.[0];
    if (row == null) return -1;
    let n = 0;
    for (; n < cs.length; n++) { const { at, s } = cs[n]; if (!at || at[0] !== row || at[1] !== n || Object.keys(s.d).length) break; }
    return n === this.old[row]?.n && trimmed(cs).length <= n ? row : -1;
  }
  fits(p, i, chars) {
    const own = this.same({ chars });
    if (own >= 0 && !this.fixed && !p.moved) return true;
    // The page has the line like that, whatever the window measures.
    if (own >= 0 && this.flows && this.old[own].w <= this.limit(p, i) + 0.4) return true;
    const t = trimmed(chars);
    // Stretched lines may also be pressed together a little.
    const less = p.align === 'both' ? t.reduce((n, c) => n + (c.c === ' ' ? 0.05 * c.s.size : 0), 0) : 0;
    return width(t, p.align === 'both') - less <= this.limit(p, i) + 0.4;
  }
  /** Moves words between lines from line `i` on, until the lines are as they were. */
  flow(p, i, all = false) {
    const { lines } = p;
    const first = (l) => l.chars.slice(0, breaks(l.chars)[0]);
    if (i > 0 && lines[i].chars.length) {
      const w = first(lines[i]);
      if (this.fits(p, i - 1, [...lines[i - 1].chars, ...w])) {
        lines[i - 1] = { ...lines[i - 1], chars: [...lines[i - 1].chars, ...w] };
        lines[i] = { ...lines[i], chars: lines[i].chars.slice(w.length) };
        i--;
      }
    }
    let touched = true;
    for (let j = i; j < lines.length; j++) {
      const line = lines[j];
      if (!line.chars.length && lines.length > 1) { lines.splice(j--, 1); touched = true; continue; }
      if (!touched && !all) break;
      touched = false;
      if (!this.fits(p, j, line.chars)) {
        const ends = breaks(line.chars);
        let [lo, hi] = [0, ends.length - 1];
        while (lo < hi) { const mid = (lo + hi) >> 1; if (this.fits(p, j, line.chars.slice(0, ends[mid]))) lo = mid + 1; else hi = mid; }
        let cut = lo ? ends[lo - 1] : 0;
        if (!cut) {
          // A word that is longer than the line is cut anywhere.
          cut = 1;
          while (cut < ends[0] && this.fits(p, j, line.chars.slice(0, cut + 1))) cut++;
        }
        if (cut < line.chars.length) {
          const tail = line.chars.slice(cut);
          lines[j] = { ...line, chars: line.chars.slice(0, cut) };
          if (lines[j + 1]) lines[j + 1] = { ...lines[j + 1], chars: [...tail, ...lines[j + 1].chars] };
          else lines.push({ chars: tail, dy: j ? line.dy : null, big: line.big });
          touched = true;
          continue;
        }
      }
      // Is there room for words of the next line?
      while (lines[j + 1]) {
        const w = first(lines[j + 1]);
        if (!this.fits(p, j, [...lines[j].chars, ...w])) break;
        lines[j] = { ...lines[j], chars: [...lines[j].chars, ...w] };
        const rest = lines[j + 1].chars.slice(w.length);
        if (rest.length) lines[j + 1] = { ...lines[j + 1], chars: rest }; else lines.splice(j + 1, 1);
        touched = true;
      }
    }
  }

  // ---- Text that runs on from box to box

  /** How many lines there are down to this distance from the first one. */
  within(h) {
    const rows = this.place();
    const n = rows.findIndex((r) => r.y > h + 0.3 * r.big);
    return n < 0 ? rows.length : Math.max(n, 1);
  }
  /** Keeps the first `n` lines, and returns the paragraphs of the rest. */
  part(n) {
    const rest = [];
    const keep = [];
    let num = 0;
    for (const [i, p] of this.pars.entries()) {
      num = counted(p, this.pars[i - 1], num);
      if (n >= p.lines.length) keep.push(p);
      else {
        const goes = { ...p, lines: p.lines.slice(n), ...(!rest.length && num && p.num == null && { num, auto: true }) };
        if (n > 0) {
          keep.push({ ...p, lines: p.lines.slice(0, n), more: true });
          Object.assign(goes, { cont: true, ...(num && { num, auto: true }) });
        }
        rest.push(goes);
      }
      n = Math.max(0, n - p.lines.length);
    }
    this.pars = keep;
    return rest;
  }
  /** Puts paragraphs of another box after those that are here. `other`: that box is not as wide as this one. */
  add(pars, other) {
    const last = this.pars.at(-1);
    const news = pars.map((p, i) => ({ ...p, ...(last && p.auto && { num: undefined, auto: false }), lines: p.lines.map((l, k) => (i || k ? l : { ...l, dy: null })) }));
    const from = this.pars.length;
    if (news[0]?.cont && last?.more) {
      const at = last.lines.length;
      const end = last.lines[at - 1];
      const c = end.chars.at(-1);
      if (c && c.c !== ' ' && !/[-–—]/.test(c.c) && !wideScript(c.c)) last.lines[at - 1] = { ...end, chars: [...end.chars, { c: ' ', s: c.s, like: c.at ?? c.like }] };
      const [first] = news.splice(0, 1);
      if (other) last.lines.push({ ...first.lines[0], chars: first.lines.flatMap((l) => l.chars) }); else last.lines.push(...first.lines);
      last.more = first.more;
      this.flow(last, at, !!other);
    } else if (last) {
      last.more = false;
      if (news[0]) news[0].cont = false;
    }
    this.pars.push(...news);
    if (other) for (const p of this.pars.slice(from)) this.wrap(p);
  }
  /** What makes the text of a box different from another one. */
  get print() { return JSON.stringify(this.pars.map((p) => [!!p.cont, !!p.more, p.num, p.list, p.sign, p.align, p.left, p.first, p.k, ...p.lines.map((l) => trimmed(l.chars).map((c) => (c.at ? `${c.at} ${c.s.v}` : c.c + c.s.v)))])); }
  /** Gives the lines of the page other numbers, so that those of several boxes can be told apart. */
  shift(by) {
    const to = (at) => at && [at[0] + by, at[1]];
    const old = [];
    this.old.forEach((o, i) => { old[i + by] = o; });
    this.y ??= this.old[0]?.y ?? 0;
    this.old = old;
    for (const p of this.pars) for (const l of p.lines) l.chars = l.chars.map((c) => ({ ...c, at: to(c.at), like: to(c.like) }));
  }

  // ---- Places on the page

  /** Every line with its place: {x, y, fill, max, big, spread, mark}. `spread` is what each space gets on top. */
  place() {
    const out = [];
    let y = this.y ?? this.old[0]?.y ?? 0;
    // Where the text begins stays, also when its first line gets taller.
    const top = this.pars[0]?.lines[0];
    if (this.tall && top?.chars.length) y += 0.8 * (biggest(top.chars) - this.tall);
    let num = 0;
    this.pars.forEach((p, pi) => {
      num = counted(p, this.pars[pi - 1], num);
      p.lines.forEach((l, i) => {
        const big = biggest(l.chars) || p.mark?.size || l.big;
        if (pi || i) y += l.dy != null ? (l.dy * big) / l.big : p.k * big + (i ? 0 : p.before);
        const max = this.limit(p, i);
        const start = this.x + (p.rtl ? 0 : p.left + this.lead(p, i));
        const row = this.same(l);
        const text = trimmed(l.chars);
        const soft = i < p.lines.length - 1 || p.more;
        const at = { line: l, par: p, y, big, max, x: start, fill: null, spread: null, row, num };
        if (p.align === 'both' && soft && text.some((c) => c.c === ' ')) {
          at.fill = max;
          at.spread = (max - width(text, true)) / text.filter((c) => c.c === ' ').length;
        } else if (p.align === 'center' || p.align === 'right' || (p.rtl && p.align === 'both')) at.x += (max - width(text)) * (p.align === 'center' ? 0.5 : 1);
        if (row >= 0) {
          const was = this.old[row];
          // As it is on the page, if it still belongs there.
          const off = p.align === p.was ? 1.5 : 0.1;
          const fits = Math.abs(was.x - at.x) < off && (at.fill == null || Math.abs(was.w - at.fill) < 2 * off);
          if (fits) Object.assign(at, { x: was.x, fill: null, spread: null, max: null });
        } else if (l.chars[0]?.at && Math.abs(this.old[l.chars[0].at[0]]?.x - at.x) < 0.6 && at.fill == null) at.x = this.old[l.chars[0].at[0]].x;
        if (p.list && !i && !p.cont) {
          at.mark = { text: signOf(p.list, p.sign, num), x: (p.align === 'center' || p.align === 'right' ? at.x : this.x + p.left) - STEP, s: look({ ...p.mark, under: null, strike: null, rise: 0, d: { ...p.mark.d, ...(p.mark.under && { under: false }), ...(p.mark.strike && { strike: false }) } }), like: l.chars[0]?.at ?? l.chars[0]?.like };
          // A long number needs more room than others.
          at.mark.x -= Math.max(0, width([...at.mark.text].map((c) => ({ c, s: at.mark.s }))) + 3 - STEP);
          if (p.rtl) at.mark.x = this.x + this.w - p.left + STEP - width([...at.mark.text].map((c) => ({ c, s: at.mark.s })));
        }
        out.push(at);
      });
    });
    return out;
  }
  /** What the engine needs to write the lines. */
  lines() {
    const r = (v) => Math.round(v * 100) / 100;
    const nth = new Map(this.pars.map((p, i) => [p, i]));
    return this.place().map((at, n) => {
      const { par: p } = at;
      const pieces = [];
      let last;
      for (const c of trimmed(at.line.chars)) {
        const joins = last && last.s.d === c.s.d && (c.at ? last.at && c.at[0] === last.at[0] && c.at[1] === last.at[1] + 1 : !last.at && String(last.like) === String(c.like));
        if (joins) pieces.at(-1).text += c.c;
        else pieces.push({ text: c.c, at: c.at ?? null, like: c.like ?? null, ...c.s.d });
        last = c;
      }
      const note = this.noted ? JSON.stringify({ b: p.box ?? this.id, p: nth.get(p), i: n, a: p.align, ...(this.fixed && { w: r(this.w) }), ...(p.rtl ? { d: 'r' } : at.line.chars.some((c) => RTL.test(c.c)) && { d: 'l' }), ...(!this.fixed && this.pars.some((q) => q.rtl) && { e: r(this.w) }), l: r(p.left), f: r(p.first), k: r(p.k), s: r(p.before), o: r(at.x - this.x), ...(p.list && { m: p.list }), ...(p.num && { n: p.num }), ...(p.sign && { y: p.sign }), ...(this.flows && { c: this.flows, ...(p.cont && { j: 1 }), ...(p.more && { g: 1 }), ...(p.auto && { u: 1 }) }), ...(at.line.chars.some((c) => c.s.ls > 0.1 * c.s.size) && { t: 1 }) }) : null;
      return { x: at.x, y: at.y, fill: at.fill, max: at.max, rtl: !!p.rtl, note, pieces, mark: at.mark ? [{ text: at.mark.text, like: at.mark.like ?? null, ...at.mark.s.d }] : [], mark_x: at.mark?.x ?? 0 };
    });
  }
}
const fresh = () => crypto.getRandomValues(new Uint32Array(1))[0] >>> 1;
