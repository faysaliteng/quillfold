// Which keys run which command. People can change them; the choice is remembered on this computer.
import { find } from './ribbon.js';
import { emit, isMac, on, prefs } from './ui.js';

/** Command: keys. `mod` is Command on a Mac and Ctrl elsewhere. Only the first one shows in the settings and can be changed. */
const NORMAL = {
  open: ['mod+o'], save: ['mod+s'], 'save-as': ['mod+shift+s'], close: ['mod+w'], print: ['mod+p'], quit: ['mod+q'], settings: ['mod+,'],
  undo: ['mod+z'], redo: isMac ? ['mod+shift+z', 'mod+y'] : ['mod+y', 'mod+shift+z'],
  find: ['mod+f'], 'find-next': ['mod+g'], 'find-prev': ['mod+shift+g'],
  'zoom-in': ['mod+=', 'mod+plus'], 'zoom-out': ['mod+-'], 'zoom-100': ['mod+0'], 'fit-width': ['mod+1'], 'fit-page': ['mod+2'],
  'view-back': [isMac ? 'mod+[' : 'alt+arrowleft'], 'view-forward': [isMac ? 'mod+]' : 'alt+arrowright'],
  sidebar: ['mod+b'], tools: ['mod+shift+a'], present: isMac ? ['mod+shift+p', 'f5'] : ['f5', 'mod+shift+p'],
  'next-tab': isMac ? ['ctrl+tab', 'mod+tab'] : ['mod+tab'], 'prev-tab': isMac ? ['ctrl+shift+tab', 'mod+shift+tab'] : ['mod+shift+tab'],
};
/** Commands without a button. */
const NAMES = { quit: 'Quit', undo: 'Undo', redo: 'Redo', 'find-next': 'Next match', 'find-prev': 'Previous match', 'next-tab': 'Next tab', 'prev-tab': 'Previous tab' };
export const nameOf = (id) => NAMES[id] ?? find(id)?.label ?? id;
export const extra = Object.keys(NAMES);

/** Keys that belong to the system or to writing. */
const TAKEN = {
  'mod+c': 'Copy', 'mod+x': 'Cut', 'mod+v': 'Paste', 'mod+shift+v': 'Paste in the same place', 'mod+a': 'Select all', 'mod+d': 'Duplicate', 'mod+i': 'Italic', 'mod+u': 'Underline',
  ...(isMac ? { 'mod+h': 'Hide the app', 'mod+m': 'Minimise the window', 'mod+tab': 'Change the app', 'mod+space': 'Spotlight' } : { 'alt+f4': 'Close the window', 'alt+tab': 'Change the window' }),
};

const own = () => prefs.get('keys', {});
/** The keys of a command, the one that shows first. */
export function keysOf(id) {
  const mine = own()[id];
  if (mine !== undefined) return mine ? [mine] : [];
  // What was given to another command is no longer this one's.
  const given = new Set(Object.values(own()));
  return (NORMAL[id] ?? []).filter((k) => !given.has(k));
}
export const isOwn = (id) => own()[id] !== undefined;
let table = null;
const fill = () => { table = new Map(); for (const id of new Set([...Object.keys(NORMAL), ...Object.keys(own())])) for (const k of keysOf(id)) table.set(k, id); };
on('settings', () => { table = null; });

/** What a press is called: `mod+shift+k`. Null while only Shift and its kind are held. */
export function pressed(e) {
  if (['Shift', 'Control', 'Alt', 'Meta', 'AltGraph', 'Dead', 'Process', 'Unidentified', 'CapsLock'].includes(e.key) && !(e.altKey && /^(Key|Digit)/.test(e.code))) return null;
  // The letter on the key counts, also with Alt, which changes what is typed, and on keyboards without Latin letters.
  let key = e.key.toLowerCase();
  const [, letter] = /^Key(.)$/.exec(e.code) ?? [];
  const [, digit] = /^Digit(.)$/.exec(e.code) ?? [];
  if (letter && (e.altKey || !/^[ -~]+$/.test(key))) key = letter.toLowerCase();
  // French keyboards type digits only with Shift.
  const typed = key === digit;
  if (digit && !'-=+'.includes(key)) key = digit;
  if (key === '+') key = 'plus';
  if (key === ' ') key = 'space';
  // Shift is part of the sign itself for everything but letters, digits and named keys.
  const shift = e.shiftKey && !typed && (key.length > 1 ? key !== 'plus' : /[a-z0-9]/.test(key));
  const [main, control] = isMac ? [e.metaKey, e.ctrlKey] : [e.ctrlKey, false];
  return [main && 'mod', control && 'ctrl', e.altKey && 'alt', shift && 'shift', key].filter(Boolean).join('+');
}
/** The command for a press, or undefined. */
export function commandFor(e) {
  if (!table) fill();
  const k = pressed(e);
  return k && table.get(k);
}

/** Why these keys cannot be used, or null. */
export function wrong(keys) {
  const parts = keys.split('+');
  const key = parts.at(-1);
  if (TAKEN[keys]) return `${show(keys)} is always “${TAKEN[keys]}”.`;
  if (['escape', 'enter', 'tab', 'backspace', 'delete', 'space'].includes(key) && !parts.includes('mod') && !parts.includes('ctrl')) return 'This key is needed for writing and moving around.';
  if (!isMac && parts.includes('mod') && parts.includes('alt')) return 'Ctrl with Alt types letters on some keyboards. Choose other keys.';
  if (!/^f\d+$/.test(key) && !parts.some((p) => ['mod', 'ctrl', 'alt'].includes(p))) return `Hold ${isMac ? 'Command, Control or Option' : 'Ctrl or Alt'} as well.`;
  return null;
}
/** The command that has these keys, other than `id`. */
export const usedBy = (keys, id) => { if (!table) fill(); const other = table.get(keys); return other === id ? undefined : other; };
/** Gives keys to a command, or takes them away with null. Whoever had them loses them. */
export function setKeys(id, keys) {
  const all = own();
  const other = keys && usedBy(keys, id);
  if (other && keysOf(other)[0] === keys) all[other] = null;
  all[id] = keys;
  prefs.set('keys', all);
  emit('settings', 'keys');
}
/** Back to the usual keys, for one command or for all. */
export function normalKeys(id) {
  const all = own();
  if (id) {
    delete all[id];
    // Whoever has got its keys in the meantime gives them back.
    for (const [other, k] of Object.entries(all)) if (k && NORMAL[id]?.includes(k)) delete all[other];
  }
  prefs.set('keys', id ? all : {});
  emit('settings', 'keys');
}

const SIGNS = isMac ? { mod: '⌘', ctrl: '⌃', alt: '⌥', shift: '⇧' } : { mod: 'Ctrl', alt: 'Alt', shift: 'Shift' };
const KEYS = { arrowleft: '←', arrowright: '→', arrowup: '↑', arrowdown: '↓', plus: '+', '-': '−', space: 'Space', tab: 'Tab', enter: 'Enter', escape: 'Esc', pageup: 'Page Up', pagedown: 'Page Down', backspace: 'Backspace', delete: 'Delete', home: 'Home', end: 'End' };
/** Keys as people write them: ⇧⌘K or Ctrl+Shift+K. */
export function show(keys) {
  const parts = keys.split('+');
  const key = parts.pop();
  const held = (isMac ? ['ctrl', 'alt', 'shift', 'mod'] : ['mod', 'alt', 'shift']).filter((p) => parts.includes(p)).map((p) => SIGNS[p]);
  return [...held, KEYS[key] ?? key.toUpperCase()].join(isMac ? '' : '+');
}
/** All keys in the way the menu bar of the app wants them: [[command, 'Cmd+Shift+K' or null]]. */
export const forMenu = () => [...new Set([...Object.keys(NORMAL), ...Object.keys(own())])].map((id) => {
  const k = keysOf(id)[0];
  const names = { mod: 'CmdOrCtrl', ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift', plus: '=', arrowleft: 'Left', arrowright: 'Right', arrowup: 'Up', arrowdown: 'Down', pageup: 'PageUp', pagedown: 'PageDown' };
  return [id, k ? k.split('+').map((p) => names[p] ?? (p.length === 1 ? p.toUpperCase() : p[0].toUpperCase() + p.slice(1))).join('+') : null, k ? show(k) : ''];
});
