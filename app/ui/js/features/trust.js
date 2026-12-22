// Checking signatures: trusted certificates, asking whether one was withdrawn, and proof for checking later.
import { call, pickFiles, pickSave } from '../host.js';
import { S } from '../tools.js';
import { CANCELLED, askForm, button, dialog, fileName, h, plural, prefs, progress, safely, toast } from '../ui.js';

export const day = (t) => new Date(t * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' });
export const base = () => S.doc.info.name.replace(/\.pdf$/i, '');
const ending = (path, end) => (new RegExp(`\\${end}$`, 'i').test(path) ? path : path + end);
export async function saveAs(kind, name, end) {
  const path = await pickSave(kind, name + end);
  if (!path) throw CANCELLED;
  return ending(path, end);
}
export async function pickOne(kind) {
  const [path] = await pickFiles(kind);
  if (!path) throw CANCELLED;
  return path;
}

// ---- The list of trusted certificates

export const trusted = () => prefs.get('trusted', []);
/** What the engine has to know about them. */
export const trusting = () => trusted().map(({ data, issues }) => ({ data, issues: !!issues }));
const isTrusted = (data) => trusted().some((t) => t.data === data);
function trust(c) { prefs.set('trusted', [c, ...trusted().filter((t) => t.data !== c.data)]); }
export const distrust = (data) => prefs.set('trusted', trusted().filter((t) => t.data !== data));
export async function confirmTrust({ data }) {
  const c = await call('certificate_details', { data });
  const { person, details } = c;
  const also = h('input', { type: 'checkbox', id: 'f-issues' });
  const r = await dialog({
    title: `Trust the certificate of “${person.name}”?`, wide: true,
    body: [
      'Signatures made with it are then shown as trusted on this computer. Anybody can make a certificate with any name, so first compare this fingerprint with its owner, for example on the phone:',
      h('p', { class: 'fingerprint' }, c.print),
      `${person.self_signed ? 'Self-signed' : `Issued by ${person.issuer}`}. ${person.method}. Valid from ${day(person.from)} to ${day(person.to)}.`,
      details.issues && h('label', { class: 'field tick' }, also, h('span', {}, 'Also trust every certificate that it issued'), h('small', {}, 'Only for a company or an authority that checks whom it gives certificates to. Whoever owns this certificate can then vouch for any name.')),
    ].filter(Boolean),
    actions: [{ text: 'Cancel', value: '' }, { text: 'Trust It', value: 'ok', primary: true }],
  });
  if (r) trust({ data, print: c.print, name: person.name, issuer: person.self_signed ? '' : person.issuer, to: person.to, issues: also.checked });
  return !!r;
}
const facts = (c) => {
  const { person: p, details: d } = c;
  return [
    ['Name', p.name], ['Organisation', p.organisation], ['Email', p.email],
    ['Issued by', p.self_signed ? 'Itself (self-signed)' : [p.issuer, d.issuer_organisation].filter((x, i, all) => x && all.indexOf(x) === i).join(', ')],
    ['Valid', `${day(p.from)} to ${day(p.to)}`], ['Key', p.method], ['Meant for', d.uses.join(', ')], ['May issue others', d.issues ? 'Yes' : 'No'],
    ['Serial number', d.serial], ['Fingerprint (SHA-256)', c.print], ['Knows whether it was withdrawn', d.servers.join(', ')],
  ].filter(([, v]) => v);
};
/** Shows a certificate, and those of whoever stands above it. */
export async function certificates(chain) {
  const box = h('div', { class: 'report' });
  const act = (run) => safely(async () => { await run(); await fill(); });
  const fill = async () => {
    const all = await Promise.all(chain.map((data) => call('certificate_details', { data })));
    box.replaceChildren(...all.map((c, i) => h('article', { class: isTrusted(c.data) ? 'good' : '' },
      h('h4', {}, c.person.name, i > 0 && h('small', {}, ` (${i === 1 ? 'the issuer' : 'the issuer above'})`)),
      h('dl', { class: 'facts' }, facts(c).flatMap(([k, v]) => [h('dt', {}, k), h('dd', { class: k.startsWith('Finger') || k.startsWith('Serial') ? 'fingerprint' : '' }, v)])),
      h('div', { class: 'row' },
        isTrusted(c.data) ? button({ text: 'Stop trusting it', onclick: act(() => distrust(c.data)) }) : button({ text: 'Trust this certificate…', onclick: act(() => confirmTrust(c)) }),
        button({ text: 'Save as a file…', onclick: safely(async () => {
          const to = await saveAs('cer', c.person.name.replace(/[\\/:*?"<>|]/g, ' '), '.cer');
          await call('certificate_save', { data: c.data, to });
          toast(`Saved as ${fileName(to)}.`);
        }) })),
    )));
  };
  await fill();
  await dialog({
    title: 'Certificate', wide: true,
    body: [box, h('p', { class: 'small' }, chain.length > 1 ? 'Each certificate was signed by the one below it on this list.' : 'No certificate of an issuer above it is known.')],
    actions: [{ text: 'Done', value: '', primary: true }],
  });
}

// ---- Asking whether certificates were withdrawn

const host = (url) => { try { return new URL(url).host; } catch { return url; } };
const hosts = (questions) => [...new Set(questions.flatMap((q) => q.servers.map(host)))];
/** The certificates that somebody can be asked about, and those where nobody can. */
async function openQuestions(doc) {
  const all = await call('withdrawal_questions', { doc: doc.id, trusted: trusting() });
  return [all.filter((q) => !q.why), all.filter((q) => q.why)];
}
/** Asks one after the other. Returns what went wrong. */
async function askAll(doc, questions) {
  return progress('Asking about certificates', async (step, stopped) => {
    const wrong = [];
    for (const [i, q] of questions.entries()) {
      if (stopped()) break;
      step(i, questions.length, `Asking ${hosts([q]).join(', ')} about “${q.about}”`);
      try { await call('ask_withdrawn', { doc: doc.id, trusted: trusting(), id: q.id }); } catch (e) { wrong.push(`${q.about}: ${e.message}`); }
    }
    return wrong;
  });
}
/** Says who will be asked and what they learn. */
async function mayAsk(questions, why) {
  return dialog({
    title: 'Ask whether certificates were withdrawn?', wide: true,
    body: [
      `${why}These servers are named in the certificates:`,
      h('ul', { class: 'asked' }, questions.map((q) => h('li', {}, h('b', {}, hosts([q]).join(', or else ')), ` about the certificate of “${q.about}”`))),
      'They learn which certificate is checked, and the network address of this computer. They get nothing of the document.',
    ],
    actions: [{ text: 'Cancel', value: '' }, { text: 'Ask', value: 'ok', primary: true }],
  });
}

// ---- Checking signatures

const VERDICTS = { whole: 'Unchanged', later: 'Added to later', changed: 'Changed', bad: 'Not valid', unknown: 'Could not be checked' };
const intact = (s) => s.state === 'whole' || s.state === 'later';
const known = (s) => s.trust === 'own' || s.trust === 'system';
const gone = (s) => s.standing === 'withdrawn';
export const tone = (s) => (s.state === 'bad' || s.state === 'changed' || gone(s) ? 'bad' : intact(s) && known(s) ? 'good' : 'warn');
export const verdict = (s) => `${VERDICTS[s.state]}${gone(s) ? ', certificate withdrawn' : intact(s) && !known(s) && !s.stamp ? ', name not confirmed' : ''}. `;

export async function checkSignatures() {
  const { doc } = S;
  const box = h('div', { class: 'report' });
  const summary = h('p');
  const notes = h('div', { class: 'notes' });
  let wrong = [];
  const act = (run) => safely(async () => { await run(); await fill(); });
  const fill = async () => {
    const all = await call('signatures', { doc: doc.id, trusted: trusting() });
    const [can, cannot] = all.length ? await openQuestions(doc) : [[], []];
    const [n, bad] = [all.length, all.filter((s) => tone(s) === 'bad').length];
    const one = n === 1;
    summary.textContent = !n ? 'This document has no certificate signatures. A drawn or pasted picture of a signature is not one, and cannot be checked.'
      : `${plural(n, 'signature')}. ${
        bad ? `${one ? 'It has' : bad === n ? 'All have' : `${bad} of them ${bad === 1 ? 'has' : 'have'}`} a problem.`
          : all.some((s) => s.state === 'unknown') ? `${one ? 'It' : 'Not every one'} could ${one ? 'not ' : ''}be checked.`
            : all.every((s) => tone(s) === 'good') ? `No problem was found${all.some((s) => s.standing === 'unasked') ? ', but it is not known whether a certificate was withdrawn' : ''}.`
              : `What was signed is unchanged, but ${one ? 'the name of the signer is not confirmed' : 'not every signer’s name is confirmed'}.`}`;
    box.hidden = !all.length;
    box.replaceChildren(...all.map((s) => h('article', { class: tone(s) },
      h('h4', {}, s.stamp ? `Time stamp${s.person ? ` from ${s.person.name}` : ''}` : s.person?.name ?? 'Unknown signer'),
      h('p', {}, h('span', { class: 'verdict' }, verdict(s)), s.headline),
      h('ul', {}, s.facts.map((f) => h('li', {}, f))),
      h('div', { class: 'row' },
        s.at && button({ text: `Show on page ${s.at[0] + 1}`, onclick: () => { box.closest('dialog').close(); S.view.goTo(...s.at); } }),
        s.chain.length > 0 && button({ text: 'Certificate…', onclick: act(() => certificates(s.chain)) }),
        s.data && !isTrusted(s.data) && button({ text: 'Trust this certificate…', onclick: act(() => confirmTrust(s)) }),
        s.data && isTrusted(s.data) && button({ text: 'Stop trusting it', onclick: act(() => distrust(s.data)) }),
        s.covers && s.state !== 'whole' && button({ text: 'Save the signed version…', onclick: safely(async () => {
          const to = await saveAs('pdf', `${base()} as signed`, '.pdf');
          await call('signed_version', { doc: doc.id, field: s.field, to });
          toast(`Saved as ${fileName(to)}.`);
        }) })),
    )));
    const always = h('input', { type: 'checkbox', id: 'f-always', checked: prefs.get('ask-withdrawn', false), onchange: () => prefs.set('ask-withdrawn', always.checked) });
    notes.hidden = !n;
    notes.replaceChildren(...[
      ...wrong.map((w) => h('p', { class: 'small problem' }, w)),
      ...cannot.map((q) => h('p', { class: 'small' }, `Nobody can be asked whether the certificate of “${q.about}” was withdrawn. ${q.why}`)),
      can.length > 0 && h('div', { class: 'row' }, button({ text: 'Ask whether it was withdrawn…', onclick: act(async () => { if (await mayAsk(can, '')) wrong = await askAll(doc, can); }) })),
      h('label', { class: 'field tick' }, always, h('span', {}, 'Always ask whether trusted certificates were withdrawn'), h('small', {}, 'Each time signatures are checked, the servers named in the certificates are then asked without a question before. Only certificates that this computer trusts are asked about.')),
      h('p', { class: 'small' }, 'As trusted counts what is on your own list, what somebody on your list issued if you allowed that, and what your system trusts.'),
    ].filter(Boolean));
  };
  if (prefs.get('ask-withdrawn', false)) {
    const known = (await openQuestions(doc))[0].filter((q) => q.trusted);
    if (known.length) wrong = await askAll(doc, known);
  }
  await fill();
  await dialog({ title: 'Signatures', wide: true, body: [summary, box, notes], actions: [{ text: 'Done', value: '', primary: true }] });
}

// ---- Proof for checking later

/** Collects what is needed to check the signatures later and puts it into the file. Returns false if there was nothing to add. */
export async function addProof(to) {
  const { doc } = S;
  const [can] = await openQuestions(doc);
  let wrong = [];
  if (can.length) {
    if (!(await mayAsk(can, 'To check signatures later, the file needs the word of the issuers that the certificates were not withdrawn. '))) throw CANCELLED;
    wrong = await askAll(doc, can);
  }
  const p = await call('signature_proof', { doc: doc.id, trusted: trusting() });
  if (p.missing.length) {
    const r = await dialog({
      title: 'Not all proof was found', wide: true,
      body: [
        `Nothing shows whether ${p.missing.length === 1 ? 'the certificate' : 'the certificates'} of ${p.missing.map((m) => `“${m}”`).join(', ')} ${p.missing.length === 1 ? 'was' : 'were'} withdrawn. Once ${p.missing.length === 1 ? 'it has' : 'they have'} expired, other programs may no longer accept the signature.`,
        ...wrong.map((w) => h('p', { class: 'small problem' }, w)),
      ],
      actions: [{ text: 'Cancel', value: '' }, ...(p.new ? [{ text: 'Add What There Is', value: 'ok', primary: true }] : [])],
    });
    if (!r) throw CANCELLED;
  }
  if (!p.new) return false;
  await doc.seal('add_proof', { trusted: trusting(), to: to ?? await saveAs('pdf', `${base()} with proof`, '.pdf') });
  return true;
}
export const serverField = (more) => ({ id: 'server', label: 'Address of the time stamp server', placeholder: 'https://', value: prefs.get('stamp-server', ''), ...more });
export const badServer = (s) => !/^https?:\/\/[^\s/]/i.test(s.trim()) && 'Type the address of the server. It starts with https:// or http://.';

export async function makeLasting() {
  const { doc } = S;
  const p = await call('signature_proof', { doc: doc.id, trusted: trusting() });
  if (!p.signatures) throw new Error('This document has no certificate signatures. Sign it first.');
  if ((await call('protection', { doc: doc.id })).people) throw new Error('This document is encrypted for chosen people. Nothing can be added to its signatures here.');
  const v = await askForm({
    title: 'Keep signatures checkable',
    note: 'Certificates expire, and then nobody has to say any more whether they were withdrawn. This puts the certificates and the word of their issuers into the file, so that the signatures can be checked for many years. The signatures stay as they are.',
    fields: [
      { id: 'stamp', label: 'Also add a time stamp for the whole document', type: 'check', value: p.untimed.length > 0 || !!prefs.get('stamp-server'), note: p.untimed.length ? `The signature of ${p.untimed.map((n) => `“${n}”`).join(', ')} has no time stamp. Without one, nothing proves that it was made before the certificate expired.` : 'Shows that all of this existed today, and can be added again years later to make it last longer.' },
      serverField({ when: (f) => f.stamp }),
    ],
    ok: 'Continue',
    check: (f) => f.stamp && badServer(f.server),
  });
  const to = await saveAs('pdf', `${base()} with proof`, '.pdf');
  if (v.stamp) prefs.set('stamp-server', v.server.trim());
  let added = await addProof(to);
  if (v.stamp) {
    await doc.seal('time_stamp', { server: v.server.trim(), to });
    added = true;
  }
  toast(added ? `Saved as ${fileName(to)}. That file is open now.` : 'The file holds all the proof already, so nothing was added.');
}
