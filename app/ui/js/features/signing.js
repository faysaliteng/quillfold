// Sending a document to people who sign it, through DocuSign or Foxit eSign, and looking at how far they are.
// Nothing goes online before the last question, which shows who gets what.
import { feature, runFeature } from '../features.js';
import { call } from '../host.js';
import { S, settle } from '../tools.js';
import { ask, button, dialog, emit, h, icon, plural, report, safely, toast } from '../ui.js';
import { picture, paint } from '../view.js';
import { newJob, time, transfer } from './cloud.js';

const KINDS = {
  signature: { name: 'Signature', w: 150, h: 40 },
  initials: { name: 'Initials', w: 60, h: 40 },
  date: { name: 'Date', w: 90, h: 18 },
  text: { name: 'Text', w: 160, h: 18 },
};
/** Colours that can be told apart on white paper. The name stands on each field as well. */
const COLOURS = ['#14666b', '#a34700', '#6a3fb5', '#8a1c4a', '#2c6e2f', '#5a5a00'];
const tint = (el, i) => { el.style.setProperty('--who', COLOURS[i % COLOURS.length]); el.classList.add('who'); return el; };

/** What was entered for a document, so that closing the window loses nothing. */
const kept = new WeakMap();

async function desks() {
  const state = await call('cloud_state');
  const all = state.accounts.map((a) => ({ ...a, service: state.services.find((s) => s.id === a.service) })).filter((a) => a.service.signs);
  if (all.length) return all;
  const names = state.services.filter((s) => s.signs).map((s) => s.name).join(' or ');
  const r = await dialog({ title: 'Connect a signing service first', body: `Documents are sent to people through ${names}, with an account of your own there.`, actions: [{ text: 'Cancel', value: '' }, { text: 'Open Cloud', value: 'ok', primary: true }] });
  if (r) await runFeature('cloud');
  return null;
}
const chooser = (all, chosen, change) => h('label', { class: 'field' }, 'Send with', h('select', { 'aria-label': 'Send with', onchange: (e) => change(e.target.value) }, all.map((a) => h('option', { value: a.id, selected: a.id === chosen }, `${a.service.name}, ${a.name}`))));

async function send() {
  const { doc } = S;
  if (!(await settle())) return;
  await doc.last;
  if (doc.info.password) throw new Error('The signing services cannot open a PDF that is protected with a password. Remove the password from a copy first.');
  const all = await desks();
  if (!all) return;
  const plan = kept.get(doc) ?? { subject: `Please sign: ${doc.info.name.replace(/\.pdf$/i, '')}`.slice(0, 100), message: '', ordered: true, people: [{ name: '', email: '', signs: true }], marks: [] };
  kept.set(doc, plan);
  if (!all.some((a) => a.id === plan.account)) plan.account = all[0].id;
  // Pages may have gone since the last time.
  plan.marks = plan.marks.filter((m) => m.page < doc.pages.length);
  for (let step = 'people'; step;) {
    const with_ = all.find((a) => a.id === plan.account);
    if (step === 'people') step = await people(plan, all);
    else if (step === 'place') step = await place(doc, plan);
    else step = await check(doc, plan, with_);
  }
}

// ---- Who

async function people(plan, all) {
  const list = h('div', { class: 'signers' });
  const words = h('label', { class: 'field' }, 'Message', h('textarea', { rows: 3, 'aria-label': 'Message', value: plan.message, oninput: (e) => { plan.message = e.target.value; } }));
  const fit = () => { words.hidden = !all.find((a) => a.id === plan.account).service.message; };
  const draw = (focus) => {
    list.replaceChildren(...plan.people.map((p, i) => {
      const field = (key, label, type) => h('input', { type, value: p[key], placeholder: label, 'aria-label': `${label} of person ${i + 1}`, autocomplete: 'off', oninput: (e) => { p[key] = e.target.value; } });
      const swap = (by) => () => {
        const j = i + by;
        [plan.people[i], plan.people[j]] = [plan.people[j], plan.people[i]];
        for (const m of plan.marks) m.person = m.person === i ? j : m.person === j ? i : m.person;
        draw();
      };
      return h('div', { class: 'signer row', role: 'group', 'aria-label': `Person ${i + 1}` },
        tint(h('b', {}, String(i + 1)), i), field('name', 'Name', 'text'), field('email', 'Email', 'email'),
        h('select', { 'aria-label': `What person ${i + 1} does`, onchange: (e) => { p.signs = e.target.value === 'signs'; } }, h('option', { value: 'signs', selected: p.signs }, 'Signs'), h('option', { value: 'copy', selected: !p.signs }, 'Gets a copy')),
        button({ icon: 'up', label: `Person ${i + 1} earlier`, disabled: i === 0, onclick: swap(-1) }),
        button({ icon: 'down', label: `Person ${i + 1} later`, disabled: i === plan.people.length - 1, onclick: swap(1) }),
        button({ icon: 'trash', label: `Remove person ${i + 1}`, disabled: plan.people.length === 1, onclick: () => {
          plan.people.splice(i, 1);
          plan.marks = plan.marks.filter((m) => m.person !== i);
          for (const m of plan.marks) if (m.person > i) m.person--;
          draw();
        } }));
    }));
    if (focus) list.lastChild.querySelector('input').focus();
  };
  draw();
  fit();
  const r = await dialog({
    title: 'Send for signature: who', wide: 'sign-who',
    body: [
      chooser(all, plan.account, (v) => { plan.account = v; fit(); }),
      list,
      h('div', { class: 'row' }, button({ icon: 'plus', text: 'Add a Person', onclick: () => { plan.people.push({ name: '', email: '', signs: true }); draw(true); } })),
      h('label', { class: 'tick' }, h('input', { type: 'checkbox', checked: plan.ordered, onchange: (e) => { plan.ordered = e.target.checked; } }), 'One after the other, in this order'),
      h('label', { class: 'field' }, 'Subject', h('input', { type: 'text', maxlength: 100, value: plan.subject, 'aria-label': 'Subject', oninput: (e) => { plan.subject = e.target.value; } })), words,
    ],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Place the Fields', value: 'place', primary: true }],
  });
  if (r !== 'place') return null;
  const why = !plan.people.some((p) => p.signs) ? 'Name at least one person who signs.'
    : plan.people.some((p) => !p.name.trim()) ? 'Somebody in the list has no name yet.'
      : plan.people.some((p) => !/^[^\s@<>,;"]+@[^\s@<>,;"]+\.[^\s@<>,;".]+$/.test(p.email.trim())) ? 'Every person needs a complete email address.'
        : !plan.subject.trim() ? 'Write a subject for the message first.' : null;
  if (why) { toast(why, 'bad'); return 'people'; }
  plan.marks = plan.marks.filter((m) => plan.people[m.person].signs);
  return 'place';
}

// ---- Where

async function place(doc, plan) {
  let [who, page, scale, turn] = [plan.people.findIndex((p) => p.signs), Math.min(S.view.current ?? 0, doc.pages.length - 1), 1, 0];
  if (plan.marks.length) ({ page } = plan.marks[0]);
  let kind = 'signature';
  const canvas = h('canvas');
  const over = h('div', { class: 'sign-over', onclick: (e) => { if (e.target === over) put(e.offsetX / scale, e.offsetY / scale); } });
  const paper = h('div', { class: 'sign-paper' }, canvas, over);
  const name = h('span', { role: 'status' });
  const tools = h('div', { class: 'sign-tools' });
  const say = h('p', { class: 'small', role: 'status' });
  const go = (by) => safely(() => { page += by; return show(); });
  const arrows = [button({ icon: 'back', label: 'Page before', onclick: go(-1) }), button({ icon: 'forward', label: 'Page after', onclick: go(1) })];
  const size = () => doc.pages[page];
  const inside = (m) => {
    const { w, h: hh } = doc.pages[m.page];
    m.w = Math.min(m.w, w); m.h = Math.min(m.h, hh);
    m.x = Math.max(0, Math.min(m.x, w - m.w)); m.y = Math.max(0, Math.min(m.y, hh - m.h));
    return m;
  };
  function put(x, y) {
    const k = KINDS[kind];
    const m = inside({ kind, person: who, page, x: x - k.w / 2, y: y - k.h / 2, w: k.w, h: k.h });
    plan.marks.push(m);
    fields();
    over.lastChild.focus();
  }
  /** A field can be dragged, and moved with the arrow keys. */
  const field = (m) => {
    const label = `${KINDS[m.kind].name} of ${plan.people[m.person].name}`;
    const el = h('button', { type: 'button', class: 'sign-field', 'aria-label': label, title: `${label}. Drag it, or move it with the arrow keys. Delete removes it.` }, `${KINDS[m.kind].name}, ${plan.people[m.person].name}`);
    tint(el, m.person);
    const lay = () => Object.assign(el.style, { left: `${m.x * scale}px`, top: `${m.y * scale}px`, width: `${m.w * scale}px`, height: `${m.h * scale}px`, fontSize: `${Math.max(6, Math.min(10, m.h * scale * 0.7))}px` });
    lay();
    el.addEventListener('pointerdown', (e) => {
      if (e.button) return;
      const [x, y, mx, my] = [e.clientX, e.clientY, m.x, m.y];
      el.setPointerCapture(e.pointerId);
      el.onpointermove = (v) => { m.x = mx + (v.clientX - x) / scale; m.y = my + (v.clientY - y) / scale; inside(m); lay(); };
      el.onpointerup = el.onpointercancel = () => { el.onpointermove = null; };
    });
    el.addEventListener('keydown', (e) => {
      const by = e.shiftKey ? 10 : 1;
      const [dx, dy] = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[e.key] ?? [0, 0];
      if (dx || dy) { e.preventDefault(); m.x += dx; m.y += dy; inside(m); lay(); } else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); plan.marks.splice(plan.marks.indexOf(m), 1); fields(); }
    });
    return el;
  };
  function fields() {
    over.replaceChildren(...plan.marks.filter((m) => m.page === page).map(field));
    const missing = plan.people.filter((p, i) => p.signs && !plan.marks.some((m) => m.person === i && m.kind === 'signature')).map((p) => p.name);
    say.textContent = missing.length ? `Still without a signature: ${missing.join(', ')}.` : `${plural(plan.marks.length, 'field')} on ${plural(new Set(plan.marks.map((m) => m.page)).size, 'page')}.`;
  }
  function choices() {
    const pick = (list, now, set) => list.map(([v, text]) => h('button', { type: 'button', 'aria-pressed': String(v === now), onclick: () => { set(v); choices(); } }, text));
    tools.replaceChildren(
      h('h3', {}, 'Who'), ...pick(plan.people.flatMap((p, i) => (p.signs ? [[i, p.name]] : [])), who, (v) => { who = v; }).map((b, n) => tint(b, plan.people.flatMap((p, i) => (p.signs ? [i] : []))[n])),
      h('h3', {}, 'What'), ...pick(Object.entries(KINDS).map(([k, v]) => [k, v.name]), kind, (v) => { kind = v; }),
      h('p', { class: 'small' }, 'Click on the page to put it there.'),
      button({ text: 'Put It in the Middle', onclick: () => put(size().w / 2, size().h / 2) }));
  }
  async function show() {
    const mine = ++turn;
    page = Math.max(0, Math.min(page, doc.pages.length - 1));
    const { w, h: hh } = size();
    scale = Math.min(520 / w, Math.max(300, window.innerHeight * 0.86 - 210) / hh);
    Object.assign(paper.style, { width: `${w * scale}px`, height: `${hh * scale}px` });
    name.textContent = `Page ${page + 1} of ${doc.pages.length}`;
    arrows[0].disabled = page === 0;
    arrows[1].disabled = page === doc.pages.length - 1;
    fields();
    const img = await picture(doc, page, scale * (window.devicePixelRatio || 1));
    if (mine === turn) paint(canvas, img);
  }
  choices();
  const r = await dialog({
    title: 'Send for signature: where', wide: 'sign-where',
    body: h('div', { class: 'sign-place' }, tools, h('div', { class: 'sign-desk' }, paper, h('div', { class: 'row' }, arrows[0], name, arrows[1]), say)),
    actions: [{ text: 'Back', value: 'people', apart: true }, { text: 'Cancel', value: '' }, { text: 'Look It Over', value: 'check', primary: true }],
    setup: () => { show().catch(report); },
  });
  turn++;
  if (r !== 'check') return r;
  const missing = plan.people.find((p, i) => p.signs && !plan.marks.some((m) => m.person === i && m.kind === 'signature'));
  if (missing) { toast(`${missing.name} has no place to sign yet.`, 'bad'); return 'place'; }
  return 'check';
}

// ---- The last look, and off it goes

const task = (plan, i) => {
  const mine = plan.marks.filter((m) => m.person === i);
  return Object.entries(KINDS).flatMap(([k, v]) => {
    const pages = [...new Set(mine.filter((m) => m.kind === k).map((m) => m.page + 1))].sort((a, b) => a - b);
    return pages.length ? [`${v.name} on ${pages.length > 1 ? 'pages' : 'page'} ${pages.join(', ')}`] : [];
  }).join('. ');
};
async function check(doc, plan, account) {
  const { service } = account;
  const r = await dialog({
    title: 'Send this for signature?', wide: 'sign-who',
    body: [
      `“${doc.info.name}”, ${plural(doc.pages.length, 'page')}, goes to ${service.name}. From there these people get a message with a link to it:`,
      h('table', { class: 'sign-list' }, h('thead', {}, h('tr', {}, h('th', {}, ''), h('th', {}, 'Who'), h('th', {}, 'What'))),
        h('tbody', {}, plan.people.map((p, i) => h('tr', {}, h('td', {}, plan.ordered ? `${i + 1}.` : ''), h('td', {}, h('b', {}, p.name), h('br'), p.email), h('td', {}, p.signs ? task(plan, i) : 'Gets a copy'))))),
      plan.ordered && plan.people.length > 1 ? 'Each one is asked when the one before has finished.' : 'All of them are asked at once.',
      h('p', {}, 'Subject: ', h('b', {}, plan.subject.trim()), service.message && plan.message.trim() && [h('br'), h('span', { class: 'sign-words' }, plan.message.trim())]),
      doc.info.signed && 'This PDF is digitally signed already. The service makes a new file from it, in which that signature may no longer be valid.',
    ].filter(Boolean),
    actions: [{ text: 'Back', value: 'place', apart: true }, { text: 'Cancel', value: '' }, { text: 'Send', value: 'send', primary: true }],
  });
  if (r !== 'send') return r;
  const letter = { subject: plan.subject, message: service.message ? plan.message : '', people: plan.people, ordered: plan.ordered, marks: plan.marks, pages: doc.pages.map((p) => [p.w, p.h]) };
  // The window stays usable from here on.
  transfer(`Sending “${doc.info.name}” for signature`, 'cloud_sign_send', { doc: doc.id, account: account.id, name: doc.info.name, letter }).then(() => {
    kept.delete(doc);
    toast(`Sent with ${service.name}. Sent for Signature shows how far it is.`);
  }).catch(report);
  return null;
}

// ---- What was sent

const STAGE = { waiting: 'Waiting', done: 'Finished', declined: 'Declined', cancelled: 'Taken back', expired: 'Run out', draft: 'Draft' };
const DOING = { later: 'not asked yet', asked: 'asked', seen: 'has opened it', signed: 'has signed', declined: 'has declined', copy: 'gets a copy', unknown: 'not finished yet' };

async function sent() {
  const all = await desks();
  if (!all) return;
  let account = all[0];
  let [turn, waiting, after] = [0, null, null];
  const list = h('div', { class: 'sent-list', role: 'list' });
  const say = h('p', { class: 'small', role: 'status' });
  const more = h('div', { class: 'row' });
  const leave = (then) => { after = then; list.closest('dialog').close(); };
  const work = (id, title, cmd, args) => transfer(title, cmd, { account: id, ...args });
  const open = (s) => leave(async () => {
    const got = await work(account.id, `Fetching “${s.subject}”`, 'cloud_sign_fetch', { id: s.id, subject: s.subject });
    try { emit('new-doc', await call('cloud_open', { ticket: got.ticket, path: got.name })); } catch (e) { await call('cloud_forget', { ticket: got.ticket }); throw e; }
  });
  const back = async (s) => {
    const why = (await ask({ title: `Take back “${s.subject}”?`, label: 'Why (the people are told this)', ok: 'Take Back', note: `Nobody can sign it any more. This cannot be undone in ${account.service.name}.` })).trim();
    if (!why) throw new Error('Write why first. The people are told this.');
    await work(account.id, `Taking back “${s.subject}”`, 'cloud_sign_cancel', { id: s.id, why });
    toast('Taken back.');
    await load();
  };
  const row = (s) => h('div', { class: 'sent-row', role: 'listitem' },
    h('div', { class: 'sent-head' }, h('b', {}, s.subject), h('span', { class: 'badge', 'data-stage': s.stage }, STAGE[s.stage]), h('small', {}, time(s.when))),
    h('ul', {}, s.people.map((p) => h('li', {}, `${p.name} (${p.email}): ${DOING[p.doing]}${p.when ? `, ${time(p.when)}` : ''}`))),
    s.why && h('p', { class: 'small' }, `Reason: ${s.why}`),
    (s.stage === 'done' || s.stage === 'waiting') && h('div', { class: 'row' }, s.stage === 'done' ? button({ text: 'Open Signed File', onclick: safely(() => open(s)) }) : button({ text: 'Take Back…', onclick: safely(() => back(s)) })));
  async function load(next) {
    const mine = ++turn;
    if (!next) list.replaceChildren();
    more.replaceChildren();
    say.textContent = 'Looking…';
    const job = newJob();
    waiting = job;
    try {
      const l = await call('cloud_sign_list', { account: account.id, next: next ?? null, job });
      if (mine !== turn) return;
      list.append(...l.items.map(row));
      say.textContent = list.childElementCount ? '' : l.next ? 'Nothing among the newest.' : 'Nothing was sent in the last months.';
      more.replaceChildren(l.next ? button({ text: 'Show More', onclick: safely(() => load(l.next)) }) : '');
    } catch (e) {
      if (mine !== turn) return;
      say.textContent = e.message;
      more.replaceChildren(button({ text: 'Try Again', onclick: safely(() => load()) }));
    } finally { if (waiting === job) waiting = null; }
  }
  await dialog({
    title: 'Sent for signature', wide: 'sign-who',
    body: [h('div', { class: 'row' }, all.length > 1 ? h('select', { 'aria-label': 'Sent with', onchange: safely((e) => { account = all.find((a) => a.id === e.target.value); return load(); }) }, all.map((a) => h('option', { value: a.id }, `${a.service.name}, ${a.name}`))) : h('span', {}, `${account.service.name}, ${account.name}`), button({ text: 'Look Again', onclick: safely(() => load()) })), list, say, more],
    actions: [{ text: 'Close', value: '' }],
    setup: () => { load().catch(report); },
  });
  turn++;
  if (waiting) call('cloud_stop', { job: waiting }).catch(() => {});
  if (after) await after();
}

feature({ id: 'sign-send', group: 'Share', title: 'Send for signature', text: 'Send this document to people who sign it, through DocuSign or Foxit eSign.', icon: 'signsend', run: send });
feature({ id: 'sign-sent', group: 'Share', title: 'Sent for signature', text: 'See who has signed, fetch the signed file, or take a document back.', icon: 'signsent', run: sent, always: true });
