// Single keys that take up a comment tool. They can be switched off.
import { kindButtons } from '../../comment.js';
import { feature } from '../../features.js';
import { S, setTool, tools } from '../../tools.js';
import { emit, h, dialog, prefs, safely } from '../../ui.js';

export const TOOL_KEYS = {
  v: ['select', 'Select'], h: ['mark-highlight', 'Highlight'], u: ['mark-underline', 'Underline'], k: ['mark-strikeout', 'Strike out'], g: ['mark-squiggly', 'Squiggly line'],
  n: ['mark-note', 'Note'], t: ['mark-textbox', 'Text box'], c: ['mark-callout', 'Callout'], d: ['mark-pen', 'Pen'], e: ['mark-eraser', 'Eraser'],
  l: ['mark-line', 'Line'], a: ['mark-arrow', 'Arrow'], r: ['mark-square', 'Rectangle'], o: ['mark-circle', 'Ellipse'], p: ['mark-polygon', 'Polygon'], s: ['stamp', 'Stamp'],
};
const active = () => prefs.get('single-keys', true);
/** Only while looking at pages or commenting: other tools have keys of their own. */
const free = (e) => S.doc && ['select', 'hand', 'comment', 'stamp', 'measure'].includes(S.tool) && !(e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.isComposing)
  && !e.target.closest?.('input, textarea, select, [contenteditable], .card, #side') && !document.querySelector('dialog[open], :popover-open, .writing') && !document.body.classList.contains('present');
document.addEventListener('keydown', safely(async (e) => {
  const to = active() && !e.defaultPrevented && !e.repeat && free(e) && TOOL_KEYS[e.key.toLowerCase()]?.[0];
  if (!to) return;
  e.preventDefault();
  if (kindButtons[to]) await kindButtons[to].run(); else if (tools[to]) await setTool(to);
}));

const show = safely(async () => {
  const box = h('input', { type: 'checkbox', checked: active() });
  const r = await dialog({
    title: 'Keys for comment tools', body: [
      'One key without any other takes up a tool, unless you are typing.',
      h('label', { class: 'field tick' }, box, h('span', {}, 'Use single keys')),
      h('dl', { class: 'tool-keys' }, Object.entries(TOOL_KEYS).map(([k, [, name]]) => h('div', {}, h('dt', {}, h('kbd', {}, k.toUpperCase())), h('dd', {}, name)))),
    ], actions: [{ text: 'Cancel', value: '' }, { text: 'Save', value: 'ok', primary: true }],
  });
  if (!r) return;
  prefs.set('single-keys', box.checked);
  emit('tool');
});
feature({ id: 'single-keys', group: 'Comment and mark', title: 'Tool keys', text: 'Lists the single keys that take up comment tools, and switches them on or off.', icon: 'keyboard', always: true, run: show });
