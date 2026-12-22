// The Edit tool (paragraphs and pictures already on the page) and the tools that add text and pictures.
import { makeBox } from './box.js';
import { call, pickFiles } from './host.js';
import { cssFamily, lineBox, measure } from './text.js';
import { S, addDecorator, css, hint, numberBox, refreshBar, separator, setTool, setUnfinished, settle, swatch, tools } from './tools.js';
import { CANCELLED, button, clamp, h, isMac, mod, prefs, report, safely } from './ui.js';

/** Scripts whose letters join up. Spacing the letters would tear them apart, so such lines are stretched. */
const JOINED = /[\u0590-\u1cff]/;
const near = (list, r) => list.reduce((best, b) => { const d = Math.hypot(b.rect.x - r.x, b.rect.y - r.y); return !best || d < best.d ? { b, d } : best; }, null)?.b;
const newStyle = () => prefs.get('text-style', { family: 'Helvetica', size: 12, color: [0, 0, 0], bold: false, italic: false });

let editor = null;

class Editor {
  /** Edits `block`, or writes new text at the point `at`. `click` puts the caret under the mouse. */
  constructor(pv, block, at, click) {
    Object.assign(this, { pv, block, at, changed: {}, shift: { dx: 0, dy: 0 } });
    this.style = block ? { family: block.family, size: block.size, color: block.color, bold: block.bold, italic: block.italic } : newStyle();
    this.ed = h('div', { class: 'ed', contentEditable: 'true', spellcheck: false, role: 'textbox', 'aria-multiline': 'true', 'aria-label': block ? 'Paragraph text' : 'New text', style: { color: css(this.style.color) } });
    const rect = block ? this.#layBlock() : this.#layNew();
    this.box = makeBox(pv, rect, { class: 'editor', label: 'Text being edited', border: true, move: async (_, d) => {
      this.shift = { dx: this.shift.dx + d.dx, dy: this.shift.dy + d.dy };
      // New text only comes into the document at the end, so until then only the frame moves.
      if (block && !(await this.finish())) throw CANCELLED;
    } });
    this.box.append(this.ed);
    pv.live.append(this.box);
    this.before = this.text();
    this.ed.addEventListener('keydown', (e) => this.#key(e));
    this.ed.addEventListener('beforeinput', (e) => { if (e.inputType.startsWith('format')) e.preventDefault(); });
    this.ed.addEventListener('paste', (e) => {
      e.preventDefault();
      document.execCommand('insertText', false, e.clipboardData.getData('text/plain').replace(/\r\n?/g, '\n'));
    });
    this.ed.addEventListener('drop', (e) => e.preventDefault());
    this.ed.focus({ preventScroll: true });
    this.#caret(click);
    editor = this;
    setUnfinished(() => this.finish());
    refreshBar();
  }

  /** One line of the editor for each line on the page, with the same baseline, width and look. */
  #layBlock() {
    const { block, ed } = this;
    const angle = (block.angle * Math.PI) / 180;
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    const r = block.rect;
    const mid = { x: r.x + r.w / 2, y: r.y + r.h / 2 };
    const lines = block.lines.map((l) => {
      const b = lineBox(l, angle);
      const [dx, dy] = [b.cx - mid.x, b.cy - mid.y];
      return { l, w: b.length, h: b.height, x: dx * c + dy * s - b.length / 2, y: dy * c - dx * s - b.height / 2 };
    });
    const x0 = Math.min(...lines.map((b) => b.x));
    const y0 = Math.min(...lines.map((b) => b.y));
    const [w, hh] = [Math.max(...lines.map((b) => b.x + b.w)) - x0, Math.max(...lines.map((b) => b.y + b.h)) - y0];
    let bottom = y0;
    for (const { l, w: width, h: height, x, y } of lines) {
      const m = measure(l, l.text);
      const top = y + l.base - (height + (m.up - m.down) * l.size) / 2;
      const line = h('div', { class: 'ln', style: {
        fontFamily: cssFamily(l), fontSize: `${l.size}px`, fontWeight: l.bold ? 700 : 400, fontStyle: l.italic ? 'italic' : 'normal',
        // In units of the font size, so that all of it follows a change of size.
        lineHeight: '1.1', height: '1.1em', marginTop: `${(top - bottom) / l.size}em`, marginLeft: `${(x - x0) / l.size}em`,
      } }, l.text || h('br'));
      if (m.width && JOINED.test(l.text)) line.style.transform = `scaleX(${width / (m.width * l.size)})`;
      else if (m.width) line.style.letterSpacing = `${(width / l.size - m.width) / l.text.length}em`;
      ed.append(line);
      bottom = top + height;
    }
    ed.style.setProperty('--paper', this.pv.background(r));
    Object.assign(ed.style, { minWidth: `${w}px`, minHeight: `${hh}px`, transform: angle ? `rotate(${angle}rad)` : '', transformOrigin: `${w / 2}px ${hh / 2}px` });
    return { x: mid.x - w / 2, y: mid.y - hh / 2, w, h: hh };
  }
  #layNew() {
    const { size } = this.style;
    this.ed.append(h('div', { class: 'ln' }, h('br')));
    this.ed.classList.add('new');
    this.#restyle();
    // The engine puts the first baseline one text size below the point.
    const m = measure(this.style, 'x');
    return { x: this.at.x, y: this.at.y + size * (0.4 - (m.up - m.down) / 2), w: Math.min(size * 8, Math.max(this.pv.page.w - this.at.x, 20)), h: size * 1.2 };
  }
  #restyle() {
    const { family, size, color, bold, italic } = this.style;
    Object.assign(this.ed.style, { color: css(color) });
    if (!this.block) {
      Object.assign(this.ed.style, { fontFamily: cssFamily({ family }), fontSize: `${size}px`, fontWeight: bold ? 700 : 400, fontStyle: italic ? 'italic' : 'normal' });
      return;
    }
    const c = this.changed;
    for (const line of this.ed.children) {
      if ('family' in c || 'bold' in c || 'italic' in c) Object.assign(line.style, { letterSpacing: '', transform: '' });
      if ('family' in c) line.style.fontFamily = cssFamily({ family });
      if ('size' in c) line.style.fontSize = `${size}px`;
      if ('bold' in c) line.style.fontWeight = bold ? 700 : 400;
      if ('italic' in c) line.style.fontStyle = italic ? 'italic' : 'normal';
    }
  }
  set(change) {
    Object.assign(this.style, change);
    Object.assign(this.changed, change);
    if (!this.block) prefs.set('text-style', this.style);
    this.#restyle();
    this.ed.focus({ preventScroll: true });
    refreshBar();
  }

  #caret(click) {
    const sel = getSelection();
    const r = click && document.caretRangeFromPoint?.(click.x, click.y);
    if (r && this.ed.contains(r.startContainer)) { sel.removeAllRanges(); sel.addRange(r); }
    else { sel.selectAllChildren(this.ed); sel.collapseToEnd(); }
  }
  #key(e) {
    if (e.isComposing) return;
    const cmd = mod(e);
    if (e.key === 'Escape') this.close();
    else if (cmd && e.key === 'Enter') this.finish();
    else if (cmd && e.key === 'b') this.set({ bold: !this.style.bold });
    else if (cmd && e.key === 'i') this.set({ italic: !this.style.italic });
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  text() {
    const lines = [];
    const walk = (node) => {
      for (const n of node.childNodes) {
        if (n.nodeType === Node.TEXT_NODE) { if (!lines.length) lines.push(''); lines[lines.length - 1] += n.data; }
        else if (n.tagName === 'BR') { if (n.nextSibling) lines.push(''); }
        else { if (n.tagName === 'DIV') lines.push(''); walk(n); }
      }
    };
    walk(this.ed);
    // Typed spaces can come out as fixed ones.
    return lines.join('\n').replace(/\u00a0/g, ' ');
  }

  /** Puts the changes into the document. Returns whether that worked; if not, the editor stays open. */
  finish() {
    return (this.finishing ??= this.#finish().finally(() => { this.finishing = null; }));
  }
  async #finish() {
    const { pv, block, changed, shift } = this;
    const text = this.text();
    const page = pv.i;
    this.box.classList.add('busy');
    try {
      const only = { pages: [page] };
      if (!block) {
        if (text.trim()) await S.doc.run('add_text', { page, x: this.at.x + shift.dx, y: this.at.y + shift.dy, text, style: this.style }, only);
      } else {
        if (text !== this.before || Object.keys(changed).length) {
          await S.doc.run('edit_block', { page, id: block.id, text, style: changed }, only);
          Object.assign(this, { before: text, changed: {} });
        }
        if (shift.dx || shift.dy) {
          // The edit may have renumbered the paragraphs.
          const now = near(await S.doc.get('blocks', page), block.rect);
          if (now) await S.doc.run('move_block', { page, id: now.id, ...shift }, only);
        }
      }
      await pv.painted();
      this.close();
      return true;
    } catch (e) {
      report(e === CANCELLED ? e : new Error(`${e.message} Your text is still open. Press Esc to leave the page as it was.`));
      this.shift = { dx: 0, dy: 0 };
      this.box.classList.remove('busy');
      this.ed.focus({ preventScroll: true });
      return false;
    }
  }
  close() {
    this.box.remove();
    if (editor !== this) return;
    editor = null;
    setUnfinished(null);
    refreshBar();
  }
}

// A click anywhere outside applies the text.
document.addEventListener('pointerdown', (e) => {
  if (editor && !e.target.closest('.editor, #props, #props-handle, dialog, .menu')) editor.finish();
}, true);

async function openAt(pv, block, click) {
  if (!(await settle())) return;
  if (click) {
    const { x, y } = pv.toPoint(click.clientX, click.clientY);
    const hit = (b) => x >= b.rect.x && y >= b.rect.y && x <= b.rect.x + b.rect.w && y <= b.rect.y + b.rect.h;
    block = (await S.doc.get('blocks', pv.i)).filter(hit).sort((a, b) => a.rect.w * a.rect.h - b.rect.w * b.rect.h)[0];
  }
  if (block?.editable) new Editor(pv, block, null, click && { x: click.clientX, y: click.clientY });
}

// ---- Frames around everything that can be edited

/** Where the thing that was just moved or added will be. */
let focusNext = null;
addDecorator(async (pv, ok) => {
  if (S.tool !== 'edit') return;
  const [blocks, objects] = await Promise.all([S.doc.get('blocks', pv.i), S.doc.get('objects', pv.i)]);
  if (!ok()) return;
  const only = { pages: [pv.i] };
  const run = (cmd, args) => S.doc.run(cmd, { page: pv.i, ...args }, only);
  /** What was moved stays selected. */
  const moveTo = (rect, cmd, args) => { focusNext = { page: pv.page, rect }; return run(cmd, args); };
  const pictures = objects.filter((o) => o.kind === 'image').map((o) => {
    const el = makeBox(pv, o.rect, {
      class: 'picture', label: 'Picture. Arrow keys move it, Delete removes it.', resize: true, ghost: true,
      move: (to) => moveTo(to, 'move_object', { id: o.id, to }),
      remove: () => run('delete_object', { id: o.id }),
    });
    return { el, rect: o.rect };
  });
  const paragraphs = blocks.map((b) => {
    const { rect } = b;
    if (!b.editable) return { rect, el: makeBox(pv, b.rect, { class: 'locked', label: 'Text that cannot be edited', title: 'This text cannot be edited: its font has no usable letters, or it is drawn as part of a graphic.' }) };
    const start = b.lines[0].text.slice(0, 60);
    const el = makeBox(pv, rect, {
      class: 'paragraph', label: `Paragraph: ${start}. Enter edits it, Delete removes it.`, border: true, ghost: true,
      open: safely((e) => openAt(pv, b, e)),
      move: (to, d) => moveTo(to, 'move_block', { id: b.id, ...d }),
      remove: () => run('delete_block', { id: b.id }),
    });
    return { el, rect };
  });
  const all = [...pictures, ...paragraphs];
  pv.over.replaceChildren(...all.map((x) => x.el));
  const at = focusNext?.page === pv.page && focusNext.rect;
  const moved = at && all.find(({ rect: r }) => ['x', 'y', 'w', 'h'].every((k) => Math.abs(r[k] - at[k]) < 2));
  if (moved) {
    moved.el.focus({ preventScroll: true });
    focusNext = null;
  }
});

// ---- Options

let families = null;
function styleControls(style, set, about) {
  if (!families) call('fonts').then((f) => { families = f; refreshBar(); }, report);
  const list = [...new Set([style.family, ...(families ?? [])])].filter(Boolean);
  const toggle = (key, label, text) => button({ class: `letter ${key}`, text, title: label, pressed: style[key], onclick: () => set({ [key]: !style[key] }) });
  return [
    h('select', { class: 'family', 'aria-label': 'Font', title: 'Font', onchange: (e) => set({ family: e.target.value }) },
      !style.family && h('option', { value: '', disabled: true, selected: true }, 'Font of the document'),
      list.map((f) => h('option', { value: f, selected: f === style.family }, f))),
    numberBox('Text size', style.size, { min: 1, max: 500, step: 0.5 }, (size) => set({ size })),
    toggle('bold', 'Bold', 'B'), toggle('italic', 'Italic', 'I'),
    swatch('Text colour', style.color, (color) => set({ color })),
    separator(), about,
  ].flat();
}
const editing = () => [
  button({ class: 'primary', text: 'Apply', title: `Apply (${isMac ? 'Command' : 'Ctrl'}-Enter)`, onclick: () => editor?.finish() }),
  button({ text: 'Cancel', title: 'Cancel (Escape)', onclick: () => editor?.close() }),
];

tools.edit = {
  label: 'Edit', icon: 'edit', title: 'Edit text and pictures',
  bar: () => (editor
    ? styleControls(editor.style, (c) => editor.set(c), editing())
    : hint('Click a paragraph to change its text. Drag its border to move it. Click a picture to move or resize it.')),
  // The frames take a moment to appear. A click before that still opens the text under it.
  press: safely(async (pv, e) => {
    if (editor || pv.over.childElementCount) return;
    e.preventDefault();
    await openAt(pv, null, e);
  }),
};

tools.text = {
  label: 'Add text', icon: 'text', title: 'Add new text',
  bar: () => styleControls(editor?.style ?? newStyle(), (c) => (editor ? editor.set(c) : (prefs.set('text-style', { ...newStyle(), ...c }), refreshBar())), editor ? editing() : hint('Click where the text should start.')),
  press: safely(async (pv, e, { x, y }) => {
    e.preventDefault();
    if (editor) return;
    const { size } = newStyle();
    new Editor(pv, null, { x, y: clamp(y - size * 0.7, 0, pv.page.h - size) });
  }),
};

/** Puts a picture of `size` in the middle of what is on screen, ready to be moved and resized. */
async function placePicture(source, size) {
  if (!(await setTool('edit'))) return;
  const { pv, x, y } = S.view.middle();
  const { w: pw, h: ph } = pv.page;
  const k = Math.min(0.75, (pw * 0.5) / size[0], (ph * 0.5) / size[1]);
  const [w, hh] = [size[0] * k, size[1] * k];
  const at = { x: clamp(x - w / 2, 0, pw - w), y: clamp(y - hh / 2, 0, ph - hh), w, h: hh };
  focusNext = { page: pv.page, rect: at };
  await S.doc.run('add_image', { page: pv.i, at, ...source }, { pages: [pv.i] });
}
export async function addPicture() {
  const [path] = await pickFiles('picture');
  if (path) await placePicture({ path }, await call('picture_size', { path }));
}
