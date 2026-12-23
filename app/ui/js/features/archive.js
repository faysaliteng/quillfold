// Copies for archiving (PDF/A), and the check of a file for a standard or for print.
import { feature, runFeature } from '../features.js';
import { call, pickSave } from '../host.js';
import { S } from '../tools.js';
import { APP, CANCELLED, askForm, button, dialog, h, icon, on, plural, prefs, progress, safely, toast } from '../ui.js';
import { checkAccess } from './forms-access.js';
import { asideIs, openAside } from './forms-kit.js';
import { UNIT, toPt, toUnit } from './pages.js';

const tell = (doc, cmd, args) => call(cmd, { doc, ...args });
const ALL = (doc) => [...doc.pages.keys()];
export const PDFA = {
  a2b: ['PDF/A-2b', 'The usual choice. Keeps layers and see-through colours, but no attached files.'],
  a2u: ['PDF/A-2u', 'Like 2b, and every letter can also be searched and copied.'],
  a3b: ['PDF/A-3b', 'Like 2b, and attached files of any kind stay in it, for example the data of an invoice.'],
  a1b: ['PDF/A-1b', 'The oldest and strictest one. Take it only if somebody asks for it: see-through parts and layers are not allowed.'],
};
export const levelField = (value) => ({ id: 'level', label: 'Standard', type: 'select', options: Object.entries(PDFA).map(([k, [t]]) => [k, t]), value: value ?? 'a2b' });
/** A form with a choice of the standard, which says what each one means. */
export const askLevel = (o) => {
  const say = h('p', { class: 'small level', role: 'status' });
  return askForm({ ...o, extra: say, change: (v) => { say.textContent = PDFA[v.level]?.[1] ?? ''; } });
};
const range = (pages) => pages.map((p) => p + 1).reduce((out, p) => {
  const last = out.at(-1);
  if (last?.[1] === p - 1) last[1] = p; else out.push([p, p]);
  return out;
}, []).map(([a, b]) => (a === b ? `${a}` : `${a}–${b}`)).join(', ');
const pagesText = (pages) => (pages.length ? `${pages.length === 1 ? 'Page' : 'Pages'} ${range(pages)}` : '');

/** Makes the copy and compares it with the document. `pictures` are the pages that become pictures. */
async function makeCopy(doc, count, level, pictures, step, stopped) {
  const total = pictures.length + count + 1;
  let done = 0;
  const go = (text) => { if (stopped()) throw CANCELLED; step(done++, total, text); };
  await tell(doc, 'archive_start', { level, pictures });
  for (const page of pictures) {
    go(`Page ${page + 1} becomes a picture`);
    await tell(doc, 'archive_picture', { page });
  }
  go('Making the copy and checking it…');
  const copy = await tell(doc, 'archive_build');
  const differ = [];
  for (let page = 0; page < count; page++) {
    go(`Comparing page ${page + 1} of ${count}`);
    if (!(await tell(doc, 'archive_look', { page }))) differ.push(page);
  }
  const wrong = new Set([...differ, ...copy.faults.filter((f) => f.help === 'picture').flatMap((f) => f.pages)]);
  return { ...copy, differ, wrong: [...wrong].sort((a, b) => a - b), good: !copy.faults.length && !differ.length };
}
/** Tries it, and once more with the pages as pictures that could not be kept, if `may(copy)` allows it. */
export async function archiveJob(doc, count, level, may, step, stopped) {
  let pictures = [];
  let copy = await makeCopy(doc, count, level, pictures, step, stopped);
  // A page can stand in the way of another one, but not more than a few times.
  for (let n = 0; n < 3 && !copy.good; n++) {
    const more = copy.wrong.filter((p) => !pictures.includes(p));
    if (!more.length || !(await may(copy, more))) break;
    pictures = [...pictures, ...more].sort((a, b) => a - b);
    copy = await makeCopy(doc, count, level, pictures, step, stopped);
  }
  return copy;
}

const list = (items) => h('ul', { class: 'faults' }, items.map(([kind, text, pages]) => h('li', { class: kind }, icon({ problem: 'warn', note: 'info' }[kind]), h('div', {}, text, pages.length > 0 && h('div', { class: 'on-pages' }, pagesText(pages))))));
/** What is different in a copy, with the pages. */
export const noteList = (notes) => list(notes.map((n) => ['note', n.text, n.pages]));
const troubles = (copy) => [...copy.faults.map((f) => ['problem', f.text, f.pages]), ...(copy.differ.length ? [['problem', 'The page would look different.', copy.differ]] : [])];

async function saveForArchiving(first) {
  const { doc } = S;
  const { level } = await askLevel({
    title: 'Save for archiving', ok: 'Continue',
    note: 'Makes a copy that can still be opened and looks the same in many years: everything it needs is inside, and nothing in it runs by itself. Your document stays as it is.',
    fields: [levelField(first ?? prefs.get('archive-level', 'a2b'))],
  });
  prefs.set('archive-level', level);
  const [name] = PDFA[level];
  let copy;
  try {
    // The question comes between two runs, so that no two boxes lie on top of each other.
    const work = (pictures) => progress(`Making a copy as ${name}`, (step, stopped) => makeCopy(doc.id, doc.pages.length, level, pictures, step, stopped));
    let pictures = [];
    copy = await work(pictures);
    while (!copy.good) {
      const more = copy.wrong.filter((p) => !pictures.includes(p));
      const go = await dialog({
        title: more.length ? `${plural(more.length, 'page')} cannot be kept as ${more.length === 1 ? 'it is' : 'they are'}` : `This file cannot be saved as ${name}`, wide: true,
        body: [list(troubles(copy)), h('p', {}, more.length ? `In the copy, ${more.length === 1 ? 'this page' : 'these pages'} can become ${more.length === 1 ? 'a picture that looks' : 'pictures that look'} the same. The text can still be searched and copied, but it is no longer sharp at any size, and the file gets larger.` : 'Nothing was saved.')],
        actions: more.length ? [{ text: 'Cancel', value: '' }, { text: more.length === 1 ? 'Make It a Picture' : 'Make Them Pictures', value: 'go', primary: true }] : [{ text: 'Close', value: '', primary: true }],
      });
      if (!go) return;
      pictures = [...pictures, ...more].sort((a, b) => a - b);
      copy = await work(pictures);
    }
    const ok = await dialog({
      title: 'The copy is ready', wide: true,
      body: [
        h('p', {}, `It has passed ${APP}’s own check for ${name}, and every page looks as before. If an office or archive asks for proof, let their checker look at it too.`),
        copy.notes.length > 0 && [h('p', {}, 'This is different in the copy:'), noteList(copy.notes)],
      ].flat().filter(Boolean),
      actions: [{ text: 'Cancel', value: '' }, { text: 'Save…', value: 'save', primary: true }],
    });
    if (!ok) return;
    const path = await pickSave('pdf', `${doc.info.name.replace(/\.pdf$/i, '')} ${name.replace('/', '')}.pdf`);
    if (!path) return;
    await tell(doc.id, 'archive_save', { path });
    toast(`Saved as ${name}.`);
  } finally { if (S.docs.includes(doc)) await tell(doc.id, 'archive_stop'); }
}

// ---- The check

const GOALS = [...Object.entries(PDFA).map(([k, [t]]) => [k, `Archiving: ${t}`]), ['print', 'Print shop'], ['access', 'People with a screen reader (PDF/UA-1)']];
let seen = null;

async function trim(doc) {
  const v = await askForm({
    title: 'Where the paper is cut', ok: 'Set', wide: false,
    note: 'What lies beyond is cut off. Take 3 mm if colours or pictures reach the edge and the page was made larger for that. Take 0 if the page has its final size already.',
    fields: [{ id: 'bleed', label: `Distance from the edge of the page (${UNIT})`, type: 'number', min: 0, max: toUnit(300), step: 'any', value: 0 }],
    check: (x) => (x.bleed == null ? 'Type a distance.' : null),
  });
  await doc.run('set_trim', { pages: ALL(doc), bleed: toPt(v.bleed) }, { pages: [] });
}
async function embed(doc) {
  const { left } = await doc.run('embed_fonts', {}, { pages: ALL(doc) });
  toast(left.length ? `This computer does not have ${left.map((n) => `“${n}”`).join(', ')}. The other fonts are inside now.` : 'All fonts are inside the file now.');
}
async function thicken(doc) {
  const v = await askForm({
    title: 'Thicken thin lines', ok: 'Thicken', wide: false, note: 'Thinner lines get this width. All others stay as they are.',
    fields: [{ id: 'least', label: 'Width in points', type: 'number', min: 0.05, max: 5, step: 'any', value: 0.25 }],
    check: (x) => (x.least == null ? 'Type a width.' : null),
  });
  const { count } = await doc.run('thicken', { pages: ALL(doc), least: v.least }, { pages: ALL(doc) });
  toast(`${plural(count, 'line')} made wider.`);
}
/** What can be done about a remark for print. */
const FIXES = {
  font: ['Put them inside', embed], hairline: ['Thicken…', thicken], trim: ['Set it…', trim], bleed: ['Change…', trim],
};
const RULES = { font: 'All fonts are inside the file', sharpness: 'All larger pictures are sharp enough', rgb: 'No colours made for screens', hairline: 'No lines that are too thin', transparency: 'Nothing is see-through', trim: 'It says where the paper is cut' };
/** So many pages go into one command. Each command reads the whole file once. */
const CHUNK = 20;

async function checkPrint(doc, least, rules) {
  const found = new Map();
  const ok = await progress('Checking for print', async (step, stopped) => {
    for (let at = 0; at < doc.pages.length; at += CHUNK) {
      if (stopped()) return false;
      step(at, doc.pages.length, `Page ${at + 1} of ${doc.pages.length}`);
      for (const r of await tell(doc.id, 'check_print', { pages: ALL(doc).slice(at, at + CHUNK), least })) {
        if (rules && !rules.includes(r.rule)) continue;
        const old = found.get(r.text);
        if (old) old.places.push(...r.places); else found.set(r.text, r);
      }
    }
    return true;
  });
  return ok ? [...found.values()] : null;
}
async function findings(doc, { goal, least }) {
  if (goal === 'print') {
    const found = await checkPrint(doc, least);
    if (!found) return null;
    const out = found.map((r) => ({ state: r.grade === 'problem' ? 'bad' : 'look', text: r.text, places: r.places, fix: FIXES[r.rule] }));
    const had = new Set(found.map((r) => r.rule));
    return [...out, ...Object.entries(RULES).filter(([k]) => !had.has(k)).map(([, text]) => ({ state: 'good', text, places: [] }))];
  }
  const faults = await tell(doc.id, 'check_standard', { level: goal });
  return faults.map((f) => ({ state: 'bad', text: f.text, places: f.pages.map((page) => ({ page })), help: f.help }));
}
const HEADS = { bad: 'To fix', look: 'Good to know', good: 'In order' };
function draw() {
  const { doc, goal, items } = seen;
  const count = (s) => items.filter((f) => f.state === s).length;
  const title = goal === 'print' ? 'Check for print' : `Check for ${PDFA[goal][0]}`;
  const place = (p) => h('button', { type: 'button', class: 'to-page', 'aria-label': `Go to page ${p.page + 1}${p.note ? `, ${p.note}` : ''}`, onclick: () => doc.view.goTo(p.page, p.rect ?? undefined) }, `Page ${p.page + 1}`, p.note && h('small', {}, p.note));
  const act = (text, run) => button({ text, onclick: safely(async () => { const { rev } = doc.info; await run(doc); if (asideIs('standard') && doc === S.doc && doc.info.rev !== rev) await check(seen); }) });
  const item = (f) => h('li', { class: `finding ${f.state}` }, h('b', {}, f.text),
    f.places.length > 0 && h('div', { class: 'places' }, f.places.slice(0, 40).map(place), f.places.length > 40 && h('small', {}, `and ${f.places.length - 40} more`)),
    f.fix && h('div', { class: 'row' }, act(...f.fix)));
  const archive = PDFA[goal] && count('bad') > 0;
  const say = goal === 'print'
    ? (count('bad') ? `${plural(count('bad'), 'thing')} may go wrong in print.` : 'Nothing is likely to go wrong in print.')
    : count('bad') ? `The file does not follow ${PDFA[goal][0]}: ${plural(count('bad'), 'rule')} broken.` : `No broken rule of ${PDFA[goal][0]} was found.`;
  openAside('standard', title, h('div', { class: 'props report standard' },
    h('p', { class: count('bad') ? 'small' : 'fine' }, say),
    seen.rev !== doc.info.rev && h('div', { class: 'stale' }, h('span', {}, 'The document has changed since this check.'), button({ text: 'Check again', onclick: safely(() => check(seen)) })),
    archive && h('div', { class: 'row' }, button({ text: 'Save a copy that does…', class: 'primary', onclick: safely(() => saveForArchiving(goal)) })),
    archive && items.some((f) => f.help === 'nothing') && h('p', { class: 'small' }, 'Some of this cannot be put right by saving a copy.'),
    ['bad', 'look', 'good'].map((s) => count(s) > 0 && h('section', {}, h('h3', {}, HEADS[s]), h('ul', { class: 'findings' }, items.filter((f) => f.state === s).map(item)))),
    h('div', { class: 'row' }, button({ text: 'Check for something else…', onclick: safely(() => runFeature('check-standard')) })),
    h('p', { class: 'small' }, goal === 'print' ? 'The print shop has the last word. Ask for its rules.' : `This is ${APP}’s own check. It is not a certificate.`)));
}
async function check({ goal, least }) {
  const { doc } = S;
  const { rev } = doc.info;
  const items = await findings(doc, { goal, least });
  if (!items || doc !== S.doc) return;
  seen = { doc, rev, goal, least, items };
  draw();
}
on('changed', (doc) => { if (doc === S.doc && asideIs('standard') && seen?.doc === doc && seen.rev !== doc.info.rev) draw(); });

async function checkStandard() {
  const last = prefs.get('standard', {});
  const v = await askForm({
    title: 'Check for a standard or for print', ok: 'Check',
    fields: [
      { id: 'goal', label: 'The file is for', type: 'select', options: GOALS, value: last.goal ?? 'a2b' },
      { id: 'least', label: 'Pictures should have at least (dots per inch)', type: 'number', min: 30, max: 2400, step: 1, value: last.least ?? 200, when: (x) => x.goal === 'print', note: '300 for books and photos, 150 for posters.' },
    ],
    check: (x) => (x.goal === 'print' && !x.least ? 'Type the dots per inch.' : null),
  });
  prefs.set('standard', { goal: v.goal, least: v.least ?? last.least });
  if (v.goal !== 'access') return check(v);
  // PDF/UA wants the fonts inside too, which the check for screen readers does not look at.
  const { doc } = S;
  const fonts = await checkPrint(doc, 1, ['font']);
  if (!fonts) return undefined;
  return checkAccess(fonts.length
    ? fonts.map((f) => ({ state: 'bad', title: f.text.split(',')[0], text: `PDF/UA wants all fonts inside. It is used on ${pagesText(f.places.map((p) => p.page)).toLowerCase()}.`, fixes: [{ text: 'Put them inside', run: () => embed(doc) }] }))
    : [{ state: 'good', title: 'All fonts are inside the file', text: '', fixes: [] }]);
}

feature({ id: 'save-archive', group: 'Convert', title: 'Save for archiving', text: 'Saves a copy that keeps the rules of PDF/A.', icon: 'archive', run: () => saveForArchiving() });
feature({ id: 'check-standard', group: 'Check', title: 'Check for a standard', text: 'Looks whether the file is ready for an archive (PDF/A), a print shop or a screen reader.', icon: 'standard', run: checkStandard });
