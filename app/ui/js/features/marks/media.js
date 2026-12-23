// Sound and video on a page: adding it, changing it, and playing it in its place.
import { makeBox } from '../../box.js';
import { put } from '../../comment.js';
import { feature } from '../../features.js';
import { call, pickFiles, pickSave } from '../../host.js';
import { S, addDecorator, hint, setTool, tools } from '../../tools.js';
import { CANCELLED, askForm, button, clamp, fileName, h, on, report, safely, toast } from '../../ui.js';
import { drag, sizeOf } from './parts.js';

const mediaOf = (i) => S.doc.get('media', i);
/** Longest side of the picture that is taken from a video. */
const COVER = 900;

/** Puts sound or video into an address that the window can play. The recorder's own name for MP4 is not known to every window. */
const address = (bytes, mime) => URL.createObjectURL(new Blob([bytes], { type: mime === 'video/quicktime' ? 'video/mp4' : mime }));
/** Loads it without a sound. Null if this window cannot play it. */
function probe(url, video) {
  return new Promise((done) => {
    const el = h(video ? 'video' : 'audio', { preload: 'auto', muted: true, playsInline: true });
    const wait = setTimeout(() => done(null), 15000);
    const end = (v) => { clearTimeout(wait); done(v); };
    el.addEventListener('error', () => end(null));
    el.addEventListener('loadeddata', () => end(el));
    el.src = url;
    el.load();
  });
}
const seconds = (el) => (Number.isFinite(el.duration) ? el.duration : 0);
/** Goes to a moment of a video, and waits until its picture is there. */
const seek = (el, at) => new Promise((done) => {
  at = clamp(at, 0, Math.max(0, seconds(el) - 0.05));
  // The time is the new one at once, the picture follows later.
  const there = Math.abs(el.currentTime - at) < 0.001;
  if (there && !el.seeking) return done();
  const end = () => { clearTimeout(wait); el.removeEventListener('seeked', arrived); done(); };
  const arrived = () => { if (!el.seeking) end(); };
  const wait = setTimeout(end, 5000);
  el.addEventListener('seeked', arrived);
  if (!there) el.currentTime = at;
});
/** The picture of a video at a moment, as the engine wants it. */
async function frameAt(el, at) {
  await seek(el, at);
  const k = Math.min(1, COVER / Math.max(el.videoWidth, el.videoHeight));
  const c = h('canvas', { width: Math.round(el.videoWidth * k), height: Math.round(el.videoHeight * k) });
  c.getContext('2d').drawImage(el, 0, 0, c.width, c.height);
  return c.toDataURL('image/png').split(',')[1];
}
async function ownPicture() {
  const [path] = await pickFiles('picture');
  if (!path) throw CANCELLED;
  return (await call('stamp_picture', { doc: S.doc.id, path })).image;
}

/** Asks how something is played. Returns {play, how, cover}. */
async function askHow({ title, ok, name, el, now, extra = [] }) {
  const moving = !!el?.videoWidth;
  const kinds = [now && ['keep', 'As it is'], moving && ['frame', 'A moment of the video'], ['plain', 'Its name on a dark area'], ['picture', 'A picture of your own']].filter(Boolean);
  const v = await askForm({
    title, ok, note: name, fields: [
      { id: 'cover', label: 'Shown before it plays', type: 'select', value: kinds[0][0], options: kinds },
      { id: 'second', label: 'Moment, in seconds', type: 'number', min: 0, max: moving ? Math.max(0, Math.floor(seconds(el) * 10) / 10) : 0, step: 0.1, value: 0, when: (x) => x.cover === 'frame' },
      { id: 'controls', label: 'Show buttons to pause and go back', type: 'check', value: now?.controls ?? true },
      { id: 'repeat', label: 'Start again at the end', type: 'check', value: now?.repeat ?? false },
      { id: 'volume', label: 'Loudness, from 0 to 100', type: 'number', min: 0, max: 100, step: 1, value: now?.volume ?? 100 },
      { id: 'about', label: 'What it is about', value: now?.about ?? '', note: 'Read out to people who cannot see or hear it.' },
    ],
    extra: [moving && h('div', { class: 'media-look' }, el), !el && h('p', { class: 'small' }, 'This window cannot play this kind of file. It travels in the PDF all the same, and can be saved from it or played by programs that know it.'), ...extra].filter(Boolean),
    change: (x) => { if (moving) { el.parentElement.hidden = x.cover !== 'frame'; if (x.cover === 'frame') seek(el, x.second ?? 0); } },
    check: (x) => (x.volume == null ? 'Type how loud it is, from 0 to 100.' : x.cover === 'frame' && x.second == null ? 'Type a moment of the video.' : null),
  });
  const cover = v.cover === 'frame' ? await frameAt(el, v.second) : v.cover === 'picture' ? await ownPicture() : null;
  return { cover, how: cover ? 'picture' : v.cover, play: { controls: v.controls, repeat: v.repeat, volume: Math.round(v.volume), about: v.about } };
}

/** Adds a file where a frame was drawn, or around a point if it was only clicked. */
async function add(pv, point, rect) {
  const [file] = await pickFiles('media');
  if (!file) return;
  const mime = await call('media_look', { doc: S.doc.id, file });
  const video = mime.startsWith('video');
  const url = address(await call('media_bytes', { doc: S.doc.id, file }), mime);
  try {
    const el = await probe(url, video);
    const { cover, play } = await askHow({ title: video ? 'Add this video' : 'Add this sound', ok: 'Add', name: fileName(file), el });
    const w = Math.min(video ? 320 : 220, pv.page.w);
    const tall = Math.min(video ? (el?.videoWidth ? (w * el.videoHeight) / el.videoWidth : w * 0.5625) : 60, pv.page.h);
    rect ??= { x: point.x - w / 2, y: point.y - tall / 2, w, h: tall };
    await put(pv, 'add_media', { at: rect, file, cover, play });
    toast(`${fileName(file)} is on the page. Choose Select or Hand and click it to play it.`);
  } finally { URL.revokeObjectURL(url); }
}
async function change(pv, m) {
  if (!m.ours) return toast('This was made by another program in a way that cannot be changed here. It can be moved and removed.');
  const url = address(await call('media_file', { doc: S.doc.id, page: pv.i, id: m.id }), m.mime);
  try {
    const el = await probe(url, m.video);
    const out = await askHow({ title: m.video ? 'Change video' : 'Change sound', ok: 'Change', name: [m.name, sizeOf(m.size)].filter(Boolean).join(', '), el, now: m.play, extra: [button({ icon: 'save', text: 'Save the file…', onclick: () => save(pv.i, m) })] });
    await S.doc.run('set_media', { page: pv.i, id: m.id, ...out }, { pages: [pv.i] });
  } finally { URL.revokeObjectURL(url); }
}
const save = safely(async (page, m) => {
  const path = await pickSave('any', m.name);
  if (!path) return;
  await call('save_media', { doc: S.doc.id, page, id: m.id, path });
  toast(`Saved as ${fileName(path)}.`);
});

tools.media = {
  label: 'Audio and video', icon: 'media', title: 'Puts a sound or a video on a page', cursor: 'crosshair', quiet: true,
  bar: () => hint('Drag over the place where a sound or video should play, or click for its own size. Click one to change it, or drag it to another place.'),
  press: (pv, e, a) => drag(pv, e, a, safely((r) => add(pv, a, r))),
};
addDecorator(async (pv, ok) => {
  if (!['select', 'hand', 'media'].includes(S.tool)) return;
  const all = await mediaOf(pv.i);
  if (!ok()) return;
  const what = (m) => (m.video ? 'Video' : 'Sound');
  const mine = all.map((m) => (S.tool === 'media' ? makeBox(pv, m.rect, {
    class: 'linked media', label: `${what(m)} ${m.name}. Enter changes it, Delete removes it.`, title: m.name, resize: true,
    open: safely(() => change(pv, m)),
    move: (to) => S.doc.run('move_media', { page: pv.i, id: m.id, to }, { pages: [pv.i] }),
    remove: () => S.doc.run('delete_media', { page: pv.i, id: m.id }, { pages: [pv.i] }),
  }) : h('button', { type: 'button', class: 'media-spot', 'aria-label': `Play ${m.name}`, title: m.play.about || `Play ${m.name}`, style: { left: `${m.rect.x}px`, top: `${m.rect.y}px`, width: `${m.rect.w}px`, height: `${m.rect.h}px` }, onpointerdown: (e) => e.stopPropagation(), onclick: safely(() => play(pv, m)) })));
  // The buttons of 3D models look the same, but are not from here.
  const old = [...pv.over.querySelectorAll('.media, .media-spot:not(.model-spot)')];
  const held = old.indexOf(document.activeElement);
  old.forEach((el) => el.remove());
  pv.over.prepend(...mine);
  if (held >= 0) mine[held]?.focus({ preventScroll: true });
});

// ---- Playing

/** What plays now: {doc, el, box, url}. Only one thing at a time. */
let player = null;
function close() {
  if (!player) return;
  const old = player;
  player = null;
  old.el.pause();
  old.el.removeAttribute('src');
  old.el.load();
  old.box.remove();
  URL.revokeObjectURL(old.url);
}
async function play(pv, m) {
  close();
  const { doc } = S;
  const bytes = await call('media_file', { doc: doc.id, page: pv.i, id: m.id });
  if (doc !== S.doc || !pv.el.isConnected) return;
  const url = address(bytes, m.mime);
  const el = h(m.video ? 'video' : 'audio', { controls: m.play.controls, loop: m.play.repeat, playsInline: true, volume: m.play.volume / 100, 'aria-label': m.play.about || m.name });
  const box = h('div', { class: `player${m.video ? '' : ' sound'}`, style: { left: `${m.rect.x}px`, top: `${m.rect.y}px`, width: `${m.rect.w}px`, height: `${m.rect.h}px` }, onpointerdown: (e) => e.stopPropagation() }, el,
    h('div', { class: 'player-bar' }, button({ icon: 'save', label: `Save ${m.name}`, onclick: () => save(pv.i, m) }), button({ icon: 'close', label: 'Stop and close', onclick: close })));
  const now = { doc, el, box, url };
  player = now;
  // Without buttons, a click pauses it and lets it go on.
  if (!m.play.controls) box.addEventListener('click', (e) => { if (!e.target.closest('.player-bar')) { if (el.paused) el.play().catch(report); else el.pause(); } });
  const failed = () => {
    if (player !== now) return;
    close();
    toast(`This window cannot play ${m.name}. Save the file to play it in another program.`, 'error', { text: 'Save…', run: () => save(pv.i, m) });
  };
  el.addEventListener('error', failed);
  // A page that is scrolled far away takes its player along, which stops it.
  el.addEventListener('pause', () => { if (player === now && !box.isConnected) close(); });
  el.src = url;
  pv.over.append(box);
  try { await el.play(); } catch (e) { if (e.name !== 'AbortError') failed(); }
}
addEventListener('keydown', (e) => {
  if (e.key !== 'Escape' || !player || document.querySelector('dialog[open], :popover-open')) return;
  e.preventDefault();
  close();
}, true);
on('active', close);
on('tool', close);
on('changed', (doc) => { if (player?.doc === doc) close(); });

feature({ id: 'media-add', group: 'Edit', title: 'Audio and video', text: 'Puts a sound or a video on a page, to play it there.', icon: 'media', run: safely(() => setTool('media')), on: () => S.tool === 'media' });
