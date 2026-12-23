// Files and folders that the person trusts. Their links open without a question, their attached programs are saved without
// a warning, and no bar tells of what is active in them. Scripts run in none, trusted or not.
import { feature, runFeature } from '../features.js';
import { call, pickFiles, pickFolder } from '../host.js';
import { S } from '../tools.js';
import { CANCELLED, button, dialog, emit, fileName, h, icon, on, plural, prefs, report, safely, toast } from '../ui.js';

const places = () => prefs.get('trusted-places', []);
/** The place on the list that covers the open file, or null. It is looked up each time, because files can be moved and replaced. */
async function placeOf(doc) {
  const list = places();
  if (!doc?.info.path || !list.length) return null;
  return list[await call('trusted_place', { doc: doc.id, places: list.map(({ path, folder }) => ({ path, folder })) })] ?? null;
}
export const isTrusted = async (doc) => !!(await placeOf(doc));
async function keep(path) {
  const p = await call('place', { path });
  prefs.set('trusted-places', [p, ...places().filter((x) => x.path !== p.path)]);
  emit('places');
  return p;
}
const EFFECT = 'In what you trust, links to web pages and mail open without a question, attached programs are saved without a warning, and no bar tells of scripts. Scripts never run in Quillfold, and a form is never sent without a question, trusted or not.';

async function manage() {
  const box = h('div', { class: 'report' });
  const act = (run) => safely(async () => { await run(); fill(); });
  const fill = () => box.replaceChildren(...places().map((p) => h('div', { class: 'find-row' }, icon(p.folder ? 'open' : 'file'), h('div', {}, h('b', {}, fileName(p.shown)), h('small', { style: { display: 'block' } }, `${p.folder ? 'Everything in' : 'Only'} ${p.shown}`)),
    button({ icon: 'trash', label: 'Take off the list', onclick: act(() => { prefs.set('trusted-places', places().filter((x) => x.path !== p.path)); emit('places'); }) }))),
  places().length ? '' : h('p', { class: 'small' }, 'None yet.'),
  h('div', { class: 'row' },
    button({ text: 'Add a file…', onclick: act(async () => { for (const f of await pickFiles('pdf')) await keep(f); }) }),
    button({ text: 'Add a folder…', onclick: act(async () => { const f = await pickFolder(); if (f) await keep(f); }) })));
  fill();
  await dialog({ title: 'Trusted files and folders', wide: true, body: [box, h('p', { class: 'small' }, `${EFFECT} What is put into a trusted place later is trusted as well, so do not choose a folder where downloads end up.`)], actions: [{ text: 'Done', value: '', primary: true }] });
}

/** Asks whether to trust this file or all of its folder. */
async function trustThis(doc) {
  const r = await dialog({
    title: `Trust “${doc.info.name}”?`, wide: true, body: [EFFECT, 'Do this only if you know who made it.'],
    actions: [{ text: 'Trust Its Folder…', value: 'folder', apart: true }, { text: 'Cancel', value: '' }, { text: 'Trust This File', value: 'file', primary: true }],
  });
  if (!r) throw CANCELLED;
  const { shown, path } = await call('place', { path: doc.info.path });
  if (r === 'file') return void await keep(path);
  const cut = (p) => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')));
  const sure = await dialog({ title: 'Trust everything in this folder?', wide: true, body: [h('p', { class: 'address' }, cut(shown)), 'That goes for all files in it and in the folders inside, also for those that come later.'], actions: [{ text: 'Cancel', value: '' }, { text: 'Trust the Folder', value: 'ok', primary: true }] });
  if (!sure) throw CANCELLED;
  await keep(cut(path));
}

// ---- The bar over a document that holds something active

const bar = h('div', { id: 'active', class: 'notice', role: 'note', hidden: true });
document.getElementById('notice').after(bar);
/** What was found in each document, and in which it was put away. */
const found = new WeakMap(), away = new WeakSet();
const inWords = (a) => [
  a.programs && (a.programs === 1 ? 'an attached program' : `${a.programs} attached programs`),
  a.starts && (a.starts === 1 ? 'a link or button that starts a program or opens a file' : `${a.starts} links or buttons that start programs or open files`),
  a.scripts && plural(a.scripts, 'script'),
].filter(Boolean);
async function look() {
  const { doc } = S;
  bar.hidden = true;
  at = doc?.info.path;
  if (!doc || away.has(doc)) return;
  if (!found.has(doc)) found.set(doc, await call('active', { doc: doc.id }));
  const what = inWords(found.get(doc));
  if (!what.length || (await isTrusted(doc)) || doc !== S.doc) return;
  bar.replaceChildren(icon('warning'), h('span', {}, `This document holds ${what.length > 1 ? `${what.slice(0, -1).join(', ')} and ${what.at(-1)}` : what[0]}. None of it runs here, but it may in other programs.`),
    button({ text: 'Look at it…', onclick: safely(() => runFeature('safety-check')) }),
    doc.info.path && button({ text: 'Trust this file…', onclick: safely(async () => { await trustThis(doc); toast('Trusted from now on. “Trusted places” shows the list.'); }) }),
    button({ icon: 'close', label: 'Put this away', onclick: () => { away.add(doc); bar.hidden = true; } }));
  bar.hidden = false;
}
/** The pages that are in view are asked for first, because looking takes a moment in long documents. */
let timer = 0;
const later = () => { bar.hidden = true; clearTimeout(timer); timer = setTimeout(() => look().catch(report), 100); };
on('active', later);
on('places', later);
// It may have been saved to another place.
let at;
on('changed', (doc) => { if (doc === S.doc && doc.info.path !== at) later(); });
// Everything was forgotten, and this list with it.
on('settings', (what) => { if (what === 'keys') later(); });
// Some of it was taken out.
on('active-content', (doc) => { found.delete(doc); later(); });

feature({ id: 'trusted-places', group: 'Protect and sign', title: 'Trusted places', text: 'Keep a list of files and folders whose links open without a question.', icon: 'trustplace', always: true, run: manage });
