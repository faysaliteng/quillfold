// The assistant: questions about the document, summaries, and new words for chosen text, from the model that the user
// has chosen. The requests are made in Rust. This part never sees the key again once it is stored.
import { colorOf } from '../comment.js';
import { nearest } from '../edit.js';
import { feature } from '../features.js';
import { call } from '../host.js';
import { Editor, read } from '../rich.js';
import { addPanel, showSide } from '../side.js';
import { selection, selectionActions } from '../text.js';
import { S, addDecorator, redecorate, settle } from '../tools.js';
import { CANCELLED, askForm, button, dialog, emit, h, on, plural, popupMenu, prefs, progress, report, safely, toast } from '../ui.js';
import { openWeb } from './marks/links.js';

// ---- Who answers

/** The providers: [id, name, whether it runs on this computer, where its keys are made]. */
const PROVIDERS = [
  ['anthropic', 'Anthropic (Claude)', false, 'platform.claude.com'],
  ['openai', 'OpenAI (GPT)', false, 'platform.openai.com'],
  ['gemini', 'Google Gemini', false, 'aistudio.google.com'],
  ['openrouter', 'OpenRouter (models of many makers)', false, 'openrouter.ai'],
  ['ollama', 'Ollama, on this computer', true],
  ['lmstudio', 'LM Studio, on this computer', true],
  ['other', 'Another address with the format of OpenAI', false],
];
const START = { anthropic: { model: 'claude-opus-5-6' } };
const LOCAL = { ollama: 'http://localhost:11434', lmstudio: 'http://localhost:1234/v1', other: 'https://' };
const ownAddress = (id) => id in LOCAL;

/** {on: provider or null, by: {provider: {url, model, input, output, context, away}}, agreed: [addresses]}. The key is never in here. */
const saved = () => ({ on: null, agreed: [], ...prefs.get('ai', {}), by: { ...START, ...prefs.get('ai', {}).by } });
const who = (s = saved()) => ({ provider: s.on, url: '', ...s.by[s.on] });
/** What the engine side says about the provider: {name, host, address, here, needs, key, place}. */
let place = null;
let looked = '';
async function look() {
  const now = JSON.stringify(who());
  if (now === looked) return;
  const found = saved().on ? await call('ai_look', who()).catch((e) => ({ error: e.message })) : null;
  [place, looked] = [found, now];
}
/** Where the text ends up. Ollama also lists models that run somewhere else. */
const goesTo = () => (who().away ? new URL(who().away).host : place.here ? null : place.host);

// ---- Settings

async function settings() {
  const s = saved();
  let id = s.on ?? 'anthropic';
  let models = [];
  let testing = null;
  const mine = () => (s.by[id] ??= {});
  const provider = h('select', { 'aria-label': 'Provider', onchange: () => { keep(); id = provider.value; models = []; show(); } }, PROVIDERS.map(([v, name]) => h('option', { value: v, selected: v === id }, name)));
  const url = h('input', { type: 'text', 'aria-label': 'Address', spellcheck: false, autocapitalize: 'off', onchange: () => { keep(); models = []; show(); } });
  const key = h('input', { type: 'password', 'aria-label': 'Key', autocomplete: 'off', spellcheck: false });
  const keyNote = h('small');
  const forget = button({ text: 'Remove the key', onclick: safely(async () => { await call('ai_forget', me()); await show(); }) });
  const list = h('datalist', { id: 'ai-models' });
  const model = h('input', { type: 'text', 'aria-label': 'Model', spellcheck: false, autocapitalize: 'off', oninput: () => { keep(); tellModel(); } });
  model.setAttribute('list', 'ai-models');
  const modelNote = h('small');
  const context = h('input', { type: 'number', min: 1024, max: 2000000, step: 1024, 'aria-label': 'Space of the model' });
  const result = h('p', { class: 'ai-result', role: 'status' });
  const say = (text, bad) => { result.textContent = text; result.classList.toggle('bad', !!bad); };
  const me = () => ({ provider: id, ...mine() });
  const row = (label, note, ...kids) => h('div', { class: 'field' }, h('span', {}, label), h('div', { class: 'row' }, kids), note);
  const addressRow = row('Address', h('small', {}, 'It has to begin with https://, unless it is this computer.'), url);
  const keyRow = row('Key', keyNote, key, forget);
  const contextRow = row('Space of the model, in tokens', h('small', {}, 'How much it holds at once, text and answer together. A token is about three quarters of a word. Longer texts are read in parts.'), context);
  const getList = button({ text: 'Get the list', onclick: () => run(async () => { await getModels(); say(models.length ? `${plural(models.length, 'model')} found. Choose one in the field.` : 'The list is empty.'); }) });
  const test = button({ text: 'Test', onclick: () => (testing ? stopTest() : run(tryIt)) });

  function keep() {
    const m = mine();
    if (ownAddress(id)) m.url = url.value.trim();
    m.context = +context.value || 8192;
    if (m.model === model.value.trim()) return;
    for (const k of ['input', 'output', 'away']) delete m[k];
    m.model = model.value.trim();
    learn();
  }
  /** What the list says about the chosen model is needed later. */
  function learn() {
    const m = models.find((x) => x.id === mine().model);
    if (m) Object.assign(mine(), { input: m.input ?? undefined, output: m.output ?? undefined, away: m.away ?? undefined });
  }
  function tellModel() {
    const m = mine();
    modelNote.textContent = m.away ? `This model does not run on this computer. Ollama passes the text on to ${new URL(m.away).host}.`
      : id === 'anthropic' && m.model === 'claude-opus-5-6' ? 'For this model, Anthropic keeps what is sent for 30 days.' : 'Choose one from the list of the provider, or type its name.';
  }
  async function show() {
    const m = mine();
    const [, , here, where] = PROVIDERS.find((p) => p[0] === id);
    addressRow.hidden = contextRow.hidden = !ownAddress(id);
    url.value = m.url || LOCAL[id] || '';
    context.value = m.context ?? 8192;
    model.value = m.model ?? '';
    key.value = '';
    say('');
    fillList();
    tellModel();
    const asked = id;
    const seen = await call('ai_look', me()).catch((e) => { if (url.value !== LOCAL.other) say(e.message, true); return null; });
    if (asked !== id) return;
    key.placeholder = seen?.key ? 'A key is kept. Type a new one to change it.' : here || id === 'other' ? 'Only if one is asked for' : '';
    keyNote.textContent = `${where ? `You make a key on ${where}. ` : ''}It is kept in the ${seen?.place ?? 'key store of this computer'} and only sent to ${seen?.host ?? 'this address'}.`;
    forget.hidden = !seen?.key;
  }
  function fillList() { list.replaceChildren(...models.map((m) => h('option', { value: m.id }, m.away ? `${m.id}, not on this computer` : m.name && m.name !== m.id ? m.name : ''))); }
  /** Puts a typed key into the key store, and forgets it here. */
  async function storeKey() {
    keep();
    if (!key.value) return;
    await call('ai_key', { ...me(), key: key.value });
    await show();
  }
  async function getModels() {
    await storeKey();
    models = await call('ai_models', me());
    learn();
    fillList();
    tellModel();
  }
  async function run(work) {
    for (const b of [getList, test]) b.disabled = true;
    say('One moment…');
    try { await work(); } catch (e) { say(e.message, true); }
    for (const b of [getList, test]) b.disabled = false;
  }
  async function tryIt() {
    await storeKey();
    // Whether a model runs elsewhere is only in the list.
    if (id === 'ollama') await getModels();
    testing = await call('ai_test', me());
    test.disabled = false;
    test.lastChild.textContent = 'Stop';
    try {
      const end = await follow(testing);
      if (end.error) say(end.error.text, end.error.kind !== 'stopped');
      else say(`It works. ${mine().model} has answered.`);
    } finally { testing = null; test.lastChild.textContent = 'Test'; }
  }
  const stopTest = () => call('ai_stop', { job: testing }).catch(report);

  const r = await dialog({
    title: 'Assistant settings', wide: true,
    body: [
      h('p', {}, 'The assistant is off until you set it up. It uses the model that you choose, and your own account there. Nothing is sent until you press a button, and you see before what it will be.'),
      h('label', { class: 'field' }, h('span', {}, 'Provider'), provider), addressRow, keyRow, row('Model', modelNote, model, list, getList), contextRow,
      h('div', { class: 'row ai-test' }, test, h('small', {}, 'Sends one short question, and nothing of your document.')), result,
    ],
    actions: [s.on && { text: 'Turn Off', value: 'off', apart: true }, { text: 'Cancel', value: '' }, { text: 'Save', value: 'save', primary: true }].filter(Boolean),
    setup: (d) => {
      show().catch(report);
      const ok = d.querySelector('footer .primary');
      ok.addEventListener('click', async (e) => {
        e.preventDefault();
        ok.disabled = true;
        try {
          await storeKey();
          const now = await call('ai_look', me());
          if (now.needs && !now.key) throw new Error('Enter a key first.');
          if (!mine().model) throw new Error('Choose a model first.');
          d.close('save');
        } catch (x) { say(x.message, true); }
        ok.disabled = false;
      });
    },
  });
  if (testing) stopTest();
  if (r === 'off') prefs.set('ai', { ...prefs.get('ai', {}), on: null });
  if (r === 'save') prefs.set('ai', { ...s, on: id });
  looked = '';
  fill();
  if (r === 'off') toast('The assistant is off. Keys stay in the key store until you remove them in the settings.');
}

/** Waits for the end of a job, and hands on what is there so far. */
async function follow(job, told = () => {}) {
  let [text, at, pause] = ['', 0, 60];
  for (;;) {
    const s = await call('ai_poll', { job, from: at });
    pause = s.at === at ? Math.min(pause + 40, 400) : 60;
    text += s.text;
    at = s.at;
    s.text = text;
    if (s.done) return s;
    told(s);
    await new Promise((r) => setTimeout(r, pause));
  }
}

// ---- What the next question will send

let scope = 'page';
let typed = '';
/** Text that was chosen on a page: {doc, ver, page, parts}. It stays chosen while the user is in the panel. */
let picked = null;
const verOf = (doc, i) => doc.pages[i]?.ver;
const stillThere = () => picked && picked.doc === S.doc && picked.parts.every((p) => verOf(S.doc, p.page) === p.ver);

document.addEventListener('selectionchange', () => {
  if (!saved().on || !S.doc) return;
  const parts = selection();
  if (parts.length) picked = { doc: S.doc, parts: parts.map((p) => ({ page: p.pv.i, ver: p.pv.page.ver, text: p.text, rect: p.rect, from: p.from, at: p.span.at, end: p.span.lastOfBlock })) };
  else if (!picked || document.activeElement?.closest('.assistant, dialog, .menu')) return;
  else picked = null;
  later();
});
let timer;
const later = () => { clearTimeout(timer); timer = setTimeout(() => { if (panel.isConnected) fill(); }, 150); };
/** Shows which text is meant while the cursor is in the panel. */
addDecorator((pv) => {
  pv.el.querySelector('.ai-picked')?.remove();
  if (!stillThere() || !panel.isConnected || selection().length) return;
  const rects = picked.parts.filter((p) => p.page === pv.i).map((p) => p.rect);
  if (rects.length) pv.marks.after(h('div', { class: 'spoken ai-picked' }, rects.map((r) => h('i', { style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } }))));
});

/** Reads "1-3, 7" as places of pages. */
function pagesOf(text, count) {
  const out = new Set();
  for (const part of text.split(/[,;\s]+/).filter(Boolean)) {
    const m = part.match(/^(\d+)(?:[-–](\d+))?$/);
    const [a, b] = m ? [+m[1], +(m[2] ?? m[1])] : [0, 0];
    if (!a || a > b || b > count) throw new Error(`There is no page “${part}”. Write numbers from 1 to ${count}, such as 1-3, 5.`);
    for (let i = a; i <= b; i++) out.add(i - 1);
  }
  if (!out.size) throw new Error('Write which pages, such as 1-3, 5.');
  return [...out].sort((a, b) => a - b);
}
const range = (list) => {
  const runs = [];
  for (const p of list) { if (runs.at(-1)?.[1] === p - 1) runs.at(-1)[1] = p; else runs.push([p, p]); }
  return `${list.length === 1 ? 'page' : 'pages'} ${runs.map(([a, b]) => (a === b ? a + 1 : `${a + 1}–${b + 1}`)).join(', ')}`;
};
/** What is meant at the moment: {doc, pages, texts, name}. */
function meant() {
  const { doc } = S;
  if (scope === 'picked' && stillThere()) {
    const texts = [];
    for (const p of picked.parts) {
      const last = texts.at(-1);
      if (last?.page === p.page && !last.end) last.text += `\n${p.text}`;
      else texts.push({ page: p.page, text: p.text });
      texts.at(-1).end = p.end;
    }
    return { doc, texts: texts.map(({ page, text }) => ({ page, text })), pages: [...new Set(texts.map((t) => t.page))], name: 'the chosen text' };
  }
  const pages = scope === 'all' ? doc.pages.map((_, i) => i) : scope === 'some' ? pagesOf(typed, doc.pages.length) : [S.view.current ?? 0];
  return { doc, pages, name: scope === 'all' ? 'the whole document' : range(pages) };
}
/** Lets the engine take the text out of the document. The same text is not taken twice. */
let taken = null;
async function gather(m, step, stopped) {
  const mark = JSON.stringify([m.doc.id, m.texts ?? m.pages.map((i) => [i, verOf(m.doc, i)])]);
  if (taken?.mark === mark) return taken;
  let sum = m.texts ? await call('ai_gather', { doc: m.doc.id, texts: m.texts }) : null;
  for (let k = 0; !m.texts && k < m.pages.length; k += 20) {
    if (stopped?.()) return null;
    step?.(k, m.pages.length);
    sum = await call('ai_gather', { doc: m.doc.id, basket: sum?.basket ?? null, pages: m.pages.slice(k, k + 20) });
  }
  return (taken = { mark, ...sum });
}

// ---- The panel

const talks = new WeakMap();
/** The questions about a document: {entries, job}. */
const talkOf = (doc) => { if (!talks.has(doc)) talks.set(doc, { doc, entries: [], job: null }); return talks.get(doc); };

const entries = h('div', { class: 'list talk', role: 'log', 'aria-label': 'Answers' });
const question = h('textarea', { rows: 3, placeholder: 'Ask about this document', 'aria-label': 'Question', onkeydown: (e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); ask('ask'); } } });
const scopes = h('select', { 'aria-label': 'What goes along', onchange: () => { scope = scopes.value; fill(); if (scope === 'some') some.focus(); } });
const some = h('input', { type: 'text', 'aria-label': 'Which pages', placeholder: '1-3, 5', oninput: () => { typed = some.value; later(); } });
const goes = h('p', { class: 'small goes', role: 'status' });
const send = button({ text: 'Send', class: 'primary', onclick: () => (S.doc && talkOf(S.doc).job ? stop(talkOf(S.doc)) : ask('ask')) });
const quick = h('div', { class: 'quick' });
const asking = h('div', { class: 'asking' }, quick, h('div', { class: 'row' }, scopes, some), goes, question, h('div', { class: 'row' }, button({ icon: 'options', label: 'Assistant settings', onclick: safely(settings) }), button({ text: 'New talk', title: 'Forget the questions and answers about this document', onclick: () => clear() }), h('span', { class: 'space' }), send));
const intro = h('div', { class: 'list' });
const panel = h('div', { class: 'panel assistant' }, intro, entries, asking);

const TASKS = [['summary', 'Summarise'], ['explain', 'Explain'], ['points', 'Key points'], ['translate', 'Translate…']];
const TONES = [['friendly', 'Friendlier'], ['formal', 'More formal'], ['simple', 'Simpler'], ['firm', 'Firmer']];
const CHANGES = [['rewrite', 'Write anew'], ['correct', 'Correct mistakes'], ['shorten', 'Shorter'], ['longer', 'Longer']];
const NAMES = Object.fromEntries([...TASKS, ...CHANGES]);

let filling = 0;
async function fill() {
  const run = ++filling;
  if (!S.doc) return;
  const { doc } = S;
  await look();
  if (run !== filling || doc !== S.doc) return;
  const ready = !!saved().on && place && !place.error;
  intro.hidden = ready;
  entries.hidden = asking.hidden = !ready;
  if (!ready) {
    intro.replaceChildren(...[
      h('p', {}, 'The assistant answers questions about a document, sums it up, explains and translates it, and suggests other words for text that you choose.'),
      h('p', {}, 'It is off. To use it, choose a provider and enter your own key, or a model that runs on this computer. Then the text that you ask about goes there. Everything else in Quillfold works without it.'),
      place?.error && h('p', { class: 'complaint' }, place.error),
      button({ text: 'Set up…', class: 'primary', onclick: safely(settings) }),
    ].filter(Boolean));
    return;
  }
  const t = talkOf(doc);
  // Chosen text is what most people then ask about.
  const there = stillThere();
  if (there && picked.told !== true) { picked.told = true; scope = 'picked'; }
  if (!there && scope === 'picked') scope = 'page';
  scopes.replaceChildren(...[there && ['picked', 'The chosen text'], ['page', 'This page'], ['some', 'Some pages'], ['all', 'The whole document']].filter(Boolean).map(([v, text]) => h('option', { value: v, selected: v === scope }, text)));
  some.hidden = scope !== 'some';
  const busy = !!t.job;
  quick.replaceChildren(...[...TASKS.map(([id, text]) => button({ text, disabled: busy, onclick: () => ask(id) })),
    there && button({ text: 'Change this text', class: 'more', disabled: busy, onclick: (e) => popupMenu(e.currentTarget, [...CHANGES.map(([id, text]) => ({ text, run: () => change(id) })), null, ...TONES.map(([id, text]) => ({ text, run: () => change('tone', id) }))]) })].filter(Boolean));
  send.lastChild.textContent = busy ? 'Stop' : 'Send';
  entries.replaceChildren(...t.entries.map((e) => e.el));
  redecorate();
  await tellWhatGoes(run);
}
async function tellWhatGoes(run) {
  let text;
  let bad = false;
  try {
    const m = meant();
    const long = m.pages.length > 40;
    if (!long || taken) goes.textContent = `Next: ${m.name}. Counting the words…`;
    const g = await gather(m, (k, n) => { if (run === filling && long) goes.textContent = `Next: ${m.name}. Counting the words, ${k} of ${n} pages…`; }, () => run !== filling);
    if (!g || run !== filling) return;
    const earlier = before(talkOf(m.doc)).length / 2;
    const to = goesTo();
    text = g.pieces ? `Next: ${m.name}, ${plural(g.words, 'word')}${earlier ? `, with ${earlier === 1 ? 'the last question and its answer' : `the last ${earlier} questions and answers`}` : ''}. ${to ? `Goes to ${to}` : 'Stays on this computer'} (${who().model}).` : `There is no text in ${m.name}. If it is a scan, use Recognise text first.`;
    if (g.pieces && g.empty.length) text += ` No text was found on ${range(g.empty)}.`;
    bad = !g.pieces;
  } catch (e) { [text, bad] = [e.message, true]; }
  if (run !== filling) return;
  goes.textContent = text;
  goes.classList.toggle('bad', bad);
}
addPanel('assistant', 'AI assistant', panel, fill);
on('page', () => { if (scope === 'page' && saved().on) later(); });
on('active', () => { picked = null; later(); });
// What was asked about a document that is closed is of no use any more.
on('tool', () => { for (const t of running) if (!S.docs.includes(t.doc)) stop(t); });
const running = new Set();
const stop = (t) => t.job && call('ai_stop', { job: t.job }).catch(report);
function clear() {
  const t = talkOf(S.doc);
  stop(t);
  t.entries = [];
  fill();
}
/** The talk so far, as far as it was answered. A few turns are enough to understand the next question. */
const before = (t) => t.entries.filter((e) => e.talk && e.text && !e.busy).slice(-4).flatMap((e) => [{ theirs: false, text: e.said }, { theirs: true, text: e.text }]);

// ---- Descriptions of pictures

/**
 * A button that asks for a description of a picture, for the window where people write them. What comes back stands
 * beside their own words until they take it. `lang` is the code of the document's language, if it has one.
 */
export async function describer(doc, { page, rect }, lang, words) {
  await look();
  if (!saved().on || !place || place.error) return '';
  const said = h('p', { class: 'proposal', role: 'status' });
  const take = button({ text: 'Use this', onclick: () => { words.value = said.textContent; words.focus(); } });
  take.hidden = true;
  const note = h('p', { class: 'small' });
  let job = null;
  const el = h('div', { class: 'describer' }, h('div', { class: 'row' }, button({ text: 'Suggest a description', onclick: safely(async (e) => {
    const b = e.currentTarget;
    if (job) return call('ai_stop', { job });
    await agreePicture();
    take.hidden = true;
    note.textContent = said.textContent = '';
    b.disabled = true;
    try {
      const { basket } = await call('ai_picture', { doc: doc.id, page, rect });
      job = await call('ai_ask', { ...who(), basket, to: Object.keys(LANGUAGES).find((l) => LANGUAGES[l] === lang || LANGUAGES[l] === lang?.split('-')[0]) ?? '' });
      b.lastChild.textContent = 'Stop';
      b.disabled = false;
      note.textContent = 'The model is looking at the picture…';
      const s = await follow(job, (now) => {
        said.textContent = now.text;
        // The window with the picture was closed.
        if (!el.isConnected) call('ai_stop', { job }).catch(report);
      });
      said.textContent = s.text.trim().replace(/\s+/g, ' ');
      take.hidden = !said.textContent || !!s.error;
      note.textContent = [s.error?.text, ...s.notes, !s.error && said.textContent ? 'A model can be wrong. Compare it with the picture before you use it.' : !s.error && 'The model gave no description.'].filter(Boolean).join(' ');
    } finally {
      job = null;
      b.disabled = false;
      b.lastChild.textContent = 'Suggest a description';
    }
  }) }), take), said, note);
  return el;
}
/** Pictures are something else than text, so they are asked about for themselves. */
async function agreePicture() {
  const to = goesTo();
  const where = `${to ?? place.address} pictures`;
  if (saved().agreed.includes(where)) return;
  const r = await dialog({
    title: to ? 'Send this picture?' : 'Give this picture to the model?', wide: true,
    body: [h('dl', { class: 'facts' }, [['What', 'This picture, as the page shows it, without comments'], ['Where', to ? `${who().away ? 'Ollama, which passes it on' : place.name} (${to})` : `${place.name}, on this computer`], ['Model', `${who().model}. It has to be one that can see pictures`]].flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, v)])),
      to ? `What ${place.name} does with it is written in its terms. Your key and your account are used, and it may cost money there. Do not send what you must keep secret.` : 'Nothing of it leaves this computer.',
      'You are asked this once for each address. Each picture is only sent when you press the button.'],
    actions: [{ text: 'Cancel', value: '' }, { text: to ? 'Send' : 'Go On', value: 'ok', primary: true }],
  });
  if (r !== 'ok') throw CANCELLED;
  prefs.set('ai', { ...saved(), agreed: [...new Set([...saved().agreed, where])] });
}

// ---- Asking

/** Says what goes where, before the first time and before every long text. */
async function agree(m, g, args) {
  const s = saved();
  const plan = await call('ai_plan', { ...args, basket: g.basket });
  const to = goesTo();
  const where = to ?? place.address;
  const known = s.agreed.includes(where);
  if (known && plan <= 3) return;
  const list = [
    ['What', `${m.name}, ${plural(g.words, 'word')}, and what you ask`],
    ['Where', to ? `${who().away ? 'Ollama, which passes it on' : place.name} (${to})` : `${place.name}, on this computer`],
    ['Model', who().model],
    ...(plan > 1 ? [['How', `Because it is long, in ${plan} parts, one after the other${args.change || args.task === 'translate' ? '' : ', and then at least once more for the answer from all parts'}. Each time counts as a request.`]] : []),
  ];
  const r = await dialog({
    title: to ? 'Send this text?' : 'Give this text to the model?', wide: true,
    body: [h('dl', { class: 'facts' }, list.flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, v)])),
      to ? `What ${place.name} does with it is written in its terms. Your key and your account are used, and it may cost money there. Do not send what you must keep secret.` : 'Nothing of it leaves this computer.',
      known ? '' : 'You are asked this once for each address, and again before long texts.'].filter(Boolean),
    actions: [{ text: 'Cancel', value: '' }, { text: to ? 'Send' : 'Go On', value: 'ok', primary: true }],
  });
  if (r !== 'ok') throw CANCELLED;
  prefs.set('ai', { ...saved(), agreed: [...new Set([...s.agreed, where])] });
}

/** Runs one question at a time for each document. */
const single = (fn) => safely(async (...a) => {
  const t = S.doc && talkOf(S.doc);
  if (!t || t.busy) return;
  t.busy = true;
  try { await fn(t, ...a); } finally { t.busy = false; }
});
/** Asks about what is meant at the moment. */
const ask = single(async (t, task) => {
  const said = question.value.trim();
  if (task === 'ask' && !said) return question.focus();
  const m = meant();
  const { to, as } = task === 'translate' ? await language(m) : { to: '' };
  if (to && m.texts) return changeText(t, 'translate', to);
  if (as === 'look') return translatePages(t, m, to);
  const g = await gather(m);
  if (!g.pieces) throw new Error(goes.textContent);
  const args = { ...who(), task, to, question: said };
  await agree(m, g, args);
  const e = entry(t, task === 'ask' ? said : `${to ? `Translate into ${to}` : NAMES[task]}: ${m.name}`, { talk: true, pages: new Set(m.pages) });
  if (task === 'ask') question.value = '';
  await answer(t, e, { ...args, basket: g.basket, before: task === 'translate' ? [] : before(t) });
});
async function answer(t, e, args) {
  e.busy = true;
  e.draw();
  try {
    e.job = t.job = await call('ai_ask', args);
    running.add(t);
    if (t.doc === S.doc) fill();
    Object.assign(e, await follow(e.job, (s) => { Object.assign(e, s); e.draw(); }));
    if (args.change) e.made = await call('ai_made', { job: e.job });
  } catch (x) {
    e.error = { kind: 'other', text: x.message };
  } finally {
    e.job = t.job = null;
    e.busy = false;
    running.delete(t);
    e.draw();
    if (t.doc === S.doc) fill();
  }
}
/** Languages with their codes, which a document states for programs that read it aloud. */
const LANGUAGES = {
  Arabic: 'ar', Bengali: 'bn', 'Chinese (simplified)': 'zh-Hans', 'Chinese (traditional)': 'zh-Hant', Czech: 'cs', Danish: 'da', Dutch: 'nl', English: 'en', Finnish: 'fi', French: 'fr', German: 'de',
  Greek: 'el', Hebrew: 'he', Hindi: 'hi', Hungarian: 'hu', Indonesian: 'id', Italian: 'it', Japanese: 'ja', Korean: 'ko', Norwegian: 'nb', Persian: 'fa', Polish: 'pl', Portuguese: 'pt', Romanian: 'ro',
  Russian: 'ru', Spanish: 'es', Swedish: 'sv', Thai: 'th', Turkish: 'tr', Ukrainian: 'uk', Urdu: 'ur', Vietnamese: 'vi',
};
async function language(m) {
  const last = prefs.get('ai-language', 'English');
  const known = Object.hasOwn(LANGUAGES, last);
  const v = await askForm({
    title: 'Translate', ok: 'Translate',
    fields: [
      { id: 'to', label: 'Into', type: 'select', value: known ? last : '', options: [...Object.keys(LANGUAGES).map((l) => [l, l]), ['', 'Another language']] },
      { id: 'other', label: 'Which one', value: known ? '' : last, when: (x) => !x.to },
      !m.texts && { id: 'as', label: 'What you get', type: 'select', value: scope === 'all' ? 'look' : 'text', options: [['text', 'The text, here in the panel'], ['look', 'Pages that look like these']], note: 'Pages keep their pictures and the places of the text. Nothing in this document is changed until you say so.' },
    ].filter(Boolean),
    check: (x) => !x.to && !x.other.trim() && 'Write the name of a language.',
  });
  const to = v.to || v.other.trim();
  prefs.set('ai-language', to);
  return { to, as: v.as };
}

// ---- Answers. All of it is put into the page as text, so nothing in it can act.

function entry(t, said, more) {
  const e = { said, text: '', notes: [], step: [0, 0], ...more, el: h('section', { class: 'entry' }) };
  e.draw = () => {
    // Whoever reads further up is not pulled down.
    const low = entries.scrollHeight - entries.scrollTop - entries.clientHeight < 40;
    e.el.replaceChildren(...drawn(t, e).filter(Boolean));
    if (low) entries.scrollTop = entries.scrollHeight;
  };
  t.entries.push(e);
  e.draw();
  if (t.doc === S.doc) { entries.append(e.el); entries.scrollTop = entries.scrollHeight; }
  return e;
}
/** Whether there are words that differ from the old ones. */
const fresh = (e) => e.made?.some((m) => m.new && m.new !== m.old);
function drawn(t, e) {
  const [k, n] = e.step;
  const busy = e.thinking ? 'The model is thinking…' : n > 1 ? (e.pieces || e.look ? `${k} of ${n} parts of the text are done…` : k === n && !e.text ? 'Putting it together…' : `Reading part ${k} of ${n}…`) : 'Waiting for the answer…';
  const facts = [e.used && `${plural(e.used.in, 'token')} sent, ${e.used.out} received`, !e.used && !e.busy && e.text && 'The provider gave no number of tokens'].filter(Boolean).join('');
  const done = !e.busy && e.text;
  return [
    h('h3', {}, e.said),
    e.text && h('div', { class: 'told' }, format(e.text, (i) => cite(t.doc, e, i))),
    ...(e.look && !e.busy ? pagesDrawn(t, e) : []),
    e.report && kept(t.doc, e, e.report),
    !e.look && e.made && h('p', {}, e.put ? 'The new words were put in.' : fresh(e) ? 'The new words are ready. Nothing is changed yet.' : e.made.some((m) => m.new) ? 'The model would change nothing in this text.' : 'No new words came back.'),
    e.busy && (!e.text || n > 1 || e.thinking) && h('p', { class: 'small waiting' }, busy),
    e.error && h('p', { class: e.error.kind === 'stopped' ? 'small' : 'complaint', role: 'alert' }, e.error.text, e.text && e.error.kind !== 'stopped' ? ' The answer above is not complete.' : ''),
    ...(e.busy ? [] : e.notes.map((x) => h('p', { class: 'small' }, x))),
    !e.look && fresh(e) && h('div', { class: 'row' }, button({ text: 'Compare old and new…', class: 'primary', onclick: safely(() => compare(t.doc, e)) })),
    done && h('div', { class: 'row' },
      button({ icon: 'copy', label: 'Copy the answer', onclick: safely(async () => { await navigator.clipboard.writeText(e.text); toast('Answer copied.'); }) }),
      button({ icon: 'note', label: 'Save the answer as a note', onclick: safely(() => asNote(t.doc, e)) })),
    facts && h('small', { class: 'used' }, facts),
  ];
}
/** A page number in an answer. It leads there only if the page is one that was sent. */
function cite(doc, e, i) {
  if (!e.pages.has(i)) return h('span', { class: 'no-page', title: 'The model was not given this page, so the number is wrong.' }, `[p. ${i + 1}?]`);
  return h('button', { type: 'button', class: 'cite', title: `Go to page ${i + 1}`, onclick: safely(async () => {
    if (doc !== S.doc || i >= doc.pages.length) throw new Error('This page is no longer there.');
    S.view.goTo(i);
  }) }, `p. ${i + 1}`);
}
const CITE = /\[(?:pages?|pp?\.?)\s*(\d+(?:\s*(?:[-–,;]|and)\s*(?:pp?\.\s*)?\d+)*)\]/i;
const WEB = /\bhttps?:\/\/[^\s<>"“”)\]]+/i;
const BOLD = /\*\*([^*\n]+)\*\*/;
const CODE = /`([^`\n]+)`/;
/** One line of an answer as nodes. */
function inline(text, page) {
  const out = [];
  while (text) {
    const found = [CITE, WEB, BOLD, CODE].map((r) => [r, text.match(r)]).filter(([, m]) => m).sort((a, b) => a[1].index - b[1].index)[0];
    if (!found) { out.push(text); break; }
    const [r, m] = found;
    if (m.index) out.push(text.slice(0, m.index));
    text = text.slice(m.index + m[0].length);
    if (r === BOLD) out.push(h('b', {}, inline(m[1], page)));
    else if (r === CODE) out.push(h('code', {}, m[1]));
    else if (r === WEB) {
      const url = m[0].replace(/[.,;:!?]+$/, '');
      out.push(h('button', { type: 'button', class: 'web', title: 'Shows the whole address first', onclick: safely(() => openWeb(url, true)) }, url), m[0].slice(url.length));
    } else {
      const list = [...m[1].matchAll(/(\d+)(?:\s*[-–]\s*(?:pp?\.\s*)?(\d+))?/g)].flatMap(([, a, b]) => (b && +b > +a && +b - a < 30 ? Array.from({ length: b - a + 1 }, (_, i) => +a + i) : b ? [+a, +b] : [+a]));
      list.forEach((n, i) => out.push(i ? ' ' : '', page(n - 1)));
    }
  }
  return out;
}
function format(text, page) {
  const out = [];
  let list = null;
  for (const line of text.split('\n')) {
    const item = line.match(/^(\s*)(?:[-*•]|(\d+)[.)])\s+(.*)$/);
    const head = line.match(/^#{1,6}\s+(.*)$/);
    if (item) {
      const tag = item[2] ? 'OL' : 'UL';
      if (list?.tagName !== tag) out.push(list = h(tag.toLowerCase(), item[2] ? { start: +item[2] } : {}));
      list.append(h('li', { class: item[1].length > 1 ? 'deeper' : null }, inline(item[3], page)));
      continue;
    }
    if (!line.trim()) continue;
    list = null;
    out.push(head ? h('h4', {}, inline(head[1], page)) : h('p', {}, inline(line, page)));
  }
  return out;
}
const bare = (text) => text.replace(/\*\*([^*\n]+)\*\*/g, '$1').replace(/^#{1,6}\s+/gm, '');
async function asNote(doc, e) {
  if (doc !== S.doc) return;
  const named = [...e.text.matchAll(new RegExp(CITE, 'gi'))].map((m) => parseInt(m[1], 10) - 1).find((i) => e.pages.has(i));
  const page = Math.min(named ?? Math.min(...e.pages), doc.pages.length - 1);
  const list = await doc.get('annots', page);
  // Beside the notes that are there already, not on top of them.
  const notes = list.filter((a) => a.kind === 'note' && a.rect.y < 60).length;
  await doc.run('add_annot', { page, annot: { kind: 'note', x: 24 + (notes * 26) % Math.max(doc.pages[page].w - 60, 26), y: 24, text: `${e.said}\n\n${bare(e.text)}`, color: colorOf('note') } }, { pages: [page] });
  S.view.goTo(page);
  toast(`Saved as a note on page ${page + 1}.`);
}

// ---- New words for chosen text

const quiet = (doc, i) => ({ i, page: doc.pages[i], painted: async () => {} });
/** A mouse easily misses the first or last letter of a word, and half a word cannot be put into other words. */
function wholeWords(text, a, z) {
  let at = 0;
  for (const { segment, isWordLike } of new Intl.Segmenter(undefined, { granularity: 'word' }).segment(text.join(''))) {
    const end = at + [...segment].length;
    if (isWordLike && at < a && a < end) a = at;
    if (isWordLike && at < z && z < end) z = end;
    at = end;
  }
  return [a, z];
}
/** Finds the chosen letters again in the paragraphs that hold them: [{page, rect, a, b, old}]. */
async function piecesOf(doc, parts) {
  const page = parts[0].page;
  if (parts.some((p) => p.page !== page)) throw new Error('Choose text on one page only. Then it can be put in as one step.');
  const blocks = await doc.get('blocks', page);
  const out = [];
  for (const id of new Set(parts.map((p) => p.at.block))) {
    const mine = parts.filter((p) => p.at.block === id);
    const b = blocks[id];
    if (!b?.editable) throw new Error('A part of this text is drawn in a way that cannot be edited.');
    const e = new Editor(quiet(doc, page), { ids: [id], sheet: await read({ i: page }, [id]) }, { quiet: true });
    const chosen = new Map(mine.map((p) => { const from = [...b.lines[p.at.line].text.slice(0, p.from)].length; return [p.at.line, [from, from + [...p.text].length]]; }));
    const at = e.layout.rows().flatMap((r) => r.line.chars.map((c, k) => [r.start + k, c.at])).filter(([, c]) => c && c[1] >= chosen.get(c[0])?.[0] && c[1] < chosen.get(c[0])[1]).map(([k]) => k);
    if (!at.length) continue;
    let [a, z] = [at[0], at.at(-1) + 1];
    const text = [...e.layout.text()];
    while (a < z && !text[a].trim()) a++;
    while (z > a && !text[z - 1].trim()) z--;
    [a, z] = wholeWords(text, a, z);
    if (a < z) out.push({ page, rect: b.rect, a, b: z, old: text.slice(a, z).join('') });
  }
  if (!out.length) throw new Error('There are no words in the chosen text.');
  return out;
}
async function changeText(t, task, to = '') {
  if (!stillThere()) throw new Error('Choose text on a page first.');
  if (!(await settle())) return;
  const { doc } = t;
  const pieces = await piecesOf(doc, picked.parts);
  const m = { doc, name: 'the chosen text', texts: pieces.map((p) => ({ page: p.page, text: p.old })), pages: [pieces[0].page] };
  const g = await gather(m);
  const args = { ...who(), task, to, change: true };
  await agree(m, g, args);
  const name = task === 'translate' ? `Translate into ${to}` : task === 'tone' ? TONES.find((x) => x[0] === to)[1] : NAMES[task];
  const short = [...pieces[0].old].slice(0, 60).join('');
  const e = entry(t, `${name}: “${short}${short.length < pieces[0].old.length || pieces.length > 1 ? '…' : ''}”`, { pieces, pages: new Set(m.pages) });
  await answer(t, e, { ...args, basket: g.basket });
}
const change = single(changeText);

/** Which words differ: [[start, end, new words]], counted in letters of the old text. */
function differences(old, now) {
  const cut = (s) => s.match(/\s+|[^\s]+/g) ?? [];
  const [a, b] = [cut(old), cut(now)];
  const tall = a.length + 1;
  // How many words both have in common from each place on.
  const same = Array.from({ length: b.length + 1 }, () => new Uint16Array(tall));
  for (let j = b.length - 1; j >= 0; j--) for (let i = a.length - 1; i >= 0; i--) same[j][i] = a[i] === b[j] ? same[j + 1][i + 1] + 1 : Math.max(same[j + 1][i], same[j][i + 1]);
  const out = [];
  let [i, j, at] = [0, 0, 0];
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) { at += [...a[i++]].length; j++; continue; }
    const hunk = [at, at, ''];
    while (i < a.length || j < b.length) {
      if (i < a.length && j < b.length && a[i] === b[j]) break;
      if (j >= b.length || (i < a.length && same[j][i + 1] >= same[j + 1][i])) { at += [...a[i++]].length; hunk[1] = at; } else hunk[2] += b[j++];
    }
    out.push(hunk);
  }
  return out;
}
/** How many paragraphs stand on one another. */
const overlaps = (blocks) => {
  const list = blocks.map((b) => b.rect);
  const over = (a, b) => Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x) > 1 && Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y) > 2;
  return list.reduce((n, a, i) => n + list.slice(i + 1).filter((b) => over(a, b)).length, 0);
};
async function compare(doc, e) {
  const rows = e.made.map((m, i) => ({ ...m, ...e.pieces[i], tick: h('input', { type: 'checkbox', id: `f-part${i + 1}`, checked: !!m.new && m.new !== m.old, disabled: !m.new, 'aria-label': `Put in part ${i + 1}` }) }));
  const both = rows.flatMap((r) => {
    const [olds, news] = [[], []];
    let at = 0;
    const letters = [...r.old];
    for (const [a, b, text] of r.new ? differences(r.old, r.new) : []) {
      const equal = letters.slice(at, a).join('');
      olds.push(equal, b > a && h('del', {}, letters.slice(a, b).join('')));
      news.push(equal, text && h('ins', {}, text));
      at = b;
    }
    olds.push(letters.slice(at).join(''));
    news.push(letters.slice(at).join(''));
    return [h('div', {}, olds.filter(Boolean)), h('div', {}, r.new ? news.filter(Boolean) : h('em', {}, 'The model gave no new words for this part.'))];
  });
  const r = await dialog({
    title: 'Old and new', wide: 'compare-words',
    body: [h('div', { class: 'words', style: { gridTemplateColumns: '1fr 1fr' } }, h('b', {}, 'Now in the document'), h('b', {}, 'New'), both),
      rows.length > 1 && h('div', { class: 'row which-parts' }, 'Put in:', rows.map((x, i) => h('label', { class: 'row' }, x.tick, `Part ${i + 1}`))),
      h('p', { class: 'small' }, 'Read the new words before you put them in. A model can change the meaning.')].filter(Boolean),
    actions: [{ text: 'Copy the new text', value: 'copy', apart: true }, { text: 'Cancel', value: '' }, { text: 'Put In', value: 'ok', primary: true }],
  });
  if (r === 'copy') { await navigator.clipboard.writeText(rows.map((x) => x.new ?? x.old).join('\n\n')); return toast('Text copied.'); }
  if (r !== 'ok') return;
  if (doc !== S.doc || !(await settle())) return;
  const page = rows[0].page;
  const was = await doc.get('blocks', page);
  let done = 0;
  for (const x of rows.filter((q) => q.tick.checked && q.new !== q.old)) {
    const b = nearest(await doc.get('blocks', x.page), x.rect);
    const ed = b && new Editor(quiet(doc, x.page), { ids: [b.id], sheet: await read({ i: x.page }, [b.id]) }, { quiet: true });
    if (!ed || [...ed.layout.text()].slice(x.a, x.b).join('') !== x.old) throw new Error('This text has changed in the meantime. Choose it again.');
    // From the end to the start, so that the places before stay right. Words that stay the same keep their look.
    for (const [from, to, text] of differences(x.old, x.new).reverse()) ed.insert(text, null, { a: x.a + from, b: x.a + to });
    ed.join = done > 0;
    if (!(await ed.finish())) return;
    done++;
  }
  if (!done) return toast('Nothing was changed.');
  picked = null;
  e.put = true;
  e.draw();
  S.view.goTo(page, rows[0].rect);
  const covers = overlaps(await doc.get('blocks', page)) > overlaps(was);
  toast(covers ? 'The new words are in the document, but they need more room and now cover other text. Undo this, or make that text smaller.' : 'The new words are in the document.', covers ? 'error' : '');
}

// ---- Pages in another language that look as they did

const STAYS = 'Form fields, comments, bookmarks and writing in pictures are not translated. Words that were bold or coloured within a paragraph look like the rest of it afterwards.';

async function translatePages(t, m, to) {
  const { doc } = t;
  if (!(await settle())) return;
  const left = [];
  let sum = null;
  for (let k = 0; k < m.pages.length; k += 5) {
    goes.textContent = `Reading the paragraphs, ${k} of ${plural(m.pages.length, 'page')}…`;
    sum = await call('ai_wordings', { doc: doc.id, basket: sum?.basket ?? null, pages: m.pages.slice(k, k + 5) });
    left.push(...sum.left);
  }
  if (!sum.pieces) throw new Error(`There is no text in ${m.name} that can be translated in its place. If it is a scan, use Recognise text first.`);
  const args = { ...who(), task: 'translate', to, change: true };
  await agree(m, sum, args);
  const e = entry(t, `Translate into ${to}: ${m.name}`, { look: { to, all: m.pages.length === doc.pages.length }, left, empty: sum.empty, pages: new Set(m.pages) });
  await answer(t, e, { ...args, basket: sum.basket });
  if (fresh(e) && !e.error) toast('The translation is ready. The assistant shows what you can do with it.');
}
/** The new words by pages, for the engine. */
function byPage(e) {
  const all = new Map();
  for (const { page, id, old, new: now } of e.made) if (now && now !== old) all.set(page, [...(all.get(page) ?? []), { id, old, new: now }]);
  return [...all];
}
/** What the model gave no words for. */
const missing = (e) => e.made.filter((x) => !x.new).map((x) => ({ page: x.page, text: x.old, why: e.error ? 'The translation ended before this.' : 'The model gave no translation.' }));
function pagesDrawn(t, e) {
  if (!e.made) return [];
  const got = e.made.filter((x) => x.new).length;
  if (e.put) return [h('p', {}, 'The translation is on the page. Undo takes it back.')];
  return [
    h('p', {}, fresh(e) ? `${got} of ${plural(e.made.length, 'paragraph')} ${got === 1 ? 'is' : 'are'} translated. ${e.copied ? `The copy is called “${e.copied}”.` : 'Nothing is changed yet.'}` : got ? 'The model would change nothing in this text.' : 'No translation came back, and nothing was changed.'),
    fresh(e) && h('div', { class: 'row' }, button({ text: 'Make a translated copy', class: e.copied ? null : 'primary', onclick: single(() => makeCopy(t, e)) }),
      e.pages.size === 1 && button({ text: 'Put it on this page', onclick: single(() => putHere(t, e)) })),
    fresh(e) && h('p', { class: 'small' }, `The copy is a new document, and this one stays as it is. ${STAYS}`),
  ];
}
/** Which paragraphs stayed in the old language, and why. */
function kept(doc, e, { left, empty }) {
  const shown = left.slice(0, 200);
  return h('div', {},
    left.length ? h('details', { open: left.length < 6 }, h('summary', {}, left.length === 1 ? '1 paragraph stayed as it was' : `${left.length} paragraphs stayed as they were`),
      h('ul', {}, shown.map((x) => h('li', {}, cite(doc, e, x.page), ` “${[...x.text].slice(0, 80).join('')}${[...x.text].length > 80 ? '…' : ''}” `, h('small', {}, x.why))), left.length > shown.length && h('li', {}, `And ${left.length - shown.length} more.`))) : h('p', {}, 'All paragraphs have their new words.'),
    e.copy && doc.info.signed ? h('p', { class: 'small' }, 'The original is signed. Its signatures do not hold for this copy.') : '',
    empty.length ? h('p', { class: 'small' }, `No text was found on ${range(empty)}.`) : '',
    h('p', { class: 'small' }, STAYS, ' Read the translation before you rely on it.'));
}
async function putHere(t, e) {
  const { doc } = t;
  if (doc !== S.doc || !(await settle())) return;
  const [[page, wordings]] = byPage(e);
  const { left } = await doc.run('ai_place', { page, wordings }, { pages: [page] });
  if (left.length < wordings.length) { e.put = true; picked = null; }
  e.report = { left: [...e.left, ...missing(e), ...left.map((x) => ({ page, ...x }))], empty: e.empty };
  e.draw();
  S.view.goTo(page);
  if (e.put) toast('The translation is on the page.');
  else throw new Error('None of the new words could be put in their places, so nothing was changed. The assistant says why.');
}
async function makeCopy(t, e) {
  const { doc } = t;
  if (doc !== S.doc || !(await settle())) return;
  const name = `${doc.info.name.replace(/\.pdf$/i, '')}, ${e.look.to}.pdf`;
  const all = byPage(e);
  const left = [...e.left, ...missing(e)];
  let put = 0;
  const info = await progress('Making the translated copy', async (tell, stopped) => {
    const go = () => { if (stopped()) throw CANCELLED; };
    // Each page is a step of its own in this copy. What the user gets is a second one, without all these steps.
    const { id } = await call('ai_twin', { doc: doc.id, name });
    try {
      for (const [k, [page, wordings]] of all.entries()) {
        go();
        tell(k, all.length, `Page ${page + 1}, ${k + 1} of ${all.length}…`);
        const r = await call('ai_place', { doc: id, page, wordings });
        put += wordings.length - r.left.length;
        left.push(...r.left.map((x) => ({ page, ...x })));
      }
      go();
      if (!put) return null;
      if (e.look.all && LANGUAGES[e.look.to]) await call('ai_language', { doc: id, code: LANGUAGES[e.look.to] });
      return await call('ai_twin', { doc: id, name });
    } finally { await call('close', { doc: id }); }
  });
  const report = { left: left.sort((a, b) => a.page - b.page), empty: e.empty };
  if (!info) {
    e.report = report;
    e.draw();
    throw new Error('None of the new words could be put in their places, so no copy was made. The assistant says why.');
  }
  e.copied = name;
  e.draw();
  const made = await new Promise((done) => { emit('open-at', { info, done }); });
  if (!made) return;
  entry(talkOf(made), `Translated into ${e.look.to}`, { report, copy: true, pages: e.pages });
  await fill();
}

// ---- Ways to it

const open = (then) => async () => { showSide('assistant'); await fill(); if (!saved().on) return; await then?.(); };
const tool = (id, title, text, icon, run) => feature({ id, group: 'Assistant', title, text, icon, run });
tool('assistant-open', 'Ask', 'Ask questions about this document. The answers name the pages.', 'assistant', open(() => question.focus()));
tool('ai-summary', 'Summarise', 'Says in short what a text is about.', 'summary', open(() => ask('summary')));
tool('ai-explain', 'Explain', 'Explains a text in simple words.', 'explain', open(() => ask('explain')));
tool('ai-points', 'Key points', 'Lists the facts, dates and duties in a text.', 'keypoints', open(() => ask('points')));
tool('ai-change', 'Change chosen text', 'Write chosen text anew, correct it, or make it shorter, longer or friendlier.', 'reword', open(async () => {
  if (!stillThere()) throw new Error('Choose text on a page first.');
  const v = await askForm({ title: 'Change the chosen text', ok: 'Suggest New Words', fields: [{ id: 'how', label: 'How', type: 'select', value: 'rewrite', options: [...CHANGES, ...TONES.map(([id, text]) => [`tone ${id}`, text])] }], note: 'You see old and new next to each other before anything is changed.' });
  await change(...v.how.split(' '));
}));
tool('ai-translate', 'Translate', 'Translates a text into another language.', 'translate', open(() => ask('translate')));
feature({ id: 'ai-settings', group: 'Assistant', title: 'Assistant settings', text: 'Choose who answers, and enter your key.', icon: 'options', always: true, run: settings });
selectionActions.push({ icon: 'assistant', label: 'Ask the assistant', more: true, run: safely(open(() => question.focus())) });
