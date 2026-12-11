<p align="center">
  <img src="docs/assets/logo.png" width="160" alt="ofd2pdf logo" />
</p>

<h1 align="center">ofd2pdf</h1>

<p align="center">
  <strong>macOS Hybrid OFD-to-PDF Converter</strong><br/>
  Fast Local WPS CLI Conversion &bull; Offline CJK Font Subsetting &bull; Poppler Quality Gate &bull; Automated GUI Print Fallback
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
</p>

---

Chinese official and enterprise `.ofd` documents on macOS often face an awkward trade-off when converted to PDF: CLI engines produce tiny files but omit embedded CJK fonts (`FZXBSK--GBK1-0`, `FangSong_GB2312`, etc.), causing titles to fall back to generic Heiti, while virtual GUI printing preserves layout at the cost of huge rasterized PDFs (>10 MB) with no native searchable text layer.

`ofd2pdf` solves both problems with a **100% local offline hybrid pipeline**: compact file sizes (**200–400 KB**), **native searchable/selectable text**, **fully embedded CJK font subsets**, **vector red-header & official seal fidelity**, and strict **non-overwrite atomic delivery**.

## Why Hybrid?

| Approach | Native Searchable Text | Stamps & Red-Header Fidelity | Cross-Platform CJK Fonts | Typical File Size | Speed & Automation |
| --- | --- | --- | --- | --- | --- |
| Raw `wpscli ofd2pdf` | ✅ Preserved | ✅ Vector overlay | ⚠️ Unembedded (`emb: no`) if missing in OFD | ~100 KB | ~1–2s/doc, headless |
| Pure WPS GUI Print | ❌ Raster bitmap only | ✅ Visual match | ✅ Rasterized | ~12 MB+ | ~14s/doc, takes foreground focus |
| **`ofd2pdf` v2.0 Hybrid (Default)** | ✅ Preserved | ✅ Vector overlay | ✅ **Auto font subset embedding + `pdffonts` gate, GUI fallback on exception** | **~200–400 KB** | **~2–5s/doc, silent by default** |

## System Architecture

![ofd2pdf System Architecture](docs/assets/architecture.png)

- **CLI & Orchestration (`cli.mjs`, `core.mjs`, `runner.mjs`)**: Handles single-file or directory discovery (optional recursive scan), `--doctor` diagnostics, retry control, JSONL audit logs, and POSIX `link + unlink` (`promoteFileExclusive`) atomic writes that never overwrite existing PDFs.
- **Hybrid Orchestrator (`engines/hybrid-converter.mjs`)**: Routes `hybrid | cli | gui` modes, manages isolated working files, triggers offline font embedding, enforces the `pdffonts` gate, and invokes GUI fallback only when necessary.
- **Execution Engines (`engines/`) & Font Embedder (`python/embed_fonts.py`)**: Combines `wpscli ofd2pdf` (with automatic macOS App Sandbox/TCC `204/212` staging relay via `~/Downloads`), `pypdf + fontTools` CJK subsetting with Flate compression, and upgraded JXA print automation (`Cmd+Shift+G` directory navigation).

## Technical Implementation Route

![ofd2pdf Technical Implementation Route](docs/assets/tech-route.png)

<details>
<summary>Expand Mermaid pipeline diagram</summary>

```mermaid
flowchart LR
    A["Input .ofd / Directory"] --> B["wpscli ofd2pdf Local Engine"]
    B -- "Sandbox code 204/212" --> B1["Auto ~/Downloads Staging Relay & Cleanup"]
    B1 --> C
    B -- "Temp PDF" --> C{"All CJK fonts embedded?"}
    C -- "Yes (skip re-embed)" --> E["pdffonts Quality Gate"]
    C -- "No (UniGB-UCS2-H / TrueType)" --> D["python/embed_fonts.py Subset + Flate Embed"]
    D --> E
    E -- "All critical CJK emb=yes" --> F["Atomic Promotion link+unlink (No Overwrite)"]
    E -- "Missing glyphs / unmatched (hybrid)" --> G["JXA WPS Open -> Print -> Save as PDF"]
    G --> F
```

</details>

## Requirements & Installation

### System Dependencies

1. **macOS** + **WPS Office for Mac** (signed into a local WPS account to enable its built-in `wpscli ofd2pdf` engine at `/Applications/wpsoffice.app/Contents/MacOS/wpscli`).
2. **Node.js >= 20**.
3. **Python >= 3.10**.
4. **Poppler** (provides `pdffonts` for font embedding verification):
   ```bash
   brew install poppler
   ```

### Clone & Setup

```bash
git clone https://github.com/cikorsky/ofd2pdf.git
cd ofd2pdf

python3 -m venv .venv
.venv/bin/pip install -r requirements.txt

# Optional: install global `ofd2pdf` command
npm link
```

### Environment Check (`--doctor`)

```bash
node cli.mjs --doctor
# Or, if linked globally:
ofd2pdf --doctor
```

`--doctor` verifies macOS platform, Node.js version, `wpscli`, `pdffonts`, Python dependencies (`pypdf`, `fontTools`), and reports resolution status for core Chinese official fonts (`FZXBSK--GBK1-0`, `FZXBSJW--GB1-0`, `FZSSK--GBK1-0`, `FangSong_GB2312`, `KaiTi_GB2312`, `SimHei`, `SimSun`, `MicrosoftYaHei`).

## Quick Start

```bash
# 1. Convert a single OFD file (writes beside the input .ofd)
node cli.mjs ./notice.ofd

# 2. Preview conversion plan (read-only dry run)
node cli.mjs ~/Downloads --dry-run

# 3. Hybrid batch conversion (CLI + font subsetting first, GUI fallback only on edge cases)
node cli.mjs ~/Downloads --limit 5

# 4. Headless CLI-only mode (no GUI window, custom output folder, recursive)
node cli.mjs ./archive --mode cli --recursive --output-dir ./out

# 5. Add extra local font directories (repeatable; takes precedence over system dirs)
node cli.mjs ./docs --font-dir ~/Fonts/Official

# 6. Force WPS GUI print mode only
node cli.mjs ./special.ofd --mode gui
```

## CLI Options & Environment Variables

### CLI Options

| Option | Default | Description |
| --- | --- | --- |
| `[source]` | `~/Downloads` | Positional path to a single `.ofd` file or directory |
| `--source DIR\|FILE` | `~/Downloads` | Explicitly specify an `.ofd` file or directory |
| `--output-dir DIR` | Beside input `.ofd` | Unified output directory (preserves relative tree with `--recursive`) |
| `--mode MODE` | `hybrid` | `hybrid` (CLI + embed + GUI fallback) / `cli` (headless) / `gui` (print only) |
| `--recursive` | `false` | Recursively scan subdirectories for `.ofd` files |
| `--font-dir DIR` | None | Extra font directory to search (repeatable) |
| `--no-fallback` | — | Disable WPS GUI fallback in `hybrid` mode |
| `--no-embed-fonts` | — | Skip offline font subset embedding |
| `--dry-run` | `false` | Print and log plan without converting files |
| `--limit N` | Unlimited | Convert at most `N` non-skipped documents |
| `--timeout N` | `120` | Per-file timeout in seconds |
| `--log-dir DIR` | `~/.ofd2pdf/logs` | Directory for JSONL run audit logs |
| `--doctor` | — | Verify dependencies and core CJK font availability |
| `-v, --version` | — | Print package version |
| `-h, --help` | — | Show help text |

### Environment Variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `OFD2PDF_SOURCE` | `~/Downloads` | Default input file or directory |
| `OFD2PDF_LOG_DIR` | `~/.ofd2pdf/logs` | Default JSONL audit log directory |
| `OFD2PDF_WPSCLI` | `/Applications/wpsoffice.app/Contents/MacOS/wpscli` | Custom `wpscli` binary path |
| `OFD2PDF_STAGING_DIR` | `~/Downloads` | Staging parent directory used when `wpscli` hits TCC `code=204/212` |
| `OFD2PDF_PYTHON` | `.venv/bin/python3` or `python3` | Python interpreter used to run `embed_fonts.py` |
| `OFD2PDF_FONT_DIRS` | None | Extra colon-separated (`:`) font search paths |
| `OFD2PDF_PDFFONTS` | `pdffonts` | Custom `pdffonts` executable path |

## Troubleshooting

1. **`wpscli` returns exit code `100`**: Open WPS Office for Mac and sign in to your account (`wpscli` runs locally but requires an authenticated client session). This error is non-retryable (`WPS_NOT_SIGNED_IN`) and fails fast without redundant retries.
2. **`wpscli` hits permission errors (`204` or `212`) outside `~/Downloads`**: `engines/wpscli-converter.mjs` catches both codes automatically, relays both inputs outside `OFD2PDF_STAGING_DIR` and outputs through a temporary `~/Downloads/.ofd2pdf_staging_<pid>_<ts>/` folder, and removes it in `finally`.
3. **Missing official Chinese fonts**: This repository **does not bundle or distribute** commercial font binaries. Place legitimately licensed TrueType (`.ttf`/`.ttc`) fonts into `~/Library/Fonts` (or pass `--font-dir` / `OFD2PDF_FONT_DIRS`), then verify with `--doctor`. CFF OpenType (`.otf`-only) fonts are not directly written into `/FontFile2` and automatically fall back to WPS GUI print in `hybrid` mode.
4. **Will existing `.pdf` files be overwritten?** Never. `buildPlan` skips existing targets upfront, and `promoteFileExclusive` uses `link + unlink` to fail with `EEXIST` rather than overwriting any existing file.
5. **GUI fallback lacks Accessibility permission**: Grant Accessibility control to your terminal app or `osascript` in **System Settings → Privacy & Security → Accessibility**. When navigating folders via clipboard (`Cmd+Shift+G`), `wps-print-one.jxa.js` saves and restores your previous clipboard contents.

## Future Roadmap

![ofd2pdf Technical Roadmap](docs/assets/roadmap.png)

| Milestone | Status | Key Deliverables |
| --- | --- | --- |
| `v1.0 — Foundation` | Done | JXA WPS print pipeline, exclusive non-overwrite promotion (`link + unlink`), retry runner, JSONL logs |
| `v2.0 — Hybrid Engine` | Current | `wpscli` fast engine, offline CJK font subsetting, `pdffonts` quality gate, `--doctor`, macOS TCC staging relay |
| `v2.5 — Quality & UX` | Next | Apple Vision offline OCR layer for GUI fallback outputs, external font alias config, parallel batch queue & progress UI |
| `v3.0 — Ecosystem` | Future | Homebrew formula distribution, Raycast & Alfred workflows, pluggable cross-OS conversion engines |

## Privacy & Font Licensing

- All document conversions and font subsetting run **100% locally offline**; no files are uploaded to external services.
- Source code is licensed under the [MIT License](LICENSE). Third-party Chinese fonts referenced in `FONT_CANDIDATES` remain the intellectual property of their respective font foundries; use only fonts you are licensed to hold locally.

## Development & Testing

```bash
npm run test:all
# Or run separately:
npm test
.venv/bin/python3 -m unittest discover -s test -v
```
