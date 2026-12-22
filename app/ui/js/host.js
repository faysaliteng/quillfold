// The way to the engine and to the system: Tauri in the app, plain HTTP in the test server.
import { ask, button, emit, fileName, h, isMac, safely } from './ui.js';

const tauri = window.__TAURI__;
export const inApp = !!tauri;

export async function call(cmd, args = {}) {
  if (tauri) {
    try { return await tauri.core.invoke('call', { cmd, args }); } catch (e) { throw new Error(e); }
  }
  const r = await fetch(`/api/${cmd}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) });
  if (!r.ok) throw new Error(await r.text());
  return r.headers.get('content-type') === 'application/json' ? r.json() : r.arrayBuffer();
}

// Only the Mac can read the pictures of phones by itself.
const PICTURES = ['png', 'jpg', 'jpeg', 'gif', 'bmp', 'webp', 'tif', 'tiff', ...(isMac ? ['heic', 'heif'] : [])];
export const WRITTEN = ['txt', 'text', 'log', 'md', 'markdown', 'html', 'htm', 'xhtml', 'csv', 'tsv'];
const OFFICE = ['doc', 'docx', 'docm', 'dot', 'dotx', 'rtf', 'odt', 'xls', 'xlsx', 'xlsm', 'ods', 'ppt', 'pptx', 'pptm', 'ppsx', 'odp', 'odg'];
const KINDS = {
  pdf: { name: 'PDF', extensions: ['pdf'] },
  picture: { name: 'Pictures', extensions: PICTURES },
  png: { name: 'PNG picture', extensions: ['png'] },
  text: { name: 'Text', extensions: ['txt'] },
  any: { name: 'Files', extensions: ['pdf', ...PICTURES, ...WRITTEN, ...OFFICE] },
  word: { name: 'Word document', extensions: ['docx'] },
  excel: { name: 'Excel workbook', extensions: ['xlsx'] },
  slides: { name: 'PowerPoint presentation', extensions: ['pptx'] },
  html: { name: 'Web page', extensions: ['html'] },
  markdown: { name: 'Markdown', extensions: ['md'] },
  rtf: { name: 'Rich text', extensions: ['rtf'] },
};

/** Lets the person choose files. Returns a list of paths, empty if they changed their mind. */
export async function pickFiles(kind, multiple = false) {
  if (tauri) return [await tauri.dialog.open({ multiple, filters: [KINDS[kind]] })].flat().filter(Boolean);
  const typed = await ask({ title: 'Choose files', label: `Path of the ${KINDS[kind].name} (separate several with a comma)` });
  return typed.split(',').map((s) => s.trim()).filter(Boolean);
}

/** A list of files that can be put in order. `files` is changed in place, and `changed` runs after that. */
export function fileList(files, kind, changed = () => {}) {
  const list = h('ol', { class: 'files' });
  const fill = () => {
    const act = (name, label, run, disabled) => button({ icon: name, label, disabled, onclick: () => { run(); fill(); changed(); } });
    list.replaceChildren(...files.map((f, i) => h('li', {}, h('span', {}, fileName(f)),
      act('up', 'Move up', () => files.splice(i - 1, 2, f, files[i - 1]), i === 0),
      act('down', 'Move down', () => files.splice(i, 2, files[i + 1], f), i === files.length - 1),
      act('close', 'Leave out', () => files.splice(i, 1), files.length === 1))));
  };
  fill();
  return [list, button({ icon: 'plus', text: 'Add more…', onclick: safely(async () => { files.push(...await pickFiles(kind, true)); fill(); changed(); }) })];
}

/** Lets the person choose a folder. Returns its path, or null. */
export function pickFolder() {
  if (tauri) return tauri.dialog.open({ directory: true });
  return ask({ title: 'Choose a folder', label: 'Path of the folder' });
}

/** Lets the person choose where to save. Returns a path, or null. */
export function pickSave(kind, name) {
  if (tauri) return tauri.dialog.save({ defaultPath: name, filters: [KINDS[kind]] });
  return ask({ title: 'Save as', label: 'Path', value: name, ok: 'Save' });
}

/** The name in the title bar. The web view does not pass on `document.title` by itself. */
export function setTitle(text) {
  document.title = text;
  tauri?.window.getCurrentWindow().setTitle(text);
}

// The Mac window has no title bar of its own: its buttons sit in the top row of the page.
if (tauri && /Mac/.test(navigator.platform)) document.documentElement.classList.add('mac-app');

export async function fullScreen(yes) {
  if (tauri) return tauri.window.getCurrentWindow().setFullscreen(yes);
  if (yes) return document.documentElement.requestFullscreen().catch(() => {});
  if (document.fullscreenElement) await document.exitFullscreen();
}

export const quit = () => tauri?.core.invoke('quit');

/** Passes on menu choices, dropped files and files opened from the desktop. */
export async function connect() {
  if (!tauri) return;
  const { listen } = tauri.event;
  const openPending = async () => emit('open-files', await tauri.core.invoke('pending'));
  await listen('menu', (e) => emit('command', e.payload));
  await listen('pending', openPending);
  await listen('tauri://drag-enter', () => document.body.classList.add('dropping'));
  await listen('tauri://drag-leave', () => document.body.classList.remove('dropping'));
  await listen('tauri://drag-drop', (e) => {
    document.body.classList.remove('dropping');
    emit('open-files', e.payload.paths);
  });
  await openPending();
}
