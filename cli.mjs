#!/usr/bin/env node

import { appendFile, mkdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { buildPlan, discoverOfdFiles, parseArgs } from './core.mjs';
import { runDoctor } from './engines/font-embedder.mjs';
import { createHybridConverter } from './engines/hybrid-converter.mjs';
import { runJobs } from './runner.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

async function readVersion() {
  const pkgPath = path.join(__dirname, 'package.json');
  const raw = await readFile(pkgPath, 'utf8');
  return JSON.parse(raw).version || '0.0.0';
}

function usage() {
  return `Usage: ofd2pdf [source] [options]

Arguments:
  source              Single .ofd file or directory (default: ~/Downloads)

Options:
  --source DIR|FILE   Explicitly specify input .ofd file or directory
  --output-dir DIR    Output directory (default: beside each input .ofd)
  --mode MODE         hybrid | cli | gui (default: hybrid)
  --recursive         Scan subdirectories recursively
  --font-dir DIR      Extra font directory for CJK subset embedding (repeatable)
  --no-fallback       In hybrid mode, do not fall back to WPS GUI print
  --no-embed-fonts    Skip offline font subset embedding
  --dry-run           Show the conversion plan without converting
  --limit N           Convert at most N non-skipped files
  --timeout N         Per-file timeout in seconds (default: 120)
  --log-dir DIR       Directory for JSONL run logs (default: ~/.ofd2pdf/logs)
  --doctor            Check local dependencies (wpscli, poppler, python, fonts)
  -v, --version       Show version number
  -h, --help          Show this help
`;
}

function selectJobs(plan, limit) {
  let selectedConversions = 0;
  return plan.filter((job) => {
    if (job.action === 'skip') return true;
    if (selectedConversions >= limit) return false;
    selectedConversions += 1;
    return true;
  });
}

function timestampForFilename(date = new Date()) {
  return date.toISOString().replace(/[:.]/g, '-');
}

function printDoctorReport(report) {
  console.log('=== ofd2pdf Environment Check ===');
  for (const check of report.checks) {
    const icon = check.ok ? '[OK]' : '[FAIL]';
    console.log(`${icon} ${check.name.padEnd(10)} ${check.detail}`);
    if (check.hint) {
      console.log(`       -> ${check.hint}`);
    }
  }
  if (report.fontStatus) {
    const entries = Object.entries(report.fontStatus.fonts || {});
    const foundCount = entries.filter(([, p]) => Boolean(p)).length;
    console.log(
      `[INFO] core-fonts ${foundCount}/${entries.length} resolved (indexed ${report.fontStatus.indexed_count} font files)`,
    );
    for (const [name, resolved] of entries) {
      console.log(`       ${resolved ? '[FOUND]' : '[MISS] '} ${name}${resolved ? ` -> ${resolved}` : ''}`);
    }
  }
  console.log(report.ok ? 'Result: ready' : 'Result: missing required dependencies');
}

async function main() {
  const options = parseArgs(process.argv.slice(2));

  if (options.help) {
    process.stdout.write(usage());
    return;
  }
  if (options.version) {
    process.stdout.write(`${await readVersion()}\n`);
    return;
  }
  if (options.doctor) {
    const report = await runDoctor({ fontDirs: options.fontDirs });
    printDoctorReport(report);
    if (!report.ok) process.exitCode = 1;
    return;
  }

  const sourceStat = await stat(options.source);
  const inputs = await discoverOfdFiles(options.source, {
    recursive: options.recursive,
  });
  const fullPlan = await buildPlan(inputs, {
    outputDir: options.outputDir,
    sourceRoot: options.recursive && sourceStat.isDirectory() ? options.source : null,
  });
  const jobs = selectJobs(fullPlan, options.limit);

  await mkdir(options.logDir, { recursive: true });
  const logFile = path.join(
    options.logDir,
    `run-${timestampForFilename()}.jsonl`,
  );

  const converter = createHybridConverter({
    mode: options.mode,
    timeoutSeconds: options.timeoutSeconds,
    fallback: options.fallback,
    embedFonts: options.embedFonts,
    fontDirs: options.fontDirs,
  });

  console.log(`模式: ${options.mode} | 回嵌字体: ${options.embedFonts} | GUI兜底: ${options.fallback}`);
  console.log(`发现 OFD: ${inputs.length}`);
  console.log(`本次任务: ${jobs.filter((job) => job.action === 'convert').length}`);
  console.log(`跳过已有 PDF: ${jobs.filter((job) => job.action === 'skip').length}`);
  console.log(`日志: ${logFile}`);

  const results = await runJobs(jobs, {
    dryRun: options.dryRun,
    convert: converter,
    onResult: async (result) => {
      await appendFile(
        logFile,
        `${JSON.stringify({ timestamp: new Date().toISOString(), ...result })}\n`,
      );
      const label = {
        success: '成功',
        failed: '失败',
        skipped: '跳过',
        'dry-run': '计划',
      }[result.status];
      const engineNote = result.details?.engineUsed
        ? ` [${result.details.engineUsed}${result.details.fallbackUsed ? '<-fallback' : ''}${
            result.details.fontGate ? `, fonts=${result.details.fontGate.embeddedCount}/${result.details.fontGate.totalFonts}` : ''
          }]`
        : '';
      console.log(
        `[${label}] ${path.basename(result.input)} -> ${path.basename(result.output)}${engineNote}`,
      );
    },
  });

  const counts = { success: 0, failed: 0, skipped: 0, 'dry-run': 0 };
  for (const result of results) {
    counts[result.status] = (counts[result.status] ?? 0) + 1;
  }
  console.log(
    `完成：成功 ${counts.success}，失败 ${counts.failed}，` +
      `跳过 ${counts.skipped}，计划 ${counts['dry-run']}`,
  );
  if (counts.failed > 0) process.exitCode = 1;
}

main().catch((error) => {
  console.error(`错误：${error.message}`);
  process.exitCode = 1;
});
