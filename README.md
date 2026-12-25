# NotepadRS (`notepad-rs`)

[简体中文](README.md) | [English](README_EN.md)

基于 **Rust** 从零构建的跨平台、高性能、轻量级开源文本与代码编辑器，参考并 1:1 复刻国产开源项目 [cxasm/notepad--](https://github.com/cxasm/notepad--) 的核心与进阶功能，采用 **GPL-3.0** 协议完整开源。

---

## 界面预览

### 1. 代码编辑与文件夹资源管理器（Default 浅色主题 + 中文界面）
![Editor Light](docs/screenshots/editor_light.png)

### 2. 内置左右文件对比（Monokai 深色主题 + 行内字符级高亮 + Hunk 双向同步 + 差异缩略图）
![File Compare Monokai](docs/screenshots/compare_monokai.png)

### 3. 内置二进制 / 十六进制编辑器（Deep Black 主题 + 字节级编辑与撤销）
![Hex Editor Deep Black](docs/screenshots/hex_deepblack.png)

---

## 1:1 功能复刻清单（对标 Notepad--）

| 功能模块 | 实现详情 |
| :--- | :--- |
| **跨平台纯 Rust GUI** | 基于 `eframe` / `egui`（OpenGL），零 Qt / GTK / Electron 依赖，支持 Windows、Linux（含统信 UOS / 麒麟 / Ubuntu / Arch）与 macOS；自动加载系统 CJK 与等宽字体 |
| **高性能文本引擎** | `ropey` Rope 数据结构 + 视口虚拟化渲染（仅绘制可见行）、行号槽、修改历史指示条、缩进参考线、空白/行尾符号显示、括号匹配、多级代码折叠（`Alt+1..8` / `Alt+Shift+1..8`）、点击打开网页链接 |
| **完整编辑操作** | 无限撤销/重做与事务分组、6 种空白字符操作、8 种大小写转换、15 种行操作（复制/去重/拆分/合并/上下移/去空行/插入空行/倒序/4 种排序）、行注释 `Ctrl+Q` / 块注释 `Ctrl+K` `Ctrl+Shift+K` |
| **列块选择与列编辑器** | 列块模式（`Alt+拖拽`）与列块编辑器 `Alt+X`（支持文本插入及十进制/十六进制/八进制/二进制递增序号、重复次数与前缀生成） |
| **查找、替换、标记与书签** | 四标签悬浮窗（查找 / 替换 / 目录查找 / 标记，支持 `Esc` 关闭、搜索历史、普通/扩展 `\n\r\t\0\x` / 正则 `$1` 分组替换、`F3`/`F4`、计数、正则结果复制、Rayon 多线程目录查替）、批量关键词查替（支持导入导出与交换）、10 种书签操作（`Ctrl+F2`/`F2`/`Shift+F2`）、单词高亮 `F8` 与 5 色标记 |
| **大文件与万能文本处理器** | 分级打开模式（普通 / 1 MB 分块索引大文本 mmap / 超大文本流式 / 巨长行分块 / 十六进制）、`O(log B)` 行号跳转、全文件流式搜索、安全另存为大文件编码转换与正则替换、万能文本处理器（18+ 项批量文本处理） |
| **二进制 / 十六进制编辑** | 小于 1 MB 全量加载、大于 1 MB `mmap` 分页浏览，16 字节对齐 + ASCII 视图、任意地址跳转、Hex/ASCII 搜索、字节级补丁修改、撤销/重做与保存 |
| **内置对比工具（CCompare）** | 左右文件对比（忽略空白/空行/大小写规则、行内字符级差异高亮、块级 `→`/`←` 双向同步、右侧差异缩略图、直接粘贴文本对比）、递归目录对比（正则过滤、状态筛选、左右复制、递归删除独有文件）、二进制范围对比 |
| **编码与换行符** | 自动探测并支持 UTF-8 / UTF-8 BOM / UTF-16 LE/BE BOM / GBK / Big5 / Windows-1251 / Shift-JIS / EUC-JP / EUC-KR / KOI8-R / ANSI；支持重载解码、编码转换与目录批量转码；支持 `CRLF` / `LF` / `CR` 互转 |
| **65+ 语言与 18 套主题** | 完整覆盖 Notepad-- 语言菜单 A–Z 全部 65+ 编程语言、自定义语言高亮与文件后缀关联；完整复刻 18 套内置浅/深色主题并支持 TOML 导入导出 |
| **宏录制与 Lua 插件系统** | 支持宏录制、停止、单次/多次回放与命名持久化；内置 Lua 5.4 运行时（`mlua`）与 `ndd` 宿主 API，支持插件管理器、热重载、交互式 Lua 控制台，内置 4 个实用示例插件 |
| **实用工具集与视图面板** | MD5/MD4/SHA-1/SHA-256/SHA3-256/Keccak-256 文件与文本哈希计算、Base64/URL 编解码、JSON/XML/JS 格式化与压缩、批量文件重命名（带预览）、Markdown 实时分屏预览、`Tail -f` 实时监控、文件夹资源管理器、打开文件列表、可自定义快捷键管理器（45+ 项冲突检测）、中/英/俄三语界面与会话崩溃恢复 |

---

## 实测性能指标（Release 构建，实机实测）

在 Ubuntu 24.04 x86_64 环境下运行 `cargo test --release -p ndd-bigfile --test perf_and_scale -- --nocapture`：

- **100,000 行文本 Rope 文档**：加载 **5 ms**，文档中部插入 **22 µs**，全量 10 万行排序 **12 ms**
- **32 MB（368,641 行）mmap 大文件**：构建 1 MB 行索引 **11 ms**（~3 GB/s），`O(log B)` 跳转至第 200,000 行 **1 ms**，全文件流式搜索 **8 ms**（~4 GB/s）
- **单文件可执行体积**：Release 剥离符号后约 **16 MB**（含完整 Lua 5.4 运行时、语法高亮与全部内置工具）

---

## 快速开始

### 环境要求
- Rust `1.80+`（推荐最新 Stable 工具链）
- Linux / Windows / macOS（无需安装 Qt、GTK 开发头或 Node.js）

### 编译与运行
```bash
# 克隆仓库并运行
cargo run --release --bin notepad-rs

# 打开指定文件并跳转到第 42 行
cargo run --release --bin notepad-rs -- path/to/file.rs --line 42

# 以 Monokai 主题打开文件夹与多个文件
cargo run --release --bin notepad-rs -- --theme monokai --folder . Cargo.toml README.md

# 直接启动左右文件对比
cargo run --release --bin notepad-rs -- --diff left.rs right.rs

# 直接启动递归目录对比
cargo run --release --bin notepad-rs -- --dir-diff dir_a dir_b

# 直接以十六进制模式打开二进制文件
cargo run --release --bin notepad-rs -- --hex target/release/notepad-rs
```

### 运行全部测试与代码规范检查
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --release --workspace
```

---

## Workspace 架构

项目采用 10 个高内聚、低耦合的 Cargo Workspace Crate 分层组织，详见 [架构设计文档](docs/ARCHITECTURE.md)：

```text
crates/
├── ndd-core/      # Rope 文档模型、Undo/Redo、编码与换行符、空白/大小写/行变换、列编辑、JSON/XML/JS 格式化、宏
├── ndd-search/    # 普通/扩展/正则查替、Rayon 并行目录查找与替换、多关键词批量查替
├── ndd-syntax/    # 65+ 语言目录、18 套 Notepad-- 主题、语法高亮引擎、括号匹配与代码折叠
├── ndd-bigfile/   # 分级大文件 mmap 索引/流式/巨长行分块读取、流式编码替换器、万能文本处理器
├── ndd-hex/       # 十六进制编辑器（mmap 分页、字节补丁、撤销保存、Hex/ASCII 搜索与二进制对比）
├── ndd-diff/      # 左右文件对齐 Diff（行内字符级高亮与 Hunk 同步）及递归目录对比
├── ndd-tools/     # 6 种哈希算法、Base64/URL、目录批量转码、批量文件重命名、Markdown AST
├── ndd-plugin/    # 内嵌 Lua 5.4 插件运行时与安全宿主 API
├── ndd-config/    # TOML 配置持久化、会话恢复、45+ 可定制快捷键、中/英/俄 i18n
└── ndd-app/       # 基于 eframe/egui 的桌面 GUI 主程序与虚拟化代码编辑器画布
```

---

## 三端打包与自动发布（Ubuntu / Windows / macOS）

仓库内置完整的多平台打包脚本（`packaging/`）与 GitHub Actions 发布流水线（`.github/workflows/release.yml`）：

- **自动发布（推荐）**：推送 `v*` 标签（例如 `git tag v0.1.0 && git push origin v0.1.0`）或在 GitHub Actions 页面手动触发 `workflow_dispatch`，自动构建并发布以下产物及 `SHA256SUMS.txt`：
  - **Ubuntu (x86_64)**：`notepad-rs-<ver>-ubuntu-amd64.deb`（含桌面菜单/图标/MIME 关联）与 `notepad-rs-<ver>-linux-amd64.tar.gz`
  - **Windows (x64)**：`notepad-rs-<ver>-windows-x64-setup.exe`（Inno Setup 安装程序，支持右键菜单集成）与 `notepad-rs-<ver>-windows-x64-portable.zip`
  - **macOS (Apple Silicon & Intel)**：`notepad-rs-<ver>-macos-arm64.dmg` 与 `notepad-rs-<ver>-macos-x64.dmg`（`.app` + Retina `.icns` + 拖拽安装）
- **本地手动打包**：
  - Ubuntu：`./packaging/linux/package-deb.sh v0.1.0`
  - Windows（PowerShell）：`.\packaging\windows\package-windows.ps1 -Version v0.1.0 -Arch x64`
  - macOS：`./packaging/macos/package-macos.sh v0.1.0 arm64`

---

## 插件开发

内置 4 个即用型 Lua 插件位于 `plugins/examples/`（C/C++ 缩进格式化、日志行过滤、文档字数统计、CSV 转 Markdown 表格）。编写自定义插件请查阅 [插件开发指南](docs/PLUGIN_GUIDE.md)。

---

## 开源协议

本项目遵循 [GNU General Public License v3.0 (GPL-3.0-or-later)](LICENSE) 协议开源。欢迎提交 Issue 与 Pull Request，详见 [贡献指南](CONTRIBUTING.md)。

---

## 赞助支持 · 投喂一点 Token

**NotepadRS** 遵循 GPL-3.0 协议永久免费开源、无广告、无捆绑。从零用 Rust 复刻并持续打磨性能、三端打包与社区 Issue 修复，背后少不了持续投入的时间与不断燃烧的 **AI Token 额度**。

如果 NotepadRS 帮你在日常编码、看大日志或对比文件时省下了时间，欢迎微信扫码随意赞助一点 Token，给作者补充“算力弹药”，让项目持续迭代下去；当然，点一个 **Star ⭐**、反馈 **Issue** 或提交 **PR** 同样是莫大的鼓励！

<div align="center">
  <img src="site/wechat-pay.jpg" alt="微信收款码 - 赞助 NotepadRS" width="240" />
  <br />
  <sub>微信扫一扫 · 随意投喂一点 Token（自愿赞助，感谢支持 ❤️）</sub>
</div>
