# Changelog

All notable changes to this project will be documented in this file.

## [2.0.1] - 2026-12-11

### Fixed
- **Node.js 20 Compatibility**: Replaced `Object.groupBy` in `cli.mjs` with an explicit summary counter so `ofd2pdf` runs cleanly on Node.js `>=20.0.0` as documented.
- **macOS Sandbox Staging Relay (`code=212`)**: `engines/wpscli-converter.mjs` now copies inputs outside `OFD2PDF_STAGING_DIR` into the staging directory even when `wpscli` fails with `code=212` first, and tags `code=100` (WPS not signed in) as non-retryable (`WPS_NOT_SIGNED_IN`).
- **Runner Safety**: `runner.mjs` now halts immediately without retrying or touching existing files on `EEXIST` conflicts or `retryable === false` errors, and reports the actual attempt count.
- **Font Subsetting & Content Stream Parser (`python/embed_fonts.py`)**:
  - Replaced regex token scanning with a deterministic PDF content stream lexer/state machine handling nested parentheses, comments, inline/property dictionaries (`<< ... >>`), and UTF-16BE surrogate pairs.
  - Prevented CFF OpenType (`OTTO` `.otf`) fonts from being written into `/FontFile2`, prioritizing `.ttc`/`.ttf` candidates and reporting `.otf`-only or non-BMP codepoints as `unhandled` for safe GUI fallback.
  - Distinguished unembedded `/Type0` fonts declared in `/Resources` but unused in content (`unused_unembedded`) so `evaluateFontGate` does not trigger unnecessary GUI fallbacks.
- **Clipboard Preservation**: `engines/wps-print-one.jxa.js` now saves and restores the user's clipboard around `Cmd+Shift+G` directory navigation.

### Tests
- Added `test/wpscli.test.mjs`, CLI integration and unused-font gate tests in `test/hybrid.test.mjs`, `EEXIST` / non-retryable tests in `test/runner.test.mjs`, and end-to-end `pypdf` + `FontBuilder` tests in `test/test_python_embed.py`.

## [2.0.0] - 2026-12-11

### Added
- **Hybrid Engine (`--mode hybrid`)**: Combines local `wpscli ofd2pdf`, offline CJK font subset embedding (`python/embed_fonts.py`), `pdffonts` quality gate, and automatic WPS GUI print fallback.
- **Offline CJK Font Subset Embedding**: Subsets and Flate-compresses missing fonts (`FZXBSK--GBK1-0`, `FZXBSJW--GB1-0`, `FZSSK--GBK1-0`, `FangSong_GB2312`, `KaiTi_GB2312`, `SimHei`, `SimSun`, `MicrosoftYaHei`, etc.) into `/FontFile2`, rebuilding `/CIDToGIDMap` and `/ToUnicode` while preserving already-embedded PDFs untouched.
- **macOS App Sandbox / TCC Staging**: Automatically handles `wpscli` read/write permission denials (`code=204` / `code=212`) outside `~/Downloads` via temporary staging directories cleaned up in `finally`.
- **Single-file & Recursive Support**: Supports single `.ofd` positional argument, `--output-dir`, `--recursive`, `--font-dir`, `--doctor`, and `--version`.
- **GUI Print Path Robustness**: Updated `wps-print-one.jxa.js` with clipboard + `Cmd+Shift+G` directory navigation and dual intermediate path polling (`.ofd.pdf` and legacy colonized paths).

## [1.0.0] - 2026-08-26

### Added
- Initial JXA WPS print-to-PDF batch converter (`WPS Open -> macOS Print -> Save as PDF`) with exclusive `link + unlink` non-overwrite promotion, retry controller, and JSONL audit logging.
