<p align="center">
  <img src="docs/assets/logo.png" width="160" alt="ofd2pdf logo" />
</p>

<h1 align="center">ofd2pdf</h1>

<p align="center">
  <strong>跨平台 OFD 转 PDF 桌面端与纯 Rust CLI 工具</strong><br/>
  Tauri v2 双语桌面工作台 &bull; 单二进制零依赖 Rust 核心 &bull; AI Agent 友好（<code>--json</code>） &bull; 离线公文字体子集回嵌 &bull; 绝不覆盖既有文件
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong> | <a href="CHANGELOG.md">更新日志</a>
</p>

---

针对中文政务与企业 `.ofd` 版式文件在本地转 PDF 时“**要么缺失方正小标宋/仿宋导致字体回退成黑体，要么虚拟打印体积巨大（>10 MB）且丢失原生文本层**”的痛点，`ofd2pdf v3` 采用 **Tauri v2 + 纯 Rust 调度/离线嵌字底座 + 本地 WPS 转换引擎**，在本地离线完成转换：**小体积（~200–400 KB）**、**原生可检索文本层**、**公文字体子集嵌入与内置门禁**、**矢量红头与电子公章保真**，以及 **绝不覆盖既有 PDF** 的排他原子交付。

同时支持两种形态，开箱适配桌面用户与自动化 / AI Agent 场景：

- **桌面端（macOS / Windows）**：基于 Tauri v2 的横向三层工作台，默认简体中文并支持右上角切换英文，支持原生文件/文件夹拖放、长文件名悬停查看、目录直达、环境体检与随时取消清理。
- **纯 Rust 单二进制 CLI（无需安装桌面端）**：将发现、调度、权限中转、TrueType 字体子集回嵌与门禁全部编译进单一可执行文件 `ofd2pdf`（零 Node.js、零 Python、零 Poppler 依赖），提供 `--json` 结构化输出，可直接交给 AI Agent（Claude Code、Codex、OpenClaw 等）或流水线脚本静默调用。

## 为什么选择混合方案？

| 方案对比 | 原生可检索文本 | 红头/公章保真 | 跨端方正小标宋/仿宋保真 | 单文件体积 | 速度与自动化 |
| --- | --- | --- | --- | --- | --- |
| 纯 `wpscli ofd2pdf` | ✅ 完整保留 | ✅ 矢量叠加 | ⚠️ 源 OFD 未嵌字时会缺失（`emb: no`） | ~100 KB | ~1–2s/份，后台静默 |
| 纯 WPS GUI 虚拟打印 | ❌ 栅格位图，无文本层 | ✅ 视觉一致 | ✅ 曲线/位图固化 | ~12 MB+ | ~14s/份，占前台键鼠 |
| **`ofd2pdf` v3 Hybrid（默认）** | ✅ 完整保留 | ✅ 矢量叠加 | ✅ **纯 Rust 离线子集回嵌 + 内置字体门禁，异常自动兜底** | **~200–400 KB** | **~2–5s/份，默认静默** |

---

## 给 AI Agent 使用（无需桌面客户端 / 无界面调用）

即使没有安装 macOS `.app` 或 Windows 桌面端，**AI Agent（如 Claude Code、Codex、Antigravity、OpenClaw 或自建 MCP/Shell 工具）**也可以直接调用单个纯 Rust 二进制文件 `ofd2pdf`（Windows 下为 `ofd2pdf.exe`）完成批量转换与结果审计。

### 1. 为什么适合 AI Agent 接入

- **单文件零运行时依赖**：从 [Releases](https://github.com/cikorsky/ofd2pdf/releases) 下载对应平台的 `ofd2pdf-v*-cli-*` 压缩包解压即可运行，无需预先配置 Python 虚拟环境、Node.js 或 Poppler。
- **只读自检与预演安全阀**：通过 `--doctor --json` 探测本地 WPS 与公文字体状态；通过 `--dry-run --json` 预览待转换列表而不改动任何文件。
- **静默无干扰**：指定 `--mode cli` 时全程后台执行，不抢占前台窗口或键鼠焦点。
- **确定性结果与明确退出码**：传入 `--json` 时，stdout 仅输出单个标准 JSON 对象（全部成功或无失败任务返回退出码 `0`，出现任何失败或前置错误返回 `1`），同时持久化 JSONL 审计日志。
- **防覆盖落盘**：默认跳过同名 `.pdf`，落盘采用排他 `link + unlink` 原子提升，遇到目标冲突立即返回错误而不破坏已有文件。

### 2. AI Agent 标准三步调用流程

```bash
# 第 1 步：体检环境（WPS 与核心公文字体就绪状态，纯 JSON 输出）
ofd2pdf --doctor --json

# 第 2 步：只读预览计划（确认会转换哪些文件、跳过哪些已存在 PDF）
ofd2pdf ./inbox --mode cli --recursive --dry-run --json

# 第 3 步：执行静默批量转换并输出机器可读 JSON（建议显式指定输出目录）
ofd2pdf ./inbox --mode cli --recursive --output-dir ./out --json
```

> **提示**：如遇生僻字体（例如源文档依赖仅 `.otf` 的字体）需要人工确认或走图形界面兜底，在有桌面权限的本机环境可去掉 `--mode cli`，保持默认的 `--mode hybrid`；在纯无头自动化任务中建议加上 `--mode cli --no-fallback` 以避免拉起 WPS 弹窗。

### 3. 可直接复制给 AI Agent 的指令模板

可将下面这段说明直接写入 `AGENTS.md`、`CLAUDE.md` 或任务 Prompt 中：

```markdown
当需要将 `.ofd` 文档批量转为 PDF 时，优先使用本地 `ofd2pdf` CLI 工具，并始终遵守以下流程：
1. 先执行 `ofd2pdf --doctor --json` 检查本机 `wpscli`/`wps` 与中文字体就绪情况。
2. 对目标路径先执行只读预演 `ofd2pdf "<INPUT_PATH>" --mode cli --recursive --dry-run --json`，核对拟转换和跳过的文件数量。
3. 执行正式转换 `ofd2pdf "<INPUT_PATH>" --mode cli --recursive --output-dir "<OUTPUT_DIR>" --json`（如无输出目录要求可省略 `--output-dir`），解析标准输出中的 `summary` 与 `results` 字段确认每份文件状态及 `font_gate` 结果。
4. 若某文件因 WPS 未登录（退出码或错误信息含 `WPS_NOT_SIGNED_IN` / `100`）失败，请停止重试并提示用户在本地登录 WPS Office。
```

### 4. 其他平台 / 无 WPS 环境的运行边界与远程委托方案

- **在无客户端的 macOS / Windows 上**：无需安装 `.dmg` 或 `.exe` 桌面应用，仅放置单二进制 `ofd2pdf` CLI 即可由 Agent 直接调用（但宿主仍需已安装对应系统版本的 WPS Office）。
- **在 Linux 容器 / 纯服务端 / 无 WPS 平台上的 AI Agent**：由于高保真解析 `.ofd` 版式、红头和电子签章目前仍依赖本地 WPS 引擎，**目前不支持在没有 WPS 的纯 Linux 环境下独立完成 `.ofd -> .pdf` 转换**。若 Agent 运行在 Linux 或云端沙盒中，建议通过 SSH 或内部作业队列将“转换步”委托给一台在线的 macOS 或 Windows 节点：

```bash
# 示例：Linux 上的 AI Agent 通过 SSH 委托 macOS/Windows 工作节点转换并取回结果
scp ./notice.ofd wps-worker:~/ofd-staging/notice.ofd
ssh wps-worker 'ofd2pdf ~/ofd-staging/notice.ofd --mode cli --json'
scp wps-worker:~/ofd-staging/notice.pdf ./notice.pdf
```

---

## 系统架构与技术路线

![ofd2pdf 项目系统架构图](docs/assets/architecture.zh-CN.png)

- **Pure-Rust 核心底座（`crates/core`）**：负责输入扫描与计划生成、排他防覆盖提升（`promote_file_exclusive`）、重试与并发取消调度、macOS TCC `204/212` 自动临时中转、`lopdf + subsetter + ttf-parser` 离线中文字体子集裁剪与内嵌、内置字体门禁及环境体检。
- **跨平台引擎层（`crates/core/src/engine/`）**：
  - **macOS**：`wpscli` 本地引擎为主，异常或字体门禁未通过时可选切换 JXA WPS 打印兜底（自动保存恢复剪贴板）。
  - **Windows**：优先调用本地 `wpscli.exe`，不可用或回退时通过 PowerShell 调用 WPS COM（`ExportAsFixedFormat`）导出（所有路径通过环境变量传递）。
- **单二进制 CLI（`crates/cli`）与 Tauri v2 桌面端（`src-tauri/`, `src/`）**：两者共享同一份 `ofd2pdf-core` 逻辑，保证 CLI 与桌面端行为完全一致。

![ofd2pdf 项目实现技术路线图](docs/assets/tech-route.zh-CN.png)

---

## 安装与构建

### 方式 1：直接下载预编译成品（推荐）

前往 [GitHub Releases](https://github.com/cikorsky/ofd2pdf/releases) 下载带版本号的压缩包或安装包：

- **macOS 桌面端**：`ofd2pdf-v<version>-macos-aarch64.dmg`
- **Windows 桌面端**：`ofd2pdf-v<version>-windows-x86_64-setup.exe` 或 `.msi`
- **纯 CLI（macOS / Windows）**：`ofd2pdf-v<version>-cli-macos-aarch64.tar.gz` / `ofd2pdf-v<version>-cli-windows-x86_64.zip`

> 下载后请核对同目录下的 `SHA256SUMS-v<version>-*.txt` 校验文件。

### 方式 2：从源码编译 v3 CLI 与桌面端

前置工具：Rust 稳定版工具链（`cargo`）、Node.js >= 20、pnpm 10。

```bash
git clone -b v3 https://github.com/cikorsky/ofd2pdf.git
cd ofd2pdf

# 1. 仅编译纯 Rust 单二进制 CLI
cargo build --release -p ofd2pdf-cli
# 产物位于 target/release/ofd2pdf（Windows 为 target/release/ofd2pdf.exe）

# 2. 运行环境变量体检
./target/release/ofd2pdf --doctor

# 3. 编译并打包当前平台的 Tauri v2 桌面应用与统一归档包
pnpm install
pnpm tauri build
pnpm run package:release
```

<details>
<summary>兼容参考：运行 v2.x 遗留 Node.js + Python CLI（main 分支结构）</summary>

本分支仍保留 `cli.mjs` 与 `python/embed_fonts.py` 测试基线。若需运行 legacy 脚本（macOS 专用，需要 Node.js >= 20、Python >= 3.10 与 Poppler）：

```bash
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
node cli.mjs --doctor
```

</details>

---

## 命令行参数与环境变量

### CLI 参数（Rust CLI）

| 参数 | 默认值 | 说明 |
| --- | --- | --- |
| `[source]` | `~/Downloads` | 位置参数：单个 `.ofd` 文件或目录 |
| `--source DIR\|FILE` | `~/Downloads` | 显式指定单个 `.ofd` 文件或目录 |
| `--output-dir DIR` | 与源 OFD 同目录 | 统一输出目录（配合 `--recursive` 时保留相对子目录结构） |
| `--mode MODE` | `hybrid` | `hybrid`（CLI + 嵌字 + 兜底）/ `cli`（纯静默）/ `gui`（打印或 COM） |
| `--recursive` | `false` | 递归扫描子目录中的 `.ofd` 文件 |
| `--font-dir DIR` | 无 | 额外本地字体目录，可重复传入，优先于系统目录检索 |
| `--no-fallback` | — | 在 `hybrid` 模式下禁用 GUI / COM 兜底 |
| `--no-embed-fonts` | — | 跳过离线字体子集回嵌 |
| `--dry-run` | `false` | 仅输出计划，不执行实际转换 |
| `--limit N` | 不限 | 本次最多转换 N 个未跳过文件 |
| `--timeout N` | `120` | 单文件转换超时秒数 |
| `--log-dir DIR` | `~/.ofd2pdf/logs` | JSONL 运行审计日志目录 |
| `--doctor` | — | 检查本地 WPS、运行环境及核心公文字体解析状态 |
| `--json` | `false` | 仅向 stdout 输出机器可读 JSON（配合 `--doctor` 或批量转换均有效，推荐 AI Agent 使用） |
| `-V, --version` | — | 输出版本号 |
| `-h, --help` | — | 显示帮助信息 |

### 环境变量

| 变量名 | 默认值 | 用途 |
| --- | --- | --- |
| `OFD2PDF_SOURCE` | `~/Downloads` | 默认输入文件或目录 |
| `OFD2PDF_LOG_DIR` | `~/.ofd2pdf/logs` | 默认 JSONL 运行日志目录 |
| `OFD2PDF_WPSCLI` | 系统默认安装路径 | 自定义 `wpscli` / `wpscli.exe` 可执行文件路径 |
| `OFD2PDF_STAGING_DIR` | `~/Downloads` | 当 macOS `wpscli` 触发 TCC 权限限制（`204/212`）时的临时中转父目录 |
| `OFD2PDF_FONT_DIRS` | 无 | 额外字体搜索路径（macOS/Linux 用 `:` 分隔，Windows 用 `;` 分隔） |

---

## 常见问题（Troubleshooting）

1. **`wpscli` 返回退出码 `100`**：请打开本机 WPS 客户端并确认已登录账号。该错误不可重试（`WPS_NOT_SIGNED_IN`），程序会立即退出以避免无效重试。
2. **macOS 非 `Downloads` 目录遇到权限码 `204` / `212`**：程序自动在 `OFD2PDF_STAGING_DIR` 下创建 `.ofd2pdf_staging_*` 临时目录双向中转输入与输出，并在退出/中断时自动清理。
3. **缺少方正/公文字体怎么办？** 本仓库**不包含也绝不分发**任何商业字体文件。请自行安装合法授权的 TrueType（`.ttf` / `.ttc`）字体到系统或用户字体目录（或通过 `--font-dir` / `OFD2PDF_FONT_DIRS` 指定），再用 `--doctor` 核对；若字体仅有 CFF `.otf` 文件，为防止 PDF 查看器异常，程序会拒绝写入 `/FontFile2` 并在 `hybrid` 模式下交由兜底引擎处理。
4. **会覆盖已有的 `.pdf` 文件吗？** 不会。调度阶段自动跳过目标已存在的任务，落盘阶段使用排他链接提升（`EEXIST`），任何情况下均不覆盖既有 PDF。
5. **macOS GUI 兜底无辅助功能权限**：请在「系统设置 → 隐私与安全性 → 辅助功能」中授权终端或桌面应用。

---

## 版本演进与路线图

| 版本阶段 | 状态 | 核心交付 |
| --- | --- | --- |
| `v1.0 — 基础能力` | 已完成 | JXA WPS 打印流水线、排他防覆盖落盘、重试控制与 JSONL 审计 |
| `v2.0.1 — 混合引擎` | 已发布 | `wpscli` 本地引擎 + Python/Poppler 字体子集回嵌与门禁 + macOS 沙盒中转加固 |
| **`v3.0 — 跨平台与零依赖`** | **当前预览（alpha）** | **Tauri v2 中英双语桌面工作台、纯 Rust 零依赖内核与单二进制 CLI（含 `--json`）、Windows 适配与跨平台打包** |

---

## 隐私与字体许可

- 所有转换与字体裁剪操作 **100% 本地离线完成**，不向任何外部服务器上传文档。
- 源码基于 [MIT License](LICENSE) 开源；代码中字库候选列表涉及的第三方中文字体版权归各自字库厂商所有，请仅在本地合法授权范围内使用。

## 开发与测试

```bash
# Rust 全工作区格式化检查、Clippy 严格门禁与单元测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端类型检查、单测与构建
pnpm run typecheck
pnpm run test:web
pnpm run build

# Legacy Node/Python 基线测试（可选）
npm test
```
