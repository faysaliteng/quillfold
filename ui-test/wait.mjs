// Measures how long a person waits, with large files that are made for it. See README.md.
// Usage: node ui-test/wait.mjs [--runs=5] [--port=4860] [--server=path of a devserver]… [--json=file] [--check] [file…]
// With two servers, both are measured in turns, so that other work on the computer disturbs both alike.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';
import { join } from 'node:path';
import { ask, end, here, load, newPage, newest, option, problems, python, send, serve, startChrome, words } from './chrome.mjs';

const CHECK = process.argv.includes('--check');
const RUNS = +option('runs', CHECK ? 1 : 5);
const PORT = +option('port', 4860);
const servers = process.argv.filter((a) => a.startsWith('--server=')).map((a) => a.slice(9));
if (!servers.length) servers.push(newest());
const FILES = words.length ? words : CHECK ? ['text', 'lines', 'scan', 'form'] : ['text', 'lines', 'scan', 'fonts', 'form'];
const WORD = { text: 'needle' };
/**
 * What `--check` allows, about ten times as much as a busy computer needs. So this only fails if something has become many
 * times slower. The last ones compare two times of the same run, which any computer slows down alike.
 */
const MOST = { open: 15000, jump: 3000, back: 3000, zoom: 10000, zoomFar: 6000, panel: 3000, find: 40000, findAgain: 6000, findFirst: 6000, edit: 12000, save: 12000, scrollLongest: 1000, zoomLongest: 1000, scrollEmpty: 60, engineMB: 1500, windowMB: 3000 };
const UNLIKE = { text: [['findAgainWork', 'findWork', 0.25]] };
const folder = join(here, 'out', 'wait');

if (spawnSync(python, [join(here, 'wait.py'), ...(CHECK ? ['small'] : [])], { stdio: 'inherit' }).status) process.exit(1);

/** Megabytes of memory that a process uses. */
function memory(pids) {
  if (!pids.length) return 0;
  if (process.platform === 'win32') {
    const said = execFileSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${pids.join(',')} -ErrorAction SilentlyContinue | Measure-Object WorkingSet64 -Sum).Sum`]).toString();
    return +said / 1048576;
  }
  return execFileSync('ps', ['-o', 'rss=', '-p', pids.join(',')]).toString().trim().split('\n').reduce((n, v) => n + +v, 0) / 1024;
}

const seconds = (t) => t.trim().split(':').reduce((n, v) => n * 60 + +v, 0);

await startChrome();
/** One file in a new server and a new window. */
async function once(server, name) {
  const s = await serve(PORT, server);
  const { sessionId, browserContextId } = await newPage();
  const path = join(folder, `${CHECK ? 'small-' : ''}${name}.pdf`);
  const copy = join(folder, 'copy.pdf');
  // What the measures need lies with the server that is newest, also for an older one.
  const code = readFileSync(join(here, 'wait.js'), 'utf8').replaceAll(/from '(\/js\/[^']+)'/g, `from 'http://127.0.0.1:${PORT}$1'`);
  // A screen with fine dots, as most new computers have. It asks for four times as many of them.
  await send('Emulation.setDeviceMetricsOverride', { width: 1400, height: 900, deviceScaleFactor: 2, mobile: false }, sessionId);
  await send('Page.setBypassCSP', { enabled: true }, sessionId);
  await load(sessionId, PORT);
  await ask(sessionId, `import(URL.createObjectURL(new Blob([${JSON.stringify(code)}], { type: 'text/javascript' }))).then((m) => { window.speed = m; })`);
  const before = (await send('SystemInfo.getProcessInfo')).processInfo;
  const out = await ask(sessionId, `speed.measure(${JSON.stringify({ path, copy, word: WORD[name] })})`);
  // There is only this page, so all of the browser works for it.
  const now = (await send('SystemInfo.getProcessInfo')).processInfo;
  out.engineMB = memory([s.pid]);
  out.windowMB = memory(now.filter((p) => p.type === 'renderer' || p.type === 'GPU').map((p) => p.id));
  // Time on the processor hardly depends on what else the computer does.
  if (process.platform !== 'win32') out.engineCPU = seconds(execFileSync('ps', ['-o', 'time=', '-p', s.pid]).toString()) * 1000;
  out.windowCPU = now.reduce((n, p) => n + (p.cpuTime - (before.find((q) => q.id === p.id)?.cpuTime ?? 0)) * 1000, 0);
  await ask(sessionId, 'speed.shut()');
  await send('Target.disposeBrowserContext', { browserContextId });
  end(s);
  await new Promise((r) => { s.on('exit', r); if (s.exitCode != null || s.signalCode) r(); });
  if (existsSync(copy)) rmSync(copy);
  return out;
}

const all = servers.map(() => ({}));
for (const name of FILES) {
  for (let n = 0; n < RUNS; n++) {
    for (const [k, server] of servers.entries()) {
      const out = await once(server, name);
      for (const [what, v] of Object.entries(out)) ((all[k][name] ??= {})[what] ??= []).push(v);
    }
  }
  const middle = (l) => [...l].sort((a, b) => a - b)[(l.length - 1) >> 1];
  console.log(`\n${name} (${RUNS} runs, median / worst, ${cpus().length} cores, load ${loadavg()[0].toFixed(1)})`);
  for (const what of Object.keys(all[0][name])) console.log(`  ${what.padEnd(14)}${all.map((a) => { const l = a[name][what] ?? [NaN]; return `${middle(l).toFixed(0).padStart(8)} /${Math.max(...l).toFixed(0).padStart(6)}`; }).join('   |')}`);
}
const over = [];
if (CHECK) {
  for (const [name, list] of all.flatMap((a) => Object.entries(a))) {
    // The best of the runs counts, because other work can only make it slower.
    const best = (what) => Math.min(...list[what]);
    for (const [what, most] of Object.entries(MOST)) if (list[what] && best(what) > most) over.push(`${name}: ${what} is ${best(what).toFixed(0)}, and at most ${most} is allowed`);
    for (const [what, than, part] of UNLIKE[name] ?? []) if (best(what) > best(than) * part) over.push(`${name}: ${what} takes ${best(what).toFixed(0)} ms, too much beside the ${best(than).toFixed(0)} ms of ${than}`);
  }
  console.log(over.length ? `\nToo slow:\n  ${over.join('\n  ')}` : '\nEverything is within its limits.');
}
if (option('json')) writeFileSync(option('json'), JSON.stringify(all));
for (const p of new Set(problems)) console.log(`In the console: ${p.slice(0, 300)}`);
process.exit(problems.length || over.length ? 1 : 0);
