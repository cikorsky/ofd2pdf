# ofd2pdf 标准批处理执行规程（V2.0）

## 1. 目标与防覆盖安全基线

在批处理 `.ofd` 文档（尤其是带红头与电子印章的正式公文）时，确保：

1. **绝不修改或删除源 `.ofd` 文件**；
2. **绝不覆盖已存在的同名 `.pdf`**（计划阶段自动 `skip`，交付阶段由 `promoteFileExclusive` 通过 `link + unlink` 强制保证原子无覆盖）；
3. **完整保留文本检索能力与公文字体保真度**：默认采用 `wpscli ofd2pdf` + 离线公文字体子集回嵌 + `pdffonts` 质量门禁 + JXA WPS 打印兜底。

## 2. 环境预检

每次在全新机器或新批量任务开始前，先执行环境体检与单元测试：

```bash
node cli.mjs --doctor
npm test
.venv/bin/python3 -m unittest discover -s test -v
```

## 3. 分阶段作业流程

### 阶段 A：只读计划核对

```bash
node cli.mjs "<目标目录或单文件>" --dry-run
```

核对发现总数、待转换数与跳过已有 PDF 数量是否符合预期。

### 阶段 B：单文件试转与视觉/字体抽检

```bash
node cli.mjs "<目标目录或单文件>" --limit 1
```

建议抽检产出 PDF：

```bash
pdffonts "<输出.pdf>"
pdftotext "<输出.pdf>" - | head -n 20
```

确认关键中文字体（`FZXBS*`、`FangSong*`、`KaiTi*`、`SimHei` 等）显示 `emb: yes` 且原生文本可读。

### 阶段 C：全量批处理与日志审计

- 默认混合模式（CLI 优先，异常自动回退 WPS 打印）：
  ```bash
  node cli.mjs "<目标目录>"
  ```
- 若需无人值守后台批跑且不打扰当前桌面焦点（如批量归档到独立输出目录）：
  ```bash
  node cli.mjs "<目标目录>" --mode cli --recursive --output-dir "<输出目录>"
  ```
- 完成后检查 `~/.ofd2pdf/logs/run-*.jsonl` 确认无遗留失败项或 `unhandled` 异常。
