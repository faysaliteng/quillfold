// A chosen picture opens in another app. Each time it is saved there, it changes in the document, as one step.
import { chooseLater, chosen, hooks, pick } from '../arrange.js';
import { call, pickApp } from '../host.js';
import { editor } from '../rich.js';
import { S, refreshBar } from '../tools.js';
import { button, h, icon, isMac, plural, popupMenu, prefs, report, safely, toast } from '../ui.js';

/** Pictures that are open elsewhere: {doc, page, rect, marks, copy}. A picture is known by its marks, whatever happens to its place and number. */
let open = [];
let timer = null;

async function start(app) {
  const [item] = chosen('image');
  if (!item) return;
  const { doc } = S;
  const { page } = pick;
  await doc.last;
  const r = await call('edit_outside', { doc: doc.id, page: doc.pages.indexOf(page), id: item.id, with: app });
  const o = { doc, page, rect: item.rect, marks: [r.mark], copy: r.path, rev: doc.info.rev };
  // The same picture may be on the page more than once.
  o.twins = (await call('find_picture', { doc: doc.id, page: doc.pages.indexOf(page), marks: o.marks, near: o.rect })).length;
  open.push(o);
  timer ??= setInterval(look, 1000);
  refreshBar();
  toast('The picture opens in the other app. Save it there under the same name, and it changes here.');
}
async function stop(list = open) {
  open = open.filter((o) => !list.includes(o));
  if (!open.length) { clearInterval(timer); timer = null; }
  refreshBar();
  for (const o of list) if (S.docs.includes(o.doc)) await call('end_outside', { doc: o.doc.id, copy: o.copy });
}
hooks.openOutside = (app) => start(app ?? prefs.get('picture-app', null)?.path);

/** Which picture of the page it is by now, or null. Looked up after each change, so that it is not mixed up with one that looks the same. */
async function which(o) {
  await o.doc.last;
  const { rev } = o.doc.info;
  const i = o.doc.pages.indexOf(o.page);
  if (i < 0) return null;
  const ids = await call('find_picture', { doc: o.doc.id, page: i, marks: o.marks, near: o.rect });
  const now = (await o.doc.get('objects', i)).find((x) => x.id === ids[0]);
  if (!now || o.doc.info.rev !== rev) return now ? which(o) : null;
  const still = ['x', 'y', 'w', 'h'].every((k) => Math.abs(now.rect[k] - o.rect[k]) < 1);
  // One of several is gone, and none is where this one was: it was this one.
  if (!still && ids.length < o.twins) return null;
  Object.assign(o, { rect: now.rect, twins: ids.length });
  return { i, id: now.id };
}
let looking = false;
async function look() {
  if (looking) return;
  looking = true;
  try {
    for (const o of [...open]) {
      if (!S.docs.includes(o.doc)) { await stop([o]); continue; }
      if (o.rev !== o.doc.info.rev) { o.rev = o.doc.info.rev; await which(o); }
      const is = await call('look_outside', { doc: o.doc.id, copy: o.copy });
      if (is === 'bad') toast('What the other app has saved is not a PNG or JPEG picture, so it was not used.', 'error');
      if (is === 'new') o.fresh = true;
      // Text that is being typed is not disturbed. The picture comes after that.
      if (o.fresh && !(o.doc === S.doc && (editor || hooks.busy()))) { o.fresh = false; await take(o); }
    }
  } catch (e) { report(e); } finally { looking = false; }
}
async function take(o) {
  const at = await which(o);
  if (!at) {
    toast('The picture is no longer in the document, so what was saved in the other app was not used.', 'error');
    return stop([o]);
  }
  const { i, id } = at;
  if (pick?.page === o.page) chooseLater(o.page, pick.items.map((p) => ({ kind: p.kind, rect: p.rect })));
  const r = await o.doc.run('replace_picture', { page: i, id, copy: o.copy }, { pages: [i] });
  if (!o.marks.includes(r.mark)) o.marks.push(r.mark);
  o.rect = (await o.doc.get('objects', i)).find((x) => x.id === id)?.rect ?? o.rect;
  o.rev = o.doc.info.rev;
  toast('The picture was taken over from the other app.');
}

const nameOf = (path) => path.split(/[\\/]/).pop().replace(/\.(app|exe)$/i, '');
const choose = async () => {
  const path = await pickApp();
  if (!path) return;
  prefs.set('picture-app', { path, name: nameOf(path) });
  refreshBar();
  await start(path);
};
hooks.outsideMenu = (el) => {
  const last = prefs.get('picture-app', null);
  popupMenu(el, [
    { text: `The usual app for pictures${isMac ? ' on this Mac' : ''}`, run: safely(() => { prefs.set('picture-app', null); return start(null); }) },
    last && { text: last.name, run: safely(() => start(last.path)) }, null,
    { text: 'Choose an app…', run: safely(choose) },
  ].filter((i, n) => i || n === 2));
};
/** For the panel of a picture. */
hooks.outside = () => {
  const mine = open.filter((o) => o.doc === S.doc);
  const last = prefs.get('picture-app', null);
  const menu = button({ class: 'fill', text: last ? `Edit in ${last.name}` : 'Edit in another app', icon: 'outside', title: 'Opens the picture in another app and takes over what is saved there', onclick: (e) => hooks.outsideMenu(e.currentTarget) });
  menu.setAttribute('aria-haspopup', 'menu');
  menu.append(icon('down'));
  return [menu, mine.length && h('p', { class: 'small' }, `${plural(mine.length, 'picture')} of this document ${mine.length === 1 ? 'is' : 'are'} open in another app. Save there, and it changes here.`),
    mine.length && button({ class: 'fill', text: 'Stop waiting', onclick: safely(() => stop(mine)) })];
};
