// Small building blocks: elements, icons, events, messages, dialogs and menus.

export function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v == null || (v === false && !(k in el))) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'style' || k === 'dataset') Object.assign(el[k], v);
    else if (k in el && !k.startsWith('aria')) el[k] = v;
    else el.setAttribute(k === 'class' ? 'class' : k, v);
  }
  el.append(...kids.flat(2).filter((k) => k != null && k !== false));
  return el;
}

const NS = 'http://www.w3.org/2000/svg';
export function svg(tag, attrs = {}, ...kids) {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  el.append(...kids);
  return el;
}

// Drawn on a 20 x 20 grid with a 1.5 stroke.
const PATHS = {
  open: 'M2.5 15.5v-11h5l1.5 2h8v2M2.5 15.5l2.5-7h13l-2.5 7z',
  save: 'M3.5 3.5h10l3 3v10h-13zM6.5 3.5v4h6v-4M6 16.5v-5h8v5',
  undo: 'M7 4L3.5 7.5 7 11M3.5 7.5h8a4.5 4.5 0 0 1 0 9H8',
  redo: 'M13 4l3.5 3.5L13 11M16.5 7.5h-8a4.5 4.5 0 0 0 0 9H12',
  select: 'M5 3l10.5 7.2-4.7.9L8.2 15.6z',
  edit: 'M3 5V3.5h9V5M7.5 3.5v11M5.5 14.5h3M11 16.5l.6-2.6 4.6-4.6 2 2-4.6 4.6z',
  text: 'M3.5 5V3.5h9V5M8 3.5v13M6 16.5h4M15.5 11v6M12.5 14h6',
  picture: 'M2.5 4h15v12h-15zM2.5 13.5l4.5-4 3.5 3 2.5-2 4.5 3.5M13 7.2v.1',
  comment: 'M3 4h14v9.5h-7L6 17v-3.5H3zM6.5 7.5h7M6.5 10h4.5',
  sign: 'M2.5 16.5h15M4 13c2.5-1 6-8 4.5-9.5S5 8 6.5 11.5s3-2 4-2 .2 2.5 1.5 2.5 1.700-1.800 4.5-1.800',
  redact: 'M2.5 4h15M2.5 16h15M2.5 8h3M14.5 12h3M7.5 6.800h10v2.400h-10zM2.5 10.800h9.5v2.400H2.5z',
  pages: 'M3 3h5.5v6H3zM11.5 3H17v6h-5.5zM3 11.5h5.5v5.5H3zM11.5 11.5H17v5.5h-5.5z',
  find: 'M8.5 3a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11zM12.5 12.5L17 17',
  sidebar: 'M2.5 3.5h15v13h-15zM7.5 3.5v13M4.5 6.5h1M4.5 9h1',
  more: 'M4.5 10h.1M10 10h.1M15.5 10h.1',
  tools: 'M3 3.5h4v4H3zM10 5.5h7M3 12.5h4v4H3zM10 14.5h7M10 10h7M3.500 10h3',
  close: 'M5.5 5.5l9 9M14.5 5.5l-9 9',
  plus: 'M10 4v12M4 10h12',
  minus: 'M4 10h12',
  up: 'M5 12.5l5-5 5 5',
  down: 'M5 7.5l5 5 5-5',
  highlight: 'M4 13l7-8.5 4 3.5-7 8H4.5zM3 18h14',
  underline: 'M6 3.5v6a4 4 0 0 0 8 0v-6M4.5 17h11',
  strikeout: 'M14 5.5C13 3 6.5 2.800 6.5 6.5c0 4 8 2 8 6.5 0 3.800-7.5 4-8.800.8M3 10h14',
  note: 'M4 3.5h12v9l-4 4H4zM12 16.5v-4h4M7 7h6M7 10h3.5',
  pen: 'M3.5 16.5l1-4L14 3l3 3-9.5 9.5zM12 5l3 3',
  line: 'M4 16L16 4',
  arrow: 'M4 16L16 4M9 4h7v7',
  square: 'M3.5 5h13v10h-13z',
  circle: 'M10 4.5c4.200 0 7 2.5 7 5.5s-2.800 5.5-7 5.5S3 13 3 10s2.800-5.5 7-5.5z',
  copy: 'M7 7h9.5v9.5H7zM13 7V3.5H3.5V13H7',
  trash: 'M3.5 5.5h13M8 5.5v-2h4v2M5 5.5l.8 11h8.400l.8-11M8.5 8.5v5M11.5 8.5v5',
  left: 'M4 4v4h4M4.300 8A6.5 6.5 0 1 1 3.5 11',
  right: 'M16 4v4h-4M15.700 8A6.5 6.5 0 1 0 16.5 11',
  blank: 'M5 2.5h7l3.5 3.5v11.5H5zM12 2.5V6h3.5M10.200 9v5M7.700 11.5h5',
  file: 'M5 2.5h7l3.5 3.5v11.5H5zM12 2.5V6h3.5',
  insert: 'M3 3h8v5M3 3v14h5M10 10h7v7h-7zM13.5 11.700v3.600M11.700 13.5h3.600',
  extract: 'M4 3h7v5M4 3v14h7v-4M9 10.5h8M14 7.5l3 3-3 3',
  combine: 'M3 3h7v9H3zM7 12v5h10V7h-7',
  lock: 'M4.5 9h11v8h-11zM7 9V6.5a3 3 0 0 1 6 0V9',
  check: 'M4 10.5l4 4 8-9',
  certificate: 'M8 14H2.5V3.5h15V9M5.500 6.500h9M5.500 9.500h4M13.500 9.500a2.700 2.700 0 1 0 0 5.400 2.700 2.700 0 0 0 0-5.400zM12 14.600V18l1.500-1 1.500 1v-3.400',
  rosette: 'M10 2.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM7 11.700L5.500 17.500 10 15.200l4.500 2.300-1.500-5.800M7.800 7.500l1.600 1.600 2.900-3.200',
  verify: 'M3 13.500c2-1 4.500-6.500 3.300-7.700S3.800 9 5 11.500s2.800-1 3.800-1M3 17h6M11 14.500l2.500 2.500 4.500-6',
  idcard: 'M2.500 4.500h15v11h-15zM7 7.200a1.600 1.600 0 1 0 0 3.200 1.600 1.600 0 0 0 0-3.200zM4.500 13.200c.4-1.500 4.600-1.500 5 0M12 8h3.500M12 11h3.500',
  clock: 'M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM10 6v4.300l2.800 1.700',
  key: 'M6.500 6.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7zM10 10h7.500v3M14.500 10v2.300M6.500 9.900v.1',
  private: 'M8 3a2.600 2.600 0 1 0 0 5.200A2.600 2.600 0 0 0 8 3zM2.500 16.500c0-3.300 2.200-5.300 5.500-5.300M13 10.200a2.900 2.900 0 1 0 0 5.800 2.900 2.900 0 0 0 0-5.800zM15.200 15.300l2.300 2.200',
  blackpage: 'M4.500 2.500h11v15h-11zM7 5.500h6M7 7.200h6M7 8.900h6M7 10.600h6M7 12.300h6M7 14h6',
  envelope: 'M2.500 5h15v6M2.500 5v10H9M2.500 5.500L10 11l7.500-5.500M14.500 11.500a2 2 0 0 0-2 2V15h4v-1.500a2 2 0 0 0-2-2zM11.500 15h6v3h-6z',
  shield: 'M10 2.500l6.500 2.300v4.700c0 4-2.600 6.700-6.500 8-3.900-1.300-6.500-4-6.500-8V4.800zM10 6.500v4M10 13.200v.1',
};
export const icon = (name) => svg('svg', { viewBox: '0 0 20 20', class: 'icon', 'aria-hidden': 'true' }, svg('path', { d: PATHS[name] }));

/** A button with an icon, a label, or both. `label` is always read out. */
export function button(o) {
  const b = h('button', { type: 'button', class: o.class, title: o.title ?? (o.text ? null : o.label), 'aria-label': o.text ? null : o.label, 'aria-pressed': o.pressed == null ? null : String(o.pressed), disabled: o.disabled, onclick: o.onclick });
  if (o.icon) b.append(icon(o.icon));
  if (o.text) b.append(h('span', {}, o.text));
  return b;
}

const bus = new EventTarget();
export const on = (name, fn) => bus.addEventListener(name, (e) => fn(e.detail));
export const emit = (name, detail) => bus.dispatchEvent(new CustomEvent(name, { detail }));

export const $ = (id) => document.getElementById(id);
export const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
export const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;

export const APP = 'Quillfold';
export const isMac = /Mac/.test(navigator.platform);
/** Whether the key for shortcuts is held: Command on a Mac, Ctrl elsewhere. AltGr counts as Ctrl with Alt on Windows, and types letters. */
export const mod = (e) => (isMac ? e.metaKey : e.ctrlKey && !e.altKey);
const SLASH = isMac ? '/' : /[\\/]/;
export const fileName = (path) => path.split(SLASH).pop();

/** Choices that are remembered on this computer. */
export const prefs = {
  get(key, fallback) {
    try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; }
  },
  set(key, value) {
    try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* Full or blocked: it is only a convenience. */ }
  },
};

let hideToast;
export function toast(text, kind = '') {
  const t = $('toast');
  t.className = kind;
  t.replaceChildren(h('span', {}, text), button({ icon: 'close', label: 'Dismiss', onclick: () => (t.className = 'off') }));
  clearTimeout(hideToast);
  hideToast = setTimeout(() => (t.className = 'off'), kind === 'error' ? 9000 : 4500);
}

/** Thrown when the person backs out of something. Not an error to show. */
export const CANCELLED = new Error('cancelled');
export const report = (e) => {
  if (e === CANCELLED) return;
  if (e?.stack && e.name !== 'Error') console.error(e);
  toast(e?.message || String(e), 'error');
};
/** Wraps an event handler, so that whatever goes wrong in it is shown. */
export const safely = (fn) => async (...a) => { try { return await fn(...a); } catch (e) { report(e); } };

/** Shows a dialog and resolves with the value of the button that closed it, or null. */
export function dialog({ title, body = [], actions, wide, setup }) {
  return new Promise((resolve) => {
    const d = h('dialog', { class: wide === true ? 'wide' : wide || '', 'aria-label': title });
    const form = h('form', { method: 'dialog' },
      h('h2', {}, title),
      ...[body].flat().map((b) => (typeof b === 'string' ? h('p', {}, b) : b)),
      h('footer', {}, actions.map((a) => h('button', { type: 'submit', value: a.value, class: [a.primary && 'primary', a.danger && 'danger', a.apart && 'apart'].filter(Boolean).join(' '), formNoValidate: true }, a.text))),
    );
    // Enter in a field means the main button, not the first one.
    form.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && e.target.tagName === 'INPUT') {
        e.preventDefault();
        form.querySelector('footer .primary, footer .danger')?.click();
      }
    });
    d.append(form);
    d.addEventListener('close', () => { d.remove(); resolve(d.returnValue || null); });
    document.body.append(d);
    setup?.(d);
    d.showModal();
    (d.querySelector('[autofocus], input, textarea') ?? form.querySelector('footer .primary'))?.focus();
  });
}

export async function ask({ title, label, value = '', type = 'text', ok = 'OK', note }) {
  const input = h('input', { type, value, 'aria-label': label });
  const r = await dialog({ title, body: [note, h('label', { class: 'field' }, label, input)].filter(Boolean), actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: true }] });
  if (r !== 'ok') throw CANCELLED;
  return input.value;
}

/**
 * Asks for several things at once. Fields: {id, label, type, value, note, options, min, max, step, placeholder, when}.
 * Types: text, area, number, color, check, select (options: [[value, label]]), password, date, range, files.
 * `when(values)` hides a field while it returns false. `check(values)` returns a complaint, or nothing.
 * `extra` holds more elements below the fields; `change(values, dialog)` runs at the start and after every change.
 * Resolves with {id: value}. Backing out throws CANCELLED.
 */
export async function askForm({ title, note, fields, ok = 'OK', danger, check, extra = [], change, wide = true }) {
  const complaint = h('p', { class: 'complaint', role: 'alert', hidden: true });
  const rows = fields.map((f) => {
    const { id, label, type = 'text', value, options } = f;
    const props = { id: `f-${id}`, 'aria-label': label, min: f.min, max: f.max, step: f.step, placeholder: f.placeholder };
    let el;
    if (type === 'select') el = h('select', props, options.map(([v, text]) => h('option', { value: v, selected: v === value }, text)));
    else if (type === 'area') el = h('textarea', { ...props, rows: f.rows ?? 3, value: value ?? '' });
    else if (type === 'check') el = h('input', { ...props, type: 'checkbox', checked: !!value });
    else el = h('input', { ...props, type, value: value ?? '' });
    const row = h('label', { class: type === 'check' ? 'field tick' : 'field' }, type === 'check' ? [el, h('span', {}, label)] : [h('span', {}, label), el], f.note && h('small', {}, f.note));
    const get = () => (type === 'check' ? el.checked : type === 'number' || type === 'range' ? (el.value === '' ? null : +el.value) : el.value);
    return { f, el, row, get };
  });
  const values = () => Object.fromEntries(rows.map((r) => [r.f.id, r.get()]));
  let box;
  const refresh = () => {
    const v = values();
    for (const r of rows) r.row.hidden = !!r.f.when && !r.f.when(v);
    complaint.hidden = true;
    change?.(v, box);
  };
  return new Promise((resolve, reject) => {
    dialog({
      title, wide,
      body: [note, h('div', { class: 'fields', oninput: refresh, onchange: refresh }, rows.map((r) => r.row)), ...[extra].flat(), complaint].filter(Boolean),
      actions: [{ text: 'Cancel', value: '' }, { text: ok, value: 'ok', primary: !danger, danger }],
      setup: (d) => {
        box = d;
        refresh();
        d.querySelector('footer button[value=ok]').addEventListener('click', (e) => {
          const v = values();
          const wrong = rows.find((r) => !r.row.hidden && !r.el.checkValidity());
          const why = wrong ? `${wrong.f.label}: ${wrong.el.validationMessage}` : check?.(v);
          if (!why) return;
          e.preventDefault();
          complaint.textContent = why;
          complaint.hidden = false;
          wrong?.el.focus();
        });
      },
    }).then((r) => (r === 'ok' ? resolve(values()) : reject(CANCELLED)), reject);
  });
}

/** Shows how far a long job is. `work(step, stopped)` calls step(done, total, text); stopped() says whether to give up. */
export async function progress(title, work) {
  let stop = false;
  const bar = h('progress', { max: 1, 'aria-label': title });
  const text = h('p', {}, 'Starting…');
  let box;
  const closed = dialog({ title, body: [bar, text], actions: [{ text: 'Stop', value: '' }], setup: (d) => { box = d; d.addEventListener('cancel', (e) => { e.preventDefault(); stop = true; }); d.querySelector('footer button').addEventListener('click', (e) => { e.preventDefault(); stop = true; text.textContent = 'Stopping…'; }); } });
  try {
    return await work((done, total, say) => { bar.max = total; bar.value = done; if (!stop) text.textContent = say ?? `${done} of ${total}`; }, () => stop);
  } finally { box.close(); await closed; }
}

/** A menu under a button. Items: {text, run, disabled} or null for a line. */
export function popupMenu(anchor, items) {
  const m = h('div', { class: 'menu', role: 'menu', popover: 'auto' }, items.map((i) => i
    ? h('button', { type: 'button', role: 'menuitem', disabled: i.disabled, onclick: () => { m.hidePopover(); i.run(); } }, i.text)
    : h('hr')));
  document.body.append(m);
  m.addEventListener('toggle', (e) => { if (e.newState === 'closed') { m.remove(); anchor.focus(); } });
  m.addEventListener('keydown', (e) => {
    const all = [...m.querySelectorAll('button:enabled')];
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) { e.preventDefault(); all.at((all.indexOf(document.activeElement) + step) % all.length)?.focus(); }
  });
  m.showPopover();
  const r = anchor.getBoundingClientRect();
  m.style.left = `${clamp(r.left, 6, innerWidth - m.offsetWidth - 6)}px`;
  m.style.top = `${r.bottom + 4}px`;
  m.querySelector('button:enabled')?.focus();
}
