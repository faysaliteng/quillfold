// Clicks through the window like a person would, one case after the other. The cases and the checks of the files that
// come out are in Python, so that nothing of our own engine is asked whether the engine was right.
import { emit, prefs, toast } from '/js/ui.js';
import { call } from '/js/host.js';
import { S, setTool } from '/js/tools.js';
import { grid } from '/js/pages.js';
import { everything } from '/js/ribbon.js';

const clock = new Worker('/test/clock.js');
const waiting = new Map();
let ticket = 0;
clock.onmessage = ({ data }) => { waiting.get(data)(); waiting.delete(data); };
const sleep = (ms) => new Promise((r) => { waiting.set(++ticket, r); clock.postMessage([ticket, ms]); });
// Nor does a page that is not in front draw frames or notice that its size is known.
if (document.hidden) window.requestAnimationFrame = (fn) => { const id = 1e9 + ++ticket; sleep(5).then(() => fn(performance.now())); return id; };
async function until(what, get, ms = 8000) {
  const end = performance.now() + ms;
  for (;;) {
    const v = get();
    if (v) return v;
    if (performance.now() > end) throw new Error(`waited in vain for ${what}`);
    await sleep(15);
  }
}
// The window is at rest when the engine has answered everything, no picture is still being read, no short timer runs, and
// two frames later nothing new has begun and nothing in the window has changed. Long timers wait for the person, not for the window.
let [asked, begun, moved] = [0, 0, 0];
/** Questions to the engine whose answers a case holds back, and for how long. */
let slow = {};
const ask = window.fetch.bind(window);
// While the assistant waits for a model it asks again and again how far that is. The window is not busy with that.
let polled = -1e9;
window.fetch = async (...a) => {
  if (a[0] === '/api/ai_poll') { polled = performance.now(); return ask(...a); }
  asked++;
  begun++;
  try {
    const r = await ask(...a);
    // The whole answer has to be here, not only its beginning.
    const body = await r.arrayBuffer();
    if (window.LATE) await sleep(Math.random() * window.LATE);
    if (slow[a[0]]) await sleep(slow[a[0]]);
    // Read at once. Else the window would seem to be at rest between the end of the answer and the moment the app has read it.
    const said = () => new TextDecoder().decode(body);
    return Object.assign(new Response(null, { status: r.status, headers: r.headers }), { arrayBuffer: async () => body, text: async () => said(), json: async () => JSON.parse(said()) });
  } finally { asked--; }
};
const SHORT = 400;
const timers = new Set();
const [later, never] = [window.setTimeout.bind(window), window.clearTimeout.bind(window)];
window.setTimeout = (fn, ms = 0, ...a) => {
  const id = later(() => { timers.delete(id); moved++; fn(...a); }, ms);
  if (ms <= SHORT) timers.add(id);
  return id;
};
window.clearTimeout = (id) => { timers.delete(id); never(id); };
// What the window wants to do in its next picture. On a busy computer that can take longer than anything else here.
const frames = new Set();
const [nextFrame, noFrame] = [window.requestAnimationFrame.bind(window), window.cancelAnimationFrame.bind(window)];
window.requestAnimationFrame = (fn) => {
  const id = nextFrame((t) => { frames.delete(id); moved++; fn(t); });
  frames.add(id);
  return id;
};
window.cancelAnimationFrame = (id) => { frames.delete(id); noFrame(id); };
// A panel that is filled anew may move a button away while the mouse is on its way.
new MutationObserver(() => { moved++; }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
// So may the panel that follows the caret: it is filled one picture after the caret has moved.
document.addEventListener('selectionchange', () => { moved++; }, true);
/** Pages that the browser would have opened. */
const opened = [];
window.open = (url) => { opened.push(url); return null; };
/** Two pictures of the window: a panel that opens moves the page only in the second one. */
const drawn = () => Promise.race([new Promise((r) => nextFrame(() => nextFrame(() => r()))), sleep(500)]);
const idle = () => !asked && document.fonts.status === 'loaded' && [...document.images].every((i) => i.complete) && !document.querySelector('dialog:not([open])');
async function rest() {
  const end = performance.now() + 60000;
  // What scrolls by itself never stops changing, so changes without a question to the engine are waited for only so long.
  let quiet = performance.now();
  for (let [before, last] = [-1, -1]; before !== begun || !idle() || ((last !== moved || frames.size || timers.size) && performance.now() < quiet + (performance.now() - polled < 500 ? 100 : 3000));) {
    if (performance.now() > end) throw new Error('waited in vain for the window to come to rest');
    if (before !== begun || !idle()) quiet = performance.now();
    [before, last] = [begun, moved];
    await drawn();
    if (!idle() || timers.size) await sleep(4);
  }
}
const dialogs = () => [...document.querySelectorAll('dialog[open]')];
const top = () => dialogs().at(-1);
const named = (root, text) => [...root.querySelectorAll('button, summary')].find((b) => (b.textContent.trim() || b.getAttribute('aria-label')) === text || b.getAttribute('aria-label') === text);
function put(el, value) {
  if (el.closest('[hidden]')) throw new Error(`${el.id || el.ariaLabel} is not shown`);
  if (el.type === 'checkbox') { if (el.checked !== !!value) el.click(); return; }
  if (el.tagName === 'SELECT' && ![...el.options].some((o) => o.value === String(value))) throw new Error(`${el.id || el.ariaLabel} has no choice ${value}`);
  el.focus();
  el.value = value;
  if (el.type !== 'select-one' && el.value !== String(value)) throw new Error(`${el.id || el.ariaLabel} shows ${el.value}, not ${value}`);
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
}
/** Presses a button in the tool tabs. Every tab is tried, so a tool without a place fails here. */
function press(id) {
  for (const t of document.querySelectorAll('#ribbon-tabs [role=tab]')) {
    t.click();
    const b = document.querySelector(`#ribbon [data-id="${id}"]`);
    if (!b) continue;
    if (b.disabled) throw new Error(`${id} is switched off`);
    b.click();
    return;
  }
  // Some tools share a button with a menu.
  for (const t of document.querySelectorAll('#ribbon-tabs [role=tab]')) {
    t.click();
    const b = [...document.querySelectorAll('#ribbon [data-holds]')].find((x) => x.dataset.holds.split(' ').includes(id));
    if (!b) continue;
    b.click();
    const c = document.querySelector(`.menu:popover-open [data-id="${id}"]`);
    if (!c || c.disabled) throw new Error(`${id} is switched off`);
    c.click();
    return;
  }
  throw new Error(`${id} has no button`);
}
const main = (d) => d.querySelector('footer .primary, footer .danger');

/** Presses a button of a window. If that closes it, what follows has begun when this returns. */
async function hit(d, b) {
  b.click();
  await sleep(0);
  if (!d.open) await until('the window to close', () => !d.isConnected);
  await sleep(0);
}

// ---- A real mouse and keyboard, which the runner moves

// A clipboard of our own. The real one belongs to the person at this computer.
let clip = null;
const copy = () => {
  const e = new ClipboardEvent('copy', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true });
  (document.activeElement ?? document.body).dispatchEvent(e);
  clip = e.defaultPrevented ? new Blob([e.clipboardData.getData('text/plain')], { type: 'text/plain' }) : null;
  return true;
};
Object.defineProperty(navigator, 'clipboard', { value: {
  write: async ([i]) => { clip = await i.getType(i.types[0]); },
  writeText: async (t) => { clip = new Blob([t], { type: 'text/plain' }); },
  readText: async () => (clip?.type === 'text/plain' ? clip.text() : ''),
} });
const command = document.execCommand.bind(document);
document.execCommand = (name, ...a) => (name === 'copy' ? copy() : command(name, ...a));

// What each click has hit. A case that fails says so, because a click on the wrong thing looks like a fault of the app.
const hits = [];
const called = (el) => el && `${el.localName}${el.id ? `#${el.id}` : ''}${typeof el.className === 'string' && el.className ? `.${el.className.trim().replaceAll(' ', '.')}` : ''}${el.ariaLabel ? ` “${el.ariaLabel}”` : ''}`;
for (const t of ['pointerdown', 'click', 'change']) addEventListener(t, (e) => { if (e.isTrusted) hits.push(`${t} ${called(e.target)}${t === 'change' ? '' : ` at ${Math.round(e.clientX)},${Math.round(e.clientY)}`}`); }, true);

/** The voice that is speaking, and all it has said. */
let talk = null;
const works = new Map();
window.robotDone = (id, said) => { works.get(id)(said); works.delete(id); };
const robot = (list) => Promise.race([new Promise((r) => { works.set(++ticket, r); window.robot(JSON.stringify({ id: ticket, list })); }), sleep(30000).then(() => { throw new Error('the mouse does not answer'); })]);
const MOD = /Mac/.test(navigator.platform) ? 'Meta' : 'Control';
const hold = (held) => (held ?? []).map((k) => (k === 'Mod' ? MOD : k));
async function pageOf(i, ...points) {
  const [xs, ys] = [points.map((p) => p[0]), points.map((p) => p[1])];
  S.view.goTo(i, { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs) + 1, h: Math.max(...ys) - Math.min(...ys) + 1 });
  await rest();
  const pv = S.view.mounted.get(S.doc.pages[i]);
  await pv.painted();
  const r = pv.el.getBoundingClientRect();
  return points.map(([x, y]) => S.view.placeOf(i, { x, y, w: 0, h: 0 })).map(({ x, y }) => [r.left + x * S.view.scale, r.top + y * S.view.scale]);
}
const pull = (a, b, held) => robot([['move', ...a, { held }], ['press', ...a, { held }],
  ...[0.02, 0.2, 0.4, 0.6, 0.8, 0.95, 1, 1].map((t) => ['move', a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, { held, button: 'held' }]), ['release', ...b, { held }]]);
const middle = (el) => { el.scrollIntoView({ block: 'nearest' }); const r = el.getBoundingClientRect(); if (!r.width) throw new Error('that is not on the screen'); return [r.left + r.width / 2, r.top + r.height / 2]; };
/** Waits until something has not moved for three looks. */
const still = async (find) => {
  const at = () => { const r = find()?.getBoundingClientRect(); return r && `${r.x} ${r.y} ${r.width}`; };
  let same = 0;
  await until('things to stand still', () => { const was = still.at; still.at = at(); same = still.at === was ? same + 1 : 0; return same >= 3; });
};
const tap = (at, o = {}) => robot([['move', ...at, o], ['press', ...at, o], ['release', ...at, o]]);
/** What a person would see of the state of the window. */
const state = () => {
  const v = S.view;
  const pv = v?.mounted.get(S.doc.pages[v.current ?? 0]);
  const box = pv?.el.getBoundingClientRect();
  return {
    tool: S.tool, name: S.doc?.info.name, path: S.doc?.info.path, dirty: S.doc?.info.dirty, count: S.doc?.pages.length, page: v?.current ?? 0, zoom: v && Math.round(v.scale * 75000) / 1000,
    box: box && [box.left, box.top, box.width, box.height], scroll: v && [v.el.scrollLeft, v.el.scrollTop], room: v && [v.el.clientWidth, v.el.clientHeight],
    status: [...document.querySelectorAll('#status input, #status .zoom')].map((e) => e.value || e.textContent), shown: v && [...v.mounted.values()].map((p) => p.i),
    tabs: [...document.querySelectorAll('#tabs .tab')].map((t) => t.innerText.trim() + (t.dataset.active === 'true' ? '*' : '') + (t.querySelector('.dirty') ? '!' : '') + (t.querySelector('.locked-file') ? '#' : '')),
    side: document.getElementById('side').hidden ? null : document.getElementById('side').innerText, title: document.title, toast: document.getElementById('toast').textContent,
    body: document.body.className, paper: document.body.dataset.paper, scheme: document.documentElement.style.colorScheme, rulers: document.querySelectorAll('.ruler').length,
    active: document.getElementById('active')?.hidden === false ? document.getElementById('active').innerText : '',
    notice: document.getElementById('notice').hidden ? '' : document.getElementById('notice').innerText, dialog: top()?.innerText ?? '', glass: !!document.querySelector('.glass:not([hidden])'),
    marked: [...document.querySelectorAll('#side .thumbs .thumb.chosen span')].map((x) => x.textContent),
    chosen: [...document.querySelectorAll('#grid .chosen')].map((t) => +t.innerText.trim()), selected: getSelection().toString(), full: !!document.fullscreenElement, back: getComputedStyle(document.body).backgroundColor,
    labels: [...document.querySelectorAll('#props:not([hidden]) [aria-label]')].map((e) => e.ariaLabel), status_hint: document.getElementById('hint').textContent, undo: S.doc?.info.undo, redo: S.doc?.info.redo, bar: document.querySelector('.selection-bar')?.innerText ?? '', props: document.getElementById('props')?.innerText ?? '',
  };
};

const STEPS = {
  // For cloud.py.
  /** Forgets all connections and names the world that the server is to play. */
  clouds: async (o, client) => { for (const a of (await call('cloud_state')).accounts) await call('cloud_disconnect', { account: a.id }); for (const app of ['microsoft', 'google', 'dropbox', 'box', 'docusign', 'esign']) await call('cloud_setup', { app, client, secret: client && ['google', 'box', 'esign'].includes(app) ? 'made-up' : null, place: { docusign: 'account-d.docusign.com', esign: 'eu1.foxitesign.foxit.com' }[app] ?? null }); },
  /** Waits until a list has been read. */
  cloudlist: async () => { await until('the list', () => top()?.querySelector('.cloud-list') && !/Looking…/.test(top().innerText)); await rest(); },
  cloudrow: async (o, name) => { const b = await until(name, () => [...document.querySelectorAll('.cloud-row > button:first-child')].find((x) => x.title === name)); await tap(middle(b)); await sleep(20); },
  arrived: async (o, name) => { await until(name, () => S.doc?.cloud?.name === name && !dialogs().length); await rest(); },
  /** Waits until the work in the corner is under way, and stops it. */
  transfer: async (o, words, stop = true) => { const t = await until(words, () => [...document.querySelectorAll('.transfer')].find((x) => x.innerText.includes(words))); await sleep(400); if (stop) await tap(middle(t.querySelector('button'))); },
  quick: async (o, cmd, args) => { const t = performance.now(); await S.doc.run(cmd, args); (o.quick ??= []).push(performance.now() - t); },
  rowmark: async (o, name) => { const b = [...document.querySelectorAll('.cloud-row > button:first-child')].find((x) => x.title === name); (o.rowmarks ??= []).push(b.querySelector('.badge')?.title ?? null); },
  told: async (o, cmd) => { (o.told ??= []).push(await call(cmd)); },
  ribbon: async (o, id) => { for (const t of document.querySelectorAll('#ribbon-tabs [role=tab]')) { t.click(); const b = document.querySelector(`#ribbon [data-id="${id}"]`); if (b) { (o.ribbon ??= []).push(!b.disabled); return; } } },
  // With mouse and keyboard. Places are in points from the top left of a page, counted from 0.
  drag: async (o, i, a, b, held) => { const [p, q] = await pageOf(i, a, b); await pull(p, q, hold(held)); await rest(); },
  tap: async (o, i, at, more = {}) => { const [p] = await pageOf(i, at); await tap(p, { ...more, held: hold(more.held) }); await rest(); },
  key: async (o, key, held = [], times = 1) => { held = hold(held); for (let n = 0; n < times; n++) await robot([['down', key, held], ['up', key, held]]); if (key === 'c' && held.includes(MOD)) copy(); await rest(); },
  write: async (o, text) => { await robot([['text', text]]); await rest(); },
  spacedrag: async (o, i, a, b) => { const [p, q] = await pageOf(i, a, b); await robot([['down', ' ']]); await pull(p, q); await robot([['up', ' ']]); await rest(); },
  wheel: async (o, by, ctrl) => { const r = S.view.el.getBoundingClientRect(); await robot([['wheel', r.left + r.width / 2, r.top + r.height / 2, by, ctrl ? 2 : 0]]); await rest(); },
  hover: async (o, i, at) => { const [p] = await pageOf(i, at); await robot([['move', p[0] - 3, p[1]], ['move', ...p]]); await rest(); },
  /** Clicks a thing found by what it is called, or by a selector. */
  hitit: async (o, name, n = 0, more = {}) => { await rest(); const [root, what] = name.includes(' >> ') ? name.split(' >> ') : [null, name]; const all = () => (!root && /^[#.[]/.test(what) ? [...document.querySelectorAll(what)] : [...document.querySelectorAll(root ? `${root} button` : 'button, [role=button], [role=option]')].filter((b) => (b.innerText.trim() || b.ariaLabel) === what || b.ariaLabel === what)).filter((e) => e.getClientRects().length); await until(what, () => all().at(n)); await tap(middle(all().at(n)), { ...more, held: hold(more.held) }); await rest(); },
  pullit: async (o, sel, n, m, side = 0) => { const all = [...document.querySelectorAll(sel)]; const a = middle(all[n]); const r = all[m].getBoundingClientRect(); await pull(a, [side ? r.right - 8 : r.left + 8, r.top + r.height / 2]); await rest(); },
  menu: async (o, id, text) => { press(id); const m = await until('the menu', () => document.querySelector('.menu:popover-open:not(.seek-list)')); const b = [...m.querySelectorAll('button')].find((x) => x.textContent.replace('✓', '').trim() === text); if (!b) throw new Error(`the menu has no ${text}`); await tap(middle(b)); await rest(); },
  see: async (o) => { await rest(); (o.see ??= []).push(state()); },
  clip: async (o) => {
    const b = await until('something copied', () => clip);
    if (b.type === 'text/plain') { o.clip = await b.text(); return; }
    const m = await createImageBitmap(b);
    const g = new OffscreenCanvas(m.width, m.height).getContext('2d');
    g.drawImage(m, 0, 0);
    o.clip = [m.width, m.height, ...[[0.5, 0.5], [0.02, 0.02]].map(([x, y]) => [...g.getImageData(m.width * x, m.height * y, 1, 1).data])];
  },
  /** What the second pane shows. */
  pane: async (o) => { await rest(); await sleep(150); const q = document.querySelector('.pane'); (o.pane ??= []).push(q && { name: q.querySelector('.pane-bar span').textContent, box: ['left', 'top', 'width', 'height'].map((k) => q.getBoundingClientRect()[k]), main: ['left', 'top', 'width', 'height'].map((k) => S.view.el.getBoundingClientRect()[k]), scroll: q.querySelector('.view').scrollTop, ink: [...q.querySelectorAll('.base')].some((c) => c.width > 10), text: q.querySelectorAll('.text span').length }); },
  /** The view that is worked in and the panes beside it: place, scrolling, zoom and whether something is drawn. */
  four: async (o) => {
    await rest(); await sleep(200); await rest();
    const all = [S.view.el, ...document.querySelectorAll('.pane .view')];
    (o.four ??= []).push(all.map((e) => { const r = e.getBoundingClientRect(); return { name: e.parentElement.ariaLabel, box: [r.left, r.top, r.width, r.height], scroll: [e.scrollLeft, e.scrollTop], most: e.scrollHeight - e.clientHeight, s: +getComputedStyle(e).getPropertyValue('--s'), ink: [...e.querySelectorAll('.base')].some((c) => c.width > 10) }; }));
  },
  scrollto: async (o, sel, x, y) => { document.querySelectorAll(sel)[0].scrollTo(x, y); await sleep(80); await rest(); },
  panepull: async (o, sel, by) => { const a = middle(document.querySelector(sel)); await pull(a, [a[0] + by[0], a[1] + by[1]]); await rest(); },
  effect: async (o) => { (o.effect ??= []).push(getComputedStyle(document.querySelector('.view .page')).animationName); },
  slide: async (o, v) => { const el = document.querySelector('.zoom-slider'); el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); await rest(); },
  rows: async (o) => { await rest(); (o.rows ??= []).push(S.view.rows); },
  // For window.py.
  /** The colour that is drawn at a place of a page. */
  pixel: async (o, i, at) => { const [p] = await pageOf(i, at); const pv = S.view.mounted.get(S.doc.pages[i]); const c = pv.base; const r = pv.el.getBoundingClientRect(); const { data } = c.getContext('2d').getImageData(Math.round((p[0] - r.left) / r.width * c.width), Math.round((p[1] - r.top) / r.height * c.height), 1, 1); (o.pixel ??= []).push([...data].slice(0, 3)); },
  /** What can be seen according to the page column: [[page, x, y, width, height]] in points. */
  frame: async (o) => { await rest(); await sleep(60); (o.frame ??= []).push([...document.querySelectorAll('.seen-part')].map((f) => { const c = f.parentElement.querySelector('canvas'); const i = [...document.querySelectorAll('#side .thumb')].indexOf(f.closest('.thumb')); const [a, b] = [f, c].map((e) => e.getBoundingClientRect()); const k = S.doc.pages[i].w / b.width; return [i, (a.left - b.left) * k, (a.top - b.top) * k, a.width * k, a.height * k]; })); },
  /** Pulls a guide out of a ruler to a place on a page. */
  lead: async (o, ruler, i, at, held) => { const [p] = await pageOf(i, at); const r = document.querySelector(`.ruler.${ruler}`).getBoundingClientRect(); await pull([r.left + r.width / 2, r.top + r.height / 2], p, hold(held)); await rest(); },
  leads: async (o) => { await rest(); (o.leads ??= []).push([...S.view.mounted.values()].flatMap((pv) => [...pv.el.querySelectorAll('.lead')].map((l) => [pv.i, l.classList.contains('x') ? 'x' : 'y', parseFloat(l.style.left || l.style.top)]))); },
  /** Something on the screen: its text, or null, and its place in points of the page it lies on. */
  spot: async (o, sel) => { await rest(); const e = document.querySelector(sel); const g = e?.closest('.page')?.getBoundingClientRect(); const r = e?.getBoundingClientRect(); (o.spot ??= []).push(e && { text: e.innerText, box: g && [(r.left - g.left) / S.view.scale, (r.top - g.top) / S.view.scale, r.width / S.view.scale, r.height / S.view.scale] }); },
  texts: async (o, sel) => { await rest(); (o.texts ??= []).push([...document.querySelectorAll(sel)].map((e) => e.innerText.replace(/\s+/g, ' ').trim())); },
  /** Opens the menu of a line in a list. Its button shows only while the mouse is on the line. */
  dots: async (o, label) => { const b = await until(label, () => document.querySelector(`[aria-label="Change ${label}"]`)); const r = (b.closest('.leaf').scrollIntoView({ block: 'nearest' }), b.closest('.leaf').getBoundingClientRect()); await robot([['move', r.left + r.width / 2, r.top + r.height / 2 - 1], ['move', r.left + r.width / 2, r.top + r.height / 2]]); await sleep(50); await tap(middle(b)); await rest(); },
  shot: async (o, name) => { await rest(); await sleep(250); await robot([['shot', name]]); },
  arrive: async (o, page) => { await until(`page ${page + 1}`, () => S.view.current === page, 9000); },
  linger: async (o, ms) => { const seen = []; for (let t = 0; t < ms; t += 50) { if (seen.at(-1) !== S.view.current) seen.push(S.view.current); await sleep(50); } (o.linger ??= []).push(seen); },
  /** Presses keys where the settings wait for them. */
  keysfor: async (o, name, key, held) => { await tap(middle(await until(name, () => top().querySelector(`[aria-label="Keys for ${name}"]`)))); await robot([['down', key, hold(held)], ['up', key, hold(held)]]); await rest(); },
  focusview: async () => { S.view.el.focus(); },
  paperpixel: async (o) => { const p = document.querySelector('.page'); const over = getComputedStyle(p, '::after'); o.filter = over.display === 'block' && over.content !== 'none' ? over.backgroundColor : getComputedStyle(p).filter; },
  // Full screen needs a real click.
  present: async () => { for (const t of document.querySelectorAll('#ribbon-tabs [role=tab]')) { t.click(); const b = document.querySelector('#ribbon [data-id=present]'); if (b) { await tap(middle(b)); break; } } await until('full screen', () => document.body.classList.contains('present')); await sleep(300); await rest(); },
  sidepages: async () => { document.querySelector('#strip [aria-label="Pages"][aria-selected="false"]')?.click(); },
  // Short pauses only wait for the window, and `rest` does that. Longer ones are about time.
  pause: async (o, ms) => { if (ms > 100) await sleep(ms); await rest(); },
  passw: async (o, text) => { const d = await until('the password', () => top()?.querySelector('input[type=password]') && top()); put(d.querySelector('input'), text); await hit(d, main(d)); await rest(); },
  open2: async (o, path, words) => { const old = S.doc; emit('open-files', [path]); for (const w of words) { await STEPS.passw(o, w); } await until('the file', () => S.doc !== old); },
  scribble: async () => { const r = (await until('the pad', () => document.querySelector('.pad'))).getBoundingClientRect(); await pull([r.left + r.width * 0.2, r.top + r.height * 0.7], [r.left + r.width * 0.7, r.top + r.height * 0.3]); await sleep(20); },
  /** Types the name of every tool into the field at the top, and keeps those that are not found first. */
  seekall: async (o) => {
    const f = document.querySelector('#seek input'); f.focus();
    const names = [...new Set(everything(true).filter((c) => !c.off).map((c) => c.label))];
    o.seekall = [names.length, names.filter((n) => { f.value = n; f.dispatchEvent(new Event('input')); return document.querySelector('#seek-list [aria-selected=true] span')?.textContent !== n; })];
    f.value = ''; f.dispatchEvent(new Event('input')); f.blur(); await rest();
  },
  /** A click on the pad, which leaves a dot. */
  paddot: async (o, x, y) => { const r = (await until('the pad', () => document.querySelector('.pad'))).getBoundingClientRect(); await tap([r.left + r.width * x, r.top + r.height * y]); await sleep(20); },
  /** The same as `scribble`, with a device that never says which button is held. */
  scribblebare: async () => { Object.defineProperty(PointerEvent.prototype, 'buttons', { configurable: true, get: () => 0 }); try { await STEPS.scribble(); } finally { delete PointerEvent.prototype.buttons; } },
  /** What the pages are called: in the box below, beside it, and under the small pictures. */
  called: async (o) => { await rest(); const box = document.querySelector('.page-number'); (o.called ??= []).push([box.value, box.nextElementSibling.textContent, [...document.querySelectorAll('.thumbs:not(.arrange) .thumb span')].map((x) => x.textContent).join(' ')]); },
  choicesof: async (o, label) => { o.choicesof = [...top().querySelector(`[aria-label="${label}"]`).options].map((x) => x.text); },
  // Printing, mail and pages of the web: the test server keeps what would have left the computer.
  printers: async (o, names) => { await call('play_printers', { names }); },
  sent: async (o, to = []) => { await rest(); (o.sent ??= []).push(...await call('play_sent', { to })); },
  drafted: async (o, to) => { await rest(); await call('play_mail', { to }); },
  here: async (o, path) => { put((await until('the address', () => top()?.querySelector('#f-url'))), location.origin + path); },
  preview: async (o) => {
    await sleep(260); await rest();
    const c = top().querySelector('.sheets canvas'); const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let dark = 0; for (let k = 0; k < d.length; k += 4) if (d[k] + d[k + 1] + d[k + 2] < 600) dark++;
    (o.previews ??= []).push({ w: c.width, h: c.height, dark: dark / (d.length / 4), name: top().querySelector('.preview .row span').textContent, say: top().querySelector('.preview-say').textContent });
  },
  folio: async (o) => {
    await rest(); await sleep(120); await rest();
    const f = document.querySelector('#folio:not([hidden])');
    (o.folio ??= []).push(f && { title: f.querySelector('h2').textContent, rows: [...f.querySelectorAll('tbody tr')].map((r) => [...r.cells].slice(0, 4).map((c) => c.innerText.trim())), peek: f.querySelector('.peek').innerText, canvas: !!f.querySelector('.peek canvas'), img: f.querySelector('.peek img')?.naturalWidth });
  },
  answer: async (o, text) => { const d = await until('the question', top); put(d.querySelector('input'), text); await hit(d, main(d)); },
  tabs: async (o) => { await rest(); (o.tabs ??= []).push(S.docs.map((d) => d.info.name)); },
  boxdrag: async (o, cls, corner, by) => {
    const el = document.querySelector(`.box.${cls}`);
    const from = middle(corner ? el.querySelector(`[data-corner=${corner}]`) : el);
    await pull(from, [from[0] + by[0] * S.view.scale, from[1] + by[1] * S.view.scale]);
    await rest();
    (o.boxes ??= []).push(['left', 'top', 'width', 'height'].map((k) => parseFloat(el.style[k])));
  },
  dragtext: async (o, i, from, to) => {
    await pageOf(i, [1, 1]);
    const spans = [...S.view.mounted.get(S.doc.pages[i]).text.querySelectorAll('span')];
    const place = (word, end) => { for (const s of spans) { const n = [...s.childNodes].find((c) => c.nodeType === 3 && c.data.includes(word)); if (!n) continue; const r = document.createRange(); const at = n.data.indexOf(word) + (end ? word.length - 1 : 0); r.setStart(n, at); r.setEnd(n, at + 1); s.scrollIntoView({ block: 'nearest' }); const b = r.getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]; } throw new Error(`no ${word}`); };
    place(to); await rest();
    const [a, b] = [place(from), place(to, true)];
    await pull(a, b); await rest();
  },
  close: async () => { emit('command', 'close'); await sleep(40); },
  open: async (o, path) => { emit('open-files', [path]); await rest(); },
  // Through the buttons.
  press: async (o, id) => press(id),
  dialog: async (o, title) => { await until(`the window “${title}”`, () => top()?.getAttribute('aria-label').startsWith(title)); },
  set: async (o, fields) => {
    const d = await until('a window', top);
    for (const [id, v] of Object.entries(fields)) { const el = d.querySelector(`[id="f-${id}"]`) ?? d.querySelector(`[aria-label="${id}"]`); if (!el) throw new Error(`no field ${id}`); put(el, v); }
  },
  tick: async (o, values) => { for (const i of (await until('a window', top)).querySelectorAll('input[type=checkbox]')) if (i.checked !== values.includes(i.value)) i.click(); },
  click: async (o, text) => { const d = await until('a window', top); const b = named(d, text); if (!b) throw new Error(`no button ${text}`); await hit(d, b); await sleep(20); },
  type: async (o, text) => { const d = await until('a window', () => /^(Choose|Save as)/.test(top()?.getAttribute('aria-label')) && top()); put(d.querySelector('input'), text); await hit(d, main(d)); },
  ok: async (o) => {
    const d = await until('a window', top);
    const img = d.querySelector('.preview img');
    if (img) { const say = d.querySelector('.preview-say'); await until('the preview', () => img.naturalWidth > 0 || say.textContent, 4000); await rest(); o.preview = say.textContent; }
    await hit(d, main(d));
    const c = d.isConnected && d.open && d.querySelector('.complaint:not([hidden])');
    if (c) { o.refused = c.textContent; await hit(d, named(d, 'Cancel')); }
  },
  read: async (o) => { (o.read ??= []).push((await until('a window', top)).innerText); },
  /** The commands that were sent to the engine since the last time. */
  asked: async (o) => { (o.asked ??= []).push(performance.getEntriesByType('resource').map((e) => e.name.split('/api/')[1]).filter(Boolean)); performance.clearResourceTimings(); },
  /** What can be switched on and off in the find panels, and what is on. */
  bar: async (o) => { await rest(); (o.bar ??= []).push([...document.querySelectorAll('#quick button')].map((b) => b.ariaLabel + (b.disabled ? ' off' : ''))); },
  /** Where these lie in the window: [left, top, width, height]. */
  places: async (o, sel) => { await rest(); (o.places ??= []).push([...document.querySelectorAll(sel)].map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; })); },
  stage: async (o) => { await rest(); (o.stage ??= []).push(getComputedStyle(document.getElementById('stage')).backgroundColor); },
  options: async (o) => { await rest(); (o.options ??= []).push([...document.querySelectorAll('#side [data-option]')].map((b) => [b.dataset.option, b.checked ?? b.getAttribute('aria-pressed') === 'true'])); },
  /** What stands out of the sidebar to the right, where it is cut off. */
  cut: async (o) => { await rest(); const end = document.querySelector('#side .panel').getBoundingClientRect().right; (o.cut ??= []).push([...document.querySelectorAll('#side .panel :is(input, select, button, p)')].filter((e) => e.getClientRects().length && e.getBoundingClientRect().right > end - 1).map((e) => e.ariaLabel || e.textContent)); },
  side: async (o, text) => { await until(text, () => document.getElementById('side').innerText.includes(text)); },
  shut: async () => { const d = await until('a window', top); await hit(d, named(d, 'Close') ?? named(d, 'OK') ?? named(d, 'Keep') ?? named(d, 'Cancel')); },
  rest: async () => rest(),
  emptyplan: async () => { for (const l of ["Password of protected files", "Add to the names"]) put(top().querySelector(`[aria-label="${l}"]`), ""); for (let b; (b = named(top(), 'Leave out')); await sleep(20)) b.click(); },
  stepform: async (o, fields) => { const d = await until('the form of the step', () => dialogs().length > 1 && top()); for (const [id, v] of Object.entries(fields)) put(d.querySelector(`#f-${id}`), v); await sleep(20); main(d).click(); await until('the form to close', () => !d.isConnected); await sleep(20); },
  name: async (o, text) => { const d = await until('the name', () => dialogs().length > 1 && top()); put(d.querySelector('input'), text); main(d).click(); await until('the window to close', () => !d.isConnected); await sleep(20); },
  until: async (o, title) => { await until(`the window “${title}”`, () => top()?.innerText.toLowerCase().includes(title.toLowerCase())); },
  pass: async (o, text) => { const d = top(); put(d.querySelector('input[type=password]'), text); await hit(d, main(d)); },
  panel: async (o, label, value) => { put(await until(label, () => document.querySelector(`#props :is(input, select, textarea)[aria-label="${label}"]`)), value); await sleep(20); },
  panelclick: async (o, text) => { (await until(text, () => { return [...document.querySelectorAll('#props button:enabled')].find((b) => b.textContent.trim() === text); })).click(); await sleep(20); },
  run: async (o, cmd, args) => { await S.doc.run(cmd, args); },
  choose: async (o, pages) => { await setTool('pages'); await sleep(60); grid.chosen.clear(); for (const i of pages) grid.chosen.add(S.doc.pages[i]); grid.mark?.(); emit('changed', S.doc); },
  goto: async (o, i) => { S.view.goTo(i); await until('the page', () => S.view.current === i); },
  done: async () => { await rest(); await until('the work to end', () => !dialogs().length, 60000); },
  sleep: async () => rest(),
  // Form fields and accessibility: the panel on the right, and fields by their names.
  setting: async (o, id, value) => { put(await until(`the setting ${id}`, () => document.querySelector(`.inspector [data-id=${JSON.stringify(id)}]`)), value); await rest(); },
  /** The page slides when the panel beside it opens. A person clicks once it stands still. */
  pickfield: async (o, name, held, n = 0) => { await rest(); await until(`the field ${name}`, () => fieldBoxes(name)[n]); await still(() => fieldBoxes(name)[n]); await tap(middle(fieldBoxes(name)[n]), { held: hold(held) }); await rest(); },
  pullfield: async (o, name, corner, by, held) => { await rest(); const el = await until(`the field ${name}`, () => fieldBoxes(name)[0]); const from = middle(corner ? el.querySelector(`.handle.${corner}`) : el); await pull(from, by.map((v, i) => from[i] + v * S.view.scale), hold(held)); await rest(); },
  fill: async (o, name, value) => {
    const el = await until(`the field ${name}`, () => [...document.querySelectorAll('.field-input')].find((x) => x.field?.name === name));
    if (!Array.isArray(value)) { put(el, value); await rest(); return; }
    for (const x of el.options) x.selected = value.includes(x.value);
    el.dispatchEvent(new Event('change', { bubbles: true }));
    await rest();
  },
  /** Presses a button and lets go of it after the window has drawn it anew. */
  slowpress: async (o, name) => {
    await rest();
    const find = () => [...document.querySelectorAll('button')].find((b) => b.ariaLabel === name || b.innerText.trim() === name);
    const [b, at] = [await until(name, find), middle(find())];
    await robot([['move', ...at], ['press', ...at]]);
    // The bar is only drawn anew when something in it changes: here another button comes to its end, or goes.
    const bar = ['open', 'save', 'print', 'undo', 'redo'];
    prefs.set('quick', prefs.get('quick', bar).length > bar.length ? bar : [...bar, 'hand']);
    emit('settings', 'quick');
    (o.anew ??= []).push(!b.isConnected);
    await sleep(60); await robot([['release', ...at]]); await rest();
  },
  /** Clicks a field of a form that lies under a message. */
  undertoast: async (o, name) => {
    const el = await until(`the field ${name}`, () => [...document.querySelectorAll('.field-input')].find((x) => x.field?.name === name));
    toast('A message that stands over this field.');
    await sleep(300);
    const [t, r] = [document.querySelector('#toast span'), el].map((x) => x.getBoundingClientRect());
    S.view.el.style.translate = `${t.left + t.width / 2 - r.left - r.width / 2}px ${t.top + t.height / 2 - r.top - r.height / 2}px`;
    const at = middle(document.querySelector('#toast span'));
    await tap(at); await rest();
    S.view.el.style.translate = '';
  },
  aside: async (o) => { await rest(); (o.aside ??= []).push(document.querySelector('.inspector')?.innerText ?? ''); },
  /** What was typed before and is offered in the field that is in use. */
  earlier: async (o) => { await rest(); (o.earlier ??= []).push([...(document.activeElement.list?.options ?? [])].map((x) => x.value)); },
  /** The colour of the page at a field, and whether the field has a frame that says it is wanted. */
  fieldlook: async (o, name) => { await rest(); await S.view.mounted.get(S.doc.pages[0]).painted(); const el = await until(`the field ${name}`, () => [...document.querySelectorAll('.form .field-input')].find((e) => e.field?.name === name)); const pv = S.view.mounted.get(S.doc.pages[0]); const k = pv.base.width / pv.page.w; const f = el.field.rect; (o.fieldlook ??= []).push({ back: [...pv.base.getContext('2d').getImageData(Math.round((f.x + f.w - 6) * k), Math.round((f.y + f.h / 2) * k), 1, 1).data].slice(0, 3), frame: getComputedStyle(el).outlineStyle, over: el.matches(':hover'), kind: el.className }); },
  /** The picture of a part of a page, to see whether it changed. */
  patch: async (o, i, [x, y, w, hh]) => { await rest(); const pv = S.view.mounted.get(S.doc.pages[i]); await pv.painted(); const k = pv.base.width / pv.page.w; let sum = 0; for (const v of pv.base.getContext('2d').getImageData(Math.round(x * k), Math.round(y * k), Math.round(w * k), Math.round(hh * k)).data) sum = (sum * 31 + v) >>> 0; (o.patch ??= []).push(sum); },
  until_bar: async (o, text) => { await until(`the setup to say “${text}”`, () => document.querySelector('.setup-bar')?.innerText.includes(text)); await rest(); },
  gone: async (o, sel) => { await rest(); if (document.querySelector(sel)) throw new Error(`${sel} is still there`); },
  // What a 3D model looks like: the sides of everything that is not background, as parts of its area, the share of it, and its mean colour.
  // With a page, the model on it is opened first.
  model: async (o, page) => {
    if (page != null) {
      if (S.view.current !== page) S.view.goTo(page);
      await rest();
      const spot = await until('the 3D model', () => [...S.view.mounted.values()].find((v) => v.i === page)?.el.querySelector('.model-spot'));
      const said = document.getElementById('toast'); said.className = 'off';
      await tap(middle(spot));
      await until('the 3D model to open', () => document.querySelector('.model-bar') || said.className !== 'off', 30000);
    }
    await rest(); await new Promise((r) => { requestAnimationFrame(() => requestAnimationFrame(r)); });
    const c = document.querySelector('.model canvas'), bar = document.querySelector('.model-bar');
    if (!c || !bar) return void (o.model ??= []).push(null);
    const k = document.createElement('canvas'), g = k.getContext('2d', { willReadFrequently: true });
    [k.width, k.height] = [c.width, c.height]; g.drawImage(c, 0, 0);
    const { data } = g.getImageData(0, 0, k.width, k.height), back = [...data.subarray(0, 3)], sum = [0, 0, 0];
    let [n, x0, y0, x1, y1] = [0, 1e9, 1e9, -1, -1];
    for (let i = 0; i < data.length; i += 4) {
      if (Math.max(...back.map((v, j) => Math.abs(v - data[i + j]))) < 12) continue;
      const x = (i / 4) % k.width, y = Math.floor(i / 4 / k.width);
      n++; sum.forEach((v, j) => { sum[j] = v + data[i + j]; });
      [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
    }
    const r = c.getBoundingClientRect(), views = bar.querySelector('.model-views');
    (o.model ??= []).push({ sides: [x0 / k.width, y0 / k.height, (x1 + 1) / k.width, (y1 + 1) / k.height], share: n / (k.width * k.height), scale: S.view.scale, tone: sum.map((v) => v / (n || 1)), back, size: [r.width / S.view.scale, r.height / S.view.scale], views: views && [...views.options].map((v) => v.text), view: views?.selectedOptions[0].text, mode: bar.querySelector('select:not(.model-views)').value });
  },
  // Dragging over a model, in parts of its area.
  spin: async (o, dx, dy, held) => { const r = document.querySelector('.model canvas').getBoundingClientRect(); const p = [r.left + r.width / 2, r.top + r.height / 2]; await pull(p, [p[0] + dx * r.width, p[1] + dy * r.height], hold(held)); await rest(); },
  // As on a computer that cannot draw in three dimensions.
  flat: async (o, on) => { const p = HTMLCanvasElement.prototype; p.usual ??= p.getContext; p.getContext = on ? function (kind, ...a) { return kind === 'webgl2' ? null : p.usual.call(this, kind, ...a); } : p.usual; },
  units: async (o) => { await rest(); (o.units ??= []).push([...document.querySelectorAll('.units li')].map((l) => l.innerText.replace(/\s+/g, ' ').trim())); },
  /** The one thing that a small window asks for. */
  setone: async (o, value) => { put((await until('a window', top)).querySelector('input, select, textarea'), value); },
  // Digital IDs, signatures and lists with tick boxes.
  pick: async (o, text) => { const d = await until('the list', () => top()?.querySelector('.choices button') && top()); const b = [...d.querySelectorAll('.choices button')].find((x) => x.innerText.includes(text)); if (!b) throw new Error(`the list has no ${text}`); await hit(d, b); },
  row: async (o, text, on) => { await rest(); const r = [...top().querySelectorAll('.find-row')].find((x) => x.innerText.includes(text)); const t = r?.querySelector('input'); if (!t) throw new Error(`no row ${text}`); if (t.disabled) throw new Error(`${text} cannot be ticked`); if (t.checked !== on) t.click(); },
  onlyrows: async (o, words) => { await rest(); for (const r of top().querySelectorAll('.find-row')) { const t = r.querySelector('input'); if (!t.disabled && t.checked !== words.some((w) => r.innerText.includes(w))) t.click(); } },
  group: async (o, title, on) => { await rest(); const all = [...top().querySelectorAll('.report section')]; for (const s of title === '*' ? all : all.filter((x) => x.querySelector('h3').innerText.startsWith(title))) { const t = s.querySelector('h3 input'); if (t.checked !== on || t.indeterminate) t.click(); if (t.checked !== on) t.click(); } },
  within: async (o, who, text) => { await rest(); const d = top(); const r = [...d.querySelectorAll('article, .find-row')].find((x) => x.innerText.includes(who)); const b = r && named(r, text); if (!b) throw new Error(`no ${text} for ${who}`); await hit(d, b); await rest(); },
  ticks: async (o) => { await rest(); (o.ticks ??= []).push([...top().querySelectorAll('input[type=checkbox]')].map((t) => [t.id.slice(2) || t.closest('.find-row, h3').innerText, t.checked, t.disabled])); },
  choices: async (o, id) => { (o.choices ??= []).push([...(await until('the choices', () => top()?.querySelector(`#f-${id}`))).options].map((x) => x.text)); },
  /** Chooses a kept look by what it is called. */
  chooselook: async (o, title) => { const s = (await until('the looks', () => top()?.querySelector('#f-look'))); put(s, [...s.options].find((x) => x.text === title)?.value); },
  /** Whether the first field of the form can not be filled in. */
  cityoff: async (o) => { (o.off ??= []).push((await until('the field', () => document.querySelector('.field-input'))).disabled); },
  boxshift: async (o, cls, corner, by) => { const c = middle(document.querySelector(`.box.${cls} [data-corner=${corner}]`)); await pull(c, [c[0] + by[0] * S.view.scale, c[1] + by[1] * S.view.scale], ['Shift']); await rest(); },
  yes: async (o) => { const d = await until('the question', () => top()?.getAttribute('aria-label').startsWith('This PDF is digitally signed') && top()); await hit(d, main(d)); await rest(); },
  fields: async (o) => { await rest(); o.fields = Object.fromEntries([...top().querySelectorAll('[id^=f-]')].map((e) => [e.id.slice(2), e.type === 'checkbox' ? e.checked : e.value])); },
  opened: async (o) => { await rest(); (o.opened ??= []).push(opened.splice(0)); },
  stored: async (o) => { o.stored = JSON.stringify(localStorage); },
  // For annotate.py. Fields are found by their name, wherever they are on the screen.
  field: async (o, label, value) => { put(await until(label, () => [...(top() ?? document).querySelectorAll('input, select, textarea')].find((e) => (e.ariaLabel === label || e.closest('label')?.innerText.trim() === label) && (e.closest('label') ?? e).getClientRects().length)), value); await sleep(30); await rest(); },
  double: async (o, i, at) => { const [p] = await pageOf(i, at); await tap(p); await tap(p, { clicks: 2 }); await rest(); },
  /** Pulls something on the screen by a distance in points of the page. */
  shift: async (o, sel, by, held) => { const a = middle(await until(sel, () => document.querySelector(sel))); await pull(a, [a[0] + by[0] * S.view.scale, a[1] + by[1] * S.view.scale], hold(held)); await rest(); },
  /** Pulls one thing onto another; `down` says how far from its top, from 0 to 1. */
  onto: async (o, from, to, down = 0.5) => { const [a, b] = [from, to].map((s) => document.querySelector(s)); const p = middle(a); const r = b.getBoundingClientRect(); await pull(p, [p[0], r.top + r.height * down]); await rest(); },
  /** What is read of an article, and where its box is in the window. */
  reading: async (o) => { await rest(); await sleep(60); const [b, r, v] = ['.speaker', '.bead-read', '.view'].map((q) => document.querySelector(q)); const at = r?.getBoundingClientRect(); const w = S.view.el.getBoundingClientRect(); (o.reading ??= []).push({ text: b?.innerText ?? null, box: at && [at.left - w.left, at.top - w.top, at.width, at.height], room: [w.width, w.height], page: S.view.current, zoom: S.view.scale, tool: S.tool }); },
  /** Voices of our own: a test must not speak to the person at this computer, and other computers have other voices. */
  voices: async (o, how = 'good') => {
    talk = { how, said: [], now: null };
    const V = (name, lang, localService = true) => ({ name, lang, localService, voiceURI: name, default: name === 'Ada' });
    const list = [V('Ada', 'en-GB'), V('Bruno', 'de-DE'), V('Cloud', 'en-US', false)];
    window.SpeechSynthesisUtterance = class { constructor(text) { this.text = text; } };
    Object.assign(SpeechSynthesis.prototype, {
      getVoices: () => list,
      cancel: () => { talk.now = null; },
      speak: (u) => {
        talk.now = u;
        talk.said.push([u.text, u.voice?.name, u.rate]);
        setTimeout(() => { if (talk.now !== u) return; if (talk.how === 'good') u.onstart({ type: 'start' }); else (talk.how === 'mute' ? u.onend : u.onerror)({ type: talk.how === 'mute' ? 'end' : 'error' }); });
      },
    });
    speechSynthesis.dispatchEvent(new Event('voiceschanged'));
    await rest();
  },
  /** The voice comes to the end of so many sentences. */
  finish: async (o, times = 1) => { for (let n = 0; n < times; n++) { const u = await until('the voice', () => talk.now); await sleep(5); talk.now = null; u.onend({ type: 'end' }); await rest(); } },
  spoken: async (o) => {
    await sleep(120); await rest();
    const pv = S.view.mounted.get(S.doc.pages[S.view.current]); const at = pv.el.getBoundingClientRect(); const z = S.view.scale;
    const bar = document.querySelector('.speaker');
    (o.spoken ??= []).push({ said: talk.said.slice(), talking: !!talk.now, page: S.view.current, bar: bar && [...bar.querySelectorAll('button')].map((b) => b.ariaLabel), voices: bar && [...bar.querySelectorAll('option')].map((x) => x.value),
      marks: [...document.querySelectorAll('.spoken i')].map((e) => e.getBoundingClientRect()).map((r) => [(r.left - at.left) / z, (r.top - at.top) / z, r.width / z, r.height / z]) });
  },
  /** Drags something to a place outside its list. */
  pullout: async (o, sel, n, to) => { await rest(); await pull(middle(document.querySelectorAll(sel)[n]), middle(document.querySelector(to))); await rest(); },
  /** The sound or video that is open. */
  player: async (o) => { await rest(); await sleep(250); const e = document.querySelector('.player :is(video, audio)'); const r = e?.parentElement.getBoundingClientRect(); (o.player ??= []).push(e && { kind: e.localName, paused: e.paused, time: e.currentTime, loop: e.loop, controls: e.controls, volume: e.volume, size: [e.videoWidth, e.videoHeight], error: !!e.error, box: [r.width, r.height], scale: S.view.scale }); },
  // Editing words and objects on the page.
  /** Opens the paragraph at a place. */
  edtap: async (o, i, at) => { await STEPS.tap(o, i, at); await until('the open text', () => document.querySelector('.ed')); await rest(); },
  /** Chooses words of the open text with the mouse. */
  edmark: async (o, from, to = from) => {
    const place = (word, end) => { const w = document.createTreeWalker(document.querySelector('.ed'), NodeFilter.SHOW_TEXT); let all = ''; const nodes = []; while (w.nextNode()) { nodes.push([w.currentNode, all.length]); all += w.currentNode.data; } const k = all.indexOf(word) + (end ? word.length - 1 : 0); if (!all.includes(word)) throw new Error(`the open text has no ${word}`); const [n, at] = nodes.findLast((x) => x[1] <= k); const r = document.createRange(); r.setStart(n, k - at); r.setEnd(n, k - at + 1); const b = r.getBoundingClientRect(); /* Hebrew and Arabic words begin at their right end. */ const last = !!end !== /[\u0590-\u08ff]/.test(word[0]); return [last ? b.right - b.width * 0.1 : b.left + b.width * 0.1, b.top + b.height / 2]; };
    await pull(place(from), place(to, true)); await sleep(200); await rest();
  },
  /** Types, moves the caret if a key for that is given, and at once presses a control for so long that the panel would follow in the meantime. */
  writepress: async (o, text, sel, key) => {
    const at = middle(await until(sel, () => document.querySelector(sel)));
    await robot([['move', ...at], ['text', text], ...(key ? [['down', key], ['up', key]] : []), ['press', ...at], ['wait', 250], ['release', ...at]]); await sleep(60); await rest();
  },
  /** Whether the browser would now do something of its own, such as showing its menu or loading the page anew. `keys` or a right click on `sel`. */
  byitself: async (o, sel, ...keys) => {
    let does = null;
    const type = keys.length ? 'keydown' : 'contextmenu';
    const look = (e) => { does = !e.defaultPrevented; e.preventDefault(); };
    addEventListener(type, look);
    if (keys.length) await robot([['down', ...keys], ['up', ...keys]]);
    else { const at = middle(await until(sel, () => document.querySelector(sel))); await robot([['move', ...at], ['press', ...at, { button: 'right' }], ['release', ...at, { button: 'right' }]]); }
    await sleep(60);
    removeEventListener(type, look);
    (o.byitself ??= []).push(does);
  },
  /** Whether a menu is open while the right button is still down on `sel`, and after it was let go. */
  rightheld: async (o, sel) => {
    const at = middle(await until(sel, () => document.querySelector(sel)));
    const open = () => !!document.querySelector('.menu:popover-open');
    await robot([['move', ...at], ['press', ...at, { button: 'right' }], ['wait', 150]]);
    const first = open();
    await robot([['release', ...at, { button: 'right' }], ['wait', 150]]);
    (o.rightheld ??= []).push([first, open()]);
  },
  /** Whether copying is kept from the system, which would empty the clipboard if nothing was given to it. */
  copykept: async (o, sel) => {
    const e = new ClipboardEvent('copy', { bubbles: true, cancelable: true, clipboardData: new DataTransfer() });
    (sel ? document.querySelector(sel) : document.body).dispatchEvent(e);
    (o.copykept ??= []).push(e.defaultPrevented);
  },
  /** Scrolls the panel on the right by the wheel. */
  panelwheel: async (o, dy) => { const r = document.querySelector('.props-list').getBoundingClientRect(); await robot([['wheel', r.left + 6, r.top + r.height / 2, dy], ['wait', 150]]); await rest(); },
  /** How far the panel is scrolled, and how far it could be. */
  panelat: async (o) => { await sleep(150); await rest(); const e = document.querySelector('.props-list'); (o.panel ??= []).push([Math.round(e.scrollTop), e.scrollHeight - e.clientHeight]); },
  /** Types into a field of the panel, whatever it may say to that. */
  edfield: async (o, label, text) => {
    const el = await until(label, () => document.querySelector(`#props :is(input, select, textarea)[aria-label="${label}"]`));
    await tap(middle(el), { clicks: 1 }); el.select?.(); await robot([['text', String(text)], ['down', 'Enter'], ['up', 'Enter']]); await rest();
  },
  /** Sets a control of the panel that the mouse cannot reach, such as the colours of the system. */
  setit: async (o, sel, value) => { const el = await until(sel, () => document.querySelector(sel)); el.value = value; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); await sleep(100); await rest(); },
  font: async (o, name) => {
    await tap(middle(await until('the font', () => document.querySelector('#props .font-name'))));
    const s = await until('the list of fonts', () => document.querySelector('.fonts input'));
    await until('fonts', () => document.querySelector('.font-list button'));
    s.focus(); await robot([['text', name]]); await rest();
    const b = [...document.querySelectorAll('.font-list button')].find((x) => x.textContent === name);
    if (!b) throw new Error(`there is no font ${name}`);
    await tap(middle(b)); await sleep(100); await rest();
  },
  /** Gives a paragraph every font of the computer in turn, and saves each. */
  allfonts: async (o, i, at, folder) => {
    const all = await call('fonts');
    o.fonts = [];
    for (const [k, name] of all.entries()) {
      try {
        await STEPS.edtap(o, i, at); await robot([['down', 'a', [MOD]], ['up', 'a', [MOD]]]); await STEPS.font(o, name);
        await STEPS.hitit(o, '#props >> Apply'); await until('the text to close', () => !document.querySelector('.ed'));
        await call('save_copy', { doc: S.doc.id, folder, name: `font${k}` });
        o.fonts.push([k, name, S.doc.info.undo ? '' : 'nothing changed']);
      } catch (e) { o.fonts.push([k, name, `${e.message} ${document.getElementById('toast').textContent}`]); }
      if (document.querySelector('.ed')) await STEPS.key(o, 'Escape');
      while (S.doc.info.undo) await S.doc.run('undo');
      await rest();
    }
  },
  /**
   * Types letters one by one, as fast as a quick person, and keeps how long the window was busy for each picture.
   * The first letters are not counted: fonts and code are still being made ready then.
   */
  speedtype: async (o, text) => {
    await robot([...'warm up '].flatMap((c) => [['text', c], ['wait', 40]]));
    await robot([['trace', true]]);
    // Letters inside a word are the browser's work, new lines and what is taken away again are ours.
    const tap = (key) => [['down', key], ['up', key], ['wait', 45]];
    await robot([...text].flatMap((c) => [['text', c], ['wait', 45]]));
    await robot([...tap('Enter'), ...Array.from({ length: 12 }, () => tap('Backspace')).flat()]);
    (o.speed ??= []).push(await robot([['trace', false]])); await rest();
  },
  /** Drags from one place on the screen by some pixels in many small moves. Only the way there is measured, not what the engine does at the end. */
  speeddrag: async (o, sel, by, held) => {
    const a = middle(await until(sel, () => document.querySelector(sel)));
    const n = 60;
    const to = (k) => [a[0] + (by[0] * k) / n, a[1] + (by[1] * k) / n];
    await robot([['move', ...a], ['press', ...a], ['move', ...to(4), { button: 'held' }], ['wait', 60], ['trace', true]]);
    await robot(Array.from({ length: n - 4 }, (_, k) => ['move', ...to(k + 5), { button: 'held' }]).flatMap((m) => [m, ['wait', 12]]));
    (o.speed ??= []).push(await robot([['trace', false]]));
    await robot([['release', ...to(n)]]); await sleep(60); await rest();
  },
  /** Clicks into a paragraph and keeps the time from letting go of the button until the caret can be seen there. */
  speedopen: async (o, i, at, times = 5) => {
    const all = [];
    for (let n = 0; n < times; n++) {
      const [p] = await pageOf(i, at);
      await robot([['move', p[0] - 2, p[1]], ['move', ...p]]); await rest();
      const seen = new Promise((r) => addEventListener('pointerup', (e) => {
        const look = () => (document.querySelector('.ed') === document.activeElement && getSelection().rangeCount ? requestAnimationFrame(() => r(performance.now() - e.timeStamp)) : setTimeout(look, 1));
        look();
      }, { capture: true, once: true }));
      await robot([['press', ...p], ['release', ...p]]);
      all.push(await Promise.race([seen, sleep(8000).then(() => { throw new Error('waited in vain for the caret'); })]));
      await rest();
      if (n < times - 1) { await robot([['down', 'Escape'], ['up', 'Escape']]); await rest(); }
    }
    (o.opened ??= []).push(all);
  },
  // The panel follows once the typing pauses.
  values: async (o) => { await rest(); if (document.querySelector('.ed')) await sleep(120); (o.values ??= []).push(Object.fromEntries([...document.querySelectorAll('#props :is(input, button, select)[aria-label]')].map((e) => [e.ariaLabel, e.value !== undefined && e.tagName !== 'BUTTON' ? e.value : e.disabled ? 'off' : e.ariaPressed]))); },
  typed: async (o) => { (o.typed ??= []).push(document.querySelector('.ed')?.innerText ?? null); },
  /** The engine takes this long to answer one kind of question. */
  slowly: async (o, what, ms) => { slow[`/api/${what}`] = ms; },
  /** Copies and pastes as fast as fingers can: nothing is waited for in between. */
  quickcopy: async (o, times = 1) => {
    const d = new DataTransfer(), at = document.activeElement;
    at.dispatchEvent(new ClipboardEvent('copy', { clipboardData: d, bubbles: true, cancelable: true }));
    for (let n = 0; n < times; n++) at.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }));
    await rest();
  },
  cutclip: async () => { const e = new ClipboardEvent('cut', { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }); document.activeElement.dispatchEvent(e); clip = new Blob([e.clipboardData.getData('text/plain')], { type: 'text/plain' }); await rest(); },
  pasteclip: async (o, text, windows) => { const d = new DataTransfer(); const t = text ?? (await clip.text()); d.setData('text/plain', windows ? t.replaceAll('\n', '\r\n') : t); (document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true })); await sleep(50); await rest(); },
  pastepicture: async (o, kind) => {
    const c = new OffscreenCanvas(80, 40); const g = c.getContext('2d'); g.fillStyle = '#c81e1e'; g.fillRect(0, 0, 80, 40);
    const d = new DataTransfer(); d.items.add(new File([await c.convertToBlob({ type: `image/${kind}` })], `a.${kind}`, { type: `image/${kind}` }));
    document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true })); await sleep(300); await rest();
  },
  /** Drags one of the handles by some points. */
  handle: async (o, sel, by, held) => { const el = await until(sel, () => document.querySelector(sel)); const r = el.getBoundingClientRect(); const a = [r.left + r.width / 2, r.top + r.height / 2]; await pull(a, [a[0] + by[0] * S.view.scale, a[1] + by[1] * S.view.scale], hold(held)); await sleep(60); await rest(); },
  path: async (o, i, points) => { const q = await pageOf(i, ...points); await robot([['move', ...q[0]], ['press', ...q[0]], ...q.map((p) => ['move', ...p, { button: 'held' }]), ['release', ...q.at(-1)]]); await sleep(60); await rest(); },
  chosen: async (o) => { const { pick } = await import('/js/arrange.js'); (o.chosen ??= []).push((pick?.items ?? []).map((x) => [x.kind, x.rect.x, x.rect.y, x.rect.w, x.rect.h, x.shape ?? null])); },
  /** How many things there are for a selector, and what they say. */
  style: async (o, sel, name) => { const e = await until(sel, () => document.querySelector(sel)); await rest(); (o.style ??= []).push(getComputedStyle(e)[name]); },
  count: async (o, sel) => { await rest(); const all = [...document.querySelectorAll(sel)].filter((e) => e.getClientRects().length); (o.count ??= []).push([all.length, all.map((e) => [e.innerText, ...[...e.querySelectorAll('textarea')].map((t) => t.value)].join(' ').trim()).join(' | ')]); },
  /** How the things for a selector look: one property, as the browser has worked it out. */
  looks: async (o, sel, prop) => { await rest(); (o.looks ??= []).push([...document.querySelectorAll(sel)].map((e) => getComputedStyle(e)[prop])); },
  /** How many points of a colour the picture of a page has in an area. */
  ink: async (o, i, [x0, y0, x1, y1], [r, g, b]) => {
    await pageOf(i, [x0, y0], [x1, y1]);
    const { base, page } = S.view.mounted.get(S.doc.pages[i]);
    const k = base.width / page.w;
    const d = base.getContext('2d').getImageData(Math.round(x0 * k), Math.round(y0 * k), Math.round((x1 - x0) * k), Math.round((y1 - y0) * k)).data;
    let n = 0;
    for (let q = 0; q < d.length; q += 4) if (Math.abs(d[q] - r) + Math.abs(d[q + 1] - g) + Math.abs(d[q + 2] - b) < 12) n++;
    (o.ink ??= []).push(Math.round(n / k / k));
  },
  view: async (o, zoom) => { S.view.zoomTo(zoom); await rest(); },
  /** Presses twice at a place. */
  /** Chooses from the menu that is open. */
  menuitem: async (o, text) => { const m = await until('the menu', () => document.querySelector('.menu:popover-open')); const b = [...m.querySelectorAll('button')].find((x) => x.innerText.replace('✓', '').trim().startsWith(text)); if (!b) throw new Error(`the menu has no ${text}`); await tap(middle(b)); await rest(); },
  /** The tools in the menus of the Edit tab, each with a picture. */
  held: async (o) => {
    [...document.querySelectorAll('#ribbon-tabs [role=tab]')].find((t) => t.textContent === 'Edit').click(); await rest(); o.held = {};
    for (const b of document.querySelectorAll('#ribbon [data-holds]')) { b.click(); const m = document.querySelector('.menu:popover-open:not(.ribbon-rest)'); o.held[b.dataset.id] = [...m.querySelectorAll('button')].filter((x) => x.querySelector('svg')).map((x) => x.dataset.id); m.hidePopover(); await rest(); }
  },
  /** What cannot be pressed in the panel. */
  off: async (o) => { await rest(); (o.off ??= []).push([...document.querySelectorAll('#props button:disabled')].map((b) => b.textContent.trim() || b.ariaLabel)); },
  /** Plays the other app: saves a file over the picture that was opened last, and tells what was opened. */
  play: async (o, file) => { (o.play ??= []).push(await call('play_outside', { doc: S.doc.id, with: file })); },
  context: async (o, i, at, text) => { await STEPS.tap(o, i, at, { button: 'right' }); const m = await until('the menu', () => document.querySelector('.menu:popover-open')); const b = [...m.querySelectorAll('button')].find((x) => x.innerText.trim() === text); if (!b) throw new Error(`the menu has no ${text}`); if (b.disabled) throw new Error(`${text} is off`); await tap(middle(b)); await sleep(100); await rest(); },
  compose: async (o, parts, end) => { await robot([...parts.map((t) => ['compose', t]), ['text', end]]); await rest(); },
  // Text recognition and converting.
  /** Waits until a long job has ended, however many windows with a bar it shows. */
  work: async () => { do { await until('the work to end', () => !document.querySelector('dialog[open] progress'), 180000); await rest(); await sleep(60); } while (document.querySelector('dialog[open] progress')); },
  /** How much of the picture in the window is dark, and how much has the colour of the mark around the word. */
  canvas: async (o) => {
    const c = await until('the picture', () => { const x = top().querySelector('canvas'); return x?.width > 300 && x; });
    await rest();
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let [dark, mark] = [0, 0];
    for (let i = 0; i < d.length; i += 4) { if (d[i] < 110 && d[i + 1] < 110) dark++; if (d[i] > 190 && d[i + 1] < 130 && d[i + 2] < 90) mark++; }
    (o.canvas ??= []).push({ size: [c.width, c.height], dark: dark / (c.width * c.height), mark });
  },
  later: async (o) => { const b = top() && named(top(), 'Later'); if (b) { await STEPS.read(o); await hit(top(), b); } },
  /** Presses “Stop” as soon as the window with the bar says this. */
  halt: async (o, words) => {
    // Looking now and then is not enough: on a quick computer the words stand there for a moment only.
    const look = () => { const d = dialogs().find((x) => x.querySelector('progress') && x.textContent.includes(words)); if (d) named(d, 'Stop').click(); return !!d; };
    let done = look();
    const eye = new MutationObserver(() => { done ||= look(); });
    if (!done) eye.observe(document.body, { childList: true, subtree: true, characterData: true });
    try { await until(words, () => done, 60000); } finally { eye.disconnect(); }
  },
  /** A paste of our own making. The clipboard of the computer is left alone. */
  paste: async (o, { text, html, file }) => {
    // The set has its samples beside the folder for what comes out.
    const samples = `/test/out/${folder.split(/[\\/]/).at(-2)}`;
    const data = new DataTransfer();
    if (text) data.setData('text/plain', text);
    if (html) data.setData('text/html', html);
    if (file) { const b = await (await ask(`${samples}/${file}`)).arrayBuffer(); data.items.add(new File([b], file, { type: `image/${file.split('.').pop()}` })); }
    (document.activeElement ?? document.body).dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
    await sleep(80); await rest();
  },
  /** Which buttons of the window can be pressed, and what is hidden. */
  buttons: async (o) => { const d = top(); (o.buttons ??= []).push({ on: [...d.querySelectorAll('button:enabled')].map((b) => b.innerText.trim() || b.ariaLabel), off: [...d.querySelectorAll('button:disabled')].map((b) => b.innerText.trim() || b.ariaLabel), fields: [...d.querySelectorAll('.field')].filter((f) => !f.closest('[hidden]')).map((f) => f.querySelector('input, select')?.id.slice(2)), value: d.querySelector('input[type=text]')?.value }); },
};
// The assistant.
Object.assign(STEPS, {
  /** Waits until the newest answer has come to its end. */
  // Starts long work and stops it at once, before it can come to an end.
  begin_stop: async (o, name) => { named(document, name).click(); (await until('the window with Stop', () => top() && named(top(), 'Stop'))).click(); await until('the work to end', () => !dialogs().length, 60000); await rest(); },
  answered: async () => { await until('the answer', () => { const all = document.querySelectorAll('.assistant .entry'); return all.length && !all[all.length - 1].querySelector('.waiting') && [...document.querySelectorAll('.assistant button.primary')].some((b) => b.textContent === 'Send'); }, 60000); await rest(); },
  /** Waits until the newest answer says this. */
  hears: async (o, words) => { await until(words, () => [...document.querySelectorAll('.assistant .entry')].at(-1)?.innerText.includes(words), 20000); },
  /** Waits until the window for the settings says this. */
  tells: async (o, words) => { await until(words, () => top()?.querySelector('.ai-result').textContent.includes(words), 20000); },
  /** What the answers are made of. */
  parts: async (o) => { await rest(); o.parts = [...document.querySelectorAll('.assistant .entry *')].map((e) => [e.localName, e.textContent]); },
});
const fieldBoxes = (name) => [...document.querySelectorAll('.fbox')].filter((b) => (b.querySelector('.tag')?.textContent ?? b.title) === name);

/** Where the case that runs saves its files. */
let folder = '';
/** Runs one case. `out` is the folder for what it saves. `half` is a case that has restarted the server or the window: what it
 *  has seen, and the step to go on with. */
export async function one(c, out, half) {
  hits.length = 0;
  const o = half?.o ?? { name: c.name };
  try { return await run(c, out, o, half); } finally { o.hits = hits.slice(-24); }
}
async function run(c, out, o, half) {
  folder = out;
  clip = null;
  slow = {};
  if (half) return rest_of(c, out, o, half.step);
  const old = S.doc;
  // A menu that a case left open belongs to that case.
  for (const m of document.querySelectorAll('.menu:popover-open')) m.hidePopover();
  for (const k of Object.keys(localStorage)) if (/^(mark-|page-pictures|batch-|text-style|list-signs|fonts-used|find-options|places$|session$|guide-lines$|find-files$)/.test(k)) localStorage.removeItem(k);
  for (const k of Object.keys(localStorage)) if (/^(mark-|page-pictures|batch-|ocr$|paper$|blank$|standard$|archive-level$)/.test(k)) localStorage.removeItem(k);
  for (const k of Object.keys(localStorage)) if (/^(mark-|page-pictures|batch-|field-look)/.test(k)) localStorage.removeItem(k);
  for (const [k, v] of Object.entries(c.prefs ?? {})) prefs.set(k, v);
  // Nor may one case find the unsaved work of another.
  for (const x of await call('unsaved_left')) await call('unsaved_forget', { kept: x.kept });
  document.getElementById('toast').textContent = '';
  try {
    emit('open-files', [c.file]);
    await until('the file', () => S.doc && S.doc !== old || (c.password && top()));
    if (c.password) { put(top().querySelector('input'), c.password); main(top()).click(); await until('the file', () => S.doc && S.doc !== old); }
    await rest();
    if (!S.view.tops) { S.view.applyFit(); await rest(); }
    document.getElementById('toast').textContent = '';
    for (const [k, ...a] of c.before ?? []) await STEPS[k](o, ...a);
    await rest();
  } catch (e) { o.error = e.message; o.toast = document.getElementById('toast').textContent; }
  return rest_of(c, out, o, 0);
}
async function rest_of(c, out, o, first) {
  try {
    if (o.error) throw new Error(o.error);
    const undo = S.doc?.info.undo;
    // After a restart, whatever is not saved counts as changed.
    const rev = first ? null : S.doc.info.rev;
    for (const [n, [k, ...a]] of c.steps.entries()) {
      if (n < first) continue;
      if (k === 'restart') { o.half = { step: n + 1, how: a[0] }; return o; }
      await STEPS[k](o, ...a);
    }
    await rest();
    if (!c.keepsOpen) await until('the windows to close', () => !dialogs().length);
    await rest();
    await S.doc?.last;
    o.toast = document.getElementById('toast').textContent;
    o.changed = !!S.doc && (first ? S.doc.info.dirty : S.doc.info.rev !== rev);
    o.undo = S.doc?.info.undo;
    o.pages = S.doc?.info.pages.length === S.doc?.pages.length;
    const copy = async (more) => call('save_copy', { doc: S.doc.id, folder: out, name: c.name + more });
    if (c.last) { if (S.doc) await copy(''); }
    else if (o.changed) {
      await copy('');
      let n = 0;
      do { await S.doc.run('undo'); n++; } while (S.doc.info.undo !== undo && n < (c.changes ?? 1));
      if (S.doc.info.undo !== undo) o.error = `undo leaves “${S.doc.info.undo}”`;
      await copy('.undo');
      while (n--) await S.doc.run('redo');
      await copy('.redo');
    }
  } catch (e) { o.error = e.message; o.toast = document.getElementById('toast').textContent; }
  // What a failed case has left open must not reach the next one: the runner loads the page anew.
  if (o.error || document.querySelector('.ed')) { o.fresh = true; return o; }
  for (const d of dialogs().reverse()) d.close();
  if (document.querySelector('.glass')) press('loupe');
  if (localStorage.getItem('props-folded') === 'true') document.getElementById('props-handle').click();
  if (document.body.classList.contains('present')) await robot([['down', 'Escape'], ['up', 'Escape']]);
  for (const i of await call('index_list')) await call('index_remove', { folder: i.folder });
  for (const k of ['effect', 'layout', 'paper', 'theme', 'ruler', 'gridlines', 'signature', 'comment-colors', 'pen-width', 'text-style', 'stamp-date', 'stamp-name', 'speech-rate', 'stamp-server', 'keep-every', 'reopen', 'remember-places', 'keys', 'open-fit', 'form-tint', 'form-hello', 'recent-count', 'snap-grid', 'grid-step', 'guides', 'guide-lines', 'heed-opening', 'heed-turns', 'advance', 'advance-loop', 'present-back', 'quick', 'thin-lines', 'find-files', 'glide', 'author', 'keep-tool', 'print', 'print-sets', 'web', 'smaller', 'page-pictures', 'usual-looks', 'look-open', 'shape-width', 'shape-fill', 'textbox', 'measure-color', 'measure-width', 'single-keys', 'tape-decimals', 'bookmark-size', 'compare-colors', 'ref-look', 'ref-order']) if (!(c.keep ?? []).includes(k)) prefs.set(k, undefined);
  // Every part of the app reads them again.
  emit('settings', '');
  if (S.doc) await STEPS.sidepages();
  while (S.doc) {
    const { doc } = S;
    await doc.last;
    for (let i = 0; i < 20 && doc.info.undo; i++) await doc.run('undo');
    await setTool('select');
    doc.info.dirty = false;
    emit('command', 'close');
    await until('the document to close', () => S.doc !== doc).catch(() => { o.error ??= 'does not close'; doc.stuck = true; });
    if (doc.stuck) break;
  }
  return o;
}
