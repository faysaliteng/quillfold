// Starts test servers and a Chrome without a window, and passes mouse and keyboard on to its pages. Used by run.mjs and speed.mjs.
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
export const option = (name, or) => process.argv.find((a) => a.startsWith(`--${name}=`))?.split('=').slice(1).join('=') ?? or;
export const words = process.argv.slice(2).filter((a) => !a.startsWith('--'));
export const python = process.platform === 'win32' ? 'python' : 'python3';
const program = process.env.CHROME ?? ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', '/usr/bin/google-chrome', 'C:/Program Files/Google/Chrome/Application/chrome.exe'].find(existsSync);
// The newest of the two builds: `release` as it ships, or `checks`, which is built faster.
const built = (p) => { try { return statSync(p).mtimeMs; } catch { return 0; } };
export const newest = () => ['release', 'checks'].map((p) => join(process.env.CARGO_TARGET_DIR ?? join(root, 'target'), `${p}/devserver${process.platform === 'win32' ? '.exe' : ''}`)).sort((a, b) => built(b) - built(a))[0];
export const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });

const started = [];
const profile = mkdtempSync(join(tmpdir(), 'quillfold-test-'));
const stop = () => { for (const p of started.splice(0)) p.kill(); try { rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); } catch { /* It lies in the folder for temporary files. */ } };
process.on('exit', stop);
for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP', 'SIGALRM']) process.on(s, () => process.exit(1));

/** Starts a test server and waits until it answers. */
export async function serve(port, server = newest()) {
  const s = spawn(server, [String(port)], { stdio: 'ignore' });
  started.push(s);
  s.on('error', (e) => { console.log(`The server does not start: ${e.message}`); process.exit(1); });
  s.on('exit', () => { if (!started.includes(s)) return; console.log(`The server on port ${port} has stopped. Is the port in use by an earlier run?`); process.exit(1); });
  for (let n = 0; ; n++) { try { await fetch(`http://127.0.0.1:${port}/`); return s; } catch (e) { if (n > 500) throw e; await sleep(20); } }
}
export function end(p) { started.splice(started.indexOf(p), 1); p.kill(); }

/** What pages have complained about. */
export const problems = [];
const pages = new Map();
let socket;
let ticket = 0;
const waiting = new Map();
export const send = (method, params = {}, sessionId) => new Promise((done, fail) => {
  waiting.set(++ticket, (m) => (m.error ? fail(new Error(`${method}: ${m.error.message}`)) : done(m.result)));
  socket.send(JSON.stringify({ id: ticket, method, params, sessionId }));
});

export async function startChrome() {
  const browser = spawn(program, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-sync', '--mute-audio', '--disable-background-networking', '--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--window-size=1400,900', '--lang=en-GB', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  started.push(browser);
  const address = await new Promise((done, fail) => {
    let said = '';
    browser.stderr.on('data', (d) => { said += d; const m = /ws:\/\/\S+/.exec(said); if (m) done(m[0]); });
    browser.on('exit', () => fail(new Error(`Chrome did not start: ${said.slice(0, 400)}`)));
  });
  socket = new WebSocket(address);
  await new Promise((r) => { socket.onopen = r; });
  socket.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) { waiting.get(m.id)(m); waiting.delete(m.id); }
    if (m.method === 'Page.loadEventFired') pages.get(m.sessionId)?.();
    if (m.method === 'Runtime.bindingCalled') act(m.sessionId, JSON.parse(m.params.payload)).catch((e) => problems.push(e.message));
    if (m.method === 'Runtime.exceptionThrown') problems.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') problems.push(m.params.args.map((a) => a.description ?? a.value).join(' '));
  };
}
export const stopChrome = () => socket.close();

/** A page with a context of its own, so that what one page remembers does not reach the others. */
export async function newPage({ late = 0, slow = 1 } = {}) {
  const { browserContextId } = await send('Target.createBrowserContext');
  const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  await send('Runtime.enable', {}, sessionId);
  await send('Page.enable', {}, sessionId);
  await send('Runtime.addBinding', { name: 'robot' }, sessionId);
  await send('Emulation.setFocusEmulationEnabled', { enabled: true }, sessionId);
  await send('Emulation.setTimezoneOverride', { timezoneId: 'Europe/Berlin' }, sessionId);
  // Some machines ask for less motion, and the app then leaves out the page changes that are tested here.
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] }, sessionId);
  // On a slow computer, what comes too late or too early shows itself.
  if (late) await send('Page.addScriptToEvaluateOnNewDocument', { source: `window.LATE = ${late}` }, sessionId);
  if (slow > 1) await send('Emulation.setCPUThrottlingRate', { rate: slow }, sessionId);
  return { sessionId, targetId, browserContextId };
}

/** Loads the page, without what it remembers. */
export async function load(sessionId, port) {
  await send('Storage.clearDataForOrigin', { origin: `http://127.0.0.1:${port}`, storageTypes: 'local_storage' }, sessionId);
  const loaded = new Promise((r) => { pages.set(sessionId, r); });
  await send('Page.navigate', { url: `http://127.0.0.1:${port}/` }, sessionId);
  // The scripts of the page have run by then: modules come before this event.
  await loaded;
}

/** The value of an expression in a page, which may be a promise. */
export async function ask(sessionId, expression) {
  const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId);
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
  return r.result.value;
}

// Mouse and keyboard as the browser gets them from a person: selecting, dragging, shortcuts all behave as usual.
const HOLD = { Alt: 1, Control: 2, Meta: 4, Shift: 8 };
const CODES = { Enter: 13, Escape: 27, Tab: 9, Backspace: 8, Delete: 46, ' ': 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, PageUp: 33, PageDown: 34, F5: 116, '=': 187, '+': 187, '-': 189 };
async function act(session, { id, list }) {
  for (const [what, ...a] of list) {
    if (what === 'wait') await sleep(a[0]);
    else if (what === 'text') await send('Input.insertText', { text: a[0] }, session);
    else if (what === 'compose') await send('Input.imeSetComposition', { text: a[0], selectionStart: a[0].length, selectionEnd: a[0].length }, session);
    else if (what === 'wheel') await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: a[0], y: a[1], deltaX: 0, deltaY: a[2], modifiers: a[3] ?? 0 }, session);
    else if (what === 'down' || what === 'up') {
      const [key, held = []] = a;
      const code = CODES[key] ?? key.toUpperCase().charCodeAt(0);
      const text = what === 'down' && !held.some((k) => k !== 'Shift') ? { Enter: '\r', ' ': ' ' }[key] ?? (key.length === 1 ? key : undefined) : undefined;
      // On a Mac the browser itself knows only the editing commands it is told. Copying is left out: this browser shares the
      // clipboard of the computer, which belongs to the person who sits there. The driver keeps a clipboard of its own.
      const commands = what === 'down' && held.includes('Meta') ? { a: ['selectAll'] }[key] : undefined;
      await send('Input.dispatchKeyEvent', { type: what === 'down' ? (text ? 'keyDown' : 'rawKeyDown') : 'keyUp', key, text, commands, code: key === ' ' ? 'Space' : /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : key, windowsVirtualKeyCode: code, modifiers: held.reduce((n, k) => n | HOLD[k], 0) }, session);
    } else {
      const [x, y, { held = [], button = 'left', clicks = 1 } = {}] = a;
      const pressed = what !== 'move' || button === 'held';
      await send('Input.dispatchMouseEvent', { type: { move: 'mouseMoved', press: 'mousePressed', release: 'mouseReleased' }[what], x, y, button: button === 'held' ? 'left' : what === 'move' ? 'none' : button, buttons: pressed && what !== 'release' ? (button === 'right' ? 2 : 1) : 0, clickCount: clicks, modifiers: held.reduce((n, k) => n | HOLD[k], 0) }, session);
    }
  }
  await send('Runtime.evaluate', { expression: `window.robotDone(${id})` }, session);
}
