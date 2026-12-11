import { unlink } from 'node:fs/promises';

import { validatePdf } from './core.mjs';

async function removeGeneratedFile(job) {
  if (job.reason !== 'target-missing') return;
  try {
    await unlink(job.output);
  } catch (error) {
    if (error?.code !== 'ENOENT') throw error;
  }
}

export async function runJobs(
  jobs,
  {
    dryRun = false,
    convert,
    validate = validatePdf,
    maxAttempts = 2,
    onResult = async () => {},
  } = {},
) {
  if (typeof convert !== 'function') throw new Error('convert function is required');
  const results = [];

  for (const job of jobs) {
    let result;

    if (job.action === 'skip') {
      result = {
        input: job.input,
        output: job.output,
        status: 'skipped',
        attempts: 0,
        reason: job.reason,
      };
    } else if (dryRun) {
      result = {
        input: job.input,
        output: job.output,
        status: 'dry-run',
        attempts: 0,
        reason: job.reason,
      };
    } else {
      let validation = { valid: false, reason: 'not-attempted', size: 0 };
      let lastError;
      let details;
      let actualAttempts = 0;
      const attemptErrors = [];

      for (let attempts = 1; attempts <= maxAttempts; attempts += 1) {
        actualAttempts = attempts;
        try {
          const ret = await convert(job.input, job.output);
          if (ret && typeof ret === 'object') details = ret;
          lastError = undefined;
        } catch (error) {
          lastError = error;
          attemptErrors.push(String(error.message ?? error));
          if (error?.code === 'EEXIST') {
            validation = { valid: false, reason: 'target-exists-conflict', size: 0 };
            break;
          }
          if (error?.retryable === false) {
            validation = { valid: false, reason: error.code || 'non-retryable-error', size: 0 };
            break;
          }
        }

        validation = await validate(job.output);
        if (validation.valid) {
          result = {
            input: job.input,
            output: job.output,
            status: 'success',
            attempts,
            validation,
            ...(details ? { details } : {}),
          };
          break;
        }

        if (attempts < maxAttempts) await removeGeneratedFile(job);
      }

      if (!result) {
        result = {
          input: job.input,
          output: job.output,
          status: 'failed',
          attempts: actualAttempts,
          validation,
          attemptErrors,
          ...(details ? { details } : {}),
          ...(lastError ? { error: String(lastError.message ?? lastError) } : {}),
        };
      }
    }

    results.push(result);
    await onResult(result);
  }

  return results;
}
