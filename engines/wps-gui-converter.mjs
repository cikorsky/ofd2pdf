import { execFile } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

import {
  exists,
  intermediatePdfPath,
  modernIntermediatePdfPath,
  promoteFileExclusive,
  validatePdf,
} from '../core.mjs';

const execFileAsync = promisify(execFile);
const scriptDirectory = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_JXA_SCRIPT = path.join(scriptDirectory, 'wps-print-one.jxa.js');

export function createWpsGuiConverter({
  timeoutSeconds = 120,
  jxaScript = DEFAULT_JXA_SCRIPT,
} = {}) {
  return async function convertWithWpsGui(input, output) {
    const targetDir = path.dirname(path.resolve(output));
    await mkdir(targetDir, { recursive: true });

    const modern = modernIntermediatePdfPath(input, targetDir);
    const colonized = intermediatePdfPath(input);

    let recovered;
    for (const cand of [modern, colonized]) {
      if ((await exists(cand)) && (await validatePdf(cand)).valid) {
        recovered = cand;
        break;
      }
    }

    let uiResult = { status: 'recovered-intermediate', input, output: recovered };
    let producedPath = recovered;

    if (!producedPath) {
      const { stdout } = await execFileAsync(
        '/usr/bin/osascript',
        [
          '-l',
          'JavaScript',
          jxaScript,
          input,
          modern,
          colonized,
          String(timeoutSeconds),
        ],
        {
          timeout: (timeoutSeconds + 25) * 1000,
          maxBuffer: 1024 * 1024,
        },
      );
      uiResult = JSON.parse(stdout.trim());
      producedPath = uiResult.output || modern;
    }

    const validation = await validatePdf(producedPath);
    if (!validation.valid) {
      throw new Error(`WPS GUI did not create a valid PDF: ${producedPath} (${validation.reason})`);
    }
    await promoteFileExclusive(producedPath, output);
    return {
      engine: 'wps-gui',
      status: 'saved-and-renamed',
      output,
      size: validation.size,
      uiStatus: uiResult.status,
    };
  };
}
