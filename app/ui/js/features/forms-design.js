// The form designer: draws, arranges and sets up form fields, reviews found ones, and changes the tab order.
import { call, pickFiles } from '../host.js';
import { linesOf, toGrid } from '../snap.js';
import { S, addDecorator, hint, redecorate, refreshBar, setTool, tools } from '../tools.js';
import { askForm, button, clamp, emit, h, mod, on, plural, popupMenu, prefs, progress, report, safely, toast } from '../ui.js';
import { actionPart } from './forms-actions.js';
import { START, barcodePart } from './forms-barcode.js';
import { KIND_LABELS, closeAside, datePattern, fieldsOf, follow, formPages, openAside, pageViews, readPages, setRect } from './forms-kit.js';

const SIZES = { text: [150, 20], date: [90, 20], check: [14, 14], radio: [14, 14], combo: [150, 20], list: [150, 60], signature: [180, 40], button: [90, 24], picture: [100, 120], barcode: [100, 100] };
const ICONS = { text: 'fieldText', date: 'fieldDate', check: 'fieldTick', radio: 'fieldRadio', combo: 'fieldCombo', list: 'fieldList', signature: 'fieldSign', button: 'fieldButton', picture: 'fieldPicture', barcode: 'fieldBarcode' };
const TITLES = { ...KIND_LABELS, date: 'Date field' };
const NAMES = { text: 'Text', date: 'Date', check: 'Box', radio: 'Group', combo: 'Choice', list: 'List', signature: 'Signature', button: 'Button', picture: 'Picture', barcode: 'Barcode' };
const LOOK = ['font', 'size', 'color', 'fill', 'border', 'width', 'line'];
const look = () => prefs.get('field-look', { font: 'Helvetica', size: 11, color: [0, 0, 0], fill: null, border: [140, 140, 140], width: 1, line: 'solid' });

/** `chosen` holds "page:id" of the fields that are selected. `kind` is the field to draw next. `order` holds the fields clicked in tab order mode. */
const D = { chosen: new Set(), kind: null, order: null, found: null, clip: null, list: [] };
const keyOf = (f) => `${f.page}:${f.id}`;
const atOf = (list) => list.map((f) => [f.page, f.id]);
const chosen = () => D.list.filter((f) => D.chosen.has(keyOf(f)));
const names = (kind) => D.list.filter((f) => f.kind === kind).map((f) => f.name);

async function load() {
  const { doc } = S;
  const list = await fieldsOf(doc);
  if (doc !== S.doc) return false;
  D.list = list;
  for (const k of D.chosen) if (!list.some((f) => keyOf(f) === k)) D.chosen.delete(k);
  return true;
}
/** Runs a change, and selects what it made. */
async function change(cmd, args, more = []) {
  try {
    const r = await S.doc.run(cmd, args, await formPages(S.doc, more));
    if (r.made) D.chosen = new Set(r.made.map(([p, i]) => `${p}:${i}`));
    await load();
  } finally { refresh(); redecorate(); }
}
/** The hint, the panel and the ribbon, which shows the kind of field to draw. */
function refresh() {
  if (S.tool === 'fields') refreshBar();
  panel();
  emit('view');
}
function choose(list, add = false) {
  if (!add) D.chosen.clear();
  for (const f of list) D.chosen.add(keyOf(f));
  mark();
  refresh();
}
/** Shows which boxes are selected, without making them again. */
function mark() {
  const one = D.chosen.size === 1;
  for (const pv of pageViews()) for (const el of pv.over.querySelectorAll('.fbox[data-key]')) {
    const has = D.chosen.has(el.dataset.key);
    el.classList.toggle('chosen', has);
    el.classList.toggle('single', has && one);
    el.setAttribute('aria-pressed', String(has));
  }
}

// ---- Boxes on the page

/** The focus is only put back, so the selection stays. */
let quiet = false;

addDecorator(async (pv, ok) => {
  if (S.tool !== 'fields') return;
  if (D.found) return pv.over.replaceChildren(...D.found.filter((f) => f.page === pv.i).map((f) => foundBox(pv, f)));
  await load();
  if (!ok() || S.tool !== 'fields' || D.found) return;
  const focus = pv.over.contains(document.activeElement) && document.activeElement.dataset.key;
  const mine = D.list.filter((f) => f.page === pv.i);
  pv.over.replaceChildren(...(D.order ? mine.map((f, i) => orderBox(pv, f, i)) : mine.map((f) => fieldBox(pv, f))));
  if (focus) {
    // New copies are selected, but the focus was still on the first one.
    const key = !D.chosen.size || D.chosen.has(focus) ? focus : [...D.chosen].find((k) => k.startsWith(`${pv.i}:`));
    quiet = true;
    pv.over.querySelector(`[data-key="${key}"]`)?.focus({ preventScroll: true });
    quiet = false;
  }
  mark();
});

const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
function fieldBox(pv, f) {
  const el = h('div', { class: `fbox kind-${f.kind}`, tabIndex: 0, role: 'button', 'aria-label': `${KIND_LABELS[f.kind]} ${f.name}`, title: f.tip ? `${f.name} – ${f.tip}` : f.name, dataset: { key: keyOf(f) } },
    h('span', { class: 'tag' }, f.kind === 'radio' ? `${f.name} (${f.export})` : f.name), HANDLES.map((c) => h('b', { class: `handle ${c}`, dataset: { c } })));
  setRect(el, f.rect);
  fit(el, pv);
  el.addEventListener('focus', () => { if (!quiet && !D.chosen.has(keyOf(f)) && el.matches(':focus-visible')) choose([f]); });
  el.addEventListener('pointerdown', (e) => {
    if (e.button || D.kind) return;
    e.stopPropagation();
    e.preventDefault();
    const { c } = e.target.dataset;
    // Shift on a handle is about the shape.
    const add = !c && (e.shiftKey || mod(e));
    if (add && D.chosen.has(keyOf(f))) { D.chosen.delete(keyOf(f)); mark(); refresh(); return; }
    if (add || !D.chosen.has(keyOf(f))) choose([f], add);
    el.focus({ preventScroll: true });
    if (c) resize(pv, f, c, e); else drag(pv, e, () => { if (!add && D.chosen.size > 1) choose([f]); });
  });
  return el;
}
/** There is no room for all handles on a small field. */
const fit = (el, pv) => el.classList.toggle('tiny', Math.min(parseFloat(el.style.width), parseFloat(el.style.height)) * pv.view.scale < 26);
on('zoom', () => { if (S.tool === 'fields') for (const pv of pageViews()) for (const el of pv.over.querySelectorAll('.fbox[data-key]')) fit(el, pv); });
/** Shows fields at new places while they are dragged. */
function preview(to) {
  for (const pv of pageViews()) for (const el of pv.over.querySelectorAll('.fbox[data-key]')) if (to.has(el.dataset.key)) setRect(el, to.get(el.dataset.key));
}
const move = (to) => change('place_fields', { to: [...to].map(([k, r]) => [...k.split(':').map(Number), r]) }).catch((e) => { report(e); });

/** Finds edges of other fields that are nearly in line. Returns how far to go, and draws the lines. */
function snap(pv, r, sides, off) {
  pv.live.querySelectorAll('.guide').forEach((g) => g.remove());
  if (off) return [0, 0];
  const near = 5 / pv.view.scale;
  const others = D.list.filter((f) => f.page === pv.i && !D.chosen.has(keyOf(f))).map((f) => f.rect);
  const best = (mine, theirs) => {
    let d = null;
    for (const a of mine) for (const b of theirs) if (Math.abs(b - a) < near && (d == null || Math.abs(b - a) < Math.abs(d.by))) d = { by: b - a, at: b };
    return d;
  };
  const own = linesOf(pv);
  const x = best(sides.x.map((s) => r.x + s * r.w), [...own.x, ...others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w])]);
  const y = best(sides.y.map((s) => r.y + s * r.h), [...own.y, ...others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h])]);
  if (x) pv.live.append(h('i', { class: 'guide up', style: { left: `${x.at}px` } }));
  if (y) pv.live.append(h('i', { class: 'guide', style: { top: `${y.at}px` } }));
  // Without another field near, the grid counts.
  const grid = (way) => (!sides[way].length ? 0 : toGrid(way === 'x' ? r.x + sides.x[0] * r.w : r.y + sides.y[0] * r.h));
  return [x?.by ?? grid('x'), y?.by ?? grid('y')];
}
const endSnap = (pv) => pv.live.querySelectorAll('.guide').forEach((g) => g.remove());

function drag(pv, e, click) {
  const start = chosen().map((f) => [keyOf(f), f.rect]);
  const mine = start.filter(([k]) => k.startsWith(`${pv.i}:`)).map(([, r]) => r);
  const all = mine.reduce((a, b) => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), r: Math.max(a.r, b.x + b.w), b: Math.max(a.b, b.y + b.h) }), { x: 1e9, y: 1e9, r: -1e9, b: -1e9 });
  let to = null;
  follow((m) => {
    if (!to && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 4) return;
    let [dx, dy] = [(m.clientX - e.clientX) / pv.view.scale, (m.clientY - e.clientY) / pv.view.scale];
    dx = clamp(dx, -all.x, pv.page.w - all.r);
    dy = clamp(dy, -all.y, pv.page.h - all.b);
    const [sx, sy] = snap(pv, { x: all.x + dx, y: all.y + dy, w: all.r - all.x, h: all.b - all.y }, { x: [0, 0.5, 1], y: [0, 0.5, 1] }, m.altKey);
    to = new Map(start.map(([k, r]) => [k, { ...r, x: r.x + dx + sx, y: r.y + dy + sy }]));
    preview(to);
  }, (u) => {
    endSnap(pv);
    if (!to) click();
    else if (u.type === 'pointerup') move(to);
    else redecorate();
  });
}
function resize(pv, f, c, e) {
  const s = f.rect;
  let r = null;
  follow((m) => {
    const p = pv.toPoint(m.clientX, m.clientY);
    const [x, y] = [clamp(p.x, 0, pv.page.w), clamp(p.y, 0, pv.page.h)];
    let [x0, y0, x1, y1] = [s.x, s.y, s.x + s.w, s.y + s.h];
    if (c.includes('w')) x0 = Math.min(x, x1 - 4);
    if (c.includes('e')) x1 = Math.max(x, x0 + 4);
    if (c.includes('n')) y0 = Math.min(y, y1 - 4);
    if (c.includes('s')) y1 = Math.max(y, y0 + 4);
    const sides = { x: c.includes('w') ? [0] : c.includes('e') ? [1] : [], y: c.includes('n') ? [0] : c.includes('s') ? [1] : [] };
    const [sx, sy] = snap(pv, { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, sides, m.altKey);
    if (sides.x[0] === 0) x0 += sx; else x1 += sx;
    if (sides.y[0] === 0) y0 += sy; else y1 += sy;
    // Tick boxes look best as squares. Shift lets them be any shape.
    if ((f.kind === 'check' || f.kind === 'radio') && c.length === 2 && !m.shiftKey) {
      const k = Math.max(x1 - x0, y1 - y0);
      if (c.includes('w')) x0 = x1 - k; else x1 = x0 + k;
      if (c.includes('n')) y0 = y1 - k; else y1 = y0 + k;
    }
    r = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    preview(new Map([[keyOf(f), r]]));
  }, (u) => {
    endSnap(pv);
    if (r && u.type === 'pointerup' && e.pointerId === u.pointerId) move(new Map([[keyOf(f), r]]));
    else redecorate();
  });
}

// ---- Drawing new fields, and selecting with a frame

function press(pv, e, a) {
  if (D.found || D.order) return;
  e.preventDefault();
  if (document.activeElement?.closest('.inspector, .fbox')) document.activeElement.blur();
  const { kind } = D;
  const el = h('div', { class: kind ? 'draft-field' : 'lasso' });
  pv.live.append(el);
  let r = null;
  follow((m) => {
    const b = pv.toPoint(m.clientX, m.clientY);
    const [x, y] = [clamp(b.x, 0, pv.page.w), clamp(b.y, 0, pv.page.h)];
    r = { x: Math.min(a.x, x), y: Math.min(a.y, y), w: Math.abs(x - a.x), h: Math.abs(y - a.y) };
    setRect(el, r);
  }, safely(async (u) => {
    el.remove();
    if (u.type !== 'pointerup') return;
    const big = r && r.w * pv.view.scale > 6 && r.h * pv.view.scale > 6;
    if (!kind) {
      const hit = big ? D.list.filter((f) => f.page === pv.i && f.rect.x < r.x + r.w && f.rect.x + f.rect.w > r.x && f.rect.y < r.y + r.h && f.rect.y + f.rect.h > r.y) : [];
      return choose(hit, e.shiftKey);
    }
    const [w, hh] = SIZES[kind];
    if (!big) r = { x: a.x, y: a.y - (hh < 30 ? hh / 2 : 0), w, h: hh };
    if (kind === 'check' || kind === 'radio') r.w = r.h = Math.max(6, Math.min(r.w, r.h));
    await add(kind, pv.i, r);
  }));
}
async function add(kind, page, rect) {
  const last = chosen().find((f) => f.kind === 'radio');
  const spec = { ...look(), kind: kind === 'date' ? 'text' : kind, name: NAMES[kind] };
  if (kind === 'date') spec.format = { kind: 'date', pattern: datePattern() };
  if (kind === 'text' && rect.h >= 36) spec.multiline = true;
  if (kind === 'combo' || kind === 'list') spec.options = ['First choice', 'Second choice'];
  if (kind === 'button') Object.assign(spec, { caption: 'Reset', action: { kind: 'reset' }, fill: spec.fill ?? [235, 235, 235] });
  // On white, so that it can be read whatever is below it.
  if (kind === 'barcode') Object.assign(spec, { barcode: { ...START }, fill: [255, 255, 255], color: [0, 0, 0] });
  if (kind === 'radio') {
    // Buttons drawn one after the other belong together. A new group starts when none is selected.
    spec.export = 'Choice';
    if (last) {
      spec.name = last.name;
    } else {
      const used = new Set(names('radio'));
      for (let n = 2; used.has(spec.name); n++) spec.name = `${NAMES.radio} ${n}`;
    }
  }
  if (kind !== 'radio') { D.kind = null; cursor(); }
  await change('add_fields', { fields: [{ page, rect, ...spec }] }, [page]);
}

// ---- The panel with all settings

const row = (label, ...el) => h('label', { class: 'prop' }, h('span', {}, label), ...el);
const wide = (label, ...el) => h('label', { class: 'prop tall' }, h('span', {}, label), ...el);
const part = (title, ...kids) => h('section', {}, h('h3', {}, title), ...kids);
const hex = (c) => '#' + (c ?? [255, 255, 255]).map((v) => v.toString(16).padStart(2, '0')).join('');
const rgb = (s) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));

function panel() {
  if (S.tool !== 'fields') return closeAside('fields');
  const list = chosen();
  const body = h('div', { class: 'props' });
  const focus = document.activeElement?.closest('.inspector') ? document.activeElement.dataset.id : null;
  // The panel is made again after every change, so it goes back to where it was.
  const scrolled = ['.props', '.picks'].map((q) => document.querySelector(`.inspector ${q}`)?.scrollTop ?? 0);
  if (D.found) {
    const kinds = Object.entries(TITLES).map(([k, t]) => [t, D.found.filter((f) => !f.off && (f.format?.kind === 'date' ? 'date' : f.kind) === k).length]).filter(([, n]) => n);
    body.append(h('p', {}, `${plural(D.found.length, 'place')} found. Click one on the page to leave it out.`), kinds.length ? h('ul', { class: 'names-list' }, kinds.map(([t, n]) => h('li', {}, `${t}: ${n}`))) : '',
      h('p', { class: 'small' }, 'Names, kinds and places are only good guesses. You can change everything afterwards.'));
  } else if (D.order) {
    body.append(h('p', {}, 'Click the fields in the order in which the Tab key should reach them. Fields that are not clicked come after the others.'), h('p', { class: 'small' }, 'Each page has an order of its own. The two buttons above order the page on the screen at once.'));
  } else if (!list.length) {
    body.append(h('div', { class: 'palette' }, Object.keys(SIZES).map((k) => button({ icon: ICONS[k], text: TITLES[k], pressed: D.kind === k, onclick: () => drawKind(k) }))),
      h('p', { class: 'small' }, D.list.length ? `${plural(D.list.length, 'field')} in this document. Click one to change it, or drag a frame around several.` : 'This document has no form fields yet. Choose a kind and draw it on the page.'),
      h('p', { class: 'small' }, 'Arrow keys move the chosen fields, Delete removes them. Hold Alt while dragging to ignore the lines of other fields.'));
  } else fillPanel(body, list);
  openAside('fields', D.found ? 'Found places' : D.order ? 'Tab order' : list.length > 1 ? `${list.length} fields` : list.length ? KIND_LABELS[list[0].kind] : 'Form fields', body, () => { if (S.tool === 'fields') setTool('select'); }, controls());
  [body.scrollTop] = scrolled;
  if (list.length && body.querySelector('.picks')) [, body.querySelector('.picks').scrollTop] = scrolled;
  if (focus) body.querySelector(`[data-id="${CSS.escape(focus)}"]`)?.focus({ preventScroll: true });
}
function fillPanel(body, list) {
  const f = list[0];
  const same = (get) => list.every((x) => JSON.stringify(get(x)) === JSON.stringify(get(f)));
  const all = (...kinds) => list.every((x) => kinds.includes(x.kind));
  const set = async (what) => {
    const kept = Object.fromEntries(Object.entries(what).filter(([k]) => LOOK.includes(k)));
    try {
      await change('change_fields', { at: atOf(chosen()), set: what });
      if (Object.keys(kept).length && !all('button')) prefs.set('field-look', { ...look(), ...kept });
    } catch (e) { report(e); }
  };
  const text = (id, props = {}) => h('input', { type: 'text', dataset: { id }, value: same((x) => x[id]) ? f[id] : '', placeholder: same((x) => x[id]) ? '' : 'Different', onchange: (e) => set({ [id]: e.target.value }), ...props });
  const area = (id, value, change, props = {}) => h('textarea', { dataset: { id }, value, onchange: (e) => change(e.target.value), ...props });
  const tick = (id, label) => {
    const el = h('input', { type: 'checkbox', dataset: { id }, checked: same((x) => x[id]) && f[id], onchange: (e) => set({ [id]: e.target.checked }) });
    el.indeterminate = !same((x) => x[id]);
    return h('label', { class: 'prop check' }, el, h('span', {}, label));
  };
  const choice = (id, options, value, change) => h('select', { dataset: { id }, onchange: (e) => change(e.target.value) }, value == null && h('option', { value: '', selected: true, disabled: true }, 'Different'), options.map(([v, t]) => h('option', { value: v, selected: v === value }, t)));
  const number = (id, value, change, props = {}) => h('input', { type: 'number', dataset: { id }, value: value ?? '', onchange: ({ target: t }) => {
    const [lo, hi] = [props.min, props.max];
    const v = t.value === '' ? null : +t.value;
    if (t.validity.badInput || (v != null && (v < lo || v > hi || (props.step == null && v % 1)))) { report(new Error(`Give a ${props.step == null ? 'whole ' : ''}number ${hi == null ? `of ${lo} or more` : `from ${lo} to ${hi}`}.`)); return panel(); }
    change(v);
  }, ...props });
  const colour = (id, label, none) => {
    const value = same((x) => x[id]) ? f[id] : [255, 255, 255];
    const pick = h('input', { type: 'color', dataset: { id }, 'aria-label': label, value: hex(value), disabled: none && !value, onchange: (e) => set({ [id]: rgb(e.target.value) }) });
    return h('div', { class: 'prop' }, h('span', {}, label), h('span', { class: 'pair' }, none && h('input', { type: 'checkbox', dataset: { id: `${id}-on` }, 'aria-label': `${label} on`, checked: !!value, onchange: (e) => set({ [id]: e.target.checked ? (id === 'border' ? [140, 140, 140] : [240, 246, 246]) : null }) }), pick));
  };
  const one = list.length === 1;

  // ---- What it is
  const about = [];
  if (one || (all('radio') && same((x) => x.name))) about.push(row(f.kind === 'radio' ? 'Group' : 'Name', text('name')));
  if (one || same((x) => x.name)) about.push(row('Tooltip', text('tip', { title: 'Shown when the mouse rests on the field, and read out by screen readers' })));
  if (!all('button', 'picture', 'barcode')) about.push(tick('required', 'Has to be filled in'));
  if (!list.some((x) => x.kind === 'barcode')) about.push(tick('readonly', 'Cannot be changed'));
  about.push(row('Is seen', choice('seen', [['visible', 'Always'], ['screen', 'On the screen only'], ['print', 'On paper only'], ['hidden', 'Never']], same((x) => x.seen) ? f.seen : null, (v) => set({ seen: v }))),
    tick('locked', 'Locked in this designer'));
  if (one && f.places > 1 && f.kind !== 'radio') about.push(h('p', { class: 'small' }, `This field shows in ${f.places} places. They all hold the same value.`));
  body.append(part('Field', about));

  // ---- What goes in
  const inside = [];
  if (all('text')) {
    if (one && !f.password) inside.push(f.multiline ? wide('Value at the start', area('value', f.value, (v) => set({ value: v }), { rows: 2 })) : row('Value at the start', text('value')));
    inside.push(tick('multiline', 'Several lines'),
      row('Most characters', number('max_len', same((x) => x.max_len) ? f.max_len : null, (v) => set(v ? { max_len: v } : { max_len: null, comb: false }), { min: 1, max: 32000, placeholder: same((x) => x.max_len) ? 'No limit' : 'Different' })),
      tick('comb', 'A box for each character'), tick('password', 'Hide what is typed'),
      row('Position', choice('align', [['0', 'Left'], ['1', 'Centre'], ['2', 'Right']], same((x) => x.align) ? String(f.align) : null, (v) => set({ align: +v }))));
  }
  if (one && all('combo', 'list')) {
    inside.push(wide('Choices, one on each line', area('options', f.options.join('\n'), (v) => set({ options: v.split('\n').map((s) => s.trim()).filter(Boolean) }), { rows: 5 })),
      h('p', { class: 'small' }, 'To store something else than what is shown, write “stored | shown”.'),
      row('Chosen at the start', choice('value', [['', 'Nothing'], ...f.options.map((o) => o.split(' | ').pop()).map((o) => [o, o]), ...(f.value && !f.options.some((o) => o.split(' | ').pop() === f.value) ? [[f.value, f.value]] : [])], f.value, (v) => set({ value: v }))),
      f.kind === 'combo' ? tick('custom', 'Other text can be typed') : tick('several', 'Several can be chosen'));
  }
  if (all('check', 'radio')) {
    inside.push(row('Sign', choice('mark', [['check', 'Tick'], ['cross', 'Cross'], ['circle', 'Dot'], ['square', 'Square'], ['diamond', 'Diamond'], ['star', 'Star']], same((x) => x.mark) ? f.mark : null, (v) => set({ mark: v }))));
    if (one) inside.push(row('Stands for', text('export', { title: 'This is stored in the form when it is ticked' })));
    if (one) inside.push(h('label', { class: 'prop check' }, h('input', { type: 'checkbox', dataset: { id: 'value' }, checked: f.value === 'true', onchange: (e) => set({ value: String(e.target.checked) }) }), h('span', {}, 'On at the start')));
    if (f.kind === 'radio') inside.push(h('p', { class: 'small' }, 'Only one button of a group can be on. While one is selected, new ones that you draw join its group. To rename a whole group, select all its buttons.'));
  }
  if (one && f.kind === 'button') inside.push(row('Words', text('caption')));
  if (one && f.kind === 'picture') {
    inside.push(h('div', { class: 'row' }, button({ text: 'Choose picture…', onclick: safely(() => choosePicture(f)) }), button({ text: 'Take out', onclick: safely(() => change('set_picture', { page: f.page, id: f.id })) })),
      h('p', { class: 'small' }, 'People can choose the picture in Quillfold. Other programs show it, but may not let them change it.'));
  }
  if (f.kind === 'signature' && one) inside.push(h('p', { class: 'small' }, 'A place for a digital signature. Programs that sign PDFs find it by itself.'));
  if (inside.length) body.append(part('Content', inside));
  const others = (fit) => [...new Set(D.list.filter((x) => x.name !== f.name && fit(x)).map((x) => x.name))];
  if (one && f.kind === 'barcode') body.append(barcodePart(f, others((x) => !['button', 'picture', 'signature', 'barcode'].includes(x.kind) && !x.password), set, { part, row, wide, area, choice }));
  if (one && all('button', 'check', 'radio')) body.append(actionPart(f, others(() => true), set, panel, { part, row, wide, choice }));
  if (all('text')) body.append(formatPart(list, same, set, { row, choice, number, text }));
  if (one && f.kind === 'text') body.append(calcPart(f, set, choice));

  // ---- How it looks
  const style = [];
  if (!all('signature', 'picture')) {
    if (!all('check', 'radio', 'barcode')) {
      style.push(row('Font', choice('font', [['Helvetica', 'Helvetica'], ['Times', 'Times'], ['Courier', 'Courier']], same((x) => x.font) ? f.font : null, (v) => set({ font: v }))),
        row('Size', number('size', same((x) => x.size) ? f.size || null : null, (v) => set({ size: v ?? 0 }), { min: 0, max: 300, step: 0.5, placeholder: same((x) => x.size) ? 'Fits by itself' : 'Different' })));
    }
    style.push(colour('color', all('check', 'radio') ? 'Sign colour' : all('barcode') ? 'Colour' : 'Text colour'));
  }
  style.push(colour('fill', 'Background', true), colour('border', 'Frame', true),
    row('Frame width', number('width', same((x) => x.width) ? f.width : null, (v) => set({ width: v ?? 1 }), { min: 0, max: 12, step: 0.5, placeholder: 'Different' })),
    row('Frame style', choice('line', [['solid', 'Plain'], ['dashed', 'Dashed'], ['raised', 'Raised'], ['sunken', 'Sunken'], ['underline', 'Line below']], same((x) => x.line) ? f.line : null, (v) => set({ line: v }))),
    row('Turned', choice('turn', [['0', 'No'], ['90', 'To the left'], ['180', 'Upside down'], ['270', 'To the right']], same((x) => x.turn) ? String(f.turn) : null, (v) => set({ turn: +v }))));
  body.append(part('Look', style));

  // ---- Where it is
  if (one) {
    const place = (k, label) => row(label, number(`at-${k}`, +f.rect[k].toFixed(1), (v) => { if (v != null) move(new Map([[keyOf(f), { ...f.rect, [k]: v }]])); }, { step: 1, min: k === 'w' || k === 'h' ? 3 : 0 }));
    body.append(part('Place, in points', h('div', { class: 'twos' }, place('x', 'Left'), place('y', 'Top'), place('w', 'Width'), place('h', 'Height'))));
  }
}
const PATTERNS = ['dd/mm/yyyy', 'mm/dd/yyyy', 'dd.mm.yyyy', 'yyyy-mm-dd', 'd mmmm yyyy', 'mmmm d, yyyy', 'dd/mm/yy', 'mm/dd/yy'];
const TIMES = ['HH:MM', 'h:MM tt', 'HH:MM:ss', 'h:MM:ss tt'];
function formatPart(list, same, set, { row, choice, number }) {
  const f = list[0];
  const now = same((x) => x.format) ? f.format : null;
  const out = [row('Kind', choice('format', [['none', 'Plain text'], ['number', 'Number'], ['percent', 'Percentage'], ['date', 'Date'], ['time', 'Time'], ['special', 'US number'], ['mask', 'Own pattern'], ...(now?.kind === 'other' ? [['other', 'Set by another program']] : [])], now?.kind ?? null,
    (v) => set({ format: { none: { kind: 'none' }, number: { kind: 'number', decimals: 2, style: 0, symbol: '', before: true, below: 0 }, percent: { kind: 'percent', decimals: 0, style: 0 }, date: { kind: 'date', pattern: datePattern() }, time: { kind: 'time', pattern: 'HH:MM' }, special: { kind: 'special', what: 'zip' }, mask: { kind: 'mask', pattern: 'AA-999' } }[v] })))];
  if (now?.kind === 'number') {
    const with_ = (x) => set({ format: { ...now, ...x } });
    out.push(row('Written as', choice('style', [['0', '1,234.56'], ['1', '1234.56'], ['2', '1.234,56'], ['3', '1234,56']], String(now.style), (v) => with_({ style: +v }))),
      row('Decimals', number('decimals', now.decimals, (v) => with_({ decimals: clamp(Math.round(v ?? 0), 0, 10) }), { min: 0, max: 10 })),
      row('Currency or unit', h('input', { type: 'text', dataset: { id: 'symbol' }, value: now.symbol, maxLength: 12, onchange: (e) => with_({ symbol: e.target.value }) })),
      now.symbol && row('It stands', choice('before', [['true', 'In front'], ['false', 'Behind']], String(now.before), (v) => with_({ before: v === 'true' }))),
      row('Below zero', choice('below', [['0', '-5'], ['1', '5 in red'], ['2', '(5)'], ['3', '(5) in red']], String(now.below ?? 0), (v) => with_({ below: +v }))));
  }
  if (now?.kind === 'percent') {
    const with_ = (x) => set({ format: { ...now, ...x } });
    out.push(row('Written as', choice('style', [['0', '1,234.56%'], ['1', '1234.56%'], ['2', '1.234,56%'], ['3', '1234,56%']], String(now.style), (v) => with_({ style: +v }))),
      row('Decimals', number('decimals', now.decimals, (v) => with_({ decimals: clamp(Math.round(v ?? 0), 0, 10) }), { min: 0, max: 10 })),
      h('p', { class: 'small' }, 'Type 50% or 0.5 for a half.'));
  }
  if (now?.kind === 'date' || now?.kind === 'time') {
    const known = now.kind === 'date' ? PATTERNS : TIMES;
    const all = known.includes(now.pattern) ? known : [now.pattern, ...known];
    out.push(row('Written as', choice('pattern', all.map((p) => [p, p]), now.pattern, (v) => set({ format: { ...now, pattern: v } }))),
      row('Or your own', h('input', { type: 'text', dataset: { id: 'pattern-own' }, value: now.pattern, title: now.kind === 'date' ? 'd, m and y, then H or h, MM, ss and tt for a time' : 'H for 24 hours or h for 12, MM, ss, and tt for am and pm', onchange: (e) => set({ format: { ...now, pattern: e.target.value.trim() } }) })));
  }
  if (now?.kind === 'special') out.push(row('Which', choice('what', [['zip', 'Zip code'], ['zip4', 'Zip code + 4'], ['phone', 'Phone number'], ['ssn', 'Social security']], now.what, (v) => set({ format: { kind: 'special', what: v } }))));
  if (now?.kind === 'mask') {
    out.push(row('Pattern', h('input', { type: 'text', dataset: { id: 'mask' }, value: now.pattern, onchange: (e) => set({ format: { kind: 'mask', pattern: e.target.value } }) })),
      h('p', { class: 'small' }, '9 is a digit, A a letter, O either and X anything. Other signs stand for themselves.'));
  }
  if (['none', 'number', 'percent'].includes(now?.kind) && same((x) => x.allowed)) {
    // A percentage is a part of one, which people think of as a hundred.
    const k = now.kind === 'percent' ? 100 : 1;
    const a = f.allowed ?? { least: null, most: null };
    const end = (id, label, key) => row(label, number(id, a[key] == null ? null : +(a[key] * k).toPrecision(12), (v) => set({ allowed: { ...a, [key]: v == null ? null : v / k } }), { step: 'any', placeholder: 'No limit' }));
    out.push(end('least', k === 1 ? 'Smallest number' : 'Smallest, in %', 'least'), end('most', k === 1 ? 'Largest number' : 'Largest, in %', 'most'));
  }
  return part('Format', out.filter(Boolean));
}
function calcPart(f, set, choice) {
  const c = f.calc;
  const usable = [...new Set(D.list.filter((x) => ['text', 'combo'].includes(x.kind) && x.name !== f.name && !x.password && x.format.kind !== 'date').map((x) => x.name))];
  const kind = draft.get(f.name) ?? c?.op ?? 'none';
  const out = [row('Work out', choice('calc', [['none', 'Nothing'], ['sum', 'The sum'], ['product', 'The product'], ['average', 'The average'], ['difference', 'The difference'], ['min', 'The smallest'], ['max', 'The largest'], ['formula', 'A formula'], ...(c?.op === 'other' ? [['other', 'Set by another program']] : [])], kind, (v) => {
    // Until fields are chosen there is nothing to calculate, so the choice is only remembered.
    if (v === 'none') { draft.delete(f.name); if (c) set({ calc: null }); else panel(); } else if (c?.of.length && v !== 'formula' && c.op !== 'formula') set({ calc: { op: v, of: c.of } }); else { draft.set(f.name, v); panel(); }
  }))];
  if (kind === 'formula') {
    out.push(h('label', { class: 'prop tall' }, h('span', {}, 'Formula'), h('textarea', { rows: 3, dataset: { id: 'formula' }, value: c?.op === 'formula' ? c.formula : '', placeholder: 'Price * Amount * 1.2', onchange: (e) => { if (e.target.value.trim()) set({ calc: { op: 'formula', of: [], formula: e.target.value } }); } })),
      h('p', { class: 'small' }, `Use the names of fields with + - * / and brackets, and round, min, max, abs, floor or ceil, such as round(Price / 3, 2). Names with spaces go in square brackets, like [Unit price]. ${usable.length ? `Here: ${usable.slice(0, 12).map((n) => (/^[\p{L}_][\p{L}\d_.]*$/u.test(n) ? n : `[${n}]`)).join(', ')}${usable.length > 12 ? ' …' : ''}` : ''}`));
  } else if (kind !== 'none' && kind !== 'other') {
    const of = c?.of ?? [];
    const save = (list) => { draft.set(f.name, kind); set({ calc: list.length ? { op: kind, of: list } : null }); };
    if (!usable.length) out.push(h('p', { class: 'small' }, 'There are no other text fields to calculate with yet.'));
    if (kind === 'difference' && usable.length) {
      out.push(row('Start with', choice('calc-first', [['', 'Choose…'], ...usable.map((n) => [n, n])], of[0] ?? '', (v) => v && save([v, ...of.slice(1).filter((n) => n !== v)]))));
      if (of.length) out.push(h('p', { class: 'small' }, 'Take away:'));
    }
    const rest = kind === 'difference' ? of.slice(1) : of;
    const shown = kind === 'difference' ? (of.length ? usable.filter((n) => n !== of[0]) : []) : usable;
    out.push(h('div', { class: 'picks' }, shown.map((n) => h('label', { class: 'prop check' }, h('input', { type: 'checkbox', dataset: { id: `calc ${n}` }, checked: rest.includes(n), onchange: (e) => {
      const next = e.target.checked ? [...rest, n] : rest.filter((x) => x !== n);
      save(kind === 'difference' ? [of[0], ...next] : next);
    } }), h('span', {}, n)))));
    out.push(h('p', { class: 'small' }, 'Empty fields count as 0. Other programs calculate it, too.'));
  }
  return part('Calculation', out);
}
/** The kind of calculation that was picked for a field before the fields to calculate with. */
const draft = new Map();

async function choosePicture(f) {
  const [path] = await pickFiles('picture');
  if (path) await change('set_picture', { page: f.page, id: f.id, path });
}

// ---- Arranging

const bounds = (list) => list.reduce((a, f) => ({ x: Math.min(a.x, f.rect.x), y: Math.min(a.y, f.rect.y), r: Math.max(a.r, f.rect.x + f.rect.w), b: Math.max(a.b, f.rect.y + f.rect.h) }), { x: 1e9, y: 1e9, r: -1e9, b: -1e9 });
function arrange(how) {
  const list = chosen();
  const b = bounds(list);
  // Sizes follow the field that was made first.
  const model = list[0].rect;
  const spread = (axis, size) => {
    const s = [...list].sort((p, q) => p.rect[axis] - q.rect[axis]);
    const [lo, hi] = axis === 'x' ? [b.x, b.r] : [b.y, b.b];
    const gap = (hi - lo - s.reduce((n, f) => n + f.rect[size], 0)) / (s.length - 1);
    let at = lo;
    return new Map(s.map((f) => { const r = { ...f.rect, [axis]: at }; at += f.rect[size] + gap; return [keyOf(f), r]; }));
  };
  const each = {
    left: (r) => ({ ...r, x: b.x }), centre: (r) => ({ ...r, x: (b.x + b.r - r.w) / 2 }), right: (r) => ({ ...r, x: b.r - r.w }),
    top: (r) => ({ ...r, y: b.y }), middle: (r) => ({ ...r, y: (b.y + b.b - r.h) / 2 }), bottom: (r) => ({ ...r, y: b.b - r.h }),
    width: (r) => ({ ...r, w: model.w }), height: (r) => ({ ...r, h: model.h }), size: (r) => ({ ...r, w: model.w, h: model.h }),
    page: (r, f) => ({ ...r, x: r.x + (S.doc.pages[f.page].w - b.x - b.r) / 2 }),
  }[how];
  return move(how === 'across' ? spread('x', 'w') : how === 'down' ? spread('y', 'h') : new Map(list.map((f) => [keyOf(f), each(f.rect, f)])));
}
function alignMenu(e) {
  const n = chosen().length;
  const item = (text, how, need = 2) => ({ text, disabled: n < need, run: () => arrange(how) });
  popupMenu(e.currentTarget, [item('Align left', 'left'), item('Align centres', 'centre'), item('Align right', 'right'), null, item('Align tops', 'top'), item('Align middles', 'middle'), item('Align bottoms', 'bottom'), null,
    item('Same width', 'width'), item('Same height', 'height'), item('Same size', 'size'), null, item('Spread evenly across', 'across', 3), item('Spread evenly down', 'down', 3), null, item('Centre on the page', 'page', 1)]);
}
const remove = () => change('delete_fields', { at: atOf(chosen()) });
const again = (list = chosen(), page = null, by = 12) => {
  // Copies on the same page are moved a little, so that both can be seen.
  const pages = page == null ? [...new Set(list.map((f) => f.page))] : [page];
  if (page == null && pages.length > 1) return toast('Choose fields on one page to copy them.', 'error');
  return change('copy_fields', { at: atOf(list), pages, same: false, dx: by, dy: by }, pages);
};
async function overPages() {
  const list = chosen();
  const count = S.doc.pages.length;
  const from = new Set(list.map((f) => f.page));
  const v = await askForm({
    title: list.length === 1 ? `Copy “${list[0].name}” to other pages` : `Copy ${list.length} fields to other pages`, ok: 'Copy',
    fields: [{ id: 'pages', label: 'Pages', value: `1-${count}`, note: `For example 2-5, 8. This document has ${plural(count, 'page')}.` },
      { id: 'same', label: 'The copies are', type: 'select', value: 'same', options: [['same', 'the same field: filling in one fills in all'], ['own', 'fields of their own with new names']] }],
    check: (x) => { const p = readPages(x.pages, count); return !p ? 'Give the pages, for example 2-5, 8.' : p.every((i) => from.has(i)) ? 'The fields are on this page already. Give other pages.' : null; },
  });
  const pages = readPages(v.pages, count).filter((p) => !from.has(p));
  await change('copy_fields', { at: atOf(list), pages, same: v.same === 'same', dx: 0, dy: 0 }, pages);
  toast(`Copied to ${plural(pages.length, 'page')}.`);
}

// ---- Tab order

function orderBox(pv, f, i) {
  const at = D.order.findIndex((k) => k === keyOf(f));
  const rest = D.list.filter((x) => x.page === f.page && !D.order.includes(keyOf(x)));
  const mine = D.order.filter((k) => k.startsWith(`${f.page}:`));
  const n = at >= 0 ? mine.indexOf(keyOf(f)) + 1 : D.order.length ? mine.length + rest.indexOf(f) + 1 : i + 1;
  const el = h('button', { type: 'button', class: `box fbox order${at >= 0 ? ' set' : ''}`, title: f.name, 'aria-label': `${f.name}, number ${n}`, onclick: () => { if (at < 0) D.order.push(keyOf(f)); else D.order.splice(at, 1); refresh(); redecorate(); } }, h('span', { class: 'number-badge' }, String(n)));
  setRect(el, f.rect);
  return el;
}
const byRule = (by) => safely(async () => {
  const page = S.view.current ?? 0;
  await change('order_fields', { page, by, ids: [] });
  D.order = [];
  redecorate();
});
const saveOrder = safely(async () => {
  for (const page of new Set(D.order.map((k) => +k.split(':')[0]))) await change('order_fields', { page, by: 'given', ids: D.order.filter((k) => k.startsWith(`${page}:`)).map((k) => +k.split(':')[1]) });
  endOrder();
});
function endOrder() {
  D.order = null;
  D.chosen.clear();
  refresh();
  redecorate();
}
/** Starts showing the numbers in which the Tab key goes through the fields. */
export async function startOrder() {
  if (S.tool !== 'fields' && !(await setTool('fields'))) return;
  await load();
  if (!D.list.length) return toast('This document has no form fields yet.');
  Object.assign(D, { order: [], found: null, kind: null });
  D.chosen.clear();
  refresh();
  redecorate();
}

// ---- Found fields

function foundBox(pv, f) {
  const el = h('button', { type: 'button', class: `box fbox found${f.off ? ' off' : ''}`, 'aria-pressed': String(!f.off), title: `${f.format?.kind === 'date' ? 'Date field' : KIND_LABELS[f.kind]}: ${f.name}. Click to ${f.off ? 'add it, too' : 'leave it out'}.`, onclick: () => { f.off = !f.off; refresh(); redecorate(); } }, h('span', { class: 'tag' }, f.name));
  setRect(el, f.rect);
  return el;
}
/** Looks through all pages for places to fill in, and shows them for review. */
export async function findFields() {
  const { doc } = S;
  const found = [];
  await progress('Looking for places to fill in', async (step, stopped) => {
    for (let i = 0; i < doc.pages.length && !stopped(); i++) {
      step(i, doc.pages.length, `Page ${i + 1} of ${doc.pages.length}`);
      found.push(...(await call('guess_fields', { doc: doc.id, page: i, date: datePattern() })));
    }
  });
  if (!found.length) return toast(`No ${(await fieldsOf(doc)).length ? 'other ' : ''}places to fill in were found. You can draw fields yourself with the Form fields tool.`);
  if (S.doc !== doc || (S.tool !== 'fields' && !(await setTool('fields')))) return;
  Object.assign(D, { found, order: null, kind: null });
  D.chosen.clear();
  refresh();
  redecorate();
  doc.view.goTo(found[0].page, found[0].rect);
}
const addFound = safely(async () => {
  const fields = D.found.filter((f) => !f.off).map(({ off, ...f }) => ({ ...f, border: null }));
  D.found = null;
  await change('add_fields', { fields }, fields.map((f) => f.page));
  D.chosen.clear();
  mark();
  panel();
  toast(`${plural(fields.length, 'field')} added. Look over them: names, kinds and places are only good guesses.`);
});
function dropFound() {
  D.found = null;
  refresh();
  redecorate();
}

// ---- The tool

/** Picks the kind of field to draw next, or puts it back. Starts the tool if needed. */
export async function drawKind(kind) {
  if (S.tool !== 'fields' && !(await setTool('fields'))) return;
  Object.assign(D, { kind: D.kind === kind ? null : kind, found: null, order: null });
  if (kind !== 'radio') D.chosen.clear();
  cursor();
  mark();
  refresh();
  redecorate();
}
/** The kinds of fields, as buttons for the ribbon. */
export const kindButtons = Object.fromEntries(Object.keys(SIZES).map((k) => [`field-${k}`, { icon: ICONS[k], label: TITLES[k], title: `Draw: ${TITLES[k].toLowerCase()}`, on: () => S.tool === 'fields' && D.kind === k, run: safely(() => drawKind(k)) }]));

/** The buttons on top of the panel. */
function controls() {
  if (D.found) {
    const n = D.found.filter((f) => !f.off).length;
    return [button({ text: `Add ${plural(n, 'field')}`, class: 'primary', disabled: !n, onclick: addFound }), button({ text: 'Discard', onclick: dropFound })];
  }
  if (D.order) {
    return [button({ text: 'Save order', class: 'primary', disabled: !D.order.length, onclick: saveOrder }), button({ text: 'Start over', disabled: !D.order.length, onclick: () => { D.order = []; refresh(); redecorate(); } }), button({ text: 'Done', onclick: endOrder }),
      button({ text: 'Row by row', title: 'Orders this page from left to right and from top to bottom', onclick: byRule('rows') }), button({ text: 'Column by column', title: 'Orders this page from top to bottom and from left to right', onclick: byRule('columns') })];
  }
  if (!chosen().length) return [];
  return [button({ text: 'Align', class: 'more', onclick: alignMenu }), button({ icon: 'copy', label: 'Duplicate', onclick: safely(() => again()) }), button({ text: 'Other pages…', title: 'Copies these fields to other pages', disabled: S.doc.pages.length < 2, onclick: safely(overPages) }), button({ icon: 'trash', label: 'Delete', onclick: safely(remove) })];
}

tools.fields = {
  label: 'Form fields', icon: 'formDesign', title: 'Draw and change form fields', quiet: true,
  bar: () => [hint(D.found ? 'Click a place to leave it out.' : D.order ? 'Click the fields in their order.' : !D.kind ? 'Click a field to change it. Drag a frame around several.' : D.kind === 'radio' && chosen().some((f) => f.kind === 'radio') ? 'Draw the next button of the group. Escape ends the group.' : 'Click on the page, or drag a size.')],
  enter() { D.chosen.clear(); draft.clear(); Object.assign(D, { kind: null, list: [] }); load().then((ok) => { if (ok && S.tool === 'fields') refresh(); }).catch(report); },
  leave() { Object.assign(D, { kind: null, order: null, found: null }); D.chosen.clear(); closeAside('fields'); cursor(); emit('view'); },
  press,
};
function cursor() { S.view?.el.classList.toggle('placing', S.tool === 'fields' && !!D.kind); }
on('tool', cursor);
on('active', () => { if (S.tool === 'fields' && S.doc) tools.fields.enter(); });
on('changed', (doc) => { if (doc === S.doc && S.tool === 'fields' && !D.found) load().then((ok) => { if (ok) refresh(); }).catch(report); });

let nudge = null;
document.addEventListener('keydown', (e) => {
  if (S.tool !== 'fields' || !S.doc || D.found || D.order || e.defaultPrevented || document.querySelector('dialog[open], :popover-open') || e.target.closest?.('input, textarea, select')) return;
  const some = D.chosen.size > 0;
  const key = e.key.toLowerCase();
  const arrow = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const page = S.view.current ?? 0;
  if (e.key === 'Escape' && (D.kind || some)) { D.kind = null; cursor(); choose([]); }
  else if (arrow && some && !mod(e)) {
    const by = e.shiftKey ? 10 : 1;
    nudge ??= { to: new Map(chosen().map((f) => [keyOf(f), { ...f.rect }])) };
    for (const [k, r] of nudge.to) {
      const { w, h: hh } = S.doc.pages[+k.split(':')[0]];
      r.x = clamp(r.x + arrow[0] * by, 0, w - r.w);
      r.y = clamp(r.y + arrow[1] * by, 0, hh - r.h);
    }
    preview(nudge.to);
    clearTimeout(nudge.later);
    nudge.later = setTimeout(() => { const { to } = nudge; nudge = null; move(to); }, 500);
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && some) remove().catch(report);
  else if (mod(e) && !e.shiftKey && key === 'd' && some) again()?.catch(report);
  else if (mod(e) && !e.shiftKey && key === 'a') choose(D.list.filter((f) => f.page === page));
  else if (mod(e) && !e.shiftKey && key === 'c' && some) { D.clip = { doc: S.doc, names: chosen().map((f) => [f.name, f.export, f.page]) }; toast(`${plural(D.chosen.size, 'field')} copied.`); }
  else if (mod(e) && !e.shiftKey && key === 'v' && D.clip?.doc === S.doc) {
    const list = D.list.filter((f) => D.clip.names.some(([n, x, p]) => n === f.name && x === f.export && p === f.page));
    if (list.length) again(list, page, list.some((f) => f.page === page) ? 12 : 0)?.catch(report);
  } else return;
  e.preventDefault();
});
