import { mkdir, rm } from 'node:fs/promises';
import path from 'node:path';

import { promoteFileExclusive } from '../core.mjs';
import { embedFontsInPdf, evaluateFontGate, inspectPdfFonts } from './font-embedder.mjs';
import { createWpsGuiConverter } from './wps-gui-converter.mjs';
import { createWpsCliConverter } from './wpscli-converter.mjs';

export function createHybridConverter({
  mode = 'hybrid',
  timeoutSeconds = 120,
  fallback = true,
  embedFonts = true,
  fontDirs = [],
  cliConvert,
  guiConvert,
  embedFontsFn = embedFontsInPdf,
  inspectFontsFn = inspectPdfFonts,
} = {}) {
  const runCli = cliConvert || createWpsCliConverter({ timeoutSeconds });
  const runGui = guiConvert || createWpsGuiConverter({ timeoutSeconds });

  return async function convertHybrid(input, output) {
    if (mode === 'gui') {
      return await runGui(input, output);
    }

    const outDir = path.dirname(path.resolve(output));
    await mkdir(outDir, { recursive: true });
    const tempPdf = path.join(
      outDir,
      `.${path.basename(output)}.__work_${process.pid}_${Date.now()}.pdf`,
    );

    const startedAt = Date.now();
    try {
      const cliRes = await runCli(input, tempPdf);

      let embedRes = null;
      if (embedFonts) {
        embedRes = await embedFontsFn(tempPdf, { fontDirs });
      }

      const fontRows = await inspectFontsFn(tempPdf);
      const fontGate = evaluateFontGate(fontRows, embedRes);

      if (!fontGate.gatePassed && mode === 'hybrid' && fallback) {
        await rm(tempPdf, { force: true });
        const guiRes = await runGui(input, output);
        return {
          ...guiRes,
          engineUsed: 'wps-gui',
          fallbackUsed: true,
          fallbackReason: fontGate.reasons.join('; '),
          fontGate,
          elapsedMs: Date.now() - startedAt,
        };
      }

      await promoteFileExclusive(tempPdf, output);
      return {
        engineUsed: 'wpscli',
        usedStaging: Boolean(cliRes?.usedStaging),
        fallbackUsed: false,
        embedResult: embedRes,
        fontGate,
        elapsedMs: Date.now() - startedAt,
        output,
      };
    } catch (cliError) {
      await rm(tempPdf, { force: true }).catch(() => {});
      if (mode === 'hybrid' && fallback) {
        const guiRes = await runGui(input, output);
        return {
          ...guiRes,
          engineUsed: 'wps-gui',
          fallbackUsed: true,
          fallbackReason: String(cliError.message ?? cliError),
          elapsedMs: Date.now() - startedAt,
        };
      }
      throw cliError;
    }
  };
}
