// A calculator with a tape: every number stays in sight, can be corrected and can have a note. The tape goes on the page as a comment.
import { cardActions, pick, put, unpick } from '../../comment.js';
import { feature } from '../../features.js';
import { call } from '../../host.js';
import { S, setTool } from '../../tools.js';
import { button, dialog, h, prefs, safely, toast } from '../../ui.js';

const KEYS = [['plus', '+', 'plus'], ['minus', '−', 'minus'], ['times', '×', 'times'], ['divide', '÷', 'divided by'], ['subtotal', '=', 'subtotal'], ['total', '=', 'total']];
/** What the keys of an adding machine are on a keyboard. */
const TYPED = { '+': 'plus', '-': 'minus', '−': 'minus', '*': 'times', x: 'times', '×': 'times', '/': 'divide', ':': 'divide', '÷': 'divide', '=': 'subtotal' };
const isSum = (k) => k === 'subtotal' || k === 'total';
/** Whether numbers have a decimal comma where this computer is. */
const comma = () => new Intl.NumberFormat().formatToParts(1.5).some((p) => p.type === 'decimal' && p.value === ',');

/** What was worked out but not put on a page. It is kept until the app is closed. */
let draft = null;
const empty = () => ({ title: '', decimals: prefs.get('tape-decimals', 2), comma: comma(), lines: [] });
const blank = (l) => !isSum(l.key) && !l.value.trim() && !l.note.trim();

/** Shows the calculator. Returns the tape, or null. `work` puts it on the page, so that a complaint leaves everything as it is. */
async function calculator(tape, ok, work) {
  const rows = h('div', { class: 'tape-rows', role: 'table', 'aria-label': 'Tape' });
  const title = h('input', { value: tape.title, placeholder: 'Title of the tape', 'aria-label': 'Title of the tape', maxLength: 100, oninput: () => { tape.title = title.value; }, onkeydown: (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); e.stopPropagation(); focus(0); } } });
  const places = h('select', { 'aria-label': 'Decimal places', onchange: () => { tape.decimals = +places.value; prefs.set('tape-decimals', tape.decimals); show(); } }, [0, 1, 2, 3, 4, 5, 6].map((n) => h('option', { value: n, selected: n === tape.decimals }, n)));
  const sum = h('output', { class: 'tape-sum', 'aria-label': 'Sum so far', 'aria-live': 'polite' });
  const say = h('p', { class: 'complaint', role: 'alert', hidden: true });
  const complain = (text) => { say.textContent = text ?? ''; say.hidden = !text; };
  const used = () => ({ ...tape, lines: tape.lines.filter((l) => !blank(l)) });
  let turn = 0;
  /** Works everything out again and writes the sums next to the lines. */
  const show = safely(async () => {
    const mine = ++turn;
    const { lines, ...rest } = tape;
    const kept = lines.map((l, i) => i).filter((i) => !blank(lines[i]));
    const sums = kept.length ? await call('tape_sums', { doc: S.doc.id, tape: { ...rest, lines: kept.map((i) => lines[i]) } }) : [];
    if (mine !== turn) return;
    [...rows.children].forEach((row, i) => {
      const s = sums[kept.indexOf(i)];
      const l = lines[i];
      row.querySelector('.tape-now').textContent = s?.sum ?? '';
      row.classList.toggle('wrong', !!s?.fault);
      const value = row.querySelector('.tape-value');
      value.title = s?.fault ?? '';
      value.setAttribute('aria-invalid', String(!!s?.fault));
      if (isSum(l.key)) value.value = s?.value ?? '';
    });
    sum.textContent = sums.findLast((s) => s.sum)?.sum ?? '0';
    const wrong = sums.findIndex((s) => s.fault);
    complain(wrong < 0 ? null : `Line ${kept[wrong] + 1}: ${sums[wrong].fault}`);
  });
  const focus = (i, what = '.tape-value') => { const el = rows.children[i]?.querySelector(what); el?.focus(); el?.select?.(); el?.scrollIntoView({ block: 'nearest' }); };
  const draw = () => { rows.replaceChildren(...tape.lines.map(rowOf)); show(); };
  /** Puts a line below another one. An empty one is used first. */
  const next = (i, key) => {
    const l = tape.lines[i];
    if (l && blank(l)) {
      l.key = key;
      if (isSum(key)) tape.lines.splice(i + 1, 0, { key: 'plus', value: '', note: '' });
    } else tape.lines.splice(i + 1, 0, { key, value: '', note: '' }, ...(isSum(key) ? [{ key: 'plus', value: '', note: '' }] : []));
    draw();
    focus(tape.lines.findIndex((x, n) => n >= i && blank(x)));
  };
  const last = () => tape.lines.length - 1;
  const rowOf = (l, i) => {
    const value = h('input', {
      class: 'tape-value', value: l.value, inputMode: 'decimal', 'aria-label': `Number in line ${i + 1}`, readOnly: isSum(l.key), autocomplete: 'off', maxLength: 60,
      oninput: () => { l.value = value.value; show(); },
      onkeydown: (e) => {
        if (e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
        const key = TYPED[e.key];
        if (key) {
          e.preventDefault();
          if (blank(l) && !isSum(key)) { l.key = key; draw(); focus(i); } else next(i, key);
        } else if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); if (!blank(l)) { if (i < last()) focus(i + 1); else next(i, 'plus'); } }
        else if (e.key === 'ArrowDown') { e.preventDefault(); focus(i + 1); }
        else if (e.key === 'ArrowUp') { e.preventDefault(); focus(i - 1); }
        else if (e.key === 'Backspace' && blank(l) && i > 0) { e.preventDefault(); tape.lines.splice(i, 1); draw(); focus(i - 1); }
      },
    });
    const note = h('input', { class: 'tape-note', value: l.note, placeholder: l.key === 'subtotal' ? 'Subtotal' : l.key === 'total' ? 'Total' : 'Note', 'aria-label': `Note in line ${i + 1}`, maxLength: 100,
      oninput: () => { l.note = note.value; show(); },
      onkeydown: (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); e.stopPropagation(); if (i < last()) focus(i + 1); else next(i, 'plus'); } } });
    const key = h('select', { class: 'tape-key', 'aria-label': `What line ${i + 1} does`, onchange: () => { l.key = key.value; if (isSum(l.key)) l.value = ''; draw(); focus(i, '.tape-key'); } }, KEYS.map(([v, sign, name]) => h('option', { value: v, selected: v === l.key }, `${sign} ${name}`)));
    return h('div', { class: `tape-row ${isSum(l.key) ? l.key : ''}`, role: 'row' }, note, key, value, h('span', { class: 'tape-now' }),
      button({ icon: 'close', label: `Remove line ${i + 1}`, onclick: () => { tape.lines.splice(i, 1); if (!tape.lines.length) tape.lines.push({ key: 'plus', value: '', note: '' }); draw(); focus(Math.min(i, last())); } }));
  };
  if (!tape.lines.length || !blank(tape.lines.at(-1))) tape.lines.push({ key: 'plus', value: '', note: '' });
  const act = (sign, label, key) => h('button', { type: 'button', class: 'tape-act', 'aria-label': label, title: label, onclick: () => next(last(), key) }, sign);
  const r = await dialog({
    title: 'Calculator', wide: 'tape',
    body: [
      h('div', { class: 'row' }, title, h('label', {}, 'Decimal places', places)),
      rows,
      h('div', { class: 'row' }, act('+', 'Plus', 'plus'), act('−', 'Minus', 'minus'), act('×', 'Times', 'times'), act('÷', 'Divided by', 'divide'), act('Subtotal', 'Subtotal', 'subtotal'), act('Total', 'Total', 'total'), h('span', { class: 'space' }), sum),
      h('small', {}, 'It works from the top down. Type 10% to add or take off a part of the sum. Only what is shown is rounded.'),
      say,
    ],
    actions: [{ text: 'Clear', value: 'clear', apart: true }, { text: 'Close', value: '' }, { text: ok, value: 'ok', primary: true }],
    setup: (d) => {
      draw();
      let busy = false;
      d.querySelector('footer button[value=clear]').addEventListener('click', (e) => { e.preventDefault(); tape.title = title.value = ''; tape.lines = [{ key: 'plus', value: '', note: '' }]; draw(); focus(0); });
      d.querySelector('footer button[value=ok]').addEventListener('click', async (e) => {
        e.preventDefault();
        if (busy) return;
        busy = true;
        try { await work(used()); d.close('ok'); } catch (err) { complain(err.message ?? String(err)); } finally { busy = false; }
      });
      // The first field has the keyboard when the window opens. It belongs to the number, before anything can be typed.
      queueMicrotask(() => focus(last()));
    },
  });
  return r === 'ok';
}
/** Chooses a comment that was just made or changed. */
async function choose(pv, id) {
  if (!pv.el.isConnected) return;
  const all = await S.doc.get('annots', pv.i);
  const a = all.at(id);
  if (a) pick(pv, a, false);
}
async function start() {
  draft ??= empty();
  const { pv, x, y } = S.view.middle();
  const done = await calculator(draft, 'Put on the Page', (tape) => put(pv, 'add_tape', { at: [Math.max(10, x - 90), Math.max(10, y - 90)], tape }));
  if (!done) return;
  draft = null;
  if (S.tool !== 'select') await setTool('select');
  await choose(pv, -1);
  toast('The tape is on the page. Drag it to where it should be.');
}
async function change(pv, a) {
  const tape = await call('tape', { doc: S.doc.id, page: pv.i, id: a.id });
  unpick();
  if (await calculator(tape, 'Change the Tape', (now) => S.doc.run('set_tape', { page: pv.i, id: a.id, tape: now }, { pages: [pv.i] }))) await choose(pv, a.id);
}
cardActions.push((pv, a) => a.variant === 'tape' && { icon: 'calculator', text: 'Change the tape', run: () => change(pv, a) });
// A double click goes straight to the lines.
document.addEventListener('dblclick', safely(async (e) => {
  const page = e.target.closest?.('.page');
  if (!page || S.tool !== 'select') return;
  const pv = [...S.view.mounted.values()].find((p) => p.el === page);
  const { x, y } = pv.toPoint(e.clientX, e.clientY);
  const a = (await S.doc.get('annots', pv.i)).findLast((b) => b.variant === 'tape' && x >= b.rect.x && y >= b.rect.y && x <= b.rect.x + b.rect.w && y <= b.rect.y + b.rect.h);
  if (a) { getSelection().removeAllRanges(); await change(pv, a); }
}));
feature({ id: 'calculator', group: 'Comment and mark', title: 'Calculator', text: 'Adds up numbers with a tape that can be corrected, and puts it on the page.', icon: 'calculator', run: start });
