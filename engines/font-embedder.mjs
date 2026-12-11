import { execFile } from 'node:child_process';
import { access } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_PYTHON_SCRIPT = path.resolve(__dirname, '../python/embed_fonts.py');
const PROJECT_VENV_PYTHON = path.resolve(__dirname, '../.venv/bin/python3');

// 无需阻塞回退的基础西文字体（公文常见页码/英文数字兜底）
const BENIGN_UNEMBEDDED_LATIN = new Set([
  'TimesNewRomanPSMT',
  'TimesNewRomanPS-BoldMT',
  'ArialMT',
  'Helvetica',
  'Courier',
]);

export function parsePdffontsOutput(stdout) {
  const lines = String(stdout || '').split(/\r?\n/);
  const rows = [];
  let inTable = false;
  for (const line of lines) {
    if (/^-{3,}/.test(line.trim())) {
      inTable = true;
      continue;
    }
    if (!inTable || !line.trim()) continue;
    // pdffonts 列末尾固定为: <emb:yes|no> <sub:yes|no> <uni:yes|no> <obj_id> <gen_id>
    const m = line.match(
      /^(.+?)\s+(TrueType|CID TrueType|Type 1|Type 1C|CID Type 0|CID Type 0C|Type 3)\s+(\S+)\s+(yes|no)\s+(yes|no)\s+(yes|no)\s+(\d+)\s+(\d+)\s*$/,
    );
    if (m) {
      rows.push({
        name: m[1].trim(),
        type: m[2].trim(),
        encoding: m[3].trim(),
        emb: m[4] === 'yes',
        sub: m[5] === 'yes',
        uni: m[6] === 'yes',
        objectId: Number(m[7]),
      });
    }
  }
  return rows;
}

export function evaluateFontGate(pdffontsRows, embedResult = null) {
  const unembeddedCritical = [];
  const unembeddedBenign = [];
  const unembeddedUnused = [];
  const unusedUnembedded = new Set(embedResult?.unused_unembedded || []);

  for (const row of pdffontsRows) {
    if (row.emb) continue;
    const cleanName = row.name.replace(/^[A-Z]{6}\+/, '');
    if (unusedUnembedded.has(cleanName)) {
      unembeddedUnused.push(cleanName);
    } else if (BENIGN_UNEMBEDDED_LATIN.has(cleanName) && row.type === 'TrueType') {
      unembeddedBenign.push(cleanName);
    } else {
      unembeddedCritical.push(`${cleanName}(${row.type}/${row.encoding})`);
    }
  }

  const missingGlyphs = embedResult?.missing_glyphs || {};
  const unhandled = embedResult?.unhandled || [];
  const hasMissingGlyphs = Object.keys(missingGlyphs).length > 0;
  const gatePassed =
    unembeddedCritical.length === 0 && unhandled.length === 0 && !hasMissingGlyphs;

  const reasons = [];
  if (unembeddedCritical.length > 0) {
    reasons.push(`unembedded critical fonts: ${unembeddedCritical.join(', ')}`);
  }
  if (unhandled.length > 0) {
    reasons.push(`unhandled fonts: ${unhandled.join(', ')}`);
  }
  if (hasMissingGlyphs) {
    reasons.push(`missing glyphs in: ${Object.keys(missingGlyphs).join(', ')}`);
  }

  return {
    gatePassed,
    totalFonts: pdffontsRows.length,
    embeddedCount: pdffontsRows.filter((r) => r.emb).length,
    unembeddedCritical,
    unembeddedBenign,
    unembeddedUnused,
    missingGlyphs,
    unhandled,
    reasons,
  };
}

export async function resolvePythonBin() {
  for (const cand of [
    process.env.OFD2PDF_PYTHON,
    PROJECT_VENV_PYTHON,
    '/opt/homebrew/bin/python3',
    '/usr/local/bin/python3',
    'python3',
  ]) {
    if (!cand) continue;
    if (cand === 'python3') return cand;
    try {
      await access(cand);
      return cand;
    } catch {
      // try next
    }
  }
  return 'python3';
}

export async function embedFontsInPdf(
  pdfPath,
  { scriptPath = DEFAULT_PYTHON_SCRIPT, fontDirs = [] } = {},
) {
  const py = await resolvePythonBin();
  const args = [scriptPath, pdfPath, '-o', pdfPath];
  for (const dir of fontDirs) {
    args.push('--font-dir', dir);
  }
  const { stdout } = await execFileAsync(py, args, {
    timeout: 60_000,
    maxBuffer: 2 * 1024 * 1024,
  });
  return JSON.parse(stdout.trim());
}

export async function inspectPdfFonts(
  pdfPath,
  { pdffontsBin = process.env.OFD2PDF_PDFFONTS || 'pdffonts' } = {},
) {
  const { stdout } = await execFileAsync(pdffontsBin, [pdfPath], {
    timeout: 30_000,
    maxBuffer: 1024 * 1024,
  });
  return parsePdffontsOutput(stdout);
}

async function checkCommandExists(bin) {
  if (bin.includes('/')) {
    await access(bin);
    return bin;
  }
  const { stdout } = await execFileAsync('which', [bin], { timeout: 5_000 });
  return stdout.trim();
}

export async function runDoctor({
  wpscliPath = process.env.OFD2PDF_WPSCLI || '/Applications/wpsoffice.app/Contents/MacOS/wpscli',
  pdffontsBin = process.env.OFD2PDF_PDFFONTS || 'pdffonts',
  fontDirs = [],
  scriptPath = DEFAULT_PYTHON_SCRIPT,
} = {}) {
  const checks = [];
  const majorNode = Number(process.versions.node.split('.')[0]);

  checks.push({
    name: 'platform',
    ok: process.platform === 'darwin',
    detail: process.platform,
    hint: process.platform === 'darwin' ? null : 'ofd2pdf requires macOS with WPS Office installed.',
  });

  checks.push({
    name: 'node',
    ok: majorNode >= 20,
    detail: process.version,
    hint: majorNode >= 20 ? null : 'Upgrade Node.js to >= 20.0.0.',
  });

  try {
    await access(wpscliPath);
    checks.push({ name: 'wpscli', ok: true, detail: wpscliPath, hint: null });
  } catch {
    checks.push({
      name: 'wpscli',
      ok: false,
      detail: `not found at ${wpscliPath}`,
      hint: 'Install WPS Office for Mac or set OFD2PDF_WPSCLI.',
    });
  }

  try {
    const resolvedPoppler = await checkCommandExists(pdffontsBin);
    checks.push({ name: 'pdffonts', ok: true, detail: resolvedPoppler, hint: null });
  } catch {
    checks.push({
      name: 'pdffonts',
      ok: false,
      detail: `${pdffontsBin} not found`,
      hint: 'Install Poppler via Homebrew: brew install poppler',
    });
  }

  let pythonBin = null;
  let pythonDepsOk = false;
  let fontStatus = null;
  try {
    pythonBin = await resolvePythonBin();
    const { stdout } = await execFileAsync(
      pythonBin,
      ['-c', 'import pypdf, fontTools; print(pypdf.__version__, fontTools.__version__)'],
      { timeout: 10_000 },
    );
    pythonDepsOk = true;
    checks.push({
      name: 'python',
      ok: true,
      detail: `${pythonBin} (${stdout.trim()})`,
      hint: null,
    });
  } catch (error) {
    checks.push({
      name: 'python',
      ok: false,
      detail: pythonBin ? `${pythonBin}: ${error.message}` : String(error.message),
      hint: 'Create .venv and run: pip install -r requirements.txt',
    });
  }

  if (pythonDepsOk && pythonBin) {
    try {
      const checkArgs = [scriptPath, '--check-fonts'];
      for (const dir of fontDirs) {
        checkArgs.push('--font-dir', dir);
      }
      const { stdout } = await execFileAsync(pythonBin, checkArgs, {
        timeout: 15_000,
        maxBuffer: 1024 * 1024,
      });
      fontStatus = JSON.parse(stdout.trim());
    } catch {
      fontStatus = null;
    }
  }

  const ok = checks.every((c) => c.ok);
  return { ok, checks, fontStatus };
}
