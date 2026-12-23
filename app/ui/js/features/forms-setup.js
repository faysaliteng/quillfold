// The accessibility setup: goes through all that a document needs for screen readers, one step after the other.
import { call } from '../host.js';
import { S, setTool } from '../tools.js';
import { $, button, h, on, plural, report, safely } from '../ui.js';
import { allTips } from './forms-data.js';
import { checkAccess, checkTables, describePictures, everyPage, giveLang, giveTitle, langName, readingOrder, tagDocument } from './forms-access.js';

/**
 * The steps: `look(a)` tells how things are, as [state, words], where the state is good, bad or look (a person has to judge).
 * `does` is the button that opens the right tool.
 */
const STEPS = [
  { title: 'Title', look: (a) => (!a.title ? ['bad', 'The document has no title. It tells people what they have opened.'] : !a.shows_title ? ['bad', `The title is “${a.title}”, but programs show the file name instead.`] : ['good', `The title is “${a.title}”.`]), does: ['Set title…', giveTitle] },
  { title: 'Language', look: (a) => (a.lang ? ['good', `The language is ${langName(a.lang)}.`] : ['bad', 'No language is set. Screen readers choose their voice by it.']), does: ['Set language…', giveLang] },
  { title: 'Tags', look: (a) => (a.tagged ? ['good', 'The document has tags, which say what is a heading, a paragraph, a list or a table.'] : ['bad', 'The document has no tags. They say what is a heading, a paragraph, a list or a table. The next steps build on them.']), does: ['Tag document…', tagDocument, (a) => !a.tagged] },
  { title: 'Names of fields', look: (a) => (!a.fields ? ['good', 'There are no form fields.'] : a.fields_without_tip ? ['bad', `${a.fields_without_tip} of ${plural(a.fields, 'field')} have no tooltip. It is read out to say what belongs in the field.`] : ['good', 'All form fields have a tooltip.']), does: ['Tooltips…', allTips, (a) => a.fields > 0] },
  { title: 'Reading order', tags: true, look: () => ['look', 'Look at each page: are the parts numbered in the order in which they should be read, and are the headings marked as headings?'], does: ['Look at it', readingOrder] },
  { title: 'Pictures', tags: true, look: async () => {
    const all = (await everyPage('Looking for pictures', 'figures'))?.flat();
    if (!all) return ['look', 'The search for pictures was stopped.'];
    const open = all.filter((f) => !f.alt.trim()).length;
    return !all.length ? ['good', 'There are no pictures that need a description.'] : open ? ['bad', `${open} of ${plural(all.length, 'picture')} have no description.`] : ['look', `All ${plural(all.length, 'picture')} have a description. Do the words fit?`];
  }, does: ['Describe pictures…', describePictures] },
  { title: 'Tables', tags: true, look: (a) => (!a.tables ? ['good', 'The tags know of no tables.'] : a.tables_without_head ? ['bad', `${a.tables_without_head} of ${plural(a.tables, 'table')} do not say which cells are headings.`] : ['look', `${plural(a.tables, 'table')} with headings. Are they the right ones?`]), does: ['Table headings…', checkTables, (a) => a.tables > 0] },
  { title: 'Full check', look: () => ['look', 'The last step looks at the whole document again, also at the contrast of the text. It lists what is still open, and can be saved as a report.'], does: ['Run the check', () => checkAccess()] },
];

let now = null;
let bar = null;
let run = 0;

async function draw() {
  const mine = ++run;
  const { doc, i } = now;
  const s = STEPS[i];
  const a = await call('access', { doc: doc.id });
  const blocked = s.tags && !a.tagged;
  const [state, words] = blocked ? ['bad', 'This step needs tags. Go back to step 3 first, or leave it out.'] : await s.look(a);
  // In the meantime the person may have gone on or closed it.
  if (mine !== run || !now || doc !== S.doc) return;
  now.states[i] = state;
  const [text, does, when] = s.does;
  const go = (to) => safely(async () => {
    if (S.tool === 'reading') await setTool('select');
    now.i = to;
    await draw();
  });
  const old = bar;
  bar = h('section', { class: 'setup-bar', 'aria-label': 'Accessibility setup' },
    h('ol', { class: 'setup-steps' }, STEPS.map((x, k) => h('li', { class: [k === i && 'on', now.states[k]].filter(Boolean).join(' ') }, h('button', { type: 'button', title: x.title, 'aria-label': `Step ${k + 1}: ${x.title}`, 'aria-current': k === i ? 'step' : null, onclick: go(k) }, String(k + 1))))),
    h('div', { class: 'setup-text', role: 'status' }, h('b', {}, `Step ${i + 1} of ${STEPS.length}: ${s.title}`), h('span', { class: state }, words)),
    h('div', { class: 'setup-buttons' },
      !blocked && (!when || when(a)) && button({ text, onclick: safely(async () => { await does(a); }) }),
      button({ text: 'Back', disabled: !i, onclick: go(i - 1) }),
      i + 1 < STEPS.length ? button({ text: 'Next', class: state === 'bad' ? '' : 'primary', onclick: go(i + 1) }) : button({ text: 'Finish', class: 'primary', onclick: stop }),
      button({ icon: 'close', label: 'Close the setup', onclick: stop })));
  if (old) old.replaceWith(bar); else $('stage').before(bar);
}
function stop() {
  run++;
  bar?.remove();
  [now, bar] = [null, null];
}
export async function startSetup() {
  if (now?.doc === S.doc) return;
  stop();
  now = { doc: S.doc, i: 0, states: [] };
  await draw();
}
on('active', () => { if (now && now.doc !== S.doc) stop(); });
on('changed', (doc) => { if (now?.doc === doc) draw().catch(report); });
