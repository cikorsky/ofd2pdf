import { execFile } from 'node:child_process';
import { copyFile, mkdir, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';

import { validatePdf } from '../core.mjs';

const execFileAsync = promisify(execFile);

export const DEFAULT_WPSCLI_PATH =
  process.env.OFD2PDF_WPSCLI || '/Applications/wpsoffice.app/Contents/MacOS/wpscli';
export const DEFAULT_STAGING_PARENT =
  process.env.OFD2PDF_STAGING_DIR || path.join(os.homedir(), 'Downloads');

export function parseWpscliJson(stdout) {
  const events = [];
  for (const line of String(stdout || '').split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed.startsWith('{')) continue;
    try {
      events.push(JSON.parse(trimmed));
    } catch {
      // ignore non-json noise
    }
  }
  const completed = events.find((e) => e.type === 'completed');
  const errEvent = events.find((e) => e.type === 'error');
  return { events, completed, errEvent };
}

function isPathInside(childPath, parentDir) {
  const rel = path.relative(path.resolve(parentDir), path.resolve(childPath));
  return rel !== '' && !rel.startsWith('..') && !path.isAbsolute(rel);
}

async function invokeWpscli(wpscliPath, input, outPath, timeoutSeconds, execFileFn = execFileAsync) {
  try {
    const { stdout, stderr } = await execFileFn(
      wpscliPath,
      ['ofd2pdf', input, '-o', outPath, '--timeout', String(timeoutSeconds), '--json'],
      {
        timeout: (timeoutSeconds + 20) * 1000,
        maxBuffer: 2 * 1024 * 1024,
      },
    );
    const parsed = parseWpscliJson(stdout);
    return { rc: 0, stdout, stderr, ...parsed };
  } catch (error) {
    const stdout = String(error.stdout || '');
    const stderr = String(error.stderr || '');
    const parsed = parseWpscliJson(stdout);
    const code = Number(parsed.errEvent?.code ?? error.code ?? 1);
    return { rc: code, stdout, stderr, error, ...parsed };
  }
}

export function createWpsCliConverter({
  wpscliPath = DEFAULT_WPSCLI_PATH,
  timeoutSeconds = 120,
  stagingParent = DEFAULT_STAGING_PARENT,
  execFileFn = execFileAsync,
} = {}) {
  return async function convertWithWpsCli(input, tempOutput) {
    await mkdir(path.dirname(tempOutput), { recursive: true });
    let run = await invokeWpscli(wpscliPath, input, tempOutput, timeoutSeconds, execFileFn);
    let usedStaging = false;

    const permCode = String(run.errEvent?.code ?? run.rc);

    // macOS WPS App Sandbox / TCC 常拒绝读取或写入 Downloads 之外的路径（退出码 204 / 212）
    if (permCode === '204' || permCode === '212') {
      usedStaging = true;
      const stagingDir = path.join(
        stagingParent,
        `.ofd2pdf_staging_${process.pid}_${Date.now()}`,
      );
      const needsInputCopy = permCode === '204' || !isPathInside(input, stagingParent);
      const stagedInput = needsInputCopy
        ? path.join(stagingDir, path.basename(input))
        : input;
      const stagedPdf = path.join(stagingDir, path.basename(tempOutput));
      await mkdir(stagingDir, { recursive: true });
      try {
        if (needsInputCopy) {
          await copyFile(input, stagedInput);
        }
        run = await invokeWpscli(wpscliPath, stagedInput, stagedPdf, timeoutSeconds, execFileFn);
        if (run.rc !== 0) {
          throw new Error(
            `wpscli ofd2pdf failed (code=${run.rc}) even in staging dir: ${run.errEvent?.message || run.stdout || run.error?.message}`,
          );
        }
        const check = await validatePdf(stagedPdf);
        if (!check.valid) {
          throw new Error(`wpscli produced invalid PDF in staging dir: ${check.reason}`);
        }
        await copyFile(stagedPdf, tempOutput);
      } finally {
        await rm(stagingDir, { recursive: true, force: true });
      }
    } else if (run.rc !== 0) {
      const hint = run.rc === 100 ? ' (WPS account not signed in)' : '';
      const err = new Error(
        `wpscli ofd2pdf failed (code=${run.rc})${hint}: ${run.errEvent?.message || run.stdout || run.error?.message}`,
      );
      if (run.rc === 100) {
        err.code = 'WPS_NOT_SIGNED_IN';
        err.retryable = false;
      }
      throw err;
    }

    const validation = await validatePdf(tempOutput);
    if (!validation.valid) {
      throw new Error(`wpscli output invalid (${validation.reason}): ${tempOutput}`);
    }

    return {
      engine: 'wpscli',
      usedStaging,
      elapsedMs: run.completed?.elapsed_ms ?? null,
      size: validation.size,
    };
  };
}
