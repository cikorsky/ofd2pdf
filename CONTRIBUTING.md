# Contributing to ofd2pdf

感谢对 `ofd2pdf` 的关注与贡献。

## 项目结构

```text
ofd2pdf/
├── cli.mjs                      # CLI 入口、参数解析与 --doctor 体检输出
├── core.mjs                     # OFD 发现、输出命名、防覆盖原子提升与参数校验
├── runner.mjs                   # 批处理调度与失败重试控制器
├── engines/
│   ├── wpscli-converter.mjs     # wpscli ofd2pdf 本地引擎与 TCC 沙盒自动中转
│   ├── font-embedder.mjs        # Python 字体回嵌桥接、pdffonts 门禁与环境体检
│   ├── hybrid-converter.mjs     # CLI -> 字体嵌入 -> 门禁 -> GUI 打印兜底编排器
│   ├── wps-gui-converter.mjs    # JXA 打印兜底封装
│   └── wps-print-one.jxa.js     # macOS System Events 自动化打印存储为 PDF 脚本
├── python/
│   └── embed_fonts.py           # 基于 pypdf + fontTools 的离线公文字体子集回嵌
├── docs/
│   ├── assets/                  # 中/英双语视觉资产（logo / architecture / tech-route / roadmap）
│   └── ci.example.yml           # GitHub Actions CI 工作流模板
├── README.md                    # 英文主文档
├── README.zh-CN.md              # 简体中文文档
└── test/
    ├── core.test.mjs
    ├── hybrid.test.mjs
    ├── runner.test.mjs
    ├── wpscli.test.mjs
    └── test_python_embed.py
```

## 本地开发环境准备

```bash
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
npm run test:all
```

## 开发与提交流程

1. 新功能或修复请补充对应的 Node (`node --test`) 或 Python (`unittest`) 单元测试。
2. 所有修改必须保证 **绝不覆盖既有目标 PDF**（核心交付需经过 `promoteFileExclusive`），并严格禁止向仓库提交 `.ofd` / `.pdf` 示例涉敏文档或商业字库 `.ttf` / `.ttc` / `.otf` 二进制文件。
3. 提交 PR 前请确认 `npm run test:all` 全部通过，且代码中不含个人绝对路径硬编码。
