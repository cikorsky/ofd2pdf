<p align="center">
  <img src="docs/assets/logo.png" width="160" alt="ofd2pdf logo" />
</p>

<h1 align="center">ofd2pdf</h1>

<p align="center">
  <strong>Cross-Platform OFD-to-PDF Desktop App & Pure-Rust CLI</strong><br/>
  Tauri v2 Bilingual Workbench &bull; Zero-Runtime Single-Binary CLI &bull; AI Agent Ready (<code>--json</code>) &bull; Offline CJK Font Subsetting &bull; Strict Non-Overwrite Delivery
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a> | <a href="CHANGELOG.md">Changelog</a>
</p>

---

Converting Chinese official and enterprise `.ofd` documents locally often forces an awkward compromise: raw CLI converters produce tiny files without embedded CJK fonts (`FZXBSK--GBK1-0`, `FangSong_GB2312`, etc.), causing titles to fall back to generic Heiti, whereas virtual GUI printing rasterizes pages into multi-megabyte PDFs without a searchable text layer.

`ofd2pdf v3` solves both with a **Tauri v2 + pure-Rust core + local WPS integration** offline pipeline: **compact output (~200–400 KB)**, **native searchable text**, **offline TrueType CJK font subsetting & built-in font gate**, **vector red-header & official seal fidelity**, and **exclusive non-overwrite atomic file promotion**.

It ships in two synchronized forms sharing the same `ofd2pdf-core` library:

- **Desktop App (macOS / Windows)**: A bilingual (`zh-CN` default + `EN` toggle) Tauri v2 horizontal workbench featuring native drag-and-drop, path hover tooltips, quick reveal-in-folder actions, live environment diagnostics, and clean task cancellation.
- **Zero-Runtime Single-Binary CLI (No Desktop App Required)**: Compiles file discovery, staging relay, TrueType subset embedding, and font gating into a single native executable (`ofd2pdf` / `ofd2pdf.exe`) with **zero Node.js, Python, or Poppler runtime dependencies**, plus `--json` output built for AI Agents and automation scripts.

## Why Hybrid?

| Approach | Native Searchable Text | Stamps & Red-Header Fidelity | Cross-Platform CJK Fonts | Typical File Size | Speed & Automation |
| --- | --- | --- | --- | --- | --- |
| Raw `wpscli ofd2pdf` | ✅ Preserved | ✅ Vector overlay | ⚠️ Unembedded (`emb: no`) if missing in OFD | ~100 KB | ~1–2s/doc, headless |
| Pure WPS GUI / COM Print | ❌ Rasterized or GUI-bound | ✅ Visual match | ✅ Rendered | ~12 MB+ (macOS print) | ~14s/doc, foreground focus |
| **`ofd2pdf` v3 Hybrid (Default)** | ✅ Preserved | ✅ Vector overlay | ✅ **Pure-Rust font subset embedding + built-in gate, fallback on edge cases** | **~200–400 KB** | **~2–5s/doc, silent by default** |

---

## Using with AI Agents (Headless / No Desktop App Required)

Even when you do not install or open the macOS/Windows GUI app, **AI Agents (Claude Code, Codex, Antigravity, OpenClaw, or custom MCP/shell runners)** can invoke the standalone `ofd2pdf` (`ofd2pdf.exe` on Windows) binary directly.

### 1. Why It Works Cleanly for Agents

- **Single Binary, Zero Runtime Setup**: Download `ofd2pdf-v*-cli-*` from [Releases](https://github.com/cikorsky/ofd2pdf/releases), unpack, and run — no Python `.venv`, Node.js, or Poppler setup required.
- **Safe Read-Only Preflight**: `--doctor --json` inspects local WPS and CJK font resolution; `--dry-run --json` previews planned conversions without modifying any files.
- **Headless Mode**: `--mode cli` executes silently without stealing window focus.
- **Machine-Readable Contract & Exit Codes**: `--json` keeps `stdout` strictly to a single valid JSON document (exit `0` when zero jobs fail, exit `1` on failures or invalid arguments) alongside persistent `.jsonl` audit logs.
- **Non-Overwrite Guarantee**: Existing `.pdf` targets are skipped upfront and atomic promotion fails with `EEXIST` instead of overwriting existing PDFs.

### 2. Standard 3-Step Agent Workflow

```bash
# 1. Preflight check: verify local WPS engine & CJK fonts
ofd2pdf --doctor --json

# 2. Read-only plan preview
ofd2pdf ./inbox --mode cli --recursive --dry-run --json

# 3. Headless batch conversion with structured JSON report
ofd2pdf ./inbox --mode cli --recursive --output-dir ./out --json
```

> **Tip**: If a document requires rare CFF `.otf` fonts and runs on an interactive workstation, omit `--mode cli` to allow `--mode hybrid` fallback; in unattended CI/agent runs, pass `--mode cli --no-fallback` to prevent GUI prompts.

### 3. Drop-In Prompt Snippet for `AGENTS.md` / `CLAUDE.md`

```markdown
When converting `.ofd` files to PDF, use the local `ofd2pdf` CLI with this sequence:
1. Run `ofd2pdf --doctor --json` first to verify WPS availability and CJK font status.
2. Preview changes read-only via `ofd2pdf "<INPUT_PATH>" --mode cli --recursive --dry-run --json`.
3. Execute `ofd2pdf "<INPUT_PATH>" --mode cli --recursive --output-dir "<OUTPUT_DIR>" --json`, then inspect `summary` and `results[].status` / `font_gate` from stdout JSON.
4. If conversion fails with `WPS_NOT_SIGNED_IN` / code `100`, stop retrying and instruct the user to sign in to local WPS Office.
```

### 4. Platform Boundaries & Remote Delegation (Linux / Cloud Agents)

- **Headless macOS / Windows hosts**: No GUI installer is needed; placing the standalone `ofd2pdf` CLI binary on a host with WPS Office installed is sufficient for AI Agent execution.
- **Linux containers / Cloud Agents without WPS**: Accurate `.ofd` layout, red-headers, and electronic seals still depend on a local **WPS Office** engine. **Standalone offline `.ofd -> .pdf` conversion on Linux without WPS is not currently supported.** Agents running in Linux/cloud sandboxes can delegate only the conversion step over SSH to a macOS or Windows worker node:

```bash
# Example: Linux AI Agent delegating conversion to a macOS/Windows worker node over SSH
scp ./notice.ofd wps-worker:~/ofd-staging/notice.ofd
ssh wps-worker 'ofd2pdf ~/ofd-staging/notice.ofd --mode cli --json'
scp wps-worker:~/ofd-staging/notice.pdf ./notice.pdf
```

---

## Architecture & Pipeline

![ofd2pdf System Architecture](docs/assets/architecture.png)

- **Pure-Rust Core (`crates/core`)**: Discovery & plan generation, exclusive promotion (`promote_file_exclusive`), retry & `AtomicBool` cancellation runner, macOS TCC `204/212` staging relay, `lopdf + subsetter + ttf-parser` offline CJK subsetting, built-in font gate, and diagnostics.
- **Cross-Platform Engines (`crates/core/src/engine/`)**:
  - **macOS**: `wpscli` primary engine with optional JXA GUI print fallback (preserves user clipboard).
  - **Windows**: `wpscli.exe` primary lookup with PowerShell WPS COM (`ExportAsFixedFormat`) fallback using environment-variable argument passing.
- **Single-Binary CLI (`crates/cli`) & Tauri v2 Desktop (`src-tauri/`, `src/`)**: Both interfaces execute the exact same `ofd2pdf-core` logic.

![ofd2pdf Technical Implementation Route](docs/assets/tech-route.png)

---

## Installation & Building

### Option 1: Prebuilt Releases (Recommended)

Download versioned archives from [GitHub Releases](https://github.com/cikorsky/ofd2pdf/releases):

- **macOS Desktop**: `ofd2pdf-v<version>-macos-aarch64.dmg`
- **Windows Desktop**: `ofd2pdf-v<version>-windows-x86_64-setup.exe` or `.msi`
- **Standalone CLI (macOS / Windows)**: `ofd2pdf-v<version>-cli-macos-aarch64.tar.gz` / `ofd2pdf-v<version>-cli-windows-x86_64.zip`

Verify downloads using the accompanying `SHA256SUMS-v<version>-*.txt` checksum file.

### Option 2: Build from Source (`v3` Branch)

Prerequisites: Stable Rust toolchain (`cargo`), Node.js >= 20, pnpm 10.

```bash
git clone -b v3 https://github.com/cikorsky/ofd2pdf.git
cd ofd2pdf

# 1. Build pure-Rust single-binary CLI
cargo build --release -p ofd2pdf-cli
# Binary: target/release/ofd2pdf (or target/release/ofd2pdf.exe on Windows)

# 2. Check environment & CJK fonts
./target/release/ofd2pdf --doctor

# 3. Build Tauri v2 desktop app & versioned release package
pnpm install
pnpm tauri build
pnpm run package:release
```

<details>
<summary>Legacy Reference: v2.x Node.js + Python CLI (macOS only)</summary>

The legacy Node + Python baseline (`cli.mjs`, `python/embed_fonts.py`) remains tested alongside `v3`. Requires macOS, Node.js >= 20, Python >= 3.10, and Poppler (`brew install poppler`):

```bash
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
node cli.mjs --doctor
```

</details>

---

## CLI Options & Environment Variables

### CLI Options (Rust CLI)

| Option | Default | Description |
| --- | --- | --- |
| `[source]` | `~/Downloads` | Positional path to a single `.ofd` file or directory |
| `--source DIR\|FILE` | `~/Downloads` | Explicitly specify an `.ofd` file or directory |
| `--output-dir DIR` | Beside input `.ofd` | Unified output directory (preserves relative tree with `--recursive`) |
| `--mode MODE` | `hybrid` | `hybrid` (CLI + embed + fallback) / `cli` (headless) / `gui` (print / COM) |
| `--recursive` | `false` | Recursively scan subdirectories for `.ofd` files |
| `--font-dir DIR` | None | Extra font directory to search (repeatable) |
| `--no-fallback` | — | Disable GUI / COM fallback in `hybrid` mode |
| `--no-embed-fonts` | — | Skip offline font subset embedding |
| `--dry-run` | `false` | Print/emit plan without converting files |
| `--limit N` | Unlimited | Convert at most `N` non-skipped documents |
| `--timeout N` | `120` | Per-file timeout in seconds |
| `--log-dir DIR` | `~/.ofd2pdf/logs` | Directory for JSONL run audit logs |
| `--doctor` | — | Verify dependencies and core CJK font resolution |
| `--json` | `false` | Emit machine-readable JSON only to stdout (works with `--doctor` and conversion runs; ideal for AI Agents) |
| `-V, --version` | — | Print version |
| `-h, --help` | — | Show help text |

### Environment Variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `OFD2PDF_SOURCE` | `~/Downloads` | Default input file or directory |
| `OFD2PDF_LOG_DIR` | `~/.ofd2pdf/logs` | Default JSONL audit log directory |
| `OFD2PDF_WPSCLI` | OS default path | Custom `wpscli` / `wpscli.exe` executable path |
| `OFD2PDF_STAGING_DIR` | `~/Downloads` | Staging parent directory when macOS `wpscli` hits TCC `204/212` |
| `OFD2PDF_FONT_DIRS` | None | Extra font directories (`:` separated on Unix, `;` on Windows) |

---

## Roadmap

| Milestone | Status | Key Deliverables |
| --- | --- | --- |
| `v1.0 — Foundation` | Done | JXA WPS print pipeline, exclusive non-overwrite promotion (`link + unlink`), retry runner, JSONL logs |
| `v2.0.1 — Hybrid Engine` | Released | `wpscli` fast engine, offline CJK font subsetting, `pdffonts` gate, hardened macOS TCC staging |
| **`v3.0 — Cross-Platform & Zero Runtime`** | **Current (alpha)** | **Tauri v2 bilingual desktop app (`zh-CN`/`EN`), pure-Rust core & single-binary CLI (`--json`), Windows support, cross-platform CI/Release** |

---

## Privacy & Font Licensing

- All conversions and font subsetting execute **100% locally offline**; no files leave your machine.
- Source code is licensed under the [MIT License](LICENSE). Third-party CJK fonts referenced in `FONT_CANDIDATES` belong to their respective foundries; use only fonts you are licensed to hold locally.

## Development & Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

pnpm run typecheck
pnpm run test:web
pnpm run build

# Legacy Node CLI tests
npm test
```
