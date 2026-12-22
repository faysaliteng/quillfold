// Links: following them, and adding, changing, finding and removing them.
import { makeBox } from '../../box.js';
import { otherClicks } from '../../comment.js';
import { feature } from '../../features.js';
import { call, openLink } from '../../host.js';
import { clearSelection, selectedAreas, selectionActions } from '../../text.js';
import { S, addDecorator, hint, setTool, tools } from '../../tools.js';
import { askForm, dialog, h, plural, progress, safely, toast } from '../../ui.js';
import '../../viewtools.js';
import { isTrusted } from '../places.js';
import { findHeadings } from './bookmarks.js';
import { drag, goTo } from './parts.js';

const linksOf = (i) => S.doc.get('links', i);
const inside = (r, { x, y }) => x >= r.x && y >= r.y && x <= r.x + r.w && y <= r.y + r.h;
const say = (to) => (to.kind === 'web' ? to.url : to.kind === 'page' ? `Page ${to.page + 1}` : 'Something outside this document');

// ---- Following

/** Opens a web or mail address, after showing all of it. A trusted document opens it at once, unless the address is not its own. False if it was not opened. */
export async function openWeb(url, foreign = false) {
  let full;
  try { full = await call('web_address', { doc: S.doc.id, text: url }); } catch {
    await dialog({ title: 'This link is not opened', body: ['It leads to something other than a web page or a mail address. That could start a program, so it stays closed.', h('p', { class: 'address' }, url.slice(0, 500))], actions: [{ text: 'Close', value: '', primary: true }] });
    return false;
  }
  if (!foreign && await isTrusted(S.doc)) { await openLink(full); return true; }
  const mail = full.startsWith('mailto:');
  // The part that says whose page it is stands out, because the rest can be made to look like anything.
  const host = mail ? full.slice(7).split('?')[0] : new URL(full).host;
  const at = full.indexOf(host, mail ? 7 : full.indexOf('//'));
  const plain = !mail && full.startsWith('http:');
  const r = await dialog({
    title: mail ? 'Write a mail to this address?' : 'Open this web page?', wide: true,
    body: [h('p', { class: 'address' }, ...(at < 0 ? [full] : [full.slice(0, at), h('b', {}, host), full.slice(at + host.length)])), mail ? 'It opens in your mail program.' : `It opens in your browser.${plain ? ' The connection to this page is not encrypted.' : ''}`],
    actions: [{ text: 'Copy', value: 'copy', apart: true }, { text: 'Cancel', value: '' }, { text: 'Open', value: 'open', primary: true }],
  });
  if (r === 'copy') { await navigator.clipboard.writeText(full); toast('Address copied.'); }
  if (r === 'open') await openLink(full);
  return r === 'open';
}
async function follow(i, l) {
  if (l.to.kind === 'web') return openWeb(l.to.url);
  if (l.to.kind !== 'page') return toast('This link opens something else than a page, such as another file or a script. It is left alone.');
  const to = await call('link_place', { doc: S.doc.id, page: i, id: l.id });
  await goTo(to?.page ?? l.to.page, to?.y);
}
const linkAt = async (pv, point) => (await linksOf(pv.i)).findLast((l) => l.parts.some((r) => inside(r, point)));
otherClicks.push(async (pv, point) => {
  if (S.tool !== 'select') return false;
  const l = await linkAt(pv, point);
  if (l) await follow(pv.i, l);
  return !!l;
});
/** The hand follows links as well, if the page was not dragged. */
const grab = tools.hand.press;
tools.hand.press = (pv, e, point) => {
  grab(pv, e, point);
  addEventListener('pointerup', safely(async (u) => {
    if (Math.hypot(u.clientX - e.clientX, u.clientY - e.clientY) > 3) return;
    const l = await linkAt(pv, point);
    if (l) await follow(pv.i, l);
  }), { once: true });
};

// ---- The frames on the page

addDecorator(async (pv, ok) => {
  if (!['select', 'hand', 'link'].includes(S.tool)) return;
  const links = await linksOf(pv.i);
  if (!ok()) return;
  const mine = S.tool === 'link' ? links.map((l) => makeBox(pv, l.rect, {
    class: 'linked', label: `Link: ${say(l.to)}. Enter changes it, Delete removes it.`, title: say(l.to), resize: true,
    open: safely(() => change(pv.i, l)),
    move: (to) => S.doc.run('move_link', { page: pv.i, id: l.id, to }, { pages: [pv.i] }),
    remove: () => S.doc.run('delete_link', { page: pv.i, id: l.id }, { pages: [pv.i] }),
  })) : links.flatMap((l) => l.parts.map((r) => h('a', { class: 'link', title: say(l.to), style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })));
  const old = [...pv.over.querySelectorAll('.link, .linked')];
  const held = old.indexOf(document.activeElement);
  old.forEach((el) => el.remove());
  pv.over.append(...mine);
  // A link that was just moved keeps the keyboard, so that Delete still means it.
  if (held >= 0) mine[held]?.focus({ preventScroll: true });
});

// ---- Adding and changing

/** The bookmarks of the document in one list: [text, {page, y}]. */
async function markedPlaces() {
  const out = [];
  const walk = async (marks, path, depth) => {
    for (const [i, b] of marks.entries()) {
      const at = [...path, i];
      if (b.page != null && out.length < 1000) out.push([`${'\u2003'.repeat(depth)}${b.title}`, (await call('bookmark_place', { doc: S.doc.id, path: at })) ?? { page: b.page, y: null }]);
      await walk(b.kids, at, depth + 1);
    }
  };
  await walk(await call('bookmarks', { doc: S.doc.id }), [], 0);
  return out;
}
/** Asks what a link opens. With `places`, a heading is offered first. */
async function askTarget(title, now, places, ok) {
  places ??= await markedPlaces();
  const n = S.doc.pages.length;
  const kinds = [['page', 'A page of this document'], places.length && ['place', 'A heading or bookmark'], ['web', 'A web or mail address']].filter(Boolean);
  const kind = now?.kind === 'web' ? 'web' : now?.kind === 'page' ? 'page' : places.offered ? 'place' : 'page';
  const v = await askForm({
    title, ok, fields: [
      { id: 'kind', label: 'Opens', type: 'select', value: kind, options: kinds },
      { id: 'page', label: `Page (1 to ${n})`, type: 'number', min: 1, max: n, step: 1, value: now?.kind === 'page' ? now.page + 1 : (S.view.current ?? 0) + 1, when: (x) => x.kind === 'page' },
      { id: 'place', label: 'Heading or bookmark', type: 'select', value: 0, options: places.map(([text, to], i) => [i, `${text}, page ${to.page + 1}`]), when: (x) => x.kind === 'place' },
      { id: 'url', label: 'Address', value: now?.kind === 'web' ? now.url : '', placeholder: 'https://example.org', when: (x) => x.kind === 'web' },
    ],
    check: (x) => (x.kind === 'web' && !x.url.trim() ? 'Type an address first.' : x.kind === 'page' && !x.page ? 'Type a page number.' : null),
  });
  if (v.kind === 'web') return { kind: 'web', url: await call('web_address', { doc: S.doc.id, text: v.url }) };
  return v.kind === 'page' ? { kind: 'page', page: v.page - 1, y: null } : { kind: 'page', ...places[v.place][1] };
}
async function change(i, l) {
  const to = await askTarget('Change link', l.to, null, 'Change');
  await S.doc.run('set_link', { page: i, id: l.id, to }, { pages: [i] });
}
async function addTo(areas, places) {
  const to = await askTarget(places ? 'Cross reference' : 'Add link', null, places, 'Add Link');
  for (const [pv, parts] of areas) await S.doc.run('add_link', { page: pv.i, parts, to }, { pages: [pv.i] });
  toast(`Link to ${to.kind === 'web' ? to.url : `page ${to.page + 1}`} added.`);
}
/** Links the selected text, or takes up the tool to draw the area. */
const begin = (cross) => safely(async () => {
  const areas = selectedAreas();
  refs = null;
  if (cross) {
    const found = await findHeadings();
    if (!found) return;
    refs = found.length ? found.map((f) => [`${'\u2003'.repeat(f.level)}${f.title}`, { page: f.page, y: Math.max(0, f.y - 6) }]) : await markedPlaces();
    if (!refs.length) throw new Error('This document has no headings or bookmarks to point to. Use Link to point to a page.');
    refs.offered = true;
  }
  if (!areas.length) return setTool('link');
  clearSelection();
  await addTo(areas, refs);
  refs = null;
});
/** The headings to choose from while cross references are made. */
let refs = null;

tools.link = {
  label: 'Link', icon: 'link', title: 'Makes the selected text or an area into a link', cursor: 'crosshair', quiet: true,
  leave: () => { refs = null; },
  bar: () => hint(refs ? 'Drag over what should lead to a heading.' : 'Drag over what should be a link. Click a link to change it, or drag it to another place.'),
  press: (pv, e, a) => drag(pv, e, a, safely(async (r) => { if (r) await addTo([[pv, [r]]], refs); })),
};
selectionActions.push({ icon: 'link', label: 'Link', more: true, run: begin(false) }, { icon: 'crossref', label: 'Cross reference', more: true, run: begin(true) });

// ---- All of them at once

const each = (title, work) => progress(title, async (step, stopped) => {
  const out = [];
  for (let i = 0; i < S.doc.pages.length; i++) {
    if (stopped()) return null;
    step(i, S.doc.pages.length, `Page ${i + 1} of ${S.doc.pages.length}`);
    const got = await work(i);
    if (got.length) out.push([i, got]);
  }
  return out;
});
const fromText = safely(async () => {
  const found = await each('Looking for web addresses', (i) => call('addresses', { doc: S.doc.id, page: i }));
  if (!found) return;
  const n = found.reduce((k, [, a]) => k + a.length, 0);
  if (!n) return toast('No web or mail addresses were found that are not links yet.');
  const picks = found.map(([, a]) => a.map(() => h('input', { type: 'checkbox', checked: true })));
  const r = await dialog({
    title: `${plural(n, 'address', 'addresses')} found`, wide: true,
    body: ['Untick what should stay plain text.', h('div', { class: 'pick-list' }, found.flatMap(([i, a], k) => a.map((x, j) => h('label', {}, picks[k][j], h('span', {}, x.url), h('small', {}, i + 1)))))],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Make Links', value: 'ok', primary: true }],
  });
  const kept = found.map(([i, a], k) => [i, a.filter((_, j) => picks[k][j].checked)]).filter(([, a]) => a.length);
  if (!r || !kept.length) return;
  const { count } = await S.doc.run('link_addresses', { found: kept }, { pages: kept.map(([i]) => i) });
  toast(`${plural(count, 'link')} made.`);
});
const removeWeb = safely(async () => {
  const found = await each('Looking for web links', async (i) => (await linksOf(i)).filter((l) => l.to.kind === 'web'));
  if (!found) return;
  const n = found.reduce((k, [, a]) => k + a.length, 0);
  if (!n) return toast('There are no web links in this document.');
  if (!(await dialog({ title: `Remove ${plural(n, 'web link')}?`, body: 'The text stays as it is. Links to pages of this document stay too.', actions: [{ text: 'Cancel', value: '' }, { text: 'Remove', value: 'ok', danger: true }] }))) return;
  await S.doc.run('delete_web_links', { pages: found.map(([i]) => i) }, { pages: found.map(([i]) => i) });
  toast(`${plural(n, 'web link')} removed.`);
});
const showAll = safely(async () => {
  const found = await each('Looking for links', linksOf);
  if (!found) return;
  if (!found.length) return toast('There are no links in this document.');
  let jump = null;
  const list = h('div', { class: 'pick-list' }, found.flatMap(([i, links]) => links.map((l) => h('button', { type: 'button', onclick: () => { jump = [i, l]; list.closest('dialog').close(); } }, h('span', {}, say(l.to)), h('small', {}, `on page ${i + 1}`)))));
  const r = await dialog({ title: 'All links', wide: true, body: ['Click one to see it on its page.', list], actions: [{ text: 'Remove Web Links…', value: 'remove', apart: true }, { text: 'Close', value: '', primary: true }] });
  if (jump) { if (await setTool('link')) S.view.goTo(jump[0], jump[1].rect); } else if (r === 'remove') await removeWeb();
});

const g = 'Edit';
feature({ id: 'link-add', group: g, title: 'Link', text: 'Makes the selected text or an area into a link to a page or a web address.', icon: 'link', run: begin(false), on: () => S.tool === 'link' && !refs });
feature({ id: 'link-cross', group: g, title: 'Cross reference', text: 'Links the selected text or an area to a heading or bookmark.', icon: 'crossref', run: begin(true), on: () => S.tool === 'link' && !!refs });
feature({ id: 'link-find', group: g, title: 'Find addresses', text: 'Makes links from the web and mail addresses in the text.', icon: 'weblink', run: fromText });
feature({ id: 'link-list', group: g, title: 'All links', text: 'Lists every link in the document.', icon: 'list', run: showAll });
feature({ id: 'link-remove', group: g, title: 'Remove web links', text: 'Removes all links to web and mail addresses. The text stays.', icon: 'unlink', run: removeWeb });
