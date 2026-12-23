// An open document: page sizes, what is known about each page, and changes to it.
import { call } from './host.js';
import { CANCELLED, ask, dialog, emit, fileName } from './ui.js';

/** Whether opening failed only for want of the right password. */
export const needsPassword = (e) => e.message.endsWith('PASSWORD_REQUIRED');

/** Whether a file opens only with somebody's digital ID. */
const needsId = (e) => e.message.startsWith('This file is encrypted for chosen people. It opens only');

/** Runs `cmd`, asking for a password or a digital ID as long as the file needs one. */
export async function withPassword(cmd, args) {
  for (let tries = 0; ; tries++) {
    try { return await call(cmd, args); } catch (e) {
      if (needsId(e)) return (await import('./features/secure.js')).withId(cmd, args);
      if (!needsPassword(e)) throw e;
      const name = fileName(args.path);
      args = { ...args, password: await ask({ title: 'Password needed', type: 'password', label: 'Password', ok: 'Open', note: tries ? 'That password did not work. Try again.' : `“${name}” is protected with a password.` }) };
    }
  }
}

class Page {
  constructor([w, h]) { this.ver = 0; this.size(w, h); }
  size(w, h) { this.w = w; this.h = h; this.known = {}; }
  /** Forgets what was read from the page and marks its picture as out of date. */
  changed([w, h]) { this.ver++; this.size(w, h); }
}

export class Doc {
  constructor(info) {
    this.id = info.id;
    this.info = info;
    /** Where it came from, if that is a service in the cloud. See features/cloud.js. */
    this.cloud = info.cloud ?? null;
    this.pages = info.pages.map((s) => new Page(s));
    /** Which pages each revision changed, so that undo and redo refresh only those. */
    this.touched = new Map();
    this.last = Promise.resolve();
  }

  /** Reads blocks, annots, fields or objects of a page, once per revision. */
  get(kind, i) {
    const pg = this.pages[i];
    return (pg.known[kind] ??= call(kind, { doc: this.id, page: i }).catch((e) => { delete pg.known[kind]; throw e; }));
  }

  /**
   * Changes the document. `change` says what is affected: {pages: [index]}, or
   * {order: [old index, or null for a new page]}, a function of the reply that returns one of
   * these, or nothing if everything may be.
   */
  run(cmd, args = {}, change) {
    const job = this.last.then(() => this.#run(cmd, args, change));
    this.last = job.catch(() => {});
    return job;
  }
  async #run(cmd, args, change) {
    if (this.info.signed && !this.warned) {
      const r = await dialog({ title: 'This PDF is digitally signed', body: 'Comments and form entries are added behind the signed part, which the signer may have allowed or not. Any other change makes the signature invalid. The original file stays as it is until you save.', actions: [{ text: 'Cancel', value: '' }, { text: 'Change It Anyway', value: 'ok', primary: true }] });
      if (!r) throw CANCELLED;
      this.warned = true;
    }
    const from = this.info.rev;
    const info = await (args.path ? withPassword : call)(cmd, { doc: this.id, ...args });
    if (typeof change === 'function') change = change(info);
    if (cmd === 'undo') change = this.touched.get(from);
    else if (cmd === 'redo') change = this.touched.get(info.rev);
    else if (info.rev !== from) this.touched.set(info.rev, change);
    // An undone move of pages runs backwards, so everything is read again.
    if ((cmd === 'undo' || cmd === 'redo') && change?.order) change = null;
    if (info.rev !== from) this.#apply(info, change);
    return this.#set(info);
  }
  #apply(info, change) {
    if (change?.order) {
      this.pages = change.order.map((old, i) => (old == null ? new Page(info.pages[i]) : this.pages[old]));
      // A picture asked for during the change may show the page that used to be at that place.
      for (const p of this.pages) p.ver++;
    } else if (change?.pages) {
      for (const i of change.pages) this.pages[i].changed(info.pages[i]);
    } else {
      this.pages = info.pages.map((s, i) => { const p = this.pages[i] ?? new Page(s); p.changed(s); return p; });
    }
  }
  /** What a page is called: its own number if it has one, or else its place. In brackets, if only the others have one. */
  called(i) {
    const own = this.info.labels;
    return own.length ? own[i] || `(${i + 1})` : String(i + 1);
  }
  /** The page that somebody means by a number: the next one that is called so, or else the one at that place. */
  meant(text, from = 0) {
    const [want, own] = [text.trim().toLowerCase(), this.info.labels];
    const same = own.flatMap((l, i) => (want && l.toLowerCase() === want ? [i] : []));
    if (same.length) return same.find((i) => i > from) ?? same[0];
    const n = parseInt(want.replace(/^\(/, ''), 10);
    return n ? Math.min(Math.max(n, 1), this.pages.length) - 1 : null;
  }
  #set(info) {
    this.info = info;
    emit('changed', this);
    return info;
  }
  /** Signs or stamps, and saves. This is the signed file afterwards, with nothing to undo. */
  seal(cmd, args) {
    const job = this.last.then(async () => {
      const info = await call(cmd, { doc: this.id, ...args });
      this.touched.clear();
      this.warned = false;
      this.#apply(info, null);
      this.#set(info);
      emit('saved-as', info.path);
      return info;
    });
    this.last = job.catch(() => {});
    return job;
  }
  /** The state `rev` of the document lies safely somewhere else than on this computer. */
  stored(rev) {
    const job = this.last.then(async () => this.#set(await call('document_stored', { doc: this.id, rev })));
    this.last = job.catch(() => {});
    return job;
  }
  async save(path) {
    await this.last;
    this.#set(await call('save', { doc: this.id, path }));
    if (path) emit('saved-as', this.info.path);
    return this.info;
  }
}
