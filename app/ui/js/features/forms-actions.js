// What a click on a button or box of a form does: its settings, and doing it. Also tells which scripts do not run.
import { call } from '../host.js';
import { S } from '../tools.js';
import { button, dialog, emit, h, on, plural, safely, toast } from '../ui.js';
import { fieldsOf, formPages } from './forms-kit.js';

const KINDS = [['reset', 'Resets fields'], ['web', 'Opens an address'], ['go', 'Goes to a page'], ['print', 'Prints'], ['show', 'Shows or hides fields'], ['submit', 'Sends the form']];
const STEPS = [['first', 'The first'], ['previous', 'The one before'], ['next', 'The next'], ['last', 'The last'], ['number', 'Page number']];
const FORMATS = [['fdf', 'FDF'], ['xfdf', 'XFDF'], ['html', 'Like a web form'], ['pdf', 'The whole PDF']];
const FRESH = { none: { kind: 'none' }, reset: { kind: 'reset' }, web: { kind: 'web', url: 'https://example.com' }, go: { kind: 'go', to: 'next' }, print: { kind: 'print' }, show: { kind: 'show', of: [], hide: true }, submit: { kind: 'submit', url: 'https://example.com', format: 'fdf' } };
/** Actions that still need a choice, by the name of the field. They are only stored when they are complete. */
const drafts = new Map();
const whole = (a) => (a.kind !== 'show' || a.of.length) && (!a.pending || a.of.length);
const listOf = (a) => (a.kind === 'several' ? a.list : a.kind === 'none' ? [] : [a]);

export function actionPart(f, names, set, again, { part, row, wide, choice }) {
  if (f.action.kind === 'other') {
    return part('When clicked', row('It does', choice('action', [['other', 'Something else'], ['none', 'Nothing'], ...KINDS], 'other', (v) => set({ action: FRESH[v] }))),
      h('p', { class: 'small' }, 'Another program set this. It is kept as it is, but Quillfold does not do it.'));
  }
  const steps = drafts.get(f.name) ?? listOf(f.action);
  const save = (list) => {
    if (list.every(whole)) {
      drafts.delete(f.name);
      const done = list.map(({ pending, ...a }) => a);
      set({ action: !done.length ? { kind: 'none' } : done.length === 1 ? done[0] : { kind: 'several', list: done } });
    } else { drafts.set(f.name, list); again(); }
  };
  const out = [];
  for (const [i, a] of (steps.length ? steps : [{ kind: 'none' }]).entries()) {
    const id = (s) => (i ? `${s}-${i + 1}` : s);
    const with_ = (x) => save(steps.map((s, k) => (k === i ? { ...s, ...x } : s)));
    out.push(row(i ? 'And then' : 'It does', choice(id('action'), [['none', i ? 'Nothing more' : 'Nothing'], ...KINDS], a.kind, (v) => save(v === 'none' ? steps.filter((_, k) => k !== i) : steps.length ? steps.map((s, k) => (k === i ? FRESH[v] : s)) : [FRESH[v]]))));
    const picks = () => h('div', { class: 'picks' }, [...new Set([...names, ...(a.of ?? [])])].map((n) => h('label', { class: 'prop check' }, h('input', { type: 'checkbox', dataset: { id: id(`act ${n}`) }, checked: (a.of ?? []).includes(n), onchange: (e) => with_({ of: e.target.checked ? [...(a.of ?? []), n] : a.of.filter((x) => x !== n) }) }), h('span', {}, n))));
    const which = () => {
      const now = a.pending ?? (a.of?.length ? (a.except ? 'except' : 'only') : 'all');
      out.push(row('Which fields', choice(id('act-which'), [['all', 'All'], ['only', 'Only these'], ['except', 'All but these']], now, (v) => with_(v === 'all' ? { of: [], except: false, pending: undefined } : { of: a.of ?? [], except: v === 'except', pending: v }))));
      if (now !== 'all') out.push(picks());
    };
    if (a.kind === 'web' || a.kind === 'submit') out.push(wide('Address', h('input', { type: 'url', dataset: { id: id('url') }, value: a.url, onchange: (e) => with_({ url: e.target.value }) })));
    if (a.kind === 'submit') out.push(row('Sent as', choice(id('act-format'), FORMATS, a.format, (v) => with_({ format: v }))));
    if (a.kind === 'reset' || a.kind === 'submit') which();
    if (a.kind === 'submit') out.push(h('p', { class: 'small' }, 'Quillfold always asks before it sends anything. Passwords are never sent in a list of fields.'));
    if (a.kind === 'go') {
      const number = /^\d+$/.test(a.to);
      out.push(row('Which page', choice(id('act-to'), STEPS, number ? 'number' : a.to, (v) => with_({ to: v === 'number' ? '1' : v }))));
      if (number) out.push(row('Number', h('input', { type: 'number', min: 1, max: S.doc.pages.length, step: 1, dataset: { id: id('act-page') }, value: a.to, onchange: (e) => with_({ to: e.target.value }) })));
    }
    if (a.kind === 'show') {
      out.push(row('It', choice(id('act-hide'), [['true', 'Hides these'], ['false', 'Shows these']], String(a.hide), (v) => with_({ hide: v === 'true' }))), picks());
      if (!a.of.length) out.push(h('p', { class: 'small' }, 'Choose at least one field.'));
    }
  }
  if (steps.length && steps.length < 8 && steps.every(whole)) out.push(button({ text: 'Add another action', onclick: () => save([...steps, FRESH.go]) }));
  return part('When clicked', out);
}

// ---- Doing it

const plain = (list) => h('ul', { class: 'names-list' }, list.slice(0, 30).map((t) => h('li', {}, t)), list.length > 30 && h('li', {}, `and ${list.length - 30} more`));
const sure = (title, body, text) => dialog({ title, body, actions: [{ text: 'Cancel', value: '' }, { text, value: 'ok', primary: true }] });
const redrawn = () => formPages(S.doc);

/** Each returns false if the person stopped it, and then nothing that follows is done either. */
const DO = {
  async reset(a) {
    const some = a.of?.length;
    if (!(await sure('Reset the form?', some ? [h('p', {}, a.except ? 'All fields but these go back to their value at the start:' : 'These fields go back to their value at the start:'), plain(a.of), h('p', {}, 'You can undo this.')] : 'All fields go back to their value at the start, or become empty. You can undo this.', 'Reset'))) return false;
    if (some) await S.doc.run('reset_fields', { of: a.of, except: !!a.except }, await redrawn());
    else await S.doc.run('reset_form', {}, await redrawn());
  },
  async web(a) {
    if (!(await sure('Open this address?', [h('p', {}, 'The button opens this in your web browser:'), h('p', { class: 'address' }, a.url)], 'Open'))) return false;
    await call('open_web', { doc: S.doc.id, url: a.url });
  },
  async go(a) {
    const [now, last] = [S.view.current ?? 0, S.doc.pages.length - 1];
    const to = { first: 0, previous: now - 1, next: now + 1, last }[a.to] ?? +a.to - 1;
    S.view.goTo(Math.min(last, Math.max(0, to)));
  },
  async print() { emit('command', 'print'); },
  async show(a) {
    await S.doc.run('show_fields', { of: a.of, hide: a.hide }, await redrawn());
  },
  async submit(a) {
    if (/^mailto:/i.test(a.url)) { toast('This button sends the form by e-mail, which Quillfold does not do. Save the form and attach it to an e-mail yourself.', 'error'); return false; }
    const what = { url: a.url, format: a.format, of: a.of ?? [], except: !!a.except };
    const { names, size } = await call('letter', { doc: S.doc.id, ...what });
    const body = [h('p', {}, a.format === 'pdf' ? `The button sends the whole document, with everything that is filled in (${Math.ceil(size / 1024).toLocaleString()} KB), to this address:` : `The button sends what is filled in to this address:`), h('p', { class: 'address' }, a.url)];
    if (/^http:/i.test(a.url)) body.push(h('p', { class: 'trouble' }, 'The way there is not encrypted. Others on the network could read it.'));
    if (a.format !== 'pdf') body.push(h('p', {}, names.length ? `${plural(names.length, 'field')} would be sent:` : 'No field would be sent.'), plain(names));
    body.push(h('p', { class: 'small' }, 'Send it only if you know who gets it. What was sent cannot be taken back.'));
    if (!(await sure('Send this form?', body, 'Send'))) return false;
    toast(await call('submit_form', { doc: S.doc.id, ...what }));
  },
  async several(a) { for (const s of a.list) if ((await DO[s.kind](s)) === false) return false; },
  async none() {},
};
/** Does what a click on a field asks for. */
export async function act(f, silent = false) {
  const a = f?.action ?? { kind: 'none' };
  if (a.kind === 'other') toast('Quillfold cannot do what this button asks for. It does not run scripts from documents.');
  else if (a.kind === 'none') { if (!silent) toast('Nothing happens when this button is clicked. You can set that with the Form fields tool.'); } else await DO[a.kind](a);
}
/** A tick box or radio button that was clicked, and that does more than change. */
on('ticked', safely(async ({ page, id }) => act((await fieldsOf(S.doc)).find((x) => x.page === page && x.id === id), true)));

// ---- Scripts that do not run

const scriptsOf = (doc) => (doc.unrun ??= call('unrun', { doc: doc.id }).catch((e) => { doc.unrun = null; throw e; }));
const about = (s) => (s.field ? `The field “${s.field}” has a script that ${s.job}.` : s.page != null ? `Page ${s.page + 1} has a script that ${s.job}.` : `The document has a script that ${s.job}.`);
export async function showScripts() {
  const list = await call('unrun', { doc: S.doc.id });
  if (!list.length) return toast('No script of this document is left out.');
  await dialog({
    title: `${plural(list.length, 'script')} that ${list.length === 1 ? 'does' : 'do'} not run`, wide: true,
    body: [h('p', {}, 'Quillfold never runs scripts from documents. It knows the usual rules for numbers, dates, times, ranges and sums, and applies those itself. What follows it does not know, so what these scripts would do has to be done by hand. They stay in the file for other programs.'),
      h('div', { class: 'scripts' }, list.slice(0, 200).map((s) => h('details', {}, h('summary', {}, about(s)), h('pre', { class: 'address' }, s.script))))],
    actions: [{ text: 'Close', value: '', primary: true }],
  });
}
/** Says once, when a form is first filled in, that some of its scripts do nothing here. */
on('filling', safely(async (doc) => {
  if (doc.toldScripts) return;
  doc.toldScripts = true;
  const list = await scriptsOf(doc);
  if (list.length && doc === S.doc) toast(`This form has ${plural(list.length, 'script')} that Quillfold does not run. ${about(list[0])}`, '', { text: 'Show them', run: safely(showScripts) });
}));
