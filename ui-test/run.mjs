// Runs sets of cases in a Chrome without a window, and judges the files that come out.
// Usage: node ui-test/run.mjs [--parts=3] [--only=words] [--port=4840] [--slow=6] [--late=300] [--times] [set…]      Build the test server first, see README.md.
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { ask, crash, here, load, newPage, option, problems, python, serve, startChrome, words as sets } from './chrome.mjs';

const PARTS = +option('parts', 3);
const PORT = +option('port', 4840);
const only = new RegExp(option('only', ''));
// The server that plays the cloud services, see clouds.py. The app asks nobody else.
process.env.CLOUD_PORT = PORT + 48;
process.env.QUILLFOLD_CLOUD_TEST = `http://127.0.0.1:${PORT + 48}`;
const TIMES = process.argv.includes('--times');
const began = Date.now();
const since = (t) => Math.round((Date.now() - t) / 1000);

/** Runs the Python side of a set. Returns whether it is content, and what it said. */
const judge = (...args) => new Promise((done) => {
  const p = spawn(python, ['-W', 'ignore::DeprecationWarning', join(here, args[0]), ...args.slice(1)], { stdio: ['ignore', 'pipe', 'pipe'] });
  const said = [];
  for (const s of [p.stdout, p.stderr]) s.on('data', (d) => said.push(d));
  p.on('close', (code) => done([code === 0, Buffer.concat(said).toString()]));
});

const browser = startChrome();
const windows = Array.from({ length: PARTS }, async (_, k) => {
  await Promise.all([browser, serve(PORT + k)]);
  return (await newPage({ late: +option('late', 0), slow: +option('slow', 1) })).sessionId;
});
/** The sets in the order they run. A set is prepared shortly before its first case, because the time stamp server that `secure` starts ends after some quiet minutes. */
const plan = sets.map((name) => { const s = { name, next: 0, results: [] }; s.verdict = new Promise((done) => { s.done = done; }); return s; });
const prepare = (s) => (s.ready ??= (async () => {
  const [ok, said] = await judge(`${s.name}.py`);
  process.stdout.write(`${s.name}: ${said}`);
  if (!ok) process.exit(1);
  const { cases, out, id } = JSON.parse(readFileSync(join(here, 'out', s.name, `cases-${s.name}.json`)));
  const list = cases.filter((c) => only.test(c.name));
  Object.assign(s, { out, id, list, left: list.length });
  if (!s.left) finish(s);
})());
/** Judges a set whose cases have all run, while the others go on. */
async function finish(s) {
  writeFileSync(join(here, 'out', s.name, `results-${s.name}-0.json`), JSON.stringify({ id: s.id, parts: 1, results: s.results }));
  const spent = s.results.reduce((n, o) => n + o.ms, 0) / 1000;
  const [ok, said] = await judge(`${s.name}.py`, 'check');
  s.done([ok, `${s.name}: ${s.results.length} cases, ${s.results.filter((o) => o.error).length} with an error, ${Math.round(spent)} s in the window\n${said}`]);
}

// Every window takes the next case that nobody has begun, so none stands idle while another has a long list.
const worker = async (k) => {
  const sessionId = await windows[k];
  let fresh = true;
  for (const [i, s] of plan.entries()) {
    // Chrome records what one page does at a time, so one window does all of this set.
    if (k && s.name === 'speed') continue;
    await prepare(s);
    while (s.next < s.list.length) {
      const n = s.next++;
      if (s.list.length - n < 5 * PARTS && plan[i + 1]) prepare(plan[i + 1]);
      if (fresh) await load(sessionId, PORT + k);
      const t = Date.now();
      const one = (half = null) => ask(sessionId, `import('/test/drive.js').then((m) => m.one(${[s.list[n], s.out, half].map((v) => JSON.stringify(v))}))`);
      let o = await one();
      // The case wants to see what comes after a restart.
      while (o.half) {
        const { step, how } = o.half;
        delete o.half;
        if (how === 'crash') await crash(PORT + k);
        await load(sessionId, PORT + k, true);
        o = await one({ o, step });
      }
      o.ms = Date.now() - t;
      // A case went wrong. The next one starts in a new window.
      fresh = o.fresh;
      s.results[n] = o;
      if (!--s.left) finish(s);
    }
  }
};
if (plan.length) prepare(plan[0]);
const work = Promise.all(windows.map((_, k) => worker(k)));
work.catch((e) => { console.log(e.message); process.exit(1); });

let bad = 0;
for (const s of plan) {
  const [ok, said] = await s.verdict;
  process.stdout.write(said);
  if (!ok) bad++;
}
await work;
if (TIMES) for (const o of plan.flatMap((s) => s.results.map((r) => ({ ...r, set: s.name }))).sort((a, b) => b.ms - a.ms).slice(0, 25)) console.log(`${String(o.ms).padStart(7)} ms  ${o.set}: ${o.name}`);
for (const p of new Set(problems)) console.log(`In the console: ${p.slice(0, 300)}`);
console.log(`Everything took ${since(began)} s with ${PARTS} windows.`);
process.exit(bad ? 1 : 0);
