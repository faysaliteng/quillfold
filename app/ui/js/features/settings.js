// One window with all settings. Every change counts at once.
import { colorOf, setColor } from '../comment.js';
import { call } from '../host.js';
import { nameOf as commandName, extra, isOwn, keysOf, normalKeys, pressed, setKeys, show, usedBy, wrong } from '../keys.js';
import { everything } from '../ribbon.js';
import { newStyle } from '../rich.js';
import { METRIC } from '../snap.js';
import { swatch } from '../tools.js';
import { button, dialog, emit, h, icon, plural, prefs, size, toast } from '../ui.js';
import { runFeature } from '../features.js';
import { voices } from './marks/speak.js';

/** A setting: {key, label, note, kind, normal, options, min, max, step, get, set}. `key` is its name among what is remembered. */
const tick = (key, normal, label, note) => ({ key, normal, label, note, kind: 'tick' });
const choice = (key, normal, label, options, note) => ({ key, normal, label, options, note, kind: 'choice' });
const number = (key, normal, label, min, max, step, note) => ({ key, normal, label, min, max, step, note, kind: 'number' });
const words = (key, normal, label, note, more = {}) => ({ key, normal, label, note, kind: 'words', ...more });
const color = (label, get, set, key) => ({ key, label, get, set, kind: 'color' });
/** One part of a setting that is remembered together with others. */
const part = (key, name, normal, all, o) => ({ ...o, key, get: () => all()[name] ?? normal, set: (v) => prefs.set(key, { ...all(), [name]: v }) });
const act = (label, note, text, run) => ({ kind: 'act', label, note, text, run });

/** The folders whose words are kept for a quick search. */
let indexes = [];
const loadIndexes = async () => { indexes = await call('index_list'); };
const dropIndex = async (i) => { await call('index_remove', { folder: i.folder }); await loadIndexes(); emit('settings', 'index'); };
const layout = () => ({ spread: 'one', paged: false, ...prefs.get('layout', {}) });
const mark = (k, label) => color(label, () => colorOf(k), (c) => setColor(k, c), 'comment-colors');

const PAGES = [
  ['general', 'General', 'file', () => [
    ['When the app starts', [
      tick('reopen', true, 'Open the documents of last time again', 'Files with a password stay closed.'),
      tick('heed-opening', true, 'Open a document that is new here as its file asks for', 'With its page, zoom, layout and panel.'),
      tick('remember-places', true, 'Open a document where it was left', 'With the page, the zoom and the turn of the view.'),
      choice('recent-count', 8, 'Files on the start page', [[0, 'None'], [4, '4'], [8, '8'], [16, '16'], [30, '30']]),
    ]],
    ['Unsaved work', [
      choice('keep-every', 2, 'Keep a copy for after a crash', [[0, 'Never'], [1, 'Every minute'], [2, 'Every 2 minutes'], [5, 'Every 5 minutes'], [10, 'Every 10 minutes']], 'Also whenever you pause for ten seconds. The copy stays on this computer and goes when you save. A protected document is protected there too.'),
    ]],
  ]],
  ['look', 'Look', 'theme', () => [
    ['Window', [choice('theme', '', 'Light or dark', [['', 'Like the computer'], ['light', 'Light'], ['dark', 'Dark']]), act('Quick bar', 'The buttons at the top left.', 'Change…', () => 'quick-bar')]],
    ['Pages', [
      part('layout', 'spread', 'one', layout, { kind: 'choice', label: 'Pages side by side', options: [['one', 'One page'], ['two', 'Two pages'], ['cover', 'Book, with the first page alone']] }),
      part('layout', 'paged', false, layout, { kind: 'tick', label: 'Show one page at a time instead of a long strip' }),
      choice('open-fit', 'width', 'Zoom of a document that is new here', [['width', 'Fit width'], ['page', 'Fit page'], ['full', 'Actual size']]),
      choice('paper', '', 'Paper colour', [['', 'As it is'], ['cream', 'Cream'], ['green', 'Soft green'], ['grey', 'Grey'], ['night', 'Night']], 'On screen only. The file stays as it is.'),
      tick('ruler', false, 'Ruler'),
      tick('gridlines', false, 'Grid'),
      tick('thin-lines', false, 'Thin lines', 'Every line of drawings as thin as the screen can show it. The file stays as it is.'),
    ]],
  ]],
  ['editing', 'Editing', 'edittext', (fonts) => [
    ['New text', [
      part('text-style', 'family', 'Helvetica', newStyle, { kind: 'choice', label: 'Font', options: [...new Set([newStyle().family, ...fonts])].map((f) => [f, f]) }),
      part('text-style', 'size', 12, newStyle, { kind: 'number', label: 'Size', min: 1, max: 400, step: 1 }),
      part('text-style', 'color', [0, 0, 0], newStyle, { kind: 'color', label: 'Colour' }),
    ]],
    ['Grid and guides', [
      choice('grid-step', METRIC ? 72 / 2.54 : 36, 'Space between the lines of the grid', METRIC ? [[72 / 25.4 * 2, '2 mm'], [72 / 5.08, '5 mm'], [72 / 2.54, '1 cm'], [144 / 2.54, '2 cm']] : [[9, '1/8 inch'], [18, '1/4 inch'], [36, '1/2 inch'], [72, '1 inch']]),
      tick('snap-grid', false, 'Snap to the grid', 'What you draw, move or resize jumps to its lines. Hold Alt to go without.'),
      tick('guides', true, 'Show guides and snap to them', 'Drag them onto the page out of the ruler, and off the page to remove them.'),
    ]],
  ]],
  ['comments', 'Comments', 'comment', () => [
    ['You', [words('author', '', 'Your name', 'New comments, answers and stamps carry it, in the PDFs you comment on too.')]],
    ['Tools', [
      tick('keep-tool', true, 'Keep a comment tool in the hand after it was used'),
      mark('highlight', 'Highlight'), mark('underline', 'Underline'), mark('strikeout', 'Strike out'), mark('note', 'Note'), mark('pen', 'Pen'),
      number('pen-width', 2, 'Width of lines', 0.5, 30, 0.5),
    ]],
    ['Stamps', [tick('stamp-date', true, 'Put today’s date on stamps'), tick('stamp-name', false, 'Put your name on stamps')]],
  ]],
  ['forms', 'Forms', 'fieldText', () => [
    ['Filling in', [
      tick('form-tint', false, 'Tint the fields that can be filled in', 'On screen only.'),
      tick('form-hello', true, 'Say when a PDF has a form'),
    ]],
  ]],
  ['reading', 'Reading', 'speak', () => [
    ['Reading aloud', [
      ...(voices().length ? [choice('speech-voice', '', 'Voice', [['', 'The one for the language of the document'], ...voices().map((v) => [v.voiceURI, `${v.name} (${v.lang})`])])] : []),
      number('speech-rate', 1, 'Speed of the voice', 0.5, 2.5, 0.1, '1 is the usual speed.'),
    ]],
    ['Auto scroll', [number('glide', 40, 'Speed of scrolling', 5, 400, 5, 'Dots on the screen in each second.')]],
    ['Full screen', [choice('effect', '', 'How pages change', [['', 'None'], ['fade', 'Fade'], ['slide', 'Slide'], ['rise', 'Rise'], ['wipe', 'Wipe'], ['grow', 'Grow']]),
      number('advance', 0, 'Go on by itself after seconds', 0, 3600, 1, '0 waits for you.'),
      tick('advance-loop', false, 'Start again after the last page'),
      color('Colour around the page', () => prefs.get('present-back', [0, 0, 0]), (c) => prefs.set('present-back', c), 'present-back'),
      tick('heed-turns', true, 'Use the page changes and times that a file has', 'They count before the settings here.'),
    ]],
  ]],
  ['privacy', 'Privacy', 'shield', () => [
    ['What this computer remembers', [
      act('Files that were open', 'The list on the start page, what is opened again, where each document was left, and its guides.', 'Forget', () => { for (const k of ['recent', 'session', 'places', 'guide-lines', 'find-files']) prefs.set(k, undefined); }),
      act('Your drawn signature', 'It is kept to be placed again.', 'Forget', () => prefs.set('signature', null)),
      act('Digital IDs and trusted certificates', 'Only where the files are. Passwords are never kept.', 'Show…', () => 'digital-ids'),
      act('Trusted files and folders', 'Their links open without a question.', 'Show…', () => 'trusted-places'),
    ]],
    ...(indexes.length ? [['Search in folders', indexes.map((i) => ({ ...act(i.folder, `The words of ${plural(i.files, 'file')} are kept, ${size(i.bytes)}. The files themselves stay as they are.`, 'Remove', () => dropIndex(i)), done: 'The index is removed.' }))]] : []),
    ['Signing', [words('stamp-server', '', 'Address of the time stamp server', 'It is only asked when you want a time stamp, and gets a check number of the document, not the document.', { placeholder: 'https://', check: (v) => (!v || /^https?:\/\/\S+$/.test(v) ? null : 'The address has to start with https://') })]],
    ['Everything', [act('All settings and lists', 'The app is then as it was on the first day. Your documents stay as they are.', 'Forget everything…', forgetAll)]],
  ]],
  ['keyboard', 'Keyboard', 'keyboard', null],
];
async function forgetAll() {
  const sure = await dialog({ title: 'Forget all settings and lists?', body: 'Your own stamps, saved plans, colours, keys, the drawn signature, the lists of files and the search indexes are gone then.', actions: [{ text: 'Cancel', value: '' }, { text: 'Forget Everything', value: 'ok', danger: true }] });
  if (!sure) return false;
  for (const i of indexes) await dropIndex(i);
  try { localStorage.clear(); } catch { /* Blocked: then nothing is remembered anyway. */ }
  emit('settings', 'keys');
}

/** The control of a setting. `say` shows why something does not work. */
function control(s, again, say) {
  const get = s.get ?? (() => prefs.get(s.key, s.normal));
  const set = (v) => { say(''); (s.set ?? ((x) => prefs.set(s.key, x)))(v); emit('settings', s.key); };
  const id = `s-${s.key}-${s.label.replace(/\W+/g, '-')}`;
  const o = { id, 'aria-label': s.label };
  let el;
  if (s.kind === 'tick') el = h('input', { ...o, type: 'checkbox', checked: get(), onchange: (e) => set(e.target.checked) });
  else if (s.kind === 'choice') el = h('select', { ...o, onchange: (e) => set(s.options[e.target.selectedIndex][0]) }, s.options.map(([v, text]) => h('option', { selected: v === get() }, text)));
  else if (s.kind === 'number') el = h('input', { ...o, type: 'number', class: 'number', min: s.min, max: s.max, step: s.step, value: get(), onchange: (e) => { const v = Math.max(s.min, Math.min(s.max, +e.target.value)); if (e.target.value && Number.isFinite(v)) set(v); e.target.value = get(); } });
  else if (s.kind === 'color') el = swatch(s.label, get(), set);
  else if (s.kind === 'words') el = h('input', { ...o, type: 'text', value: get(), placeholder: s.placeholder ?? '', onchange: (e) => { const v = e.target.value.trim(); const why = s.check?.(v); if (why) return say(why); set(v); } });
  else el = button({ text: s.text, onclick: async () => { const to = await s.run(); if (to === false) return; if (to) return again(to); emit('settings', ''); toast(s.done ?? 'Forgotten.'); again(); } });
  const text = h('span', { class: 'what' }, h('span', {}, s.label), s.note && h('small', {}, s.note));
  return h(s.kind === 'act' ? 'div' : 'label', { class: `setting is-${s.kind}` }, s.kind === 'tick' ? [el, text] : [text, el]);
}

/** The list of commands with their keys. */
function keyboard(say) {
  const search = h('input', { type: 'search', placeholder: 'Search commands or keys', 'aria-label': 'Search commands or keys', oninput: () => fill() });
  const list = h('div', { class: 'key-list', role: 'list' });
  let waiting = null;
  const fill = () => {
    const wanted = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const all = [...new Map([...everything().map((c) => [c.id, c.tab]), ...extra.map((id) => [id, 'Window'])])]
      .map(([id, tab]) => ({ id, tab, name: commandName(id), keys: keysOf(id)[0] }))
      .filter((c) => wanted.every((w) => `${c.name} ${c.tab} ${c.keys ? show(c.keys) : ''}`.toLowerCase().includes(w)))
      .sort((a, b) => !a.keys - !b.keys);
    list.replaceChildren(...all.map(row));
  };
  const row = (c) => {
    const b = h('button', { type: 'button', class: 'keys-of', 'aria-label': `Keys for ${c.name}`, onclick: () => listen(c, b) }, c.keys ? show(c.keys) : 'None');
    return h('div', { class: 'key-row', role: 'listitem', dataset: { id: c.id } }, h('span', { class: 'what' }, c.name, h('small', {}, c.tab)), b,
      button({ icon: 'close', label: `No keys for ${c.name}`, disabled: !c.keys, onclick: () => { say(''); setKeys(c.id, null); fill(); } }),
      button({ icon: 'undo', label: `Usual keys for ${c.name}`, disabled: !isOwn(c.id), onclick: () => { say(''); normalKeys(c.id); fill(); } }));
  };
  const listen = (c, b) => {
    waiting?.();
    say('');
    b.textContent = 'Press the keys…';
    b.classList.add('listening');
    const take = (keys) => { setKeys(c.id, keys); fill(); list.querySelector(`[data-id="${CSS.escape(c.id)}"] .keys-of`)?.focus(); };
    const key = (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') { stop(); fill(); return; }
      const keys = pressed(e);
      if (!keys) return;
      const why = wrong(keys);
      if (why) return say(why);
      stop();
      const other = usedBy(keys, c.id);
      if (!other) return take(keys);
      fill();
      say(`${show(keys)} is used by “${commandName(other)}”.`, button({ text: `Use it for “${c.name}” instead`, onclick: () => { say(''); take(keys); } }));
    };
    const stop = () => { removeEventListener('keydown', key, true); b.removeEventListener('blur', leave); waiting = null; };
    const leave = () => { stop(); fill(); };
    waiting = stop;
    addEventListener('keydown', key, true);
    b.addEventListener('blur', leave);
  };
  fill();
  return [search, list];
}

let page = 'general';
/** Opens the window, on a page if one is named. */
export async function settings(on = page) {
  page = on;
  const [fonts] = await Promise.all([call('fonts'), loadIndexes()]);
  const [nav, body] = [h('nav', { class: 'settings-nav', role: 'tablist', 'aria-orientation': 'vertical', 'aria-label': 'Settings' }), h('div', { class: 'settings-page', role: 'tabpanel' })];
  const complaint = h('div', { class: 'complaint', role: 'alert' });
  const say = (text, ...more) => complaint.replaceChildren(text, ...more);
  let box;
  let next = null;
  const again = (to) => { if (to) { next = to; box.close(); } else fill(); };
  const rows = () => PAGES.find((p) => p[0] === page)[3]?.(fonts) ?? null;
  const normal = () => {
    say('');
    if (page === 'keyboard') normalKeys();
    for (const key of new Set((rows() ?? []).flatMap(([, list]) => list).filter((s) => s.kind !== 'act').map((s) => s.key))) prefs.set(key, undefined);
    emit('settings', page === 'comments' ? 'author' : '');
    fill();
  };
  const fill = () => {
    nav.replaceChildren(...PAGES.map(([id, name, ic]) => h('button', { type: 'button', role: 'tab', 'aria-selected': String(id === page), autofocus: id === page, tabIndex: id === page ? 0 : -1, onclick: () => { page = id; say(''); fill(); }, onkeydown: (e) => {
      const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (!by) return;
      e.preventDefault();
      page = PAGES.at((PAGES.findIndex((p) => p[0] === page) + by) % PAGES.length)[0];
      say('');
      fill();
      nav.querySelector('[aria-selected=true]').focus();
    } }, icon(ic), h('span', {}, name))));
    const all = rows();
    body.setAttribute('aria-label', PAGES.find((p) => p[0] === page)[1]);
    body.replaceChildren(...(all ? all.map(([name, list]) => h('section', {}, h('h3', {}, name), list.map((s) => control(s, again, say)))) : keyboard(say)));
  };
  fill();
  await dialog({
    title: 'Settings', wide: 'settings-box', body: [h('div', { class: 'settings' }, nav, body), complaint],
    actions: [{ text: 'Back to Normal', value: 'normal', apart: true }, { text: 'Close', value: '', primary: true }],
    setup: (d) => { box = d; d.querySelector('footer [value=normal]').addEventListener('click', (e) => { e.preventDefault(); normal(); }); },
  });
  if (next) await runFeature(next);
}
