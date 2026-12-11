import assert from 'node:assert/strict';
import { access, mkdtemp, mkdir, readFile, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import {
  DEFAULT_LOG_DIR,
  DEFAULT_SOURCE,
  buildPlan,
  discoverOfdFiles,
  finalizeIntermediatePdf,
  intermediatePdfPath,
  intermediatePdfPaths,
  modernIntermediatePdfPath,
  parseArgs,
  promoteFileExclusive,
  targetPdfPath,
  validatePdf,
} from '../core.mjs';

async function tempDir() {
  return mkdtemp(path.join(os.tmpdir(), 'ofd2pdf-core-test-'));
}

test('discoverOfdFiles returns only top-level OFD files by default, and supports recursive and single file', async () => {
  const dir = await tempDir();
  await writeFile(path.join(dir, 'b.OFD'), 'b');
  await writeFile(path.join(dir, 'a.ofd'), 'a');
  await writeFile(path.join(dir, 'ignore.pdf'), 'pdf');
  await mkdir(path.join(dir, 'nested'));
  await writeFile(path.join(dir, 'nested', 'hidden.ofd'), 'nested');

  assert.deepEqual(
    await discoverOfdFiles(dir),
    [path.join(dir, 'a.ofd'), path.join(dir, 'b.OFD')],
  );

  assert.deepEqual(
    await discoverOfdFiles(dir, { recursive: true }),
    [
      path.join(dir, 'a.ofd'),
      path.join(dir, 'b.OFD'),
      path.join(dir, 'nested', 'hidden.ofd'),
    ],
  );

  assert.deepEqual(
    await discoverOfdFiles(path.join(dir, 'a.ofd')),
    [path.join(dir, 'a.ofd')],
  );

  await assert.rejects(
    discoverOfdFiles(path.join(dir, 'ignore.pdf')),
    /not an OFD document/i,
  );
});

test('targetPdfPath replaces only the final OFD suffix and supports outputDir', () => {
  assert.equal(
    targetPdfPath('/tmp/report.ofd.backup.ofd'),
    '/tmp/report.ofd.backup.pdf',
  );
  assert.equal(targetPdfPath('/tmp/report.OFD'), '/tmp/report.pdf');
  assert.equal(
    targetPdfPath('/tmp/in/sub/doc.ofd', '/tmp/out', '/tmp/in'),
    '/tmp/out/sub/doc.pdf',
  );
  assert.equal(
    targetPdfPath('/tmp/in/doc.ofd', '/tmp/out'),
    '/tmp/out/doc.pdf',
  );
});

test('targetPdfPath rejects non-OFD inputs', () => {
  assert.throws(() => targetPdfPath('/tmp/report.pdf'), /not an OFD file/i);
});

test('intermediatePdfPath and intermediatePdfPaths support colonized and modern names', () => {
  assert.equal(
    intermediatePdfPath('/tmp/sample/文件.ofd'),
    '/tmp/sample/:tmp:sample:文件.ofd.pdf',
  );
  assert.equal(
    modernIntermediatePdfPath('/tmp/sample/文件.ofd', '/tmp/out'),
    '/tmp/out/文件.ofd.pdf',
  );
  assert.deepEqual(
    intermediatePdfPaths('/tmp/sample/文件.ofd', '/tmp/sample'),
    [
      '/tmp/sample/文件.ofd.pdf',
      '/tmp/sample/:tmp:sample:文件.ofd.pdf',
    ],
  );
});

test('finalizeIntermediatePdf promotes the WPS intermediate without overwriting', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'document.ofd');
  const output = path.join(dir, 'document.pdf');
  const intermediate = intermediatePdfPath(input);
  await writeFile(intermediate, '%PDF-intermediate');

  await finalizeIntermediatePdf(input, output);

  assert.equal(await readFile(output, 'utf8'), '%PDF-intermediate');
  await assert.rejects(access(intermediate), { code: 'ENOENT' });
});

test('finalizeIntermediatePdf also promotes modern .ofd.pdf intermediate', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'document.ofd');
  const output = path.join(dir, 'document.pdf');
  const modern = modernIntermediatePdfPath(input, dir);
  await writeFile(modern, '%PDF-modern');

  await finalizeIntermediatePdf(input, output);

  assert.equal(await readFile(output, 'utf8'), '%PDF-modern');
  await assert.rejects(access(modern), { code: 'ENOENT' });
});

test('promoteFileExclusive preserves both files when the final target exists', async () => {
  const dir = await tempDir();
  const tempFile = path.join(dir, 'temp.pdf');
  const output = path.join(dir, 'document.pdf');
  await writeFile(tempFile, '%PDF-new');
  await writeFile(output, '%PDF-existing');

  await assert.rejects(promoteFileExclusive(tempFile, output), { code: 'EEXIST' });
  assert.equal(await readFile(tempFile, 'utf8'), '%PDF-new');
  assert.equal(await readFile(output, 'utf8'), '%PDF-existing');
});

test('buildPlan skips an existing target without overwriting it', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'document.ofd');
  const output = path.join(dir, 'document.pdf');
  await writeFile(input, 'ofd');
  await writeFile(output, '%PDF-existing');

  assert.deepEqual(await buildPlan([input]), [
    { input, output, action: 'skip', reason: 'target-exists' },
  ]);
});

test('parseArgs applies safe defaults and parses v2 options', () => {
  assert.deepEqual(parseArgs([]), {
    source: DEFAULT_SOURCE,
    dryRun: false,
    limit: Infinity,
    timeoutSeconds: 120,
    mode: 'hybrid',
    outputDir: null,
    recursive: false,
    fallback: true,
    embedFonts: true,
    fontDirs: [],
    doctor: false,
    version: false,
    help: false,
    logDir: DEFAULT_LOG_DIR,
  });

  assert.deepEqual(
    parseArgs([
      '/tmp/sample.ofd',
      '--output-dir', '/tmp/out',
      '--mode', 'cli',
      '--recursive',
      '--font-dir', '/tmp/fonts1',
      '--font-dir', '/tmp/fonts2',
      '--no-fallback',
      '--no-embed-fonts',
      '--dry-run',
      '--limit', '2',
      '--timeout', '45',
      '--log-dir', '/tmp/logs',
      '--doctor',
      '--version',
      '--help',
    ]),
    {
      source: path.resolve('/tmp/sample.ofd'),
      outputDir: path.resolve('/tmp/out'),
      mode: 'cli',
      recursive: true,
      fallback: false,
      embedFonts: false,
      fontDirs: [path.resolve('/tmp/fonts1'), path.resolve('/tmp/fonts2')],
      doctor: true,
      version: true,
      help: true,
      dryRun: true,
      limit: 2,
      timeoutSeconds: 45,
      logDir: path.resolve('/tmp/logs'),
    },
  );
});

test('parseArgs rejects unsafe or invalid options', () => {
  assert.throws(() => parseArgs(['--limit', '0']), /positive integer/i);
  assert.throws(() => parseArgs(['--timeout']), /requires a value/i);
  assert.throws(() => parseArgs(['--mode', 'fast']), /hybrid, cli, gui/i);
  assert.throws(() => parseArgs(['/tmp/a.ofd', '/tmp/b.ofd']), /positional argument/i);
  assert.throws(() => parseArgs(['--source', '/tmp/a', '/tmp/b']), /positional argument/i);
  assert.throws(() => parseArgs(['--overwrite']), /unknown option/i);
  assert.throws(() => parseArgs(['--unknown']), /unknown option/i);
});

test('validatePdf accepts a non-empty PDF header and rejects invalid output', async () => {
  const dir = await tempDir();
  const good = path.join(dir, 'good.pdf');
  const bad = path.join(dir, 'bad.pdf');
  await writeFile(good, '%PDF-1.7\nvalid payload');
  await writeFile(bad, 'not a pdf');

  const valid = await validatePdf(good);
  assert.equal(valid.valid, true);
  assert.equal(valid.size, 22);

  assert.deepEqual(await validatePdf(bad), {
    valid: false,
    reason: 'missing-pdf-header',
    size: 9,
  });
  assert.deepEqual(await validatePdf(path.join(dir, 'missing.pdf')), {
    valid: false,
    reason: 'missing-file',
    size: 0,
  });
});
