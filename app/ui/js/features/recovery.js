// Unsaved work is kept beside the app's own data now and then, and offered again after a crash.
import { call } from '../host.js';
import { withPassword } from '../doc.js';
import { S } from '../tools.js';
import { dialog, fileName, h, on, plural, prefs, report, safely, toast } from '../ui.js';

/** How long nobody has changed anything before a copy is made, in milliseconds. */
const PAUSE = 10_000;
/** Minutes between two copies while somebody goes on working. 0 means never. */
export const every = () => prefs.get('keep-every', 2);

/** For each document: the revision that is kept, when the first change after it came, and when the last one came. */
const known = new WeakMap();
let timer;
let failed = false;

function plan() {
  clearTimeout(timer);
  if (!every() || failed) return;
  const now = performance.now();
  let next = Infinity;
  for (const doc of S.docs) {
    const k = known.get(doc) ?? { rev: null, seen: null, first: null, last: null, after: 0 };
    known.set(doc, k);
    if (!doc.info.dirty) { k.first = null; k.rev = null; continue; }
    if (doc.info.rev !== k.seen) { k.seen = doc.info.rev; k.last = now; }
    if (doc.info.rev === k.rev) { k.first = null; continue; }
    k.first ??= now;
    next = Math.min(next, due(k));
  }
  if (next < Infinity) timer = setTimeout(keep, Math.max(0, next - now));
}
const due = (k) => Math.max(k.after, Math.min(k.last + PAUSE, k.first + every() * 60_000));

async function keep() {
  for (const doc of [...S.docs]) {
    const k = known.get(doc);
    if (!doc.info.dirty || !k?.first || due(k) > performance.now() + 5) continue;
    const { rev } = doc.info;
    const began = performance.now();
    try {
      await call('unsaved_keep', { doc: doc.id });
    } catch (e) {
      if (!S.docs.includes(doc)) continue;
      // Said once. The work itself goes on.
      failed = true;
      report(e);
      return;
    }
    const now = performance.now();
    // A document that takes long to copy is copied less often, so that the window does not wait for it.
    Object.assign(k, { rev, first: null, after: now + 20 * (now - began) });
  }
  plan();
}
for (const name of ['changed', 'active', 'settings']) on(name, plan);

const when = (ms) => new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

/** Offers what an earlier run has left behind. `take(info)` shows a document that was opened. */
export async function offer(take) {
  const left = await call('unsaved_left');
  if (!left.length) return;
  const rows = left.map((l) => {
    const tick = h('input', { type: 'checkbox', checked: true, value: l.kept });
    return { l, tick, el: h('label', {}, tick, h('span', { title: l.path ?? '' }, l.name, h('small', {}, l.path ? l.path.slice(0, -fileName(l.path).length - 1) : 'Never saved')), h('small', {}, when(l.when))) };
  });
  const r = await dialog({
    title: 'Unsaved work was found', wide: true,
    body: ['The app was not closed in the usual way last time. These changes had not been saved:', h('div', { class: 'pick-list left-work' }, rows.map((x) => x.el))],
    actions: [{ text: 'Delete…', value: 'delete', apart: true }, { text: 'Later', value: '' }, { text: 'Open', value: 'open', primary: true }],
  });
  const chosen = rows.filter((x) => x.tick.checked).map((x) => x.l);
  if (!r || !chosen.length) return;
  if (r === 'delete') {
    const sure = await dialog({ title: `Delete ${plural(chosen.length, 'unsaved document')}?`, body: 'The changes cannot be brought back. The saved files stay as they are.', actions: [{ text: 'Cancel', value: '' }, { text: 'Delete', value: 'ok', danger: true }] });
    if (!sure) return offer(take);
    for (const l of chosen) await call('unsaved_forget', { kept: l.kept });
    return;
  }
  let moved = 0;
  for (const l of chosen.reverse()) {
    await safely(async () => {
      const info = await withPassword('unsaved_open', { kept: l.kept, path: l.path ?? l.name });
      if (l.path && !info.path) moved++;
      await take(info);
    })();
  }
  if (moved) toast(moved === 1 ? 'The original file was changed or moved in the meantime, so save this work under a new name.' : 'Some original files were changed or moved in the meantime, so save that work under new names.');
}
