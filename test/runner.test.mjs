import assert from 'node:assert/strict';
import { mkdtemp, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { runJobs } from '../runner.mjs';

async function tempDir() {
  return mkdtemp(path.join(os.tmpdir(), 'ofd-runner-test-'));
}

test('runJobs reports dry-run without invoking conversion', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'one.ofd');
  const output = path.join(dir, 'one.pdf');
  await writeFile(input, 'ofd');

  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      dryRun: true,
      convert: async () => {
        throw new Error('conversion must not run during dry-run');
      },
    },
  );

  assert.deepEqual(results, [
    { input, output, status: 'dry-run', attempts: 0, reason: 'target-missing' },
  ]);
});

test('runJobs preserves planned skips', async () => {
  const input = '/tmp/existing.ofd';
  const output = '/tmp/existing.pdf';
  const results = await runJobs(
    [{ input, output, action: 'skip', reason: 'target-exists' }],
    { convert: async () => {} },
  );

  assert.deepEqual(results, [
    { input, output, status: 'skipped', attempts: 0, reason: 'target-exists' },
  ]);
});

test('runJobs validates a produced PDF before reporting success', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'valid.ofd');
  const output = path.join(dir, 'valid.pdf');
  await writeFile(input, 'ofd');

  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      convert: async (_input, target) => {
        await writeFile(target, '%PDF-1.7\nrendered');
      },
    },
  );

  assert.equal(results[0].status, 'success');
  assert.equal(results[0].attempts, 1);
  assert.equal(results[0].validation.valid, true);
});

test('runJobs retries once when the first produced file is invalid', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'retry.ofd');
  const output = path.join(dir, 'retry.pdf');
  await writeFile(input, 'ofd');
  let attempt = 0;

  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      convert: async (_input, target) => {
        attempt += 1;
        await writeFile(target, attempt === 1 ? 'invalid' : '%PDF-1.7\nvalid');
      },
    },
  );

  assert.equal(results[0].status, 'success');
  assert.equal(results[0].attempts, 2);
  assert.equal(results[0].validation.valid, true);
});

test('runJobs records a failure and continues to the next job', async () => {
  const dir = await tempDir();
  const firstInput = path.join(dir, 'bad.ofd');
  const firstOutput = path.join(dir, 'bad.pdf');
  const secondInput = path.join(dir, 'good.ofd');
  const secondOutput = path.join(dir, 'good.pdf');
  await writeFile(firstInput, 'ofd');
  await writeFile(secondInput, 'ofd');

  const results = await runJobs(
    [
      { input: firstInput, output: firstOutput, action: 'convert', reason: 'target-missing' },
      { input: secondInput, output: secondOutput, action: 'convert', reason: 'target-missing' },
    ],
    {
      convert: async (input, output) => {
        if (input === secondInput) await writeFile(output, '%PDF-1.7\nvalid');
      },
    },
  );

  assert.equal(results[0].status, 'failed');
  assert.equal(results[0].attempts, 2);
  assert.equal(results[0].validation.reason, 'missing-file');
  assert.equal(results[1].status, 'success');
});

test('runJobs preserves each retry error for diagnosis', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'errors.ofd');
  const output = path.join(dir, 'errors.pdf');
  await writeFile(input, 'ofd');
  let attempt = 0;

  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      convert: async () => {
        attempt += 1;
        throw new Error(`failure-${attempt}`);
      },
    },
  );

  assert.deepEqual(results[0].attemptErrors, ['failure-1', 'failure-2']);
});

test('runJobs stops immediately on EEXIST without deleting or accepting existing output', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'conflict.ofd');
  const output = path.join(dir, 'conflict.pdf');
  await writeFile(input, 'ofd');
  await writeFile(output, '%PDF-1.7\nexisting-target');

  let calls = 0;
  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      convert: async () => {
        calls += 1;
        const err = new Error('file already exists');
        err.code = 'EEXIST';
        throw err;
      },
    },
  );

  assert.equal(calls, 1);
  assert.equal(results[0].status, 'failed');
  assert.equal(results[0].attempts, 1);
  assert.equal(results[0].validation.reason, 'target-exists-conflict');
  const { readFile } = await import('node:fs/promises');
  assert.equal(await readFile(output, 'utf8'), '%PDF-1.7\nexisting-target');
});

test('runJobs does not retry errors marked retryable === false', async () => {
  const dir = await tempDir();
  const input = path.join(dir, 'auth.ofd');
  const output = path.join(dir, 'auth.pdf');
  await writeFile(input, 'ofd');

  let calls = 0;
  const results = await runJobs(
    [{ input, output, action: 'convert', reason: 'target-missing' }],
    {
      convert: async () => {
        calls += 1;
        const err = new Error('not signed in');
        err.code = 'WPS_NOT_SIGNED_IN';
        err.retryable = false;
        throw err;
      },
    },
  );

  assert.equal(calls, 1);
  assert.equal(results[0].status, 'failed');
  assert.equal(results[0].attempts, 1);
  assert.equal(results[0].validation.reason, 'WPS_NOT_SIGNED_IN');
});
