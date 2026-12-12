#!/usr/bin/env node

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function readVersions() {
  const cargoToml = readFileSync(path.join(ROOT, 'Cargo.toml'), 'utf8');
  const m = cargoToml.match(/\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error('Could not find [workspace.package].version in Cargo.toml');
  const cargoVersion = m[1];

  const pkgVersion = JSON.parse(readFileSync(path.join(ROOT, 'package.json'), 'utf8')).version;
  const tauriVersion = JSON.parse(readFileSync(path.join(ROOT, 'src-tauri/tauri.conf.json'), 'utf8')).version;

  if (cargoVersion !== pkgVersion || cargoVersion !== tauriVersion) {
    throw new Error(
      `Version mismatch: Cargo.toml=${cargoVersion}, package.json=${pkgVersion}, tauri.conf.json=${tauriVersion}`,
    );
  }
  return cargoVersion;
}

function normalizeArch(rawArch) {
  if (rawArch === 'arm64') return 'aarch64';
  if (rawArch === 'x64') return 'x86_64';
  return rawArch;
}

function normalizePlatform(rawPlatform) {
  if (rawPlatform === 'darwin') return 'macos';
  if (rawPlatform === 'win32') return 'windows';
  return rawPlatform;
}

function sha256File(filePath) {
  const data = readFileSync(filePath);
  return createHash('sha256').update(data).digest('hex');
}

function findFirstWithExt(dir, ext) {
  if (!existsSync(dir)) return null;
  const entries = readdirSync(dir)
    .filter((n) => n.toLowerCase().endsWith(ext.toLowerCase()))
    .sort();
  return entries.length > 0 ? path.join(dir, entries[0]) : null;
}

function main() {
  const version = readVersions();
  const tagVer = `v${version}`;
  const osName = normalizePlatform(process.platform);
  const arch = normalizeArch(process.arch);
  const outDir = path.join(ROOT, 'dist-release', tagVer);

  rmSync(outDir, { recursive: true, force: true });
  mkdirSync(outDir, { recursive: true });

  const targetRelease = path.join(ROOT, 'target', 'release');
  const bundleDir = path.join(targetRelease, 'bundle');
  const produced = [];

  if (osName === 'macos') {
    const cliBin = path.join(targetRelease, 'ofd2pdf');
    if (existsSync(cliBin)) {
      const cliTar = path.join(outDir, `ofd2pdf-${tagVer}-cli-macos-${arch}.tar.gz`);
      execFileSync('tar', ['-czf', cliTar, '-C', targetRelease, 'ofd2pdf']);
      produced.push(cliTar);
    }

    const dmgSrc = findFirstWithExt(path.join(bundleDir, 'dmg'), '.dmg');
    if (dmgSrc) {
      const dmgDst = path.join(outDir, `ofd2pdf-${tagVer}-macos-${arch}.dmg`);
      copyFileSync(dmgSrc, dmgDst);
      produced.push(dmgDst);
    }

    const macosBundleDir = path.join(bundleDir, 'macos');
    const appSrc = findFirstWithExt(macosBundleDir, '.app');
    if (appSrc) {
      const appTar = path.join(outDir, `ofd2pdf-${tagVer}-macos-${arch}.app.tar.gz`);
      execFileSync('tar', ['-czf', appTar, '-C', macosBundleDir, path.basename(appSrc)]);
      produced.push(appTar);
    }
  } else if (osName === 'windows') {
    const cliBin = path.join(targetRelease, 'ofd2pdf.exe');
    if (existsSync(cliBin)) {
      const cliZip = path.join(outDir, `ofd2pdf-${tagVer}-cli-windows-${arch}.zip`);
      execFileSync('powershell.exe', [
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        `Compress-Archive -Force -Path '${cliBin}' -DestinationPath '${cliZip}'`,
      ]);
      produced.push(cliZip);
    }

    const nsisSrc = findFirstWithExt(path.join(bundleDir, 'nsis'), '.exe');
    if (nsisSrc) {
      const nsisDst = path.join(outDir, `ofd2pdf-${tagVer}-windows-${arch}-setup.exe`);
      copyFileSync(nsisSrc, nsisDst);
      produced.push(nsisDst);
    }

    const msiSrc = findFirstWithExt(path.join(bundleDir, 'msi'), '.msi');
    if (msiSrc) {
      const msiDst = path.join(outDir, `ofd2pdf-${tagVer}-windows-${arch}.msi`);
      copyFileSync(msiSrc, msiDst);
      produced.push(msiDst);
    }
  } else {
    const cliBin = path.join(targetRelease, 'ofd2pdf');
    if (existsSync(cliBin)) {
      const cliTar = path.join(outDir, `ofd2pdf-${tagVer}-cli-${osName}-${arch}.tar.gz`);
      execFileSync('tar', ['-czf', cliTar, '-C', targetRelease, 'ofd2pdf']);
      produced.push(cliTar);
    }
  }

  if (produced.length === 0) {
    throw new Error(`No release artifacts found under ${targetRelease}. Run cargo/tauri build first.`);
  }

  for (const file of produced) {
    const name = path.basename(file);
    if (!name.includes(tagVer)) {
      throw new Error(`Artifact filename missing version tag ${tagVer}: ${name}`);
    }
  }

  const checksumLines = produced.map((file) => `${sha256File(file)}  ${path.basename(file)}`);
  const checksumPath = path.join(outDir, `SHA256SUMS-${tagVer}-${osName}-${arch}.txt`);
  writeFileSync(checksumPath, `${checksumLines.join('\n')}\n`, 'utf8');

  console.log(`Packaged ${produced.length} versioned artifacts into ${outDir}:`);
  for (const line of checksumLines) {
    console.log(`  ${line}`);
  }
}

main();
