// Page thumbnails: a column in the sidebar, and the Pages view for arranging pages.
import { pickFiles, pickSave, call } from './host.js';
import { S, hint, refreshBar, setTool, settle, tools } from './tools.js';
import { $, clamp, emit, fileName, h, mod, on, plural, safely, toast } from './ui.js';
import { addSource, paint, picture, pump } from './view.js';

class Thumbs {
  /** `arrange` allows choosing several pages and dragging them. `open(i)` runs for a chosen page. */
  constructor({ width, arrange, open, label }) {
    Object.assign(this, { width, arrange, open });
    this.items = new Map();
    this.chosen = new Set();
    this.el = h('div', { class: `thumbs ${arrange ? 'arrange' : ''}`, role: 'listbox', 'aria-label': label, 'aria-multiselectable': arrange ? 'true' : null, style: { gridTemplateColumns: arrange ? `repeat(auto-fill, ${width + 34}px)` : '' } });
    // Pictures exist only for pages near the visible part.
    this.seen = new IntersectionObserver((entries) => {
      for (const e of entries) {
        const it = e.target.item;
        it.near = e.isIntersecting;
        if (!it.near) { it.ver = -1; it.canvas.width = 0; }
      }
      pump();
    }, { root: this.el, rootMargin: '300px' });
    this.el.addEventListener('keydown', (e) => this.#key(e));
    if (arrange) this.el.addEventListener('pointerdown', (e) => this.#press(e));
    addSource(() => this.nextPicture());
  }
  get pages() { return this.doc?.pages ?? []; }

  sync(doc) {
    this.doc = doc;
    const pages = new Set(this.pages);
    for (const [p, it] of this.items) if (!pages.has(p)) { this.seen.unobserve(it.el); it.el.remove(); this.items.delete(p); this.chosen.delete(p); }
    this.pages.forEach((p, i) => {
      let it = this.items.get(p);
      if (!it) {
        it = { canvas: h('canvas'), number: h('span'), ver: -1 };
        it.el = h('div', { class: 'thumb', role: 'option', tabIndex: -1, onclick: (e) => this.choose(p, e), ondblclick: () => this.open(this.pages.indexOf(p)) }, h('div', { class: 'paper' }, it.canvas), it.number);
        it.el.item = it;
        this.items.set(p, it);
        this.seen.observe(it.el);
      }
      const k = this.width / Math.max(p.w, p.h);
      Object.assign(it.canvas.style, { width: `${p.w * k}px`, height: `${p.h * k}px` });
      it.scale = k;
      const called = doc.called(i);
      it.number.textContent = called;
      it.number.title = called === String(i + 1) ? '' : `${called}: page ${i + 1} of ${this.pages.length}`;
      it.el.setAttribute('aria-label', called === String(i + 1) ? `Page ${called}` : `Page ${called}, number ${i + 1} in the file`);
      if (this.el.children[i] !== it.el) this.el.insertBefore(it.el, this.el.children[i] ?? null);
    });
    this.show();
    pump();
  }
  nextPicture() {
    if (!this.el.offsetParent || !this.doc) return null;
    for (const [i, page] of this.pages.entries()) {
      const it = this.items.get(page);
      if (!it?.near || it.ver === page.ver || it.loading || it.failed === page.ver) continue;
      const { doc } = this;
      const { ver } = page;
      it.loading = true;
      return async () => {
        try {
          const img = await picture(doc, i, it.scale * (window.devicePixelRatio || 1));
          if (it.near && page.ver === ver) { paint(it.canvas, img); it.ver = ver; }
        } catch { it.failed = ver; } finally { it.loading = false; }
      };
    }
    return null;
  }

  /** Marks the chosen pages, and the current one in the sidebar. */
  show(current = this.current) {
    this.current = current;
    this.pages.forEach((p, i) => {
      const { el } = this.items.get(p);
      const chosen = this.arrange ? this.chosen.has(p) : i === current;
      el.classList.toggle('chosen', chosen);
      el.setAttribute('aria-selected', String(chosen));
      el.tabIndex = i === (this.focused ?? current ?? 0) ? 0 : -1;
    });
  }
  choose(p, e = {}) {
    const i = this.pages.indexOf(p);
    this.focused = i;
    if (!this.arrange) return this.open(i);
    if (e.shiftKey && this.anchor != null) {
      const [a, b] = [Math.min(this.anchor, i), Math.max(this.anchor, i)];
      this.chosen = new Set(this.pages.slice(a, b + 1));
    } else if (mod(e) || e.toggle) {
      if (!this.chosen.delete(p)) this.chosen.add(p);
      this.anchor = i;
    } else {
      this.chosen = new Set([p]);
      this.anchor = i;
    }
    this.show();
    refreshBar();
  }
  indexes() { return this.pages.map((p, i) => (this.chosen.has(p) ? i : -1)).filter((i) => i >= 0); }

  #key(e) {
    const i = this.pages.findIndex((p) => this.items.get(p).el === document.activeElement);
    if (i < 0) return;
    const across = this.arrange ? Math.max(1, Math.round(this.el.clientWidth / (this.el.children[1]?.offsetLeft - this.el.children[0].offsetLeft || this.el.clientWidth))) : 1;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -across, ArrowDown: across }[e.key];
    if (step && e.altKey && this.arrange) {
      const at = this.indexes();
      if (at.length) movePages(at, clamp(at[0] + Math.sign(step), 0, this.pages.length - at.length));
    } else if (step) {
      const to = clamp(i + step, 0, this.pages.length - 1);
      this.choose(this.pages[to], e);
      this.items.get(this.pages[to]).el.focus();
    } else if (e.key === 'Enter') this.open(i);
    else if (e.key === ' ') this.choose(this.pages[i], { toggle: true });
    else if (e.key === 'a' && mod(e) && this.arrange) { this.chosen = new Set(this.pages); this.show(); refreshBar(); }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && this.arrange) deletePages();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  #press(e) {
    const thumb = e.target.closest('.thumb');
    if (!thumb || e.button) return;
    const page = this.pages.find((p) => this.items.get(p).el === thumb);
    let gap = null;
    let tag = null;
    const mark = (i) => {
      this.el.querySelectorAll('.before, .after').forEach((el) => el.classList.remove('before', 'after'));
      gap = i;
      if (i != null) this.el.children[Math.min(i, this.pages.length - 1)].classList.add(i < this.pages.length ? 'before' : 'after');
    };
    const move = (m) => {
      if (!tag && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 6) return;
      if (!tag) {
        if (!this.chosen.has(page)) this.choose(page);
        tag = h('div', { class: 'drag-tag' }, plural(this.chosen.size, 'page'));
        document.body.append(tag);
      }
      Object.assign(tag.style, { left: `${m.clientX + 12}px`, top: `${m.clientY + 12}px` });
      const box = this.el.getBoundingClientRect();
      if (m.clientY < box.top + 40) this.el.scrollTop -= 14;
      if (m.clientY > box.bottom - 40) this.el.scrollTop += 14;
      const under = document.elementFromPoint(m.clientX, m.clientY);
      // Outside the grid there is no place to put them. In a space between two pages the last place counts.
      if (!under?.closest('.arrange')) return mark(null);
      const over = under.closest('.thumb');
      if (!over) return;
      const r = over.getBoundingClientRect();
      mark([...this.el.children].indexOf(over) + (m.clientX > r.left + r.width / 2 ? 1 : 0));
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      if (!tag) return;
      tag.remove();
      const to = gap;
      mark(null);
      // The click that ends a drag must not change the choice.
      const ignore = (c) => c.stopPropagation();
      this.el.addEventListener('click', ignore, { capture: true, once: true });
      // A drag that ends outside has no such click, and the next real one must count.
      setTimeout(() => this.el.removeEventListener('click', ignore, { capture: true }));
      const at = this.indexes();
      if (to != null) movePages(at, to - at.filter((i) => i < to).length);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  }
}

// ---- Changes to the pages

const range = (n) => Array.from({ length: n }, (_, i) => i);
const movePages = safely(async (pages, to) => {
  const order = range(S.doc.pages.length).filter((i) => !pages.includes(i));
  order.splice(to, 0, ...pages);
  if (order.every((v, i) => v === i)) return;
  await S.doc.run('move_pages', { pages, to }, { order });
});
/** The pages a page tool works on: the chosen ones in the Pages view, elsewhere the current page. */
export const pagesToUse = () => (S.tool === 'pages' ? grid.indexes() : [S.view.current ?? 0]);
const deletePages = safely(async () => {
  const pages = pagesToUse();
  if (!pages.length) return;
  await S.doc.run('delete_pages', { pages }, { order: range(S.doc.pages.length).filter((i) => !pages.includes(i)) });
  toast(`${plural(pages.length, 'page')} deleted. Undo brings ${pages.length === 1 ? 'it' : 'them'} back.`);
});
const rotate = (turns) => safely(async () => {
  const pages = pagesToUse();
  await S.doc.run('rotate_pages', { pages, turns }, { pages });
});
/** New pages go after the last chosen page, or to the end. */
const insertAt = () => (pagesToUse().at(-1) ?? S.doc.pages.length - 1) + 1;
const inserted = (at) => (info) => {
  const old = S.doc.pages.length;
  const order = range(old);
  order.splice(at, 0, ...Array(info.pages.length - old).fill(null));
  return { order };
};
const insertBlank = safely(async () => { const at = insertAt(); await S.doc.run('insert_blank', { at }, inserted(at)); });
const insertPdf = safely(async () => {
  const at = insertAt();
  const [path] = await pickFiles('pdf');
  if (path) await S.doc.run('insert_doc', { path, at }, inserted(at));
});
const extract = safely(async () => {
  const pages = pagesToUse();
  const path = await pickSave('pdf', S.doc.info.name.replace(/\.pdf$/i, '') + ' pages.pdf');
  if (!path) return;
  await call('extract', { doc: S.doc.id, pages, path });
  toast(`${plural(pages.length, 'page')} saved as ${fileName(path)}.`);
});

export const grid = new Thumbs({ width: 150, arrange: true, label: 'Pages', open: async (i) => { if (await setTool('select')) S.view.goTo(i); } });
grid.el.id = 'grid';
export const column = new Thumbs({ width: 128, label: 'Page thumbnails', open: (i) => S.view.goTo(i) });

tools.pages = {
  label: 'Pages', icon: 'pages', title: 'Arrange, rotate, insert and delete pages',
  enter: () => { $('views').classList.add('arranging'); grid.sync(S.doc); },
  leave: () => $('views').classList.remove('arranging'),
  quiet: true,
  bar: () => {
    const n = grid.indexes().length;
    emit('view');
    return hint(n ? `${plural(n, 'page')} selected` : 'Click pages to select them, drag to reorder.');
  },
};
/** The page tools as buttons for the ribbon. */
export const pageButtons = Object.fromEntries([
  ['rotate-left', 'left', 'Rotate left', '', rotate(-1), true], ['rotate-right', 'right', 'Rotate right', '', rotate(1), true],
  ['delete-pages', 'trash', 'Delete', 'Deletes the chosen pages, or this page', deletePages, true],
  ['extract-pages', 'extract', 'Extract', 'Saves the chosen pages, or this page, as a new PDF', extract, true],
  ['insert-blank', 'blank', 'Blank page', 'Adds an empty page after this one', insertBlank], ['insert-pdf', 'insert', 'Insert PDF', 'Adds the pages of another PDF after this page', insertPdf],
].map(([id, icon, label, title, run, need]) => [id, { icon, label, title: title || label, run: safely(async () => { if (await settle()) await run(); }), off: () => !S.doc || (need && !pagesToUse().length) }]));

function refresh() {
  if (!S.doc) return;
  if (column.el.isConnected) column.sync(S.doc);
  if (S.tool === 'pages') { grid.sync(S.doc); refreshBar(); }
}
on('changed', refresh);
on('active', () => { grid.chosen.clear(); refresh(); });
on('page', (view) => {
  if (view !== S.view || !column.el.isConnected || column.doc !== S.doc) return;
  column.show(view.current);
  column.items.get(S.doc.pages[view.current])?.el.scrollIntoView({ block: 'nearest' });
});
