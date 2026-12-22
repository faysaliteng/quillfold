// Certificate signatures, digital IDs, permissions, private data and the safety check.
import { makeBox } from '../box.js';
import { feature } from '../features.js';
import { call, pickFiles, pickSave } from '../host.js';
import { mark } from '../redact.js';
import { S, css, floatAt, setTool, setUnfinished } from '../tools.js';
import { CANCELLED, ask, askForm, button, clamp, dialog, fileName, h, icon, plural, prefs, progress, report, safely, toast } from '../ui.js';

const GROUP = 'Protect and sign';
const day = (t) => new Date(t * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' });
const base = () => S.doc.info.name.replace(/\.pdf$/i, '');
const ending = (path, end) => (new RegExp(`\\${end}$`, 'i').test(path) ? path : path + end);
async function saveAs(kind, name, end) {
  const path = await pickSave(kind, name + end);
  if (!path) throw CANCELLED;
  return ending(path, end);
}
/** Says at the start what would be refused at the end. */
function needChanges() {
  if (S.doc.info.restricted) throw new Error("The author has protected this file against changes. Open it with the owner's password to do this.");
}
async function pickOne(kind) {
  const [path] = await pickFiles(kind);
  if (!path) throw CANCELLED;
  return path;
}

// ---- Digital IDs. Only the place of the file and its certificate are remembered, never a password or a key.

const ids = () => prefs.get('ids', []);
function keepId(path, { person, data }) {
  const id = { path, data, name: person.name, issuer: person.self_signed ? '' : person.issuer, to: person.to };
  prefs.set('ids', [id, ...ids().filter((i) => i.path !== path)].slice(0, 20));
  return id;
}
/** Asks for the password of a digital ID until it is right. It is handed on and not kept. */
async function withSecret(name, ok, run) {
  for (let note = 'It is used once and not stored.'; ; note = 'That password is not right. Try again.') {
    const secret = await ask({ title: `Password of “${name}”`, type: 'password', label: 'Password of the digital ID', ok, note });
    try { return await run(secret); } catch (e) {
      if (!e.message.includes('password of the digital ID is not right')) throw e;
    }
  }
}
async function addId() {
  const path = await pickOne('id');
  return keepId(path, await withSecret(fileName(path), 'Add', (secret) => call('id_read', { id: path, secret })));
}
async function makeId() {
  const v = await askForm({
    title: 'Make a digital ID',
    note: 'A digital ID lets you sign documents with a certificate. One that you make yourself is not confirmed by anybody: others see that a signature fits the document, but have to ask you whether the certificate is really yours.',
    fields: [
      { id: 'name', label: 'Name' },
      { id: 'organisation', label: 'Organisation (optional)' },
      { id: 'email', label: 'Email (optional)' },
      { id: 'years', label: 'Valid for years', type: 'number', value: 5, min: 1, max: 30, step: 1 },
      { id: 'curve', label: 'Kind of key', type: 'select', value: 'rsa', options: [['rsa', 'RSA, 3072 bits'], ['ec', 'Elliptic curve P-256']], note: 'RSA works in every program. Elliptic curves make smaller signatures, which some older programs cannot check.' },
      { id: 'one', label: 'New password', type: 'password' },
      { id: 'two', label: 'The same password again', type: 'password' },
    ],
    extra: h('p', { class: 'small' }, 'The password has at least 6 characters, and is needed every time you sign. If it is lost, the digital ID cannot be used any more.'),
    ok: 'Choose Where to Save…',
    check: (f) => (!f.name.trim() ? 'Type the name that the digital ID is for.' : [f.name, f.organisation].some((t) => [...t.trim()].length > 64) ? 'Names can have at most 64 characters.' : f.email.trim() && !/^[!-~]+@[!-~]+$/.test(f.email.trim()) ? 'The email address does not look right.' : !(f.years >= 1) ? 'Type for how many years it is valid.' : f.one.length < 6 ? 'Choose a password with at least 6 characters.' : f.one !== f.two && 'The two passwords are not the same.'),
  });
  const to = await saveAs('newid', v.name.trim().replace(/[\\/:*?"<>|]/g, ' '), '.p12');
  const about = { name: v.name, organisation: v.organisation, email: v.email, years: v.years, curve: v.curve === 'ec' };
  const id = keepId(to, await call('id_make', { about, secret: v.one, to }));
  toast(`Digital ID saved as ${fileName(to)}. Keep a copy of that file in a safe place.`);
  return id;
}
const idText = (i) => h('span', { class: 'id-text' }, h('b', {}, i.name), h('small', {}, `${i.issuer ? `Issued by ${i.issuer}` : 'Self-signed'}, ${i.to * 1000 < Date.now() ? 'expired on' : 'valid until'} ${day(i.to)}`), h('small', {}, i.path));

/** Lets the person choose one of their digital IDs. `making` offers to make one too. */
async function chooseId(title, why, making) {
  let picked = null;
  const list = h('div', { class: 'choices' }, ids().map((i) => h('button', { type: 'button', onclick: () => { picked = i; list.closest('dialog').close(); } }, icon('idcard'), idText(i))));
  const r = await dialog({
    title, wide: true,
    body: [...(why && !ids().length ? [why] : []), ids().length ? list : making ? 'You may have one from your work, your bank or a certificate authority. You can also make one yourself.' : ''].filter(Boolean),
    actions: [making && { text: 'Make a New One…', value: 'new', apart: true }, { text: 'Cancel', value: '' }, { text: 'Use a File…', value: 'add', primary: !ids().length }].filter(Boolean),
  });
  if (r === 'new') return makeId();
  // To open a file, the password is asked for right away, so it is enough to do that once.
  if (r === 'add') return making ? addId() : { path: await pickOne('id'), unread: true };
  if (!picked) throw CANCELLED;
  return picked;
}

/** Runs a command on a file that is encrypted for chosen people. */
export async function withId(cmd, args) {
  const id = await chooseId('Open with which digital ID?', `“${fileName(args.path)}” is encrypted for chosen people. It opens with the digital ID of one of them: a file that ends in .p12 or .pfx.`);
  return withSecret(id.name ?? fileName(id.path), 'Open', async (secret) => {
    const info = await call(cmd, { ...args, id: id.path, secret });
    if (id.unread) keepId(id.path, await call('id_read', { id: id.path, secret }));
    return info;
  });
}

export const trusted = () => prefs.get('trusted', []);
function trust(c) { prefs.set('trusted', [c, ...trusted().filter((t) => t.data !== c.data)]); }
const distrust = (data) => prefs.set('trusted', trusted().filter((t) => t.data !== data));
async function confirmTrust(c) {
  const r = await dialog({
    title: `Trust the certificate of “${c.person.name}”?`, wide: true,
    body: [
      'Signatures made with it are then shown as trusted on this computer. Anybody can make a certificate with any name, so first compare this fingerprint with its owner, for example on the phone:',
      h('p', { class: 'fingerprint' }, c.print),
      `${c.person.self_signed ? 'Self-signed' : `Issued by ${c.person.issuer}`}. ${c.person.method}. Valid from ${day(c.person.from)} to ${day(c.person.to)}.`,
    ],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Trust It', value: 'ok', primary: true }],
  });
  if (r) trust({ data: c.data, print: c.print, name: c.person.name, issuer: c.person.self_signed ? '' : c.person.issuer, to: c.person.to });
  return !!r;
}

async function manageIds() {
  const box = h('div', { class: 'report' });
  const act = (run) => safely(async () => { await run(); fill(); });
  const row = (text, extra, drop) => h('div', { class: 'find-row' }, icon('idcard'), h('div', {}, text, extra), button({ icon: 'trash', label: 'Take off the list', onclick: act(drop) }));
  const hand = (i) => button({ text: 'Save certificate for others…', onclick: act(async () => {
    const to = await saveAs('cer', i.name.replace(/[\\/:*?"<>|]/g, ' '), '.cer');
    await call('certificate_save', { data: i.data, to });
    toast(`Saved as ${fileName(to)}. Others can use it to check your signatures and to encrypt files for you. It does not hold your key.`);
  }) });
  const fill = () => box.replaceChildren(
    h('h3', {}, 'Your digital IDs'),
    ...(ids().length ? ids().map((i) => row(idText(i), i.data && hand(i), () => prefs.set('ids', ids().filter((x) => x.path !== i.path)))) : [h('p', { class: 'small' }, 'None yet.')]),
    h('div', { class: 'row' }, button({ text: 'Add from a file…', onclick: act(addId) }), button({ text: 'Make a new one…', onclick: act(makeId) })),
    h('h3', {}, 'Certificates of others that you trust'),
    ...(trusted().length ? trusted().map((t) => row(idText({ ...t, path: '' }), h('p', { class: 'fingerprint' }, t.print), () => distrust(t.data))) : [h('p', { class: 'small' }, 'None yet. You can also add the certificate of a signer while you check signatures.')]),
    h('div', { class: 'row' }, button({ text: 'Add a certificate…', onclick: act(async () => confirmTrust(await call('certificate_read', { from: await pickOne('certificate') }))) })),
  );
  fill();
  await dialog({ title: 'Digital IDs and certificates', wide: true, body: [box, h('p', { class: 'small' }, 'Only the place and the certificate of each digital ID are remembered, never a password or a private key. Taking something off a list does not delete any file.')], actions: [{ text: 'Done', value: '', primary: true }] });
}

// ---- Signing

/** The signature that was drawn with the Sign tool, as a PNG. */
async function drawn() {
  const s = prefs.get('signature');
  if (s.image) return s.image.split(',')[1];
  const k = Math.min(4, 1200 / s.w);
  const c = h('canvas', { width: Math.ceil((s.w + 8) * k), height: Math.ceil((s.h + 8) * k) });
  const ctx = c.getContext('2d');
  Object.assign(ctx, { lineWidth: 2.5 * k, lineCap: 'round', lineJoin: 'round', strokeStyle: css([20, 30, 90]) });
  for (const l of s.strokes) {
    ctx.beginPath();
    l.forEach(([x, y], i) => ctx[i ? 'lineTo' : 'moveTo']((x + 4) * k, (y + 4) * k));
    ctx.stroke();
  }
  return c.toDataURL('image/png').split(',')[1];
}
const serverField = (more) => ({ id: 'server', label: 'Address of the time stamp server', placeholder: 'https://', value: prefs.get('stamp-server', ''), ...more });
const badServer = (s) => !/^https?:\/\/[^\s/]/i.test(s.trim()) && 'Type the address of the server. It starts with https:// or http://.';

/** Asks how to sign. Returns the options for the engine, where the signature goes, and its picture. */
async function signOptions(certify, anywhere) {
  const empty = await call('signature_fields', { doc: S.doc.id });
  const [last, hasDrawn] = [prefs.get('sign-last', {}), !!prefs.get('signature')];
  const shows = (v) => v.where !== 'none';
  const v = await askForm({
    title: certify ? 'Certify this document' : 'Sign with a certificate',
    note: certify ? 'Certifying is a signature that also says which later changes you allow. It has to be the first signature in a document.' : 'The signature shows whether the document was changed later, and whose certificate was used.',
    fields: [
      certify && { id: 'certify', label: 'Allowed after this', type: 'select', value: '2', options: [['1', 'No changes'], ['2', 'Filling in forms'], ['3', 'Filling in forms, comments and new signatures']], note: 'If only filling in forms is allowed, others can still sign in empty signature fields that are there already.' },
      { id: 'where', label: 'Where it shows', type: 'select', value: empty.length ? 'field:0' : 'page', options: [...empty.map((f, i) => [`field:${i}`, `In the field “${f.name}”${f.at ? `, page ${f.at[0] + 1}` : ''}`]), ...(anywhere ? [['page', 'On the page, where I put it'], ['none', 'Nowhere (invisible signature)']] : [])] },
      { id: 'picture', label: 'Picture', type: 'select', value: 'none', options: [['none', 'No picture'], hasDrawn && ['drawn', 'My drawn signature'], ['file', 'From a file…']].filter(Boolean), when: shows },
      { id: 'text', label: 'Show the name, date and reason beside the picture', type: 'check', value: true, when: (f) => shows(f) && f.picture !== 'none' },
      { id: 'reason', label: 'Reason (optional)', value: '' },
      { id: 'place', label: 'Place (optional)', value: last.place },
      { id: 'contact', label: 'Contact (optional)', value: '', note: 'Kept in the signature for others to read. It is not shown on the page.' },
      { id: 'stamp', label: 'Add a time stamp from a server', type: 'check', note: 'Proves when the document was signed. The server gets a check number of the signature, not the document. Nothing else in this tool uses the network.' },
      serverField({ when: (f) => f.stamp }),
      { id: 'older', label: 'Old format, for programs from before 2010', type: 'check' },
    ].filter(Boolean),
    ok: 'Continue',
    check: (f) => f.stamp && badServer(f.server),
  });
  prefs.set('sign-last', { place: v.place });
  if (v.stamp) prefs.set('stamp-server', v.server.trim());
  const options = { reason: v.reason, place: v.place, contact: v.contact, only_picture: !v.text, older: v.older, stamp: v.stamp ? v.server.trim() : null, certify: certify ? +v.certify : null };
  const picture = {};
  if (shows(v) && v.picture === 'file') picture.picture = await pickOne('picture');
  if (shows(v) && v.picture === 'drawn') picture.drawn = await drawn();
  if (v.where.startsWith('field:')) options.field = empty[+v.where.slice(6)].name;
  return { options, picture, place: v.where === 'page' };
}

/** Lets the person put the signature on a page. Resolves with the page and the place. */
function placeIt(name, options, picture) {
  return new Promise((resolve, reject) => {
    const { pv, x, y } = S.view.middle();
    const [w, hh] = [Math.min(210, pv.page.w * 0.7), Math.min(64, pv.page.h * 0.3)];
    let at = { x: clamp(x - w / 2, 0, pv.page.w - w), y: clamp(y - hh / 2, 0, pv.page.h - hh), w, h: hh };
    const { doc } = S;
    const img = h('img', { alt: '', draggable: false });
    let closeBar;
    const look = async () => { img.src = `data:image/png;base64,${await call('signature_look', { doc: doc.id, name, options, ...picture, w: at.w, h: at.h })}`; };
    const close = () => { box.remove(); closeBar(); setUnfinished(null); };
    const cancel = () => { close(); reject(CANCELLED); };
    const put = () => { close(); resolve([pv.i, at]); };
    const bar = () => floatAt(pv, at, h('div', { class: 'selection-bar' }, button({ icon: 'check', text: 'Sign here', class: 'primary', onclick: put }), button({ text: 'Cancel', onclick: cancel })), true);
    const box = makeBox(pv, at, {
      class: 'signature', label: 'Signature. Arrow keys move it, Enter signs here.', title: 'Drag to move. Pull a corner to resize; hold Shift to change the shape.', resize: true, inside: true, min: 20,
      open: (e) => { if (!e) put(); }, remove: cancel,
      follow: (to) => { at = to; },
      // The last step with the arrow keys is reported a moment later, when it may be signed already.
      move: async () => { if (!box.isConnected) return; closeBar(); closeBar = bar(); await look(); },
    });
    box.prepend(img);
    pv.live.append(box);
    closeBar = bar();
    look().catch((e) => { close(); reject(e); });
    // Choosing another tool drops a signature that was not placed.
    setUnfinished(async () => { cancel(); return true; });
    box.focus({ preventScroll: true });
  });
}

async function sign(certify) {
  const { doc } = S;
  // Says at the start what would fail at the end.
  const anywhere = await call('may_sign', { doc: doc.id });
  if (certify && doc.info.signed) throw new Error('This document is signed already. Only the first signature can certify it. Use “Sign with certificate” instead.');
  const id = await chooseId('Sign with which digital ID?', 'To sign with a certificate, you need a digital ID: a file that ends in .p12 or .pfx.', true);
  const { options, picture, place } = await signOptions(certify, anywhere);
  if (place) {
    if (!(await setTool('select'))) return;
    toast('Drag the signature into place, then choose “Sign here”.');
    options.at = await placeIt(id.name, options, picture);
  }
  const to = await saveAs('pdf', `${base()} signed`, '.pdf');
  await withSecret(id.name, 'Sign', (secret) => doc.seal('sign', { id: id.path, secret, options, ...picture, to }));
  toast(`Signed and saved as ${fileName(to)}. That file is open now.`);
}

async function stampIt() {
  needChanges();
  if ((await call('protection', { doc: S.doc.id })).people) throw new Error('This document is encrypted for chosen people. Such files cannot get a time stamp here.');
  const v = await askForm({
    title: 'Add a time stamp', wide: false,
    note: 'A time stamp server confirms that this version of the document exists now. It does not say who made it. The server gets a check number of the file, not the document itself.',
    fields: [serverField()],
    ok: 'Choose Where to Save…',
    check: (f) => badServer(f.server),
  });
  prefs.set('stamp-server', v.server.trim());
  const to = await saveAs('pdf', `${base()} stamped`, '.pdf');
  await S.doc.seal('time_stamp', { server: v.server.trim(), to });
  toast(`Time stamp added and saved as ${fileName(to)}. That file is open now.`);
}

// ---- Checking signatures

export const VERDICTS = { whole: 'Unchanged', later: 'Added to later', changed: 'Changed', bad: 'Not valid', unknown: 'Could not be checked' };
export const intact = (s) => s.state === 'whole' || s.state === 'later';
export const known = (s) => s.trust === 'own' || s.trust === 'system';
export const tone = (s) => (s.state === 'bad' || s.state === 'changed' ? 'bad' : intact(s) && known(s) ? 'good' : 'warn');

async function checkSignatures() {
  const { doc } = S;
  const box = h('div', { class: 'report' });
  const summary = h('p');
  const act = (run) => safely(async () => { await run(); await fill(); });
  const fill = async () => {
    const all = await call('signatures', { doc: doc.id, trusted: trusted().map((t) => t.data) });
    const [n, wrong] = [all.length, all.filter((s) => tone(s) === 'bad').length];
    const one = n === 1;
    summary.textContent = !n ? 'This document has no certificate signatures. A drawn or pasted picture of a signature is not one, and cannot be checked.'
      : `${plural(n, 'signature')}. ${
        wrong ? `${one ? 'It has' : wrong === n ? 'All have' : `${wrong} of them ${wrong === 1 ? 'has' : 'have'}`} a problem.`
          : all.some((s) => s.state === 'unknown') ? `${one ? 'It' : 'Not every one'} could ${one ? 'not ' : ''}be checked.`
            : all.every((s) => tone(s) === 'good') ? 'No problem was found.'
              : `What was signed is unchanged, but ${one ? 'the name of the signer is not confirmed' : 'not every signer’s name is confirmed'}.`}`;
    box.hidden = !all.length;
    box.replaceChildren(...all.map((s) => h('article', { class: tone(s) },
      h('h4', {}, s.stamp ? `Time stamp${s.person ? ` from ${s.person.name}` : ''}` : s.person?.name ?? 'Unknown signer'),
      h('p', {}, h('span', { class: 'verdict' }, `${VERDICTS[s.state]}${intact(s) && !known(s) && !s.stamp ? ', name not confirmed' : ''}. `), s.headline),
      h('ul', {}, s.facts.map((f) => h('li', {}, f))),
      h('div', { class: 'row' },
        s.at && button({ text: `Show on page ${s.at[0] + 1}`, onclick: () => { box.closest('dialog').close(); S.view.goTo(...s.at); } }),
        s.data && !trusted().some((t) => t.data === s.data) && button({ text: 'Trust this certificate…', onclick: act(() => confirmTrust(s)) }),
        s.data && trusted().some((t) => t.data === s.data) && button({ text: 'Stop trusting it', onclick: act(() => distrust(s.data)) }),
        s.covers && s.state !== 'whole' && button({ text: 'Save the signed version…', onclick: safely(async () => {
          const to = await saveAs('pdf', `${base()} as signed`, '.pdf');
          await call('signed_version', { doc: doc.id, field: s.field, to });
          toast(`Saved as ${fileName(to)}.`);
        }) })),
    )));
  };
  await fill();
  await dialog({ title: 'Signatures', wide: true, body: [summary, box, h('p', { class: 'small', hidden: box.hidden }, 'Nothing was asked over the network, so a certificate that was withdrawn is not noticed.')], actions: [{ text: 'Done', value: '', primary: true }] });
}

// ---- Permissions

export const RIGHTS = [
  ['print', 'print'], ['print_well', 'print in full quality'], ['copy', 'copy text and pictures'], ['access', 'use a screen reader'],
  ['comment', 'comment, and fill in forms'], ['fill', 'fill in forms and sign'], ['assemble', 'add, turn and remove pages'], ['change', 'change everything else'],
];
/** Rights that come with others: whoever may comment may also fill in forms. */
const WITH = { print_well: 'print', copy: 'access', comment: 'fill', change: 'assemble' };
/** Ticks and unticks such pairs together, so that the boxes show what will hold. */
function pairRights() {
  let old = {};
  return (v, d) => {
    for (const [more, less] of Object.entries(WITH)) {
      if (v[more] && !v[less]) d.querySelector(`#f-${old[less] ? more : less}`).checked = !old[less];
    }
    old = Object.fromEntries(RIGHTS.map(([k]) => [k, d.querySelector(`#f-${k}`).checked]));
  };
}
async function permissions() {
  const { doc } = S;
  const now = await call('protection', { doc: doc.id });
  const allowed = RIGHTS.filter(([k]) => now.rights[k]).map(([, t]) => t);
  if (now.method) {
    const r = await dialog({
      title: 'Passwords and permissions', wide: true,
      body: [
        `Protected with ${now.method}. ${now.people ? 'Only chosen people can open the file, with their digital IDs. “Change…” replaces that with passwords.' : now.password ? 'A password is needed to open the file.' : 'Everybody can open the file.'}`,
        allowed.length === RIGHTS.length ? `${now.people ? 'They' : 'Readers'} may do everything.` : `${now.people ? 'They' : 'Readers without the owner’s password'} may: ${allowed.join('; ') || 'read it, and nothing else'}.`,
        !now.owner && (now.people ? 'Whoever encrypted it did not let you change this.' : 'You opened it without the owner’s password, so you cannot change this.'),
      ].filter(Boolean),
      actions: now.owner ? [{ text: 'Remove Protection', value: 'remove', apart: true }, { text: 'Cancel', value: '' }, { text: 'Change…', value: 'change', primary: true }] : [{ text: 'Done', value: '', primary: true }],
    });
    if (!r) return;
    if (r === 'remove') {
      await doc.run('set_password', { password: null }, { pages: [] });
      toast('Protection removed. Save the document to update the file.');
      return;
    }
  }
  const v = await askForm({
    title: 'Set permissions',
    note: 'Choose what readers may do without the owner’s password. Whoever knows that password can do everything, and change these settings. These limits are requests: programs that respect them, such as most PDF readers, keep to them. A program that ignores them can still do everything once the file is open. Only the password for opening really locks the content.',
    fields: [
      { id: 'owner', label: 'Owner’s password', type: 'password' },
      { id: 'again', label: 'Owner’s password again', type: 'password' },
      ...RIGHTS.map(([id, label]) => ({ id, label: `Readers may ${label}`, type: 'check', value: now.method ? now.rights[id] : ['print', 'print_well', 'access'].includes(id) })),
      { id: 'locked', label: 'Also ask for a password to open the file', type: 'check', value: now.password },
      { id: 'open', label: 'Password for opening', type: 'password', when: (f) => f.locked },
      { id: 'open2', label: 'Password for opening again', type: 'password', when: (f) => f.locked },
    ],
    ok: 'Set Permissions',
    change: pairRights(),
    check: (f) => (!f.owner ? 'Type an owner’s password.' : f.owner !== f.again ? 'The two owner’s passwords are not the same.' : f.locked && !f.open ? 'Type a password for opening.' : f.locked && f.open !== f.open2 ? 'The two passwords for opening are not the same.' : f.locked && f.open === f.owner && 'The password for opening has to differ from the owner’s password.'),
  });
  await doc.run('protect', { owner: v.owner, open: v.locked ? v.open : null, rights: Object.fromEntries(RIGHTS.map(([k]) => [k, v[k]])) }, { pages: [] });
  toast('Permissions set. Save the document to put them into the file.');
}

// ---- Encrypting for chosen people

async function encryptFor() {
  const { doc } = S;
  if (!(await call('protection', { doc: doc.id })).owner) throw new Error('Only the owner’s password allows changing the protection of this file. Open it with that password first.');
  let picked;
  for (;;) {
    const mine = ids().filter((i, n, all) => i.data && all.findIndex((j) => j.data === i.data) === n);
    const others = trusted().filter((t) => !mine.some((i) => i.data === t.data));
    const everybody = [...mine, ...others].map((c) => c.data);
    const reasons = await call('receivers', { certificates: everybody });
    const why = (c) => reasons[everybody.indexOf(c.data)];
    picked ??= new Set(mine.filter((i) => !why(i) && i.to * 1000 > Date.now()).map((i) => i.data));
    const row = (c, extra) => h('label', { class: 'find-row' }, h('input', { type: 'checkbox', disabled: !!why(c), checked: !why(c) && picked.has(c.data), onchange: (e) => picked[e.target.checked ? 'add' : 'delete'](c.data) }), h('div', {}, idText({ ...c, path: why(c) ?? '' })), h('small', {}, extra));
    const list = h('div', { class: 'report' }, mine.map((i) => row(i, 'Your own')), others.map((t) => row(t, 'Trusted')));
    const r = await dialog({
      title: 'Encrypt for chosen people', wide: true,
      body: [
        'Only the people you tick can open the saved file, each with their own digital ID. No password has to be sent around.',
        mine.length + others.length ? list : 'You have no certificates yet. Ask the other person for theirs: a file that ends in .cer, .crt or .pem.',
        h('p', { class: 'small' }, 'The other person needs a program that knows this kind of protection. Many simple PDF readers and web browsers do not. Such a file cannot be signed here.'),
      ],
      actions: [{ text: 'Add a Certificate…', value: 'add', apart: true }, { text: 'Cancel', value: '' }, { text: 'Encrypt', value: 'ok', primary: true }],
    });
    if (!r) return;
    if (r === 'add') {
      try {
        const c = await call('certificate_read', { from: await pickOne('certificate') });
        if (trusted().some((t) => t.data === c.data) || await confirmTrust(c)) picked.add(c.data);
      } catch (e) { report(e); }
      continue;
    }
    const certificates = everybody.filter((c, i) => picked.has(c) && !reasons[i]);
    if (!certificates.length) { toast('Tick at least one person.'); continue; }
    if (!mine.some((i) => picked.has(i.data))) {
      const sure = await dialog({ title: 'You are not on the list', body: ['You could not open the saved file yourself. Keep an unprotected copy, or tick one of your own digital IDs too.'], actions: [{ text: 'Back', value: '', primary: true }, { text: 'Encrypt Anyway', value: 'ok', danger: true }] });
      if (!sure) continue;
    }
    try { await doc.run('encrypt_for', { certificates }, { pages: [] }); } catch (e) { report(e); continue; }
    toast(`Encrypted for ${certificates.length === 1 ? 'one person' : `${certificates.length} people`}. Save the document to update the file.`);
    return;
  }
}

// ---- Private data

const KINDS = [['email', 'Email addresses'], ['phone', 'Phone numbers'], ['card', 'Payment card numbers'], ['iban', 'Bank accounts (IBAN)'], ['id', 'Identity numbers'], ['date', 'Dates'], ['web', 'Web addresses']];

/** A list with tick boxes under headings. Returns it with a function that gives the ticked items. */
function tickList(groups, row) {
  const ticks = [];
  const el = h('div', { class: 'report' }, groups.filter(([, items]) => items.length).map(([title, items, on]) => {
    const own = items.map((item) => [h('input', { type: 'checkbox', checked: on(item), 'aria-label': title }), item]);
    ticks.push(...own);
    const all = h('input', { type: 'checkbox', 'aria-label': `All: ${title}`, onchange: () => own.forEach(([t]) => { t.checked = all.checked; }) });
    const show = () => { const n = own.filter(([t]) => t.checked).length; all.checked = n === own.length; all.indeterminate = n > 0 && n < own.length; };
    show();
    return h('section', { onchange: (e) => { if (e.target !== all) show(); } }, h('h3', {}, all, `${title} (${items.length})`), own.map(([t, item]) => h('label', { class: 'find-row' }, t, ...row(item))));
  }));
  return [el, () => ticks.filter(([t]) => t.checked).map(([, item]) => item)];
}

async function findPrivate() {
  needChanges();
  const { doc } = S;
  const last = prefs.get('private-kinds', ['email', 'phone', 'card', 'iban', 'id']);
  const v = await askForm({
    title: 'Find private data',
    note: 'Looks through the text, form entries and comments on every page. You then choose what to mark for redaction. Everything happens on this computer.',
    fields: [
      ...KINDS.map(([id, label]) => ({ id, label, type: 'check', value: last.includes(id), note: id === 'id' ? 'Social security, tax and identity numbers of the US, UK, Canada, Germany, France, Italy, Spain, Belgium, Poland, Brazil, India and China, and passport, licence and NID numbers that stand behind such a word.' : null })),
      { id: 'words', label: 'Own words or names, one on each line', type: 'area' },
      { id: 'pattern', label: 'Own pattern (a regular expression)', placeholder: 'For example \\bAB-\\d{4}\\b' },
    ],
    ok: 'Find',
    check: (f) => !KINDS.some(([k]) => f[k]) && !f.words.trim() && !f.pattern.trim() && 'Choose what to look for.',
  });
  const wanted = { kinds: KINDS.map(([k]) => k).filter((k) => v[k]), words: v.words.split('\n').filter((w) => w.trim()), pattern: v.pattern };
  prefs.set('private-kinds', wanted.kinds);
  const n = doc.pages.length;
  let stoppedAt = 0;
  const found = await progress('Looking for private data', async (step, stopped) => {
    const out = [];
    for (let i = 0; i < n && !stopped(); i++) {
      step(i, n, `Page ${i + 1} of ${n}, ${out.length} found`);
      out.push(...(await call('find_private', { doc: doc.id, page: i, wanted })).map((f) => ({ ...f, page: i })));
      stoppedAt = i + 1;
    }
    return out;
  });
  const limits = 'Text in pictures and scans, the title, bookmarks and attached files are not searched, and no search finds everything. Read the document yourself before you share it.';
  if (!found.length) {
    await dialog({ title: 'Nothing found', body: [stoppedAt < n && `Only the first ${plural(stoppedAt, 'page')} of ${n} were searched.`, limits].filter(Boolean), actions: [{ text: 'OK', value: '', primary: true }] });
    return;
  }
  const PLACES = { field: 'form field', comment: 'comment' };
  const [list, chosen] = tickList([...KINDS, ['own', 'Own words and patterns']].map(([k, t]) => [t, found.filter((f) => f.kind === k), () => true]), (f) => [
    h('div', {}, f.before, h('mark', {}, f.text), f.after, f.about && h('small', { style: { display: 'block' } }, f.about)),
    h('small', {}, `Page ${f.page + 1}${f.place ? `, ${PLACES[f.place]}` : ''}`),
  ]);
  const r = await dialog({
    title: `${plural(found.length, 'place')} found`, wide: true,
    body: [stoppedAt < n && `Only the first ${plural(stoppedAt, 'page')} of ${n} were searched.`, list, h('p', { class: 'small' }, limits)].filter(Boolean),
    actions: [{ text: 'Cancel', value: '' }, { text: 'Mark for Redaction', value: 'ok', primary: true }],
  });
  if (r !== 'ok') return;
  const picked = chosen();
  if (!picked.length) { toast('Nothing was ticked, so nothing was marked.'); return; }
  if (!(await setTool('redact'))) return;
  for (const i of new Set(picked.map((f) => f.page))) mark(doc.pages[i], picked.filter((f) => f.page === i).flatMap((f) => f.rects));
  S.view.goTo(picked[0].page, picked[0].rects[0]);
  toast(`${plural(picked.length, 'place')} marked. Look at the marks, then choose “Apply redaction”.`);
}

/** Reads “1, 3-5” as page indexes. Null if it is not that. */
function pageList(text, n) {
  const out = new Set();
  for (const part of text.split(',').map((t) => t.trim()).filter(Boolean)) {
    const m = /^(\d+)(?:\s*[-–]\s*(\d+))?$/.exec(part);
    if (!m) return null;
    const [a, b] = [+m[1], +(m[2] ?? m[1])];
    if (a < 1 || b > n || a > b) return null;
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  return out.size ? [...out].sort((a, b) => a - b) : null;
}
async function redactPages() {
  needChanges();
  const { doc } = S;
  const n = doc.pages.length;
  const v = await askForm({
    title: 'Redact whole pages', wide: false,
    note: 'Marks everything on these pages. The pages stay in the document, but black. To take pages out completely, delete them.',
    fields: [{ id: 'pages', label: `Pages, for example 1, 3-5 (of ${n})`, value: String((S.view.current ?? 0) + 1) }],
    ok: 'Mark Pages',
    check: (f) => !pageList(f.pages, n) && `Type page numbers from 1 to ${n}.`,
  });
  const pages = pageList(v.pages, n);
  if (!(await setTool('redact'))) return;
  for (const i of pages) mark(doc.pages[i], [{ x: 0, y: 0, w: doc.pages[i].w, h: doc.pages[i].h }]);
  S.view.goTo(pages[0]);
}

// ---- Safety check

const RISKS = [['launch', 'Programs and files on your computer'], ['script', 'Scripts'], ['send', 'Forms that send data'], ['file', 'Attached files'], ['outside', 'Content from outside'], ['media', 'Sound, video and 3D'], ['link', 'Web links']];
async function safetyCheck() {
  const { doc } = S;
  const all = await call('risks', { doc: doc.id });
  if (!all.length) {
    await dialog({ title: 'Nothing active found', body: ['This document has no scripts, automatic actions, attached files, links, or forms that send data. This is not a virus scan: a file can also be built to harm the program that opens it.'], actions: [{ text: 'OK', value: '', primary: true }] });
    return;
  }
  const [list, chosen] = tickList(RISKS.map(([k, t]) => [t, all.filter((r) => r.kind === k), () => k !== 'link']), (r) => [
    h('div', {}, r.what, r.alone && h('small', {}, ' (by itself)'), h('small', { style: { display: 'block', whiteSpace: 'normal' } }, r.place), r.detail && h('pre', {}, r.detail)),
  ]);
  const r = await dialog({
    title: 'What this document can do', wide: true,
    body: ['Quillfold shows this as text only. Other programs may run it. Much of it is harmless, such as scripts that add up a form.', list, h('p', { class: 'small' }, 'Removing takes away what a link, button or script does. The pages keep their look, but forms may no longer calculate or send. This is not a virus scan.')],
    actions: [{ text: 'Close', value: '' }, { text: 'Remove Ticked', value: 'ok', danger: true }],
  });
  if (r !== 'ok') return;
  const picked = chosen().map((x) => x.id);
  if (!picked.length) { toast('Nothing was ticked, so nothing was removed.'); return; }
  await doc.run('remove_risks', { ids: picked });
  toast(`${plural(picked.length, 'item')} removed. Save the document to update the file.`);
}

// ---- The tools

/** Dialogs start with work done. What goes wrong is shown, and backing out is not an error. */
const tool = (id, title, text, iconName, run, more) => feature({ id, group: GROUP, title, text, icon: iconName, run: async () => { try { await run(); } catch (e) { report(e); } }, ...more });
tool('sign-certificate', 'Sign with certificate', 'Sign so that later changes can be noticed. Shows on the page or not.', 'certificate', () => sign(false));
tool('certify', 'Certify document', 'Be the first to sign, and say which later changes you allow.', 'rosette', () => sign(true));
tool('check-signatures', 'Check signatures', 'See who signed, and whether the document was changed afterwards.', 'verify', checkSignatures);
tool('time-stamp', 'Time stamp', 'Have a server confirm that the document exists now.', 'clock', stampIt);
tool('digital-ids', 'Digital IDs', 'Make or add a digital ID, and keep a list of certificates you trust.', 'idcard', manageIds, { always: true });
tool('permissions', 'Permissions', 'Say what readers may do: print, copy, comment, fill in or change.', 'key', permissions);
tool('encrypt-people', 'Encrypt for people', 'Let only chosen people open the file, without a shared password.', 'envelope', encryptFor);
tool('find-private', 'Find private data', 'Find addresses, numbers and names, and mark them for redaction.', 'private', findPrivate);
tool('redact-pages', 'Redact pages', 'Mark whole pages for redaction.', 'blackpage', redactPages);
tool('safety-check', 'Safety check', 'List scripts, actions, attached files and links, and remove them.', 'shield', safetyCheck);
