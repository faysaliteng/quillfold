// How certificate signatures look: several looks can be kept and chosen from.
import { call } from '../host.js';
import { asPicture, drawingPad, typed } from '../sign.js';
import { S } from '../tools.js';
import { CANCELLED, askForm, button, dialog, h, prefs, safely } from '../ui.js';
import { pickOne } from './trust.js';

const WORDS = [['name', 'Name'], ['date', 'Date and time'], ['reason', 'Reason'], ['place', 'Place']];
const KINDS = [['none', 'No picture, only words'], ['drawn', 'Drawn by hand'], ['typed', 'Typed in handwriting'], ['picture', 'A picture from a file']];

export const looks = () => prefs.get('signature-looks', []);
function keep(all) {
  const old = looks();
  prefs.set('signature-looks', all);
  // The room for what is remembered is small, and pictures can fill it.
  if (JSON.stringify(looks()) !== JSON.stringify(all)) {
    prefs.set('signature-looks', old);
    throw new Error('There is no room to keep this look. Delete another one, or use smaller pictures.');
  }
}
/** What the engine needs to draw a look: the options, and the pictures beside them. */
export const lookOptions = (l) => [{ show: l.show }, { ...(l.picture && { drawn: asPicture(l.picture) }), ...(l.logo && { logo: l.logo }) }];

async function smallPicture() {
  const { image, w, h: tall } = await call('stamp_picture', { doc: S.doc.id, path: await pickOne('picture') });
  return { image: `data:image/png;base64,${image}`, w, h: tall };
}

/** Asks for a new look, or changes one. */
async function edit(old) {
  const { pad, clear, drawn } = drawingPad();
  const own = h('div', {}, pad, h('div', { class: 'row' }, button({ text: 'Clear', onclick: clear }), old?.kind === 'drawn' && h('small', {}, 'Leave this empty to keep the drawing as it is.')));
  const had = (kind) => old?.kind === kind;
  const v = await askForm({
    title: old ? 'Change this look' : 'New signature look',
    note: 'A look is a set of words and pictures for signatures with a certificate. It is kept only on this computer.',
    fields: [
      { id: 'title', label: 'What to call it', value: old?.title ?? '' },
      { id: 'kind', label: 'Picture', type: 'select', value: old?.kind ?? 'none', options: KINDS },
      { id: 'typed', label: 'Your name, as it should be written', value: old?.typed ?? '', when: (f) => f.kind === 'typed' },
      { id: 'again', label: 'Choose another picture', type: 'check', when: (f) => f.kind === 'picture' && had('picture') },
      ...WORDS.map(([id, label]) => ({ id, label: `Show: ${label.toLowerCase()}`, type: 'check', value: old?.show[id] ?? true })),
      { id: 'logo', label: 'A logo behind the words', type: 'select', value: old?.logo ? 'keep' : 'none', options: [['none', 'None'], old?.logo && ['keep', 'The one it has now'], ['file', 'From a file…']].filter(Boolean) },
    ],
    extra: [own],
    change: (f) => { own.hidden = f.kind !== 'drawn'; },
    ok: 'Keep',
    check: (f) => (!f.title.trim() ? 'Type a name for this look.'
      : looks().some((l) => l.id !== old?.id && l.title === f.title.trim()) ? 'There is a look with that name already.'
        : f.kind === 'drawn' && !drawn() && !had('drawn') ? 'Draw your signature in the box.'
          : f.kind === 'typed' && !f.typed.trim() ? 'Type your name.'
            : f.kind === 'none' && !WORDS.some(([k]) => f[k]) && 'Choose a picture, or something to show in words.'),
  });
  const made = { drawn: () => drawn() ?? old.picture, typed: () => typed(v.typed.trim()), picture: () => (had('picture') && !v.again ? old.picture : smallPicture()), none: () => null }[v.kind];
  const look = { id: old?.id ?? Date.now(), title: v.title.trim(), kind: v.kind, typed: v.kind === 'typed' ? v.typed.trim() : '', show: Object.fromEntries(WORDS.map(([k]) => [k, v[k]])) };
  look.picture = await made();
  if (v.logo !== 'none') look.logo = v.logo === 'keep' ? old.logo : (await smallPicture()).image.split(',')[1];
  keep(old ? looks().map((l) => (l.id === old.id ? look : l)) : [...looks(), look]);
}
/** Shows a look with made-up words. */
function sample(l) {
  const img = h('img', { alt: `How “${l.title}” looks`, class: 'look' });
  const [options, pictures] = lookOptions(l);
  call('signature_look', { doc: S.doc.id, name: 'Your Name', options: { ...options, reason: 'Your reason', place: 'Your place' }, ...pictures, w: 210, h: 64 }).then((b) => { img.src = `data:image/png;base64,${b}`; }, (e) => { img.alt = e.message; });
  return img;
}

export async function manageLooks() {
  const box = h('div', { class: 'report' });
  const act = (run) => safely(async () => { try { await run(); } catch (e) { if (e !== CANCELLED) throw e; } fill(); });
  const fill = () => box.replaceChildren(
    ...(looks().length ? looks().map((l) => h('div', { class: 'find-row look-row' }, sample(l), h('b', {}, l.title), h('div', { class: 'row' },
      button({ text: 'Change…', onclick: act(() => edit(l)) }),
      button({ icon: 'trash', label: 'Delete this look', onclick: act(() => keep(looks().filter((x) => x.id !== l.id))) }))))
      : [h('p', { class: 'small' }, 'None yet. Without one, signatures show the name, the date, the reason and the place.')]),
    h('div', { class: 'row' }, button({ text: 'Make a new one…', onclick: act(() => edit(null)) })),
  );
  fill();
  await dialog({ title: 'Signature looks', wide: true, body: [box, h('p', { class: 'small' }, 'Choose one of these when you sign with a certificate. The name and the date in it are always those of the signature.')], actions: [{ text: 'Done', value: '', primary: true }] });
}
