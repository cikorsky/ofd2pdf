import {
  copyFile,
  link,
  mkdir,
  open,
  readdir,
  stat,
  unlink,
} from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

export const DEFAULT_SOURCE =
  process.env.OFD2PDF_SOURCE || path.join(os.homedir(), 'Downloads');
export const DEFAULT_LOG_DIR =
  process.env.OFD2PDF_LOG_DIR || path.join(os.homedir(), '.ofd2pdf', 'logs');
export const VALID_MODES = new Set(['hybrid', 'cli', 'gui']);

export async function discoverOfdFiles(source, { recursive = false } = {}) {
  const sourceStat = await stat(source);
  if (sourceStat.isFile()) {
    if (!/\.ofd$/i.test(source)) {
      throw new Error(`Input file is not an OFD document: ${source}`);
    }
    return [path.resolve(source)];
  }
  if (!sourceStat.isDirectory()) {
    throw new Error(`Source must be a file or directory: ${source}`);
  }

  const results = [];

  async function walk(dir) {
    const entries = await readdir(dir, { withFileTypes: true });
    for (const entry of entries) {
      if (entry.name.startsWith('.')) continue;
      const fullPath = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        if (recursive) await walk(fullPath);
      } else if (entry.isFile() && /\.ofd$/i.test(entry.name)) {
        results.push(fullPath);
      }
    }
  }

  await walk(source);
  return results.sort();
}

export function targetPdfPath(input, outputDir = null, sourceRoot = null) {
  if (!/\.ofd$/i.test(input)) {
    throw new Error(`Not an OFD file: ${input}`);
  }
  const pdfName = path.basename(input).replace(/\.ofd$/i, '.pdf');
  if (!outputDir) {
    return input.replace(/\.ofd$/i, '.pdf');
  }
  if (sourceRoot) {
    const relDir = path.relative(path.resolve(sourceRoot), path.dirname(path.resolve(input)));
    if (relDir && !relDir.startsWith('..') && relDir !== '.') {
      return path.join(path.resolve(outputDir), relDir, pdfName);
    }
  }
  return path.join(path.resolve(outputDir), pdfName);
}

export function intermediatePdfPath(input) {
  const absoluteInput = path.resolve(input);
  const wpsFilename = `${absoluteInput.replaceAll('/', ':')}.pdf`;
  return path.join(path.dirname(absoluteInput), wpsFilename);
}

export function modernIntermediatePdfPath(input, saveDir = null) {
  const absoluteInput = path.resolve(input);
  const dir = saveDir ? path.resolve(saveDir) : path.dirname(absoluteInput);
  return path.join(dir, `${path.basename(absoluteInput)}.pdf`);
}

export function intermediatePdfPaths(input, saveDir = null) {
  const modern = modernIntermediatePdfPath(input, saveDir);
  const colonized = intermediatePdfPath(input);
  return modern === colonized ? [modern] : [modern, colonized];
}

/**
 * 不可覆盖地把临时文件提升为最终目标文件：
 * - 同文件系统使用 link + unlink（若 target 已存在则抛 EEXIST，绝不覆盖）；
 * - 若跨文件系统（EXDEV），先复制到同目录临时名，再 link + unlink。
 */
export async function promoteFileExclusive(tempFile, output) {
  const absTemp = path.resolve(tempFile);
  const absOut = path.resolve(output);
  await mkdir(path.dirname(absOut), { recursive: true });
  try {
    await link(absTemp, absOut);
    await unlink(absTemp);
  } catch (error) {
    if (error?.code !== 'EXDEV') throw error;
    const staging = `${absOut}.__promoting_${process.pid}_${Date.now()}`;
    await copyFile(absTemp, staging);
    try {
      await link(staging, absOut);
    } catch (linkErr) {
      await unlink(staging).catch(() => {});
      throw linkErr;
    }
    await unlink(staging);
    await unlink(absTemp).catch(() => {});
  }
}

export async function finalizeIntermediatePdf(input, output) {
  const candidates = intermediatePdfPaths(input, path.dirname(output));
  let chosen;
  for (const cand of candidates) {
    if (await exists(cand)) {
      chosen = cand;
      break;
    }
  }
  if (!chosen) {
    chosen = intermediatePdfPath(input);
  }
  await promoteFileExclusive(chosen, output);
}

export async function exists(file) {
  try {
    await stat(file);
    return true;
  } catch (error) {
    if (error?.code === 'ENOENT') return false;
    throw error;
  }
}

export async function buildPlan(inputs, { outputDir = null, sourceRoot = null } = {}) {
  return Promise.all(
    inputs.map(async (input) => {
      const output = targetPdfPath(input, outputDir, sourceRoot);
      const targetExists = await exists(output);
      if (targetExists) {
        return { input, output, action: 'skip', reason: 'target-exists' };
      }
      return {
        input,
        output,
        action: 'convert',
        reason: 'target-missing',
      };
    }),
  );
}

function readPositiveInteger(option, value) {
  if (value === undefined) throw new Error(`${option} requires a value`);
  if (!/^\d+$/.test(value) || Number(value) < 1) {
    throw new Error(`${option} must be a positive integer`);
  }
  return Number(value);
}

export function parseArgs(argv) {
  const options = {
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
  };

  let explicitSource = false;

  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--help' || arg === '-h') {
      options.help = true;
    } else if (arg === '--version' || arg === '-v') {
      options.version = true;
    } else if (arg === '--doctor') {
      options.doctor = true;
    } else if (arg === '--dry-run') {
      options.dryRun = true;
    } else if (arg === '--source') {
      const value = argv[++index];
      if (value === undefined) throw new Error('--source requires a value');
      if (explicitSource) throw new Error('Source specified more than once');
      options.source = path.resolve(value);
      explicitSource = true;
    } else if (arg === '--output-dir') {
      const value = argv[++index];
      if (value === undefined) throw new Error('--output-dir requires a value');
      options.outputDir = path.resolve(value);
    } else if (arg === '--font-dir') {
      const value = argv[++index];
      if (value === undefined) throw new Error('--font-dir requires a value');
      options.fontDirs.push(path.resolve(value));
    } else if (arg === '--log-dir') {
      const value = argv[++index];
      if (value === undefined) throw new Error('--log-dir requires a value');
      options.logDir = path.resolve(value);
    } else if (arg === '--limit') {
      options.limit = readPositiveInteger('--limit', argv[++index]);
    } else if (arg === '--timeout') {
      options.timeoutSeconds = readPositiveInteger('--timeout', argv[++index]);
    } else if (arg === '--mode') {
      const value = argv[++index];
      if (!value || !VALID_MODES.has(value)) {
        throw new Error(`--mode must be one of hybrid, cli, gui (got: ${value})`);
      }
      options.mode = value;
    } else if (arg === '--recursive') {
      options.recursive = true;
    } else if (arg === '--no-fallback') {
      options.fallback = false;
    } else if (arg === '--no-embed-fonts') {
      options.embedFonts = false;
    } else if (!arg.startsWith('-')) {
      if (explicitSource) {
        throw new Error(`Unexpected positional argument: ${arg}`);
      }
      options.source = path.resolve(arg);
      explicitSource = true;
    } else {
      throw new Error(`Unknown option: ${arg}`);
    }
  }

  return options;
}

export async function validatePdf(file) {
  let handle;
  try {
    const info = await stat(file);
    handle = await open(file, 'r');
    const buffer = Buffer.alloc(5);
    const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
    if (bytesRead < 5 || buffer.toString('ascii') !== '%PDF-') {
      return { valid: false, reason: 'missing-pdf-header', size: info.size };
    }
    return { valid: true, size: info.size };
  } catch (error) {
    if (error?.code === 'ENOENT') {
      return { valid: false, reason: 'missing-file', size: 0 };
    }
    throw error;
  } finally {
    await handle?.close();
  }
}
