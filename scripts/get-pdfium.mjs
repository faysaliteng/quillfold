// Downloads the PDFium library this project is built against into vendor/, and checks that it is the right file.
//
//   node scripts/get-pdfium.mjs            for this computer
//   node scripts/get-pdfium.mjs win-x64    for another system: win-x64, mac-univ, linux-x64
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const RELEASE = 'chromium/8218';
const BUILDS = {
  'mac-univ': { file: 'lib/libpdfium.dylib', sha256: 'e024ecf4dbfaaee032266bfafd58fdc297a972e57968e3f89e60ba73e607d497' },
  'win-x64': { file: 'bin/pdfium.dll', sha256: 'b2618ee0062c49b784d42457f8ec9a7fa600f2068f3a3da29abed81966eae6ec' },
  'linux-x64': { file: 'lib/libpdfium.so', sha256: '56a043d7a70a28d990a6dad6a72c84f7587d41c5ed763c830da58e06e3fcbc3b' },
};

const name = process.argv[2] ?? { darwin: 'mac-univ', win32: 'win-x64', linux: 'linux-x64' }[process.platform];
const build = BUILDS[name];
if (!build) throw new Error(`No PDFium build is listed for "${name}". Known: ${Object.keys(BUILDS).join(', ')}`);

const url = `https://github.com/bblanchon/pdfium-binaries/releases/download/${encodeURIComponent(RELEASE)}/pdfium-${name}.tgz`;
console.log(`Downloading ${url}`);
const reply = await fetch(url);
if (!reply.ok) throw new Error(`The download failed: ${reply.status} ${reply.statusText}`);
const data = Buffer.from(await reply.arrayBuffer());
const sum = createHash('sha256').update(data).digest('hex');
if (sum !== build.sha256) throw new Error(`The checksum is wrong.\n  expected ${build.sha256}\n  got      ${sum}`);

const vendor = join(dirname(dirname(fileURLToPath(import.meta.url))), 'vendor');
const work = mkdtempSync(join(tmpdir(), 'pdfium-'));
try {
  writeFileSync(join(work, 'pdfium.tgz'), data);
  // The archive is named without a path: some versions of tar take the colon of a Windows drive for a host name.
  execFileSync('tar', ['-xzf', 'pdfium.tgz'], { cwd: work, stdio: 'inherit' });
  mkdirSync(vendor, { recursive: true });
  const to = join(vendor, build.file.split('/').pop());
  copyFileSync(join(work, build.file), to);
  copyFileSync(join(work, 'LICENSE'), join(vendor, 'pdfium-binaries-LICENSE'));
  if (existsSync(join(work, 'licenses'))) cpSync(join(work, 'licenses'), join(vendor, 'pdfium-licenses'), { recursive: true });
  console.log(`Ready: ${to}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}
