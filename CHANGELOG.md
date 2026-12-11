# Changelog

All notable changes to this project will be documented in this file.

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
