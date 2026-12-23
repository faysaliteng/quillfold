// Reading aloud with the voices of this computer.
import { call } from '../../host.js';
import { feature } from '../../features.js';
import { selection, selectionActions } from '../../text.js';
import { S, settle } from '../../tools.js';
import { $, button, h, on, prefs, safely, toast } from '../../ui.js';
import { refreshRibbon } from '../../ribbon.js';

const speech = window.speechSynthesis;
/** Only voices of this computer. Others would send the text to a server. */
export const voices = () => (speech?.getVoices() ?? []).filter((v) => v.localService);
let rate = prefs.get('speech-rate', 1);
let voice = prefs.get('speech-voice', '');

/** What is being read: {doc, lines, at, page, bar, marks, paused}. */
let job = null;

/** The sentences of a page, or of the selection: [{text, parts: [rect]}]. */
function sentences(blocks) {
  const out = [];
  for (const b of blocks) {
    // Where each line starts in the text of the paragraph. A hyphen at its end joins two halves of a word.
    let text = '';
    const spans = [];
    for (const l of b.lines) {
      const said = l.text.trim();
      if (!said) continue;
      const from = text.length;
      const joined = /\p{L}-$/u.test(said);
      text += joined ? said.slice(0, -1) : `${said} `;
      spans.push([from, text.length, l.rect]);
    }
    for (const [from, part] of cut(text)) {
      if (!/[\p{L}\p{N}]/u.test(part)) continue;
      const to = from + part.length;
      const parts = spans.filter(([a, z]) => a < to && z > from).map(([a, z, r]) => {
        const [x0, x1] = [Math.max(from, a) - a, Math.min(to, z) - a].map((n) => n / (z - a));
        return Math.abs(b.angle) < 0.5 ? { x: r.x + r.w * x0, y: r.y, w: r.w * (x1 - x0), h: r.h } : r;
      });
      out.push({ text: part.trim(), parts });
    }
  }
  return out;
}
/** Cuts a text into sentences: [[start, text]]. Very long ones are cut at blanks, because some voices stop in the middle of them. */
function cut(text) {
  const lang = current()?.lang;
  const all = window.Intl?.Segmenter ? [...new Intl.Segmenter(lang, { granularity: 'sentence' }).segment(text)].map((s) => [s.index, s.segment]) : [...text.matchAll(/[^.!?]+[.!?]*\s*/g)].map((m) => [m.index, m[0]]);
  // The number in front of a heading is no sentence of its own.
  const whole = all.reduce((out, [at, s]) => { const up = out.at(-1); if (up && !/\p{L}/u.test(up[1])) up[1] += s; else out.push([at, s]); return out; }, []);
  return whole.flatMap(([at, s]) => {
    const out = [];
    while (s.length > 260) {
      const end = Math.max(s.lastIndexOf(', ', 240) + 2, 0) || Math.max(s.lastIndexOf(' ', 240) + 1, 0) || 240;
      out.push([at, s.slice(0, end)]);
      at += end;
      s = s.slice(end);
    }
    return [...out, [at, s]];
  });
}
const current = () => {
  const all = voices();
  const here = navigator.language.slice(0, 2);
  return all.find((v) => v.voiceURI === voice) ?? all.find((v) => v.default) ?? all.find((v) => v.lang.startsWith(here)) ?? all[0];
};

function mark() {
  job.marks?.remove();
  const { parts } = job.lines[job.at] ?? {};
  const pv = S.doc === job.doc && S.view.mounted.get(job.doc.pages[job.page]);
  if (!pv || !parts) return;
  job.marks = h('div', { class: 'spoken' }, parts.map((r) => h('i', { style: { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` } })));
  pv.live.append(job.marks);
}
async function next() {
  const now = job;
  while (now === job && now.at >= now.lines.length) {
    if (now.only || now.page + 1 >= now.doc.pages.length) return stop();
    now.page++;
    now.at = 0;
    now.lines = sentences(await call('blocks', { doc: now.doc.id, page: now.page }));
  }
  if (now !== job || now.paused) return;
  const { text, parts } = now.lines[now.at];
  if (S.doc === now.doc) S.view.goTo(now.page, parts[0]);
  mark();
  const u = new SpeechSynthesisUtterance(text);
  const v = current();
  if (v) { u.voice = v; u.lang = v.lang; }
  u.rate = rate;
  // An old sentence that was cut off must not move on the new one.
  now.said = u;
  let begun = false;
  u.onstart = () => { begun = true; };
  const over = (e) => {
    if (now !== job || now.said !== u) return;
    // Without this check a voice that does not work would race through the document in silence.
    if (e.type === 'error' || !begun) { stop(); return toast('This voice could not read the text. Try another one.', 'error'); }
    now.at++;
    next().catch(stop);
  };
  u.onend = over;
  u.onerror = over;
  speech.speak(u);
}
/** Starts the present sentence again, after a pause, a jump or another voice. */
function again() {
  if (!job) return;
  job.said = null;
  speech.cancel();
  // Some systems lose a sentence that follows a stop at once.
  setTimeout(() => job && next().catch(stop), 60);
}
function pause() {
  job.paused = !job.paused;
  if (job.paused) { job.said = null; speech.cancel(); } else again();
  controls();
}
function jump(by) {
  job.at = Math.max(0, job.at + by);
  if (job.paused) { if (job.lines[job.at]) mark(); } else again();
}
function stop() {
  if (!job) return;
  const old = job;
  job = null;
  speech.cancel();
  old.marks?.remove();
  old.bar.remove();
  refreshRibbon();
}
function controls() {
  const all = voices().sort((a, b) => a.lang.localeCompare(b.lang) || a.name.localeCompare(b.name));
  const v = current();
  job.bar.replaceChildren(
    button({ icon: 'back', label: 'Sentence before', onclick: () => jump(-1) }),
    button({ icon: job.paused ? 'play' : 'pause', label: job.paused ? 'Go on' : 'Pause', class: 'primary', onclick: pause }),
    button({ icon: 'forward', label: 'Next sentence', onclick: () => jump(1) }),
    button({ icon: 'stop', label: 'Stop reading', onclick: stop }),
    h('label', {}, h('span', {}, 'Speed'), h('input', { type: 'range', min: 0.5, max: 2.5, step: 0.1, value: rate, 'aria-label': 'Speed', onchange: (e) => { rate = +e.target.value; prefs.set('speech-rate', rate); if (!job.paused) again(); } })),
    h('select', { 'aria-label': 'Voice', onchange: (e) => { voice = e.target.value; prefs.set('speech-voice', voice); if (!job.paused) again(); } }, all.map((x) => h('option', { value: x.voiceURI, selected: x === v }, `${x.name} (${x.lang})`))),
  );
}
const start = safely(async () => {
  if (job) return stop();
  if (!(await settle())) return;
  const parts = selection();
  const page = parts[0]?.pv.i ?? S.view.current ?? 0;
  // A selection is read alone. Without one it goes on from this page to the end.
  const chosen = parts.filter((p) => p.pv.i === page).map((p) => ({ angle: p.span.upright ? 0 : 1, lines: [{ text: p.text, rect: p.rect }], last: p.span.lastOfBlock }));
  const joined = chosen.reduce((out, b) => { const up = out.at(-1); if (up && !up.last) { up.lines.push(...b.lines); up.last = b.last; } else out.push(b); return out; }, []);
  const lines = sentences(parts.length ? joined : await S.doc.get('blocks', page));
  if (parts.length && !lines.length) return toast('There is nothing to read in this selection.');
  job = { doc: S.doc, page, lines, at: 0, only: !!parts.length, paused: false, bar: h('div', { class: 'speaker', role: 'toolbar', 'aria-label': 'Reading aloud' }) };
  $('views').append(job.bar);
  controls();
  refreshRibbon();
  await next();
});
on('active', stop);
on('settings', () => { rate = prefs.get('speech-rate', 1); voice = prefs.get('speech-voice', ''); });
on('decorate', (pv) => { if (job && pv.page === job.doc.pages[job.page] && !job.marks?.isConnected) mark(); });
on('changed', (doc) => { if (job?.doc === doc) stop(); });

// Without a voice there is no button. Voices can turn up a moment after the start.
let there = false;
function offer() {
  if (there || !voices().length) return;
  there = true;
  feature({ id: 'speak', group: 'Comment and mark', title: 'Read aloud', text: 'Reads the selected text, or everything from this page on, with a voice of this computer.', icon: 'speak', run: start, on: () => !!job });
  selectionActions.push({ icon: 'speak', label: 'Read aloud', more: true, run: start });
}
offer();
speech?.addEventListener?.('voiceschanged', () => { offer(); refreshRibbon(); });
