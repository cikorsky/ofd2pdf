import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

import { evaluateFontGate, parsePdffontsOutput } from '../engines/font-embedder.mjs';
import { createHybridConverter } from '../engines/hybrid-converter.mjs';

const execFileAsync = promisify(execFile);
const CLI_PATH = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../cli.mjs');

async function tempDir() {
  return mkdtemp(path.join(os.tmpdir(), 'ofd2pdf-hybrid-test-'));
}

test('parsePdffontsOutput parses embedded and unembedded rows accurately', () => {
  const sample = `name                                 type              encoding         emb sub uni object ID
------------------------------------ ----------------- ---------------- --- --- --- ---------
FZXBSK--GBK1-0                       CID TrueType      Identity-H       yes no  yes     10  0
FangSong_GB2312                      CID TrueType      UniGB-UCS2-H     no  no  no      14  0
TimesNewRomanPSMT                    TrueType          WinAnsi          no  no  no      27  0
SWWICD+方正小标宋_GBK               CID TrueType      Identity-H       yes yes yes     12  0
`;
  const rows = parsePdffontsOutput(sample);
  assert.equal(rows.length, 4);
  assert.deepEqual(rows[0], {
    name: 'FZXBSK--GBK1-0',
    type: 'CID TrueType',
    encoding: 'Identity-H',
    emb: true,
    sub: false,
    uni: true,
    objectId: 10,
  });
  assert.equal(rows[1].emb, false);
  assert.equal(rows[3].sub, true);
});

test('evaluateFontGate allows benign TimesNewRomanPSMT but blocks unembedded CJK fonts', () => {
  const passRows = [
    { name: 'FZXBSK--GBK1-0', type: 'CID TrueType', encoding: 'Identity-H', emb: true, sub: false, uni: true },
    { name: 'TimesNewRomanPSMT', type: 'TrueType', encoding: 'WinAnsi', emb: false, sub: false, uni: false },
  ];
  const passGate = evaluateFontGate(passRows, { missing_glyphs: {}, unhandled: [] });
  assert.equal(passGate.gatePassed, true);
  assert.deepEqual(passGate.unembeddedBenign, ['TimesNewRomanPSMT']);

  const failRows = [
    { name: 'FZXBSJW--GB1-0', type: 'CID TrueType', encoding: 'UniGB-UCS2-H', emb: false, sub: false, uni: false },
  ];
  const failGate = evaluateFontGate(failRows, { missing_glyphs: {}, unhandled: [] });
  assert.equal(failGate.gatePassed, false);
  assert.equal(failGate.unembeddedCritical.length, 1);

  const missingGate = evaluateFontGate(passRows, { missing_glyphs: { SimHei: ['0x9999'] }, unhandled: [] });
  assert.equal(missingGate.gatePassed, false);
});

test('createHybridConverter succeeds via CLI when font gate passes without calling GUI', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'doc.ofd');
  const output = path.join(dir, 'doc.pdf');
  await writeFile(input, 'ofd');

  let guiCalled = false;
  const convert = createHybridConverter({
    mode: 'hybrid',
    cliConvert: async (_in, tmp) => {
      await writeFile(tmp, '%PDF-1.7\ncli');
      return { engine: 'wpscli' };
    },
    embedFontsFn: async () => ({ status: 'ok', missing_glyphs: {}, unhandled: [] }),
    inspectFontsFn: async () => [
      { name: 'FangSong_GB2312', type: 'CID TrueType', encoding: 'Identity-H', emb: true, sub: false, uni: true },
    ],
    guiConvert: async () => {
      guiCalled = true;
      return { engine: 'wps-gui' };
    },
  });

  const res = await convert(input, output);
  assert.equal(guiCalled, false);
  assert.equal(res.engineUsed, 'wpscli');
  assert.equal(res.fallbackUsed, false);
  assert.equal(await readFile(output, 'utf8'), '%PDF-1.7\ncli');
});

test('createHybridConverter falls back to GUI when font gate fails in hybrid mode', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'doc.ofd');
  const output = path.join(dir, 'doc.pdf');
  await writeFile(input, 'ofd');

  const convert = createHybridConverter({
    mode: 'hybrid',
    fallback: true,
    cliConvert: async (_in, tmp) => {
      await writeFile(tmp, '%PDF-1.7\nbad-fonts');
      return { engine: 'wpscli' };
    },
    embedFontsFn: async () => ({ status: 'ok', missing_glyphs: {}, unhandled: [] }),
    inspectFontsFn: async () => [
      { name: 'RareFont', type: 'CID TrueType', encoding: 'UniGB-UCS2-H', emb: false, sub: false, uni: false },
    ],
    guiConvert: async (_in, out) => {
      await writeFile(out, '%PDF-1.3\ngui-print');
      return { engine: 'wps-gui' };
    },
  });

  const res = await convert(input, output);
  assert.equal(res.engineUsed, 'wps-gui');
  assert.equal(res.fallbackUsed, true);
  assert.match(res.fallbackReason, /RareFont/);
  assert.equal(await readFile(output, 'utf8'), '%PDF-1.3\ngui-print');
});

test('createHybridConverter throws in cli mode or when fallback=false if CLI fails', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'doc.ofd');
  const output = path.join(dir, 'doc.pdf');
  await writeFile(input, 'ofd');

  const convert = createHybridConverter({
    mode: 'cli',
    cliConvert: async () => {
      throw new Error('cli boom');
    },
    guiConvert: async () => {
      throw new Error('gui should not run');
    },
  });

  await assert.rejects(() => convert(input, output), /cli boom/);
});

test('evaluateFontGate ignores unembedded fonts declared in resources but unused in content', () => {
  const rows = [
    { name: 'FZXBSK--GBK1-0', type: 'CID TrueType', encoding: 'Identity-H', emb: true, sub: true, uni: true },
    { name: 'UnusedType0Font', type: 'CID TrueType', encoding: 'UniGB-UCS2-H', emb: false, sub: false, uni: false },
  ];
  const gate = evaluateFontGate(rows, {
    unused_unembedded: ['UnusedType0Font'],
    missing_glyphs: {},
    unhandled: [],
  });
  assert.equal(gate.gatePassed, true);
  assert.deepEqual(gate.unembeddedUnused, ['UnusedType0Font']);
  assert.deepEqual(gate.unembeddedCritical, []);
});

test('cli.mjs runs --version, --help, and --dry-run cleanly', async () => {
  const pkg = JSON.parse(await readFile(path.resolve(path.dirname(CLI_PATH), 'package.json'), 'utf8'));
  const ver = await execFileAsync(process.execPath, [CLI_PATH, '--version']);
  assert.equal(ver.stdout.trim(), pkg.version);

  const help = await execFileAsync(process.execPath, [CLI_PATH, '--help']);
  assert.match(help.stdout, /Usage: ofd2pdf/);

  const dir = await tempDir();
  const logDir = path.join(dir, 'logs');
  await writeFile(path.join(dir, 'one.ofd'), 'ofd');
  await writeFile(path.join(dir, 'two.ofd'), 'ofd');
  await writeFile(path.join(dir, 'two.pdf'), '%PDF-1.7\nexisting');

  const dry = await execFileAsync(process.execPath, [
    CLI_PATH,
    dir,
    '--dry-run',
    '--log-dir',
    logDir,
  ]);
  assert.match(dry.stdout, /发现 OFD: 2/);
  assert.match(dry.stdout, /本次任务: 1/);
  assert.match(dry.stdout, /跳过已有 PDF: 1/);
  assert.match(dry.stdout, /完成：成功 0，失败 0，跳过 1，计划 1/);
});
