// Shared by the form and accessibility tools: the panel on the right, page ranges, and the list of all form fields.
import { call } from '../host.js';
import { S, tools } from '../tools.js';
import { $, button, h, on } from '../ui.js';

// ---- The panel on the right

let now = null;
/** Shows a panel right of the pages, with buttons on top. `close()` runs when the person closes it or another panel takes its place. */
export function openAside(id, title, node, close, controls = []) {
  if (now && now.id !== id) leave();
  if (!now) {
    now = { id, el: h('aside', { class: 'inspector' }) };
    $('stage').append(now.el);
  }
  now.close = close;
  now.el.setAttribute('aria-label', title);
  now.el.replaceChildren(h('header', {}, h('h2', {}, title), button({ icon: 'close', label: 'Close', onclick: () => leave() })), controls.length ? h('div', { class: 'controls' }, controls) : '', node);
}
/** Closes the panel, or only the one with this name, without calling its `close()`. */
export function closeAside(id) {
  if (!now || (id && now.id !== id)) return null;
  const old = now;
  now = null;
  old.el.remove();
  return old;
}
const leave = () => closeAside()?.close?.();
export const asideIs = (id) => now?.id === id;
on('active', () => closeAside());
// Tools with settings of their own need the room.
on('tool', () => { if (!tools[S.tool].quiet) closeAside(); });

// ---- Fields

/** All fields of a document as the designer sees them, read once per revision. */
export function fieldsOf(doc) {
  if (doc.designed?.rev !== doc.info.rev) {
    const { rev } = doc.info;
    const list = call('design', { doc: doc.id }).catch((e) => { if (doc.designed?.rev === rev) doc.designed = null; throw e; });
    doc.designed = { rev, list };
  }
  return doc.designed.list;
}
/** The pages that have fields. A calculation can change any of them. */
export const formPages = async (doc, more = []) => ({ pages: [...new Set([...(await fieldsOf(doc)).map((f) => f.page), ...more])] });

export const KIND_LABELS = { text: 'Text field', check: 'Tick box', radio: 'Radio button', combo: 'Drop-down', list: 'List', button: 'Button', picture: 'Picture', barcode: 'Barcode', signature: 'Signature' };

// ---- Small things

/** Reads "1-3, 5" as page indexes. Returns null if it makes no sense. */
export function readPages(text, count) {
  const out = new Set();
  for (const part of text.split(/[,;]/).map((s) => s.trim()).filter(Boolean)) {
    const m = /^(\d+)(?:\s*[-–]\s*(\d+))?$/.exec(part);
    const [a, b] = m ? [+m[1], +(m[2] ?? m[1])] : [0, 0];
    if (a < 1 || b < a || b > count) return null;
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  return out.size ? [...out].sort((a, b) => a - b) : null;
}
/** The way dates are written with numbers in the person's country. */
export const datePattern = () => new Intl.DateTimeFormat(undefined, { year: 'numeric', month: '2-digit', day: '2-digit' }).formatToParts(new Date(2000, 0, 2)).map((p) => ({ year: 'yyyy', month: 'mm', day: 'dd' })[p.type] ?? (p.type === 'literal' ? p.value.replace(/[^ ./-]/g, '') : '')).join('').trim();

/** Follows the pointer until it is let go. */
export function follow(move, done) {
  const stop = (e) => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', stop);
    removeEventListener('pointercancel', stop);
    done(e);
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', stop);
  addEventListener('pointercancel', stop);
}
export const setRect = (el, r) => Object.assign(el.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
export const pageViews = () => [...(S.view?.mounted.values() ?? [])];
