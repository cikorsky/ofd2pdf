import assert from 'node:assert/strict';
import { access, mkdtemp, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { createWpsCliConverter, parseWpscliJson } from '../engines/wpscli-converter.mjs';

async function tempDir() {
  return mkdtemp(path.join(os.tmpdir(), 'ofd2pdf-wpscli-test-'));
}

test('parseWpscliJson parses completed and error events while ignoring noise', () => {
  const stdout = [
    'starting wpscli...',
    '{"type":"progress","percent":50}',
    '{"type":"completed","elapsed_ms":1234}',
    '{"type":"error","code":204,"message":"read denied"}',
    '{malformed',
  ].join('\n');

  const parsed = parseWpscliJson(stdout);
  assert.equal(parsed.events.length, 3);
  assert.equal(parsed.completed.elapsed_ms, 1234);
  assert.equal(parsed.errEvent.code, 204);
});

test('createWpsCliConverter converts directly when wpscli succeeds', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'doc.ofd');
  const tempOut = path.join(dir, 'work.pdf');
  await writeFile(input, 'ofd-payload');

  const convert = createWpsCliConverter({
    wpscliPath: '/mock/wpscli',
    stagingParent: dir,
    execFileFn: async (_bin, args) => {
      const outIdx = args.indexOf('-o');
      await writeFile(args[outIdx + 1], '%PDF-1.7\ndirect');
      return {
        stdout: '{"type":"completed","elapsed_ms":321}\n',
        stderr: '',
      };
    },
  });

  const res = await convert(input, tempOut);
  assert.equal(res.usedStaging, false);
  assert.equal(res.elapsedMs, 321);
  assert.equal(await readFile(tempOut, 'utf8'), '%PDF-1.7\ndirect');
});

test('createWpsCliConverter relays both input and output through staging on code 204 and cleans up', async () => {
  const dir = await tempDir();
  const inputDir = path.join(dir, 'outside');
  const stagingParent = path.join(dir, 'downloads');
  await mkdir(inputDir, { recursive: true });
  await mkdir(stagingParent, { recursive: true });

  const input = path.join(inputDir, 'notice.ofd');
  const tempOut = path.join(inputDir, 'out.pdf');
  await writeFile(input, 'ofd-bytes');

  const calls = [];
  const convert = createWpsCliConverter({
    wpscliPath: '/mock/wpscli',
    stagingParent,
    execFileFn: async (_bin, args) => {
      const inPath = args[1];
      const outPath = args[args.indexOf('-o') + 1];
      calls.push({ inPath, outPath });
      if (calls.length === 1) {
        const err = new Error('exit 204');
        err.code = 204;
        err.stdout = '{"type":"error","code":204,"message":"permission denied"}';
        throw err;
      }
      await access(inPath);
      await writeFile(outPath, '%PDF-1.7\nstaged-204');
      return { stdout: '{"type":"completed","elapsed_ms":456}\n', stderr: '' };
    },
  });

  const res = await convert(input, tempOut);
  assert.equal(res.usedStaging, true);
  assert.equal(calls.length, 2);
  assert.notEqual(calls[1].inPath, input);
  assert.equal(path.dirname(calls[1].inPath).startsWith(stagingParent), true);
  assert.equal(await readFile(tempOut, 'utf8'), '%PDF-1.7\nstaged-204');
  assert.deepEqual(await readdir(stagingParent), []);
});

test('createWpsCliConverter also stages input outside stagingParent when wpscli fails first with code 212', async () => {
  const dir = await tempDir();
  const inputDir = path.join(dir, 'outside');
  const stagingParent = path.join(dir, 'downloads');
  await mkdir(inputDir, { recursive: true });
  await mkdir(stagingParent, { recursive: true });

  const input = path.join(inputDir, 'report.ofd');
  const tempOut = path.join(inputDir, 'out.pdf');
  await writeFile(input, 'ofd-bytes');

  const calls = [];
  const convert = createWpsCliConverter({
    wpscliPath: '/mock/wpscli',
    stagingParent,
    execFileFn: async (_bin, args) => {
      const inPath = args[1];
      const outPath = args[args.indexOf('-o') + 1];
      calls.push({ inPath, outPath });
      if (calls.length === 1) {
        const err = new Error('exit 212');
        err.code = 212;
        err.stdout = '{"type":"error","code":212,"message":"write denied"}';
        throw err;
      }
      await access(inPath);
      await writeFile(outPath, '%PDF-1.7\nstaged-212');
      return { stdout: '{"type":"completed","elapsed_ms":222}\n', stderr: '' };
    },
  });

  const res = await convert(input, tempOut);
  assert.equal(res.usedStaging, true);
  assert.equal(calls.length, 2);
  assert.notEqual(calls[1].inPath, input);
  assert.equal(path.dirname(calls[1].inPath).startsWith(stagingParent), true);
  assert.equal(await readFile(tempOut, 'utf8'), '%PDF-1.7\nstaged-212');
  assert.deepEqual(await readdir(stagingParent), []);
});

test('createWpsCliConverter marks code 100 as non-retryable WPS_NOT_SIGNED_IN', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'doc.ofd');
  const tempOut = path.join(dir, 'out.pdf');
  await writeFile(input, 'ofd');

  const convert = createWpsCliConverter({
    wpscliPath: '/mock/wpscli',
    stagingParent: dir,
    execFileFn: async () => {
      const err = new Error('exit 100');
      err.code = 100;
      err.stdout = '{"type":"error","code":100,"message":"not logged in"}';
      throw err;
    },
  });

  await assert.rejects(
    () => convert(input, tempOut),
    (err) => err.code === 'WPS_NOT_SIGNED_IN' && err.retryable === false,
  );
});
