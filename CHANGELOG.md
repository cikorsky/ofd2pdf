# 更新日志 / Changelog

All notable changes to this project will be documented in this file.
本项目的所有重要变更都会记录在此文件中（中英双语）。

## [3.0.0-alpha.2] - 2026-12-12

### 中文摘要
- **AI Agent `--json` 输出与双语文档体系**：
  - 纯 Rust CLI（`crates/cli`）新增 `--json` 参数与 Windows `USERPROFILE` 自动回退：支持 `--doctor --json`、`--dry-run --json` 与批量转换向 stdout 仅输出结构化 JSON（配合明确 `0` / `1` 退出码）。
  - 更新 [README.md](README.md)、[README.zh-CN.md](README.zh-CN.md) 与 [CHANGELOG.md](CHANGELOG.md) 为完整中英双语，并新增面向 AI Agent 与无界面自动化接入的专题说明（含 Linux 无 WPS 远程委托示例）。
  - 升级 `.github/workflows/release-v3.yml` 自动加载对应版本的双语 Release Notes。
- **跨平台 CI 与 Windows 预发布包修复**：
  - 修复 `crates/core/src/discover.rs` 单元测试对 POSIX `/tmp/...` 的硬编码，改用跨平台 `tempdir()`，通过 `windows-latest` 全量单测。
  - 修复 Rust 1.100 Clippy 新增 lint（`crates/core/src/font_embed.rs` 改用 `as_chunks::<2>()`）。
  - 调整 `src-tauri/tauri.conf.json` 打包目标为 `["dmg", "app", "nsis"]`（Windows 预发布版先生成 NSIS `-setup.exe`，避开 WiX MSI 对 `-alpha` 非数字预发布标识的限制）。

### Summary (English)
- **AI Agent `--json` Mode & Bilingual Docs**: Added `--json` structured stdout output and `USERPROFILE` home fallback to the pure-Rust CLI; updated bilingual `README.md`, `README.zh-CN.md`, `CHANGELOG.md`, and automated bilingual Release notes workflow.
- **Cross-Platform CI & Windows Pre-release Fixes**: Replaced hardcoded `/tmp/...` test paths in `discover.rs` with `tempdir()`, resolved Rust 1.100 Clippy `chunks_exact_to_as_chunks` in `font_embed.rs`, and configured Tauri bundle targets as `["dmg", "app", "nsis"]` so Windows pre-release builds succeed without WiX MSI pre-release suffix errors.

---

## [3.0.0-alpha.1] - 2026-12-12

### 中文摘要
- **纯 Rust 核心底座与单二进制 CLI（`crates/core`, `crates/cli`）**：
  - 全量重实现调度发现、排他防覆盖落盘（`link + unlink`）、重试状态机、`wpscli` 沙盒权限（`204/212`）中转、离线公文字体子集裁剪与嵌入、内置字体质量门禁，以及 `--doctor` 环境体检。
  - 生成零 Node.js、零 Python、零 Poppler 依赖的独立 `ofd2pdf` 可执行文件（macOS `aarch64` 体积约 `2.7 MB`）。
  - 新增 `--json` 输出模式与跨平台 `HOME` / `USERPROFILE` 自动识别，供 AI Agent 与自动化脚本稳定解析结构化执行结果。
- **Tauri v2 跨平台双语桌面工作台（`src/`, `src-tauri/`）**：
  - 采用默认简体中文 + 右上角中英文切换的横向三层布局，支持原生文件/文件夹拖放、长文件名悬停与独立队列分列、默认打开源文件所在目录及输出 PDF 预览。
  - 顶部显示版本号徽章，右上角提供纯图标 GitHub 仓库入口，后端仅允许访问官方仓库地址。
  - 支持任务级与子进程级取消信号，停止任务或关闭窗口时自动终止子进程并清理临时目录。
- **Windows 本地引擎适配与带版本号跨平台发版流程**：
  - 新增 `WinWpsConverter`（优先调用本地 `wpscli.exe`，不可用或失败时回退 PowerShell WPS COM 导出，路径通过环境变量传递避免命令注入）。
  - 新增统一归档脚本 `scripts/package-release.mjs` 与 GitHub Actions 双平台矩阵工作流（`macos-latest` + `windows-latest`），产物文件名强制携带版本号并附带 `SHA256SUMS`。

### Summary (English)
- **Pure-Rust Core & Single-Binary CLI (`crates/core`, `crates/cli`)**: Replaces runtime dependencies on Node.js, Python, and Poppler (`pdffonts`) with a native Rust core featuring offline CJK font subsetting, embedded font gate, exclusive non-overwrite atomic promotion, `--doctor`, and `--json` machine-readable output for AI Agents.
- **Tauri v2 Cross-Platform Desktop Workbench (`src/`, `src-tauri/`)**: Bilingual (`zh-CN` default / `EN` toggle) horizontal workspace with native drag-and-drop, cancellation cleanup, version badge, and icon-only GitHub repository link.
- **Windows Engine & Release Automation**: Added `WinWpsConverter` (`wpscli.exe` + PowerShell WPS COM fallback), versioned release packager (`scripts/package-release.mjs`), and cross-platform CI/Release workflows.

---

## [2.0.1] - 2026-12-11

### 中文摘要（Fixed & Tests）
- **Node.js 20 兼容性修复**：替换 `cli.mjs` 中的 `Object.groupBy` 为显式汇总计数，确保在 Node.js `>=20.0.0` 下正常运行。
- **macOS 沙盒中转加固（`code=212` & `code=100`）**：`engines/wpscli-converter.mjs` 在 `wpscli` 先报 `code=212` 时也会自动将输入与输出中转至临时目录，并将 `code=100`（未登录 WPS）标记为不可重试错误（`WPS_NOT_SIGNED_IN`）。
- **调度安全加固**：`runner.mjs` 遇到 `EEXIST` 冲突或不可重试错误时立即中止，不删除或覆盖既有 PDF，准确记录尝试次数。
- **字体子集解析与回嵌改进（`python/embed_fonts.py`）**：改用确定性 PDF 内容流词法状态机；阻止 CFF OpenType（`.otf`）错误写入 `/FontFile2`；区分“资源字典声明但正文未使用的字体（`unused_unembedded`）”，避免无效触发 GUI 兜底。
- **剪贴板恢复与测试扩展**：`engines/wps-print-one.jxa.js` 在 `Cmd+Shift+G` 导航前后自动保存并恢复剪贴板；自动化测试扩展至 31 项 Node 测试与 7 项 Python 测试。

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
- Added `test/wpscli.test.mjs`, CLI integration and unused-font gate tests in `test/hybrid.test.mjs`, `EEXIST` / non-retryable runner tests in `test/runner.test.mjs`, and end-to-end `pypdf` + `FontBuilder` tests in `test/test_python_embed.py`.

---

## [2.0.0] - 2026-12-11

### 中文摘要（Added）
- **混合转换引擎（`--mode hybrid`）**：结合本地 `wpscli ofd2pdf`、离线中文字体子集回嵌（`python/embed_fonts.py`）、`pdffonts` 门禁检查及 WPS GUI 打印自动兜底。
- **离线公文字体子集回嵌**：支持 `FZXBSK--GBK1-0`、`FangSong_GB2312`、`KaiTi_GB2312`、`SimHei`、`SimSun`、`MicrosoftYaHei` 等公文字体子集裁剪与 Flate 压缩嵌入，保留既有已嵌入字体不被重写。
- **macOS TCC 权限中转与多目录支持**：自动隔离 `~/Downloads` 外的沙盒报错，新增单文件参数、`--output-dir`、`--recursive`、`--font-dir`、`--doctor`。

### Added
- **Hybrid Engine (`--mode hybrid`)**: Combines local `wpscli ofd2pdf`, offline CJK font subset embedding (`python/embed_fonts.py`), `pdffonts` quality gate, and automatic WPS GUI print fallback.
- **Offline CJK Font Subset Embedding**: Subsets and Flate-compresses missing fonts (`FZXBSK--GBK1-0`, `FZXBSJW--GB1-0`, `FZSSK--GBK1-0`, `FangSong_GB2312`, `KaiTi_GB2312`, `SimHei`, `SimSun`, `MicrosoftYaHei`, etc.) into `/FontFile2`, rebuilding `/CIDToGIDMap` and `/ToUnicode` while preserving already-embedded PDFs untouched.
- **macOS App Sandbox / TCC Staging**: Automatically handles `wpscli` read/write permission denials (`code=204` / `code=212`) outside `~/Downloads` via temporary staging directories cleaned up in `finally`.
- **Single-file & Recursive Support**: Supports single `.ofd` positional argument, `--output-dir`, `--recursive`, `--font-dir`, `--doctor`, and `--version`.
- **GUI Print Path Robustness**: Updated `wps-print-one.jxa.js` with clipboard + `Cmd+Shift+G` directory navigation and dual intermediate path polling (`.ofd.pdf` and legacy colonized paths).

---

## [1.0.0] - 2026-08-26

### 中文摘要（Added）
- 初代基于 JXA 自动化驱动 WPS 打开、打印与存储为 PDF 的批处理工具，内置排他防覆盖落盘（`link + unlink`）、重试调度和 JSONL 审计日志。

### Added
- Initial JXA WPS print-to-PDF batch converter (`WPS Open -> macOS Print -> Save as PDF`) with exclusive `link + unlink` non-overwrite promotion, retry controller, and JSONL audit logging.
