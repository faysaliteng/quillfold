// While a form is filled in: the colours that show the fields, and what was typed into fields like this one before.
import { call } from '../host.js';
import { S } from '../tools.js';
import { askForm, button, h, on, plural, prefs, report, toast } from '../ui.js';

const START = { tint: true, color: '#d9e6ff', wanted: true, wantedColor: '#c62828', remember: false };
const look = () => ({ ...START, ...prefs.get('form-filling', {}) });
const rgb = (s) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));

/** The colour of the fields is drawn into the picture of the page, but never into the file. */
async function colours() {
  const v = look();
  document.body.classList.toggle('show-wanted', v.wanted);
  document.body.style.setProperty('--wanted', v.wantedColor);
  await call('field_tint', { color: v.tint ? rgb(v.color) : null });
}

// ---- Earlier entries. They stay on this computer, in the settings of the window, and only when that is switched on.

const FIELDS = 300;
const EACH = 8;
/** Fields of the same name in other forms, or with the same words for what belongs in them, are taken as one. */
const keyOf = (f) => (f.hint || f.name.split('.').pop()).toLowerCase().replace(/[\s\d_:*-]+/g, ' ').trim();
/** Secrets and long numbers, such as those of cards and accounts, are not kept. */
const may = (f, v) => f.kind === 'text' && !f.password && !f.multiline && !f.readonly && v.trim().length > 1 && v.length <= 120 && (v.match(/\d/g) ?? []).length < 10;
const entries = () => prefs.get('form-entries', []);

on('filled', ({ field, value }) => {
  const key = keyOf(field);
  if (!look().remember || !key || !may(field, value)) return;
  // The field that was used last comes first, so the ones that are never used again fall off the end.
  const all = entries();
  const old = all.find(([k]) => k === key)?.[1] ?? [];
  prefs.set('form-entries', [[key, [value, ...old.filter((x) => x !== value)].slice(0, EACH)], ...all.filter(([k]) => k !== key)].slice(0, FIELDS));
});
on('typing', ({ el, field }) => {
  if (!look().remember || field.kind !== 'text' || field.password || field.multiline) return;
  const known = entries().find(([k]) => k === keyOf(field))?.[1].filter((v) => !field.max_len || v.length <= field.max_len);
  if (!known?.length) return;
  const list = h('datalist', { id: 'earlier-entries' }, known.map((v) => h('option', { value: v })));
  document.getElementById(list.id)?.remove();
  document.body.append(list);
  el.setAttribute('list', list.id);
  el.addEventListener('blur', () => { el.removeAttribute('list'); list.remove(); }, { once: true });
});

export async function fillingOptions() {
  const v = look();
  const count = entries().reduce((n, [, list]) => n + list.length, 0);
  const forget = button({ text: count ? `Forget ${plural(count, 'entry', 'entries')}` : 'Nothing is remembered', disabled: !count, onclick: () => { prefs.set('form-entries', []); forget.disabled = true; forget.textContent = 'Nothing is remembered'; toast('All earlier entries are forgotten.'); } });
  const got = await askForm({
    title: 'Filling in forms', note: 'These settings are for this computer. They are not part of any document.',
    fields: [
      { id: 'tint', label: 'Show where fields are', type: 'check', value: v.tint },
      { id: 'color', label: 'Colour of fields', type: 'color', value: v.color, when: (x) => x.tint },
      { id: 'wanted', label: 'Frame the required fields that are still empty', type: 'check', value: v.wanted },
      { id: 'wantedColor', label: 'Colour of the frame', type: 'color', value: v.wantedColor, when: (x) => x.wanted },
      { id: 'remember', label: 'Suggest what I typed before', type: 'check', value: v.remember, note: 'Entries are kept on this computer only, and are not encrypted. Passwords, long texts and entries with ten or more digits are never kept.' },
    ],
    extra: h('div', { class: 'row' }, forget),
  });
  prefs.set('form-filling', got);
  if (!got.remember) prefs.set('form-entries', []);
  await colours();
  for (const doc of S.docs) for (const pg of doc.pages) pg.ver++;
  S.view?.layout();
}
colours().catch(report);
