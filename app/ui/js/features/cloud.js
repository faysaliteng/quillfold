// Files in the cloud: connecting a service, looking through its folders, opening, saving back and saving copies.
// Nothing goes online before the person presses a button for it. What the services need lies in app/src/cloud.
import { feature, runFeature } from '../features.js';
import { call, openLink } from '../host.js';
import { withPassword } from '../doc.js';
import { addCommands } from '../ribbon.js';
import { S, settle } from '../tools.js';
import { $, CANCELLED, ask, button, dialog, emit, h, icon, plural, popupMenu, report, safely, toast } from '../ui.js';

let count = 0;
export const newJob = () => `job-${++count}`;
export const time = (t) => (t ? new Date(t).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }) : '');
const size = (n) => (n == null ? '' : n < 1e6 ? `${Math.max(1, Math.round(n / 1000))} KB` : `${(n / 1e6).toFixed(1)} MB`);

// ---- Work that takes a while: shown in the corner, while the window stays usable

/** Runs a command that can be watched and stopped. */
export async function transfer(title, cmd, args) {
  const job = newJob();
  const bar = h('progress', { 'aria-label': title });
  const text = h('small', {}, 'Starting…');
  const stop = button({ text: 'Stop', onclick: safely(async () => { stop.disabled = true; text.textContent = 'Stopping…'; await call('cloud_stop', { job }); }) });
  const row = h('div', { class: 'transfer', role: 'group', 'aria-label': title }, h('div', {}, h('span', {}, title), bar, text), stop);
  $('transfers').append(row);
  const look = setInterval(async () => {
    const p = await call('cloud_progress', { job }).catch(() => null);
    if (!p || stop.disabled) return;
    if (p.total) { bar.max = p.total; bar.value = Math.min(p.done, p.total); } else bar.removeAttribute('value');
    text.textContent = p.total && p.done >= p.total ? 'Finishing…' : p.total ? `${size(p.done)} of ${size(p.total)}` : p.say;
  }, 250);
  try {
    return await call(cmd, { ...args, job });
  } catch (e) {
    throw e.message === 'Stopped.' ? CANCELLED : e;
  } finally {
    clearInterval(look);
    row.remove();
  }
}

// ---- Opening and saving

async function openFrom(account, item) {
  const open = S.docs.find((d) => d.cloud?.account === account && d.cloud.id === item.id);
  if (open) return emit('show-doc', open);
  const got = await transfer(`Opening “${item.name}”`, 'cloud_fetch', { account, id: item.id });
  try {
    emit('new-doc', await withPassword('cloud_open', { ticket: got.ticket, path: got.name }));
  } catch (e) {
    await call('cloud_forget', { ticket: got.ticket });
    throw e;
  }
}

/** Saves a document to where it came from. Returns whether it is safe there. */
export async function saveBack(doc, over) {
  if (doc.saving) { toast('This document is still being saved.'); return false; }
  const { name, where } = doc.cloud;
  let r;
  doc.saving = transfer(`Saving “${name}” in ${where}`, 'cloud_save', { doc: doc.id, over });
  try { r = await doc.saving; } finally { doc.saving = null; }
  if (r.changed) return conflict(doc, r.changed);
  doc.cloud = r.cloud;
  await doc.stored(r.rev);
  toast(`Saved in ${where}.`);
  if (r.between) await tooLate(doc, r.between);
  return true;
}
const own = (name) => name.replace(/(\.pdf)?$/i, ' (my changes).pdf');
const who = (c) => [c.by ? `${c.by} saved it` : 'Somebody saved it', c.when && `on ${time(c.when)}`].filter(Boolean).join(' ');

async function conflict(doc, changed) {
  const { name, where } = doc.cloud;
  const r = await dialog({
    title: `“${name}” was changed by somebody else`, wide: 'cloud-ask',
    body: [`${who(changed)}, after you opened it. Nothing in ${where} has been replaced yet, and your changes are still here.`, 'Keep Both puts yours next to the other one, under a new name.'],
    actions: [{ text: 'Replace Theirs', value: 'over', danger: true, apart: true }, { text: 'Cancel', value: '' }, { text: 'Open Theirs', value: 'open' }, { text: 'Keep Both', value: 'both', primary: true }],
  });
  if (r === 'over') return saveBack(doc, changed.version);
  if (r === 'both') return copyTo(doc, doc.cloud, own(name), true);
  if (r === 'open') {
    const { account, id } = doc.cloud;
    const got = await transfer(`Opening “${name}”`, 'cloud_fetch', { account, id });
    emit('new-doc', await withPassword('cloud_open', { ticket: got.ticket, path: got.name }));
  }
  return false;
}
/** Some services cannot keep two people from saving at the same moment. Then this is told afterwards. */
async function tooLate(doc, b) {
  const { account, id, folder, name, where } = doc.cloud;
  const r = await dialog({
    title: 'Somebody else saved at the same moment', wide: 'cloud-ask',
    body: [`${who(b)}, just before yours arrived. Yours is in “${name}” now. Theirs is still in the list of older versions in ${where}.`],
    actions: [{ text: 'Leave It', value: '' }, { text: 'Keep Both', value: 'both', primary: true }],
  });
  if (r !== 'both') return;
  const kept = await transfer(`Saving the other version of “${name}”`, 'cloud_keep', { account, id, version: b.version, folder, name: name.replace(/(\.pdf)?$/i, ` (${b.by || 'other version'}).pdf`) });
  toast(`Both are kept. The other version is “${kept.name}”.`);
}
/** Puts the document into a folder as a new file. `adopt` says that it lives there from then on. */
async function copyTo(doc, { account, folder, where }, name, adopt, free = adopt) {
  if (!folder) throw new Error(`${where} does not say which folder this file is in. Open Cloud, choose a folder, and save a copy there.`);
  const r = await transfer(`Saving “${name}” in ${where}`, 'cloud_copy', { doc: doc.id, account, folder, name, adopt, free });
  if (r.taken) {
    const again = await dialog({ title: `“${r.taken}” is there already`, body: 'Quillfold does not replace it. It can put yours next to it, with a number behind the name.', actions: [{ text: 'Cancel', value: '' }, { text: 'Keep Both', value: 'both', primary: true }] });
    return again ? copyTo(doc, { account, folder, where }, name, adopt, true) : false;
  }
  if (r.cloud) { doc.cloud = r.cloud; await doc.stored(r.rev); }
  toast(`Saved in ${where} as “${r.cloud?.name ?? r.name}”.`);
  return true;
}

// ---- The window

/** What to do once, for people who register the program themselves. */
const SETUP = {
  microsoft: {
    page: 'https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade',
    steps: [
      'Open the page below, sign in, and choose New registration. Any name will do.',
      'For the account types, choose the entry with any organisation and personal Microsoft accounts.',
      ['Under Authentication, add the platform Mobile and desktop applications, with this return address:', 'http://localhost'],
      ['Under API permissions, add these delegated rights of Microsoft Graph:', 'Files.ReadWrite  offline_access  openid  profile'],
      ['For SharePoint, add these as well:', 'Files.ReadWrite.All  Sites.Read.All'],
      'On the overview page, copy the Application (client) ID into the field here. Do not make a secret: it is not needed.',
    ],
  },
  google: {
    secret: true,
    page: 'https://console.cloud.google.com/auth/clients',
    steps: [
      'Open the page below, sign in, and make a project. Any name will do.',
      'In its library of APIs, switch on the Google Drive API and the Google Picker API.',
      ['Under Data access, add this one right:', 'https://www.googleapis.com/auth/drive.file'],
      'Under Clients, create a client of the type Desktop app. It needs no return address.',
      'Copy the client ID and the client secret into the fields here. Google hands out a secret for desktop programs too. It stays in the key store of this computer.',
      'While the project is being tested, only the people on its list of test users can sign in, and Google asks them again every seven days.',
    ],
  },
  dropbox: {
    page: 'https://www.dropbox.com/developers/apps/create',
    steps: [
      'Open the page below, sign in, and create an app with scoped access and full access. Its name must not contain “Dropbox”.',
      'On its Settings page, allow public clients (Implicit Grant & PKCE).',
      ['Add both of these return addresses, exactly as they stand here:', 'http://localhost:47814/\nhttp://localhost:47815/'],
      ['Under Permissions, tick these rights and press Submit:', 'account_info.read  files.metadata.read  files.content.read  files.content.write'],
      'Copy the App key into the field here. The App secret is not needed.',
    ],
  },
  docusign: {
    page: 'https://admindemo.docusign.com/apps-and-keys',
    steps: [
      'Open the page below and sign in with a developer account of DocuSign, which costs nothing. Add an app. Any name will do.',
      'Where it asks whether the app can keep a client secret safe, choose No, and take Authorization Code Grant with PKCE.',
      ['Add both of these return addresses, exactly as they stand here:', 'http://localhost:47814/\nhttp://localhost:47815/'],
      'Copy the integration key into the field for the client ID here.',
      'With a developer account, documents are only for trying out and have no legal force. For real documents DocuSign has to look over the app first, and you need a paid account.',
    ],
  },
  esign: {
    secret: true,
    names: ['API key', 'API secret'],
    place: 'Region of your account',
    note: 'Foxit eSign has no sign-in for programs. It gives each account a key and a secret of its own, if the plan includes them.',
    page: 'https://developersguide.foxitesign.foxit.com/',
    steps: [
      'Sign in at Foxit eSign as an administrator, and open Settings, then API. This entry is only there if your plan includes the API.',
      'Fill in the form there to get an API key and an API secret.',
      'Copy both into the fields here, and choose the region of your account. The secret stays in the key store of this computer. Everybody who has it can send documents in your name.',
    ],
  },
  box: {
    secret: true,
    page: 'https://account.box.com/developers/console',
    steps: [
      'Open the page below, sign in, choose New App, and take the type User. Any name will do.',
      ['On its Configuration page, add this return address:', 'http://127.0.0.1/box'],
      'Tick the right to read and write all files and folders, and save the changes.',
      'Copy the client ID and the client secret into the fields here. The secret stays in the key store of this computer. Give it to nobody outside your firm.',
      'In a firm, an administrator of Box may have to allow the app first.',
    ],
  },
};
const ABOUT = {
  box: 'Files and folders that you can see in Box.',
  docusign: 'Send documents to people who sign them, with your own DocuSign account.',
  esign: 'Send documents to people who sign them, with your own Foxit eSign account.',
  dropbox: 'Files in your Dropbox, and folders that others share with you.',
  google: 'Files that you choose in Google Drive, and files that Quillfold puts there. Google shows Quillfold no others.',
  onedrive: 'Files in your OneDrive, with a personal, work or school account.',
  sharepoint: 'Libraries of your sites, with a work or school account.',
};

/** Official files, unchanged. See docs/TRADEMARKS.md. */
const LOGOS = { google: 'logos/google-drive.png', dropbox: 'logos/dropbox.svg' };

let place = null; // Where the person was when the window was closed: {account, path: [{id, name}]}

async function cloud() {
  let state = await call('cloud_state');
  let waiting = null; // The job that the window is waiting for.
  let turn = 0; // What comes back for a view that is no longer shown is dropped.
  const side = h('nav', { class: 'cloud-side', 'aria-label': 'Services' });
  const main = h('section', { class: 'cloud-main' });
  let after = null; // What happens once the window has closed.
  const leave = (then) => { after = then; main.closest('dialog').close(); };
  const accounts = (s) => state.accounts.filter((a) => a.service === s.id);
  const service = (id) => state.services.find((s) => s.id === id);

  function show(chosen, ...kids) {
    turn++;
    const row = (key, name, small, run, mark) => h('button', { type: 'button', 'aria-current': String(key === chosen), title: small || null, onclick: safely(run) }, h('span', {}, h('b', {}, name), small && h('small', {}, small)), mark);
    side.replaceChildren(
      ...(state.accounts.length ? [h('h3', {}, 'Connected'), ...state.accounts.map((a) => row(a.id, service(a.service).name, a.name, () => enter(a), a.asleep && icon('info')))] : []),
      h('h3', {}, state.accounts.length ? 'Connect another' : 'Connect'),
      ...state.services.map((s) => row(s.id, s.name, s.ready ? '' : 'Needs setting up', () => (s.ready ? offer(s) : setUp(s)))));
    main.replaceChildren(...kids.flat().filter(Boolean));
  }
  const again = async () => { state = await call('cloud_state'); };

  function start() {
    show(null, h('h3', {}, 'Your files in the cloud'), h('p', {}, 'Open PDFs from a service that you use, and save them back or put copies there. Or send them to people who sign them. Choose a service on the left.'), h('p', {}, 'Nothing goes online before you press a button for it, and only what you send yourself leaves this computer.'));
  }

  // -- Connecting
  const signIn = (s, text) => (s.app === 'microsoft'
    ? h('button', { type: 'button', class: 'ms', 'aria-label': 'Sign in with Microsoft', onclick: safely(() => connect(s)) }, h('img', { src: 'logos/ms-signin-light.svg', alt: '', class: 'by-day' }), h('img', { src: 'logos/ms-signin-dark.svg', alt: '', class: 'by-night' }))
    : button({ class: LOGOS[s.id] ? 'branded' : 'primary', text: [LOGOS[s.id] && h('img', { src: LOGOS[s.id], alt: '' }), text], onclick: safely(() => connect(s)) }));
  function offer(s) {
    show(s.id, h('h3', {}, s.name), h('p', {}, ABOUT[s.id]),
      h('p', {}, SETUP[s.app].place ? 'Quillfold signs in with the key and the secret from Set Up. They are kept in the key store of this computer.' : 'Your browser opens, and you sign in there. Quillfold never sees your password. The permission that it gets is kept in the key store of this computer.'),
      h('div', { class: 'row' }, signIn(s, `Connect ${s.name}…`), button({ text: 'Set up…', onclick: safely(() => setUp(s)) })));
  }
  async function connect(s, choose = false) {
    const job = newJob();
    show(s.id, h('h3', {}, s.name), h('p', { role: 'status' }, choose ? 'Choose your files in the browser. Quillfold waits for you.' : 'Sign in with your browser. Quillfold waits for you.'), h('progress', { 'aria-label': 'Waiting for the browser' }), h('div', { class: 'row' }, button({ text: 'Stop', onclick: safely(() => call('cloud_stop', { job })) })));
    const mine = turn;
    waiting = job;
    let got;
    try { got = await call('cloud_connect', { service: s.id, job, choose }); } catch (e) {
      if (mine === turn) { if (choose) await enter(state.accounts.find((a) => a.service === s.id)); else offer(s); }
      throw e.message === 'Stopped.' ? CANCELLED : e;
    } finally { waiting = null; }
    await again();
    if (choose) toast(got.chosen.length ? `Google Drive has opened ${plural(got.chosen.length, 'entry', 'entries')} for Quillfold.` : 'Nothing was chosen.');
    if (mine === turn) await enter(state.accounts.find((a) => a.id === got.account));
  }
  async function setUp(s) {
    const { page, steps, secret, note, names = ['Client ID', 'Client secret'], place: region = 'Kind of account' } = SETUP[s.app];
    const id = h('input', { type: 'text', value: s.client ?? '', 'aria-label': names[0], spellcheck: false, autocomplete: 'off', onkeydown: enterMeans(() => keep()) });
    const word = secret && h('input', { type: 'password', 'aria-label': names[1], placeholder: s.secret ? 'Kept. Type a new one to replace it.' : '', autocomplete: 'off', onkeydown: enterMeans(() => keep()) });
    const where = s.places.length > 0 && h('select', { 'aria-label': region }, s.places.map(([v, text]) => h('option', { value: v, selected: v === s.place }, text)));
    const keep = safely(async () => {
      if (!id.value.trim() && !s.client) throw new Error(`Enter the ${names[0].replace('Client', 'client')} first.`);
      await call('cloud_setup', { app: s.app, client: id.value, secret: word ? word.value : null, place: where ? where.value : null });
      await again();
      toast(id.value.trim() ? `${s.name} can be connected now.` : `The ${names[0].replace('Client', 'client')} is removed.`);
      const now = service(s.id);
      if (now.ready) offer(now); else await setUp(now);
    });
    show(s.id, h('h3', {}, `Set up ${s.name}`),
      h('p', {}, note ?? (s.built ? 'Quillfold brings its own registration along. You only need this if your firm wants its own.' : 'Quillfold has to be registered at this service once. This costs nothing, and you or your administrator can do it.')),
      h('ol', { class: 'steps' }, steps.map((t) => h('li', {}, [t].flat().map((x, i) => (i ? h('code', {}, x) : x))))),
      h('div', { class: 'row' }, button({ icon: 'weblinks', text: 'Open the Page…', onclick: safely(async () => { if (await dialog({ title: 'Open this page in your browser?', body: h('p', { class: 'address' }, page), actions: [{ text: 'Cancel', value: '' }, { text: 'Open', value: 'ok', primary: true }] })) await openLink(page); }) })),
      h('label', { class: 'field' }, names[0], id),
      word && h('label', { class: 'field' }, names[1], word),
      where && h('label', { class: 'field' }, region, where),
      h('div', { class: 'row' }, button({ class: 'primary', text: 'Save', onclick: keep }), s.ready && button({ text: 'Back', onclick: () => offer(s) })));
  }

  // -- Looking around
  /** In a field, Enter means what belongs to it, and not the button that closes the window. */
  const enterMeans = (run) => (e) => { if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); run(); } };
  async function enter(a, path = [], found = null) {
    const s = service(a.service);
    if (s.signs) return desk(a, s);
    const folder = path.at(-1) ?? null;
    const list = h('div', { class: 'cloud-list', role: 'list' });
    const more = h('div', { class: 'row' });
    const say = h('p', { class: 'small', role: 'status' }, 'Looking…');
    const search = h('input', { type: 'search', value: found ?? '', placeholder: s.id === 'sharepoint' && !path.some((p) => !p.id.startsWith('site:')) ? 'Search sites' : 'Search', 'aria-label': `Search ${s.name}`, onkeydown: enterMeans(() => go()) });
    const go = safely(() => enter(a, path, search.value.trim() || null));
    const crumbs = h('div', { class: 'crumbs' }, [{ name: s.name }, ...path].map((p, i) => [i > 0 && h('span', {}, '›'), button({ text: p.name, onclick: safely(() => enter(a, path.slice(0, i))) })]), found && [h('span', {}, '›'), h('span', {}, `“${found}”`)]);
    const copy = h('div', { class: 'cloud-copy row', hidden: true });
    show(a.id,
      h('div', { class: 'cloud-head' }, crumbs, button({ icon: 'more', label: `${s.name}: more`, onclick: (e) => popupMenu(e.currentTarget, [{ text: 'Look again', run: () => enter(a, path, found).catch(report) }, { text: 'Disconnect…', run: safely(() => disconnect(a, s)) }]) })),
      h('div', { class: 'row cloud-find' }, search, button({ icon: 'find', label: 'Search', onclick: go }), s.id === 'google' && button({ text: 'Choose in Google Drive…', title: 'Opens Google’s own page in your browser. Quillfold sees only what you choose there.', onclick: safely(() => connect(s, true)) })), list, say, more, copy);
    const mine = turn;
    place = { account: a.id, path };
    let others = 0;
    const load = async (next) => {
      const job = newJob();
      waiting = job;
      let l;
      try {
        l = await call(found ? 'cloud_search' : 'cloud_list', { account: a.id, folder: folder?.id ?? null, text: found ?? '', next: next ?? null, job });
      } catch (e) {
        if (mine !== turn) return;
        await again();
        const now = state.accounts.find((x) => x.id === a.id);
        if (now?.asleep) return void show(a.id, h('h3', {}, s.name), h('p', {}, `${s.name} asks you to sign in again. Open documents are not lost.`), h('div', { class: 'row' }, signIn(s, 'Sign In Again…'), button({ text: 'Disconnect…', onclick: safely(() => disconnect(a, s)) })));
        say.textContent = e.message;
        more.replaceChildren(button({ text: 'Try Again', onclick: safely(() => enter(a, path, found)) }));
        return;
      } finally { if (waiting === job) waiting = null; }
      if (mine !== turn) return;
      others += l.others;
      list.append(...l.items.map((i) => entry(a, s, path, i)));
      const left = others && !found ? `${plural(others, 'other file is', 'other files are')} not shown, because Quillfold opens PDFs.` : '';
      say.textContent = !list.childElementCount && !l.next ? [found ? 'Nothing was found.' : !folder && s.id === 'sharepoint' ? 'You follow no sites. Search for one by its name.' : !folder && s.id === 'google' ? 'Google shows Quillfold only files that you have chosen for it. Press Choose in Google Drive.' : 'There is no PDF and no folder here.', left].filter(Boolean).join(' ') : left;
      more.replaceChildren(l.next ? button({ text: 'Show More', onclick: safely(() => { more.replaceChildren(); return load(l.next); }) }) : '');
      if (l.here && !found && S.doc && !copy.childElementCount) offerCopy(copy, a, s, l.here, folder?.name ?? s.name);
    };
    await load();
  }
  /** A signing service has no folders. What it does stands in the Share tab. */
  function desk(a, s) {
    place = { account: a.id, path: [] };
    const go = (id) => safely(() => leave(() => runFeature(id)));
    show(a.id, h('h3', {}, s.name), h('p', {}, `Connected as ${a.name}.`), h('p', {}, 'You find this in the Share tab as well:'),
      h('div', { class: 'row' }, S.doc && button({ class: 'primary', text: 'Send for Signature…', onclick: go('sign-send') }), button({ text: 'Sent for Signature', onclick: go('sign-sent') })),
      h('div', { class: 'row' }, button({ text: 'Disconnect…', onclick: safely(() => disconnect(a, s)) })),
      a.asleep && h('p', {}, `${s.name} asks you to sign in again.`), a.asleep && h('div', { class: 'row' }, signIn(s, 'Sign In Again…')));
  }
  const entry = (a, s, path, i) => h('div', { role: 'listitem', class: 'cloud-row' },
    h('button', { type: 'button', title: i.name, onclick: safely(() => (i.folder ? enter(a, [...path, { id: i.id, name: i.name }]) : leave(() => openFrom(a.id, i)))) },
      icon(i.folder ? 'open' : 'file'), h('span', {}, i.name), i.locked != null && h('span', { class: 'badge', title: i.locked ? `Checked out by ${i.locked}` : 'Checked out' }, icon('lock')),
      !i.folder && h('small', {}, [time(i.changed), i.by, size(i.size)].filter(Boolean).join(' · '))),
    s.id === 'sharepoint' && !i.folder && button({ icon: 'more', label: `More for ${i.name}`, onclick: (e) => popupMenu(e.currentTarget, checks(a, path, i)) }));
  const checks = (a, path, i) => {
    const run = (way, said, comment) => safely(async () => {
      await transfer(`${said} “${i.name}”`, 'cloud_check', { account: a.id, id: i.id, way, comment: comment ? await comment() : '' });
      await enter(a, path);
    });
    return i.locked == null
      ? [{ text: 'Check out', run: run('out', 'Checking out') }]
      : [{ text: 'Check in…', run: run('in', 'Checking in', () => ask({ title: `Check in “${i.name}”`, label: 'What has changed (you may leave this empty)', ok: 'Check In' })) }, { text: 'Undo check-out', run: run('undo', 'Undoing the check-out of') }];
  };
  function offerCopy(copy, a, s, here, where) {
    const { doc } = S;
    const name = h('input', { type: 'text', value: doc.info.name, 'aria-label': 'Name of the copy', onkeydown: enterMeans(() => go()) });
    const go = safely(async () => {
      if (!name.value.trim()) throw new Error('Type a name first.');
      const wanted = /\.pdf$/i.test(name.value.trim()) ? name.value.trim() : `${name.value.trim()}.pdf`;
      leave(async () => { if (await settle()) await doc.last; await copyTo(doc, { account: a.id, folder: here, where: s.name }, wanted, !doc.info.path && !doc.cloud, false); });
    });
    copy.replaceChildren(name, button({ class: 'primary', text: 'Save a Copy Here', title: `Puts the open document into ${where}`, onclick: go }));
    copy.hidden = false;
  }
  async function disconnect(a, s) {
    const using = S.docs.filter((d) => d.cloud?.account === a.id).length;
    const r = await dialog({ title: `Disconnect ${s.name}?`, body: [`Quillfold forgets the permission for ${a.name}. ${s.signs ? 'What was sent' : 'Your files'} in ${s.name} ${s.signs ? 'goes on' : 'stay'} as ${s.signs ? 'it is' : 'they are'}.`, using > 0 && `${plural(using, 'open document')} can then only be saved on this computer, until you connect again.`].filter(Boolean), actions: [{ text: 'Cancel', value: '' }, { text: 'Disconnect', value: 'ok', danger: true }] });
    if (!r) return;
    await call('cloud_disconnect', { account: a.id });
    place = null;
    await again();
    start();
    toast(`${s.name} is disconnected.`);
  }

  const known = state.accounts.find((a) => a.id === place?.account);
  start();
  const closed = dialog({ title: 'Cloud', wide: 'cloud-box', body: h('div', { class: 'cloud' }, side, main), actions: [{ text: 'Close', value: '' }], setup: () => { if (known) enter(known, place.path).catch(report); } });
  await closed;
  turn++;
  if (waiting) call('cloud_stop', { job: waiting }).catch(() => {});
  if (after) await after();
}

feature({ id: 'cloud', group: 'Share', title: 'Cloud', text: 'Connect OneDrive, SharePoint, Google Drive, Dropbox, Box, DocuSign and Foxit eSign. Open PDFs from there and save them back.', icon: 'clouds', run: cloud, always: true });
addCommands({
  'cloud-save': { icon: 'cloudsave', label: 'Save back', title: 'Save the document to the service it came from', off: () => !S.doc?.cloud, run: safely(async () => { const { doc } = S; if (!(await settle())) return; await doc.last; await saveBack(doc); }) },
});
