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

/** Asks the app itself, not the engine. The test server answers in its place. */
export const askApp = (cmd, args) => (tauri ? tauri.core.invoke(cmd, args).catch((e) => { throw new Error(e); }) : call(cmd, args));

// Only the Mac can read the pictures of phones by itself.
const PICTURES = ['png', 'jpg', 'jpeg', 'gif', 'bmp', 'webp', 'tif', 'tiff', ...(isMac ? ['heic', 'heif'] : [])];
export const WRITTEN = ['txt', 'text', 'log', 'md', 'markdown', 'html', 'htm', 'xhtml', 'csv', 'tsv'];
const OFFICE = ['doc', 'docx', 'docm', 'dot', 'dotx', 'rtf', 'odt', 'xls', 'xlsx', 'xlsm', 'ods', 'ppt', 'pptx', 'pptm', 'ppsx', 'odp', 'odg'];
/** The kind `any` is not listed: it has no filter. */
const KINDS = {
  pdf: { name: 'PDF', extensions: ['pdf'] },
  picture: { name: 'Pictures', extensions: PICTURES },
  png: { name: 'PNG picture', extensions: ['png'] },
  id: { name: 'Digital ID', extensions: ['p12', 'pfx'] },
  newid: { name: 'Digital ID', extensions: ['p12'] },
  cer: { name: 'Certificate', extensions: ['cer'] },
  certificate: { name: 'Certificate', extensions: ['cer', 'crt', 'pem', 'der'] },
  jpeg: { name: 'JPEG picture', extensions: ['jpg', 'jpeg'] },
  text: { name: 'Text', extensions: ['txt'] },
  markdown: { name: 'Markdown', extensions: ['md'] },
  csv: { name: 'Table', extensions: ['csv'] },
  json: { name: 'JSON', extensions: ['json'] },
  fdf: { name: 'FDF file', extensions: ['fdf'] },
  xfdf: { name: 'XFDF file', extensions: ['xfdf'] },
  formdata: { name: 'Form data', extensions: ['fdf', 'xfdf', 'csv', 'json'] },
  media: { name: 'Sound and video', extensions: ['mp4', 'm4v', 'mov', 'webm', 'mpg', 'mpeg', 'avi', 'wmv', 'mkv', 'mp3', 'm4a', 'aac', 'wav', 'aif', 'aiff', 'ogg', 'oga', 'opus', 'flac', 'wma'] },
  remarks: { name: 'Comments', extensions: ['fdf', 'xfdf'] },
  mixed: { name: 'Files', extensions: ['pdf', ...PICTURES, ...WRITTEN, ...OFFICE] },
  word: { name: 'Word document', extensions: ['docx'] },
  excel: { name: 'Excel workbook', extensions: ['xlsx'] },
  slides: { name: 'PowerPoint presentation', extensions: ['pptx'] },
  html: { name: 'Web page', extensions: ['html'] },
  rtf: { name: 'Rich text', extensions: ['rtf'] },
  ofd: { name: 'OFD document', extensions: ['ofd'] },
};

const filters = (kind) => (KINDS[kind] ? [KINDS[kind]] : []);

/** Lets the person choose files. Returns a list of paths, empty if they changed their mind. */
export async function pickFiles(kind, multiple = false) {
  if (tauri) return [await tauri.dialog.open({ multiple, filters: filters(kind) })].flat().filter(Boolean);
  const typed = await ask({ title: 'Choose files', label: `Path of the ${KINDS[kind]?.name ?? 'file'} (separate several with a comma)` });
  return typed.split(',').map((s) => s.trim()).filter(Boolean);
}

/** Lets the person choose a program. Returns its path, or null. */
export function pickApp() {
  const mac = /Mac/.test(navigator.platform);
  if (tauri) return tauri.dialog.open({ filters: [{ name: 'Apps', extensions: [mac ? 'app' : 'exe'] }], defaultPath: mac ? '/Applications' : 'C:\\Program Files' });
  return ask({ title: 'Choose an app', label: 'Path of the app' });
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
  if (tauri) return tauri.dialog.save({ defaultPath: name, filters: filters(kind) });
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
  if (tauri) return tauri.core.invoke('full_screen', { yes }).catch((e) => { throw new Error(e); });
  if (yes) return document.documentElement.requestFullscreen().catch(() => {});
  if (document.fullscreenElement) await document.exitFullscreen();
}

/** Opens an address in the browser or the mail program. Ask first, and show the whole address. */
export const openLink = (url) => (tauri ? tauri.core.invoke('open_link', { url }).catch((e) => { throw new Error(e); }) : void window.open(url, '_blank', 'noopener'));

/** Shows the chosen keys in the menu bar of the app. Returns the commands that it has. */
export const menuKeys = async (keys) => (tauri ? tauri.core.invoke('menu_keys', { keys }) : []);

export const quit = () => tauri?.core.invoke('quit');

/** Passes on menu choices, dropped files and files opened from the desktop. Says how many files were waiting at the start. */
export async function connect() {
  if (!tauri) return 0;
  const { listen } = tauri.event;
  const openPending = async () => { const files = await tauri.core.invoke('pending'); emit('open-files', files); return files.length; };
  await listen('menu', (e) => emit('command', e.payload));
  await listen('pending', openPending);
  await listen('tauri://drag-enter', () => document.body.classList.add('dropping'));
  await listen('tauri://drag-leave', () => document.body.classList.remove('dropping'));
  await listen('tauri://drag-drop', (e) => {
    document.body.classList.remove('dropping');
    emit('open-files', e.payload.paths);
  });
  return openPending();
}
