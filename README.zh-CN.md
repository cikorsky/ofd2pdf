<p align="center">
  <img src="docs/assets/logo.png" width="160" alt="ofd2pdf logo" />
</p>

<h1 align="center">ofd2pdf</h1>

<p align="center">
  <strong>macOS 混合引擎 OFD 转 PDF 批量工具</strong><br/>
  本地 WPS 引擎快速转换 &bull; 离线公文字体子集回嵌 &bull; Poppler 字体门禁 &bull; WPS 打印自动兜底
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong>
</p>

---

针对中文政务与企业 `.ofd` 版式文件在 macOS 上转 PDF 时“**要么缺失方正小标宋/仿宋导致字体回退成黑体，要么虚拟打印体积巨大（>10 MB）且丢失原生文本层**”的痛点，`ofd2pdf` 采用 **100% 本地离线混合流水线**，实现 **小体积（200–400 KB）**、**原生可检索/可复制文本层**、**跨端公文字体完整子集嵌入**、**矢量红头与电子公章保真**，以及 **绝不覆盖既有文件** 的原子化交付。

## 为什么选择 Hybrid 方案？

| 方案对比                          | 原生可检索文本     | 红头/公章保真 | 跨端方正小标宋/仿宋保真                              | 单文件体积           | 速度与自动化           |
| ----------------------------- | ----------- | ------- | ----------------------------------------- | --------------- | ---------------- |
| 纯 `wpscli ofd2pdf`            | ✅ 完整保留      | ✅ 矢量叠加  | ⚠️ 源 OFD 未嵌字时会缺失（`emb: no`）               | ~100 KB         | ~1–2s/份，后台静默     |
| 纯 WPS GUI 虚拟打印                | ❌ 栅格位图，无文本层 | ✅ 视觉一致  | ✅ 曲线/位图固化                                 | ~12 MB+         | ~14s/份，占前台键鼠     |
| **`ofd2pdf` V2.0 Hybrid（默认）** | ✅ 完整保留      | ✅ 矢量叠加  | ✅ **自动子集回嵌 + `pdffonts` 门禁，异常自动走 GUI 兜底** | **~200–400 KB** | **~2–5s/份，默认静默** |

## 项目系统架构

![ofd2pdf 项目系统架构图](docs/assets/architecture.zh-CN.png)

- **命令行与调度层（`cli.mjs`、`core.mjs`、`runner.mjs`）**：负责单文件或目录发现（可选递归）、`--doctor` 环境体检、失败重试调度、JSONL 审计日志，以及基于 `link + unlink`（`promoteFileExclusive`）的防覆盖原子落盘。
- **混合引擎编排层（`engines/hybrid-converter.mjs`）**：负责 `hybrid | cli | gui` 模式路由、临时文件隔离、触发离线字体子集回嵌、执行 `pdffonts` 门禁裁决并在未达标时自动切换 GUI 兜底。
- **核心执行引擎层（`engines/` & `python/embed_fonts.py`）**：整合 `wpscli ofd2pdf` 本地引擎（内置 macOS 沙盒/TCC `204/212` 权限码自动中转）、`pypdf + fontTools` 公文字体子集裁剪与 Flate 压缩嵌入，以及升级后的 JXA 打印兜底（`Cmd+Shift+G` 精确目录定位）。

## 项目实现技术路线

![ofd2pdf 项目实现技术路线图](docs/assets/tech-route.zh-CN.png)

<details>
<summary>展开查看 Mermaid 文本流程图</summary>

```mermaid
flowchart LR
    A["输入 .ofd / 目录"] --> B["wpscli ofd2pdf 本地引擎"]
    B -- "沙盒 code 204/212" --> B1["借道 ~/Downloads 临时中转并清理"]
    B1 --> C
    B -- "生成临时 PDF" --> C{"已全部嵌入字体?"}
    C -- "是（跳过重嵌）" --> E["pdffonts 质量门禁"]
    C -- "否（UniGB-UCS2-H / TrueType）" --> D["python/embed_fonts.py 子集裁剪 + Flate 压缩嵌入"]
    D --> E
    E -- "全部关键字体 emb=yes" --> F["防覆盖原子提升 link+unlink"]
    E -- "缺字/未匹配（仅 hybrid 模式）" --> G["JXA WPS 打开 → 打印 → 存储为 PDF"]
    G --> F
```

</details>

## 环境依赖与安装

### 系统与基础工具

1. **macOS** + **WPS Office for Mac**（需已登录本地 WPS 账号以启用自带 `wpscli ofd2pdf` 引擎，默认位于 `/Applications/wpsoffice.app/Contents/MacOS/wpscli`）。
2. **Node.js >= 20**。
3. **Python >= 3.10**。
4. **Poppler**（提供 `pdffonts` 用于字体嵌入状态门禁）：
   ```bash
   brew install poppler
   ```

### 克隆并初始化依赖

```bash
git clone https://github.com/cikorsky/ofd2pdf.git
cd ofd2pdf

python3 -m venv .venv
.venv/bin/pip install -r requirements.txt

# 可选：全局安装 ofd2pdf 命令
npm link
```

### 环境体检（`--doctor`）

```bash
node cli.mjs --doctor
# 若已执行 npm link，可直接运行：
ofd2pdf --doctor
```

`--doctor` 会逐项检查 macOS 平台、Node 版本、`wpscli` 路径、`pdffonts`、Python 依赖（`pypdf` / `fontTools`），并列出当前系统可解析到的核心公文字体（如 `FZXBSK--GBK1-0`、`FZXBSJW--GB1-0`、`FZSSK--GBK1-0`、`FangSong_GB2312`、`KaiTi_GB2312`、`SimHei`、`SimSun`、`MicrosoftYaHei`）。

## 快速上手

```bash
# 1. 转换单个 OFD 文件（输出至同目录同名 .pdf）
node cli.mjs ./通知.ofd

# 2. 预览待转换列表（只读，不修改任何文件）
node cli.mjs ~/Downloads --dry-run

# 3. 混合模式批量转换（CLI + 字体子集回嵌为主，未覆盖或特殊字体自动 GUI 兜底）
node cli.mjs ~/Downloads --limit 5

# 4. 纯静默 CLI 模式（不唤醒 WPS 窗口，指定输出目录，支持递归）
node cli.mjs ./archive --mode cli --recursive --output-dir ./out

# 5. 指定自定义扩展字体目录（可重复传参，优先级高于系统目录）
node cli.mjs ./docs --font-dir ~/Fonts/Official

# 6. 纯 WPS GUI 打印模式（仅走打印路径兜底）
node cli.mjs ./special.ofd --mode gui
```

## 命令行参数与环境变量

### 参数说明

| 参数 | 默认值 | 说明 |
| --- | --- | --- |
| `[source]` | `~/Downloads` | 位置参数：单个 `.ofd` 文件或包含 `.ofd` 的目录 |
| `--source DIR\|FILE` | `~/Downloads` | 显式指定单个 `.ofd` 文件或目录 |
| `--output-dir DIR` | 与源 OFD 同目录 | 统一输出目录（配合 `--recursive` 时保留相对子目录结构） |
| `--mode MODE` | `hybrid` | `hybrid`（CLI+嵌字+GUI兜底）/ `cli`（纯静默）/ `gui`（纯打印） |
| `--recursive` | `false` | 递归扫描子目录中的 `.ofd` |
| `--font-dir DIR` | 无 | 额外扫描的本地字体目录，可多次传入 |
| `--no-fallback` | — | 在 `hybrid` 模式下禁用 GUI 打印兜底 |
| `--no-embed-fonts` | — | 跳过离线字体子集回嵌 |
| `--dry-run` | `false` | 仅输出和记录执行计划，不执行转换 |
| `--limit N` | 不限 | 本次最多转换 N 个未跳过文件 |
| `--timeout N` | `120` | 单文件转换超时秒数 |
| `--log-dir DIR` | `~/.ofd2pdf/logs` | JSONL 执行审计日志目录 |
| `--doctor` | — | 检查本地工具链与公文字体就绪状态 |
| `-v, --version` | — | 输出版本号 |
| `-h, --help` | — | 显示帮助信息 |

### 环境变量

| 变量名 | 默认值 | 用途 |
| --- | --- | --- |
| `OFD2PDF_SOURCE` | `~/Downloads` | 默认输入文件或目录 |
| `OFD2PDF_LOG_DIR` | `~/.ofd2pdf/logs` | 默认 JSONL 运行日志目录 |
| `OFD2PDF_WPSCLI` | `/Applications/wpsoffice.app/Contents/MacOS/wpscli` | 自定义 `wpscli` 可执行文件路径 |
| `OFD2PDF_STAGING_DIR` | `~/Downloads` | 当 `wpscli` 触发 macOS TCC 权限拦截（`code=204/212`）时的临时中转父目录 |
| `OFD2PDF_PYTHON` | `.venv/bin/python3` 或系统 `python3` | 指定运行 `embed_fonts.py` 的 Python 解释器 |
| `OFD2PDF_FONT_DIRS` | 无 | 额外字体搜索路径，多个目录以 `:` 分隔 |
| `OFD2PDF_PDFFONTS` | `pdffonts` | 指定 `pdffonts` 可执行文件路径 |

## 常见问题（Troubleshooting）

1. **`wpscli` 返回退出码 `100`**：请先打开 WPS Office for Mac 并登录账号（本工具仅调用其本地转换能力，但客户端要求处于已登录状态）。该错误为不可重试错误（`WPS_NOT_SIGNED_IN`），会直接快速失败。
2. **`wpscli` 在非 `Downloads` 目录遇到沙盒权限限制（`204` / `212`）**：`engines/wpscli-converter.mjs` 会自动捕获这两种错误码；只要输入路径位于 `OFD2PDF_STAGING_DIR` 之外，无论先触发 `204` 还是 `212`，均会一并将输入与输出中转至 `~/Downloads/.ofd2pdf_staging_<pid>_<ts>/`，并在 `finally` 块自动删除，无需手工移动原文件。
3. **缺少方正/公文字体怎么办？** 本仓库**不包含也绝不分发**任何商业字体文件。请根据文档所需字体在用户字体目录 `~/Library/Fonts`（或通过 `--font-dir` / `OFD2PDF_FONT_DIRS`）自行配置合法授权的 TrueType（`.ttf` / `.ttc`）字体后，运行 `--doctor` 验证解析状态；若某字体仅有 CFF OpenType（`.otf`）文件，工具不会将其强行写入 `/FontFile2`，在 `hybrid` 模式下会自动转入 WPS GUI 打印兜底。
4. **会覆盖我原有的 `.pdf` 文件吗？** 不会。`buildPlan` 会提前跳过同名已存在的 PDF，且落盘阶段采用 `link + unlink`（`promoteFileExclusive`），若并发或意外遇到同名目标将直接抛出 `EEXIST`，绝不静默覆盖。
5. **GUI 兜底模式提示无辅助功能权限**：在「系统设置 → 隐私与安全性 → 辅助功能」中允许当前终端应用或 `osascript` 控制电脑。通过剪贴板与 `Cmd+Shift+G` 定位目标目录前后，脚本会自动保存并尽力恢复原有的剪贴板内容。

## 远期迭代展望（Roadmap）

![ofd2pdf 远期迭代与演进展望](docs/assets/roadmap.zh-CN.png)

| 版本阶段 | 状态 | 核心里程碑与规划要点 |
| --- | --- | --- |
| `v1.0 — 基础能力` | 已完成 | JXA WPS 打印流水线、排他防覆盖原子输出（`link + unlink`）、重试调度与 JSONL 审计日志 |
| `v2.0 — 混合引擎` | 当前版本 | `wpscli` 本地高速引擎、`pypdf + fontTools` 离线中文字体子集回嵌、`pdffonts` 门禁、`--doctor` 体检与 macOS 沙盒自动中转 |
| `v2.5 — 质量与体验` | 下一步 | GUI 兜底路径接入 Apple Vision 离线 OCR 文字层补齐、外部自定义字体映射表配置、并发批处理与进度面板 |
| `v3.0 — 分发与扩展` | 远期规划 | Homebrew 官方包发布、Raycast / Alfred 快捷工作流扩展、可插拔跨平台转换引擎 |

## 隐私与字体许可声明

- 本工具所有转换与字体裁剪过程均在 **本地离线执行**，不连接第三方转换 API。
- 本项目源码按 [MIT License](LICENSE) 开源；其中 `FONT_CANDIDATES` 映射引用的方正小标宋、仿宋、楷体等字体版权归相应字库版权方所有，请仅使用用户本机合法授权字库。

## 开发与测试

```bash
npm run test:all
# 或分开运行：
npm test
.venv/bin/python3 -m unittest discover -s test -v
```
