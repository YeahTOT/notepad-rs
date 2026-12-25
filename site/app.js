(function () {
  'use strict';

  var REPO = 'YeahTOT/notepad-rs';
  var FALLBACK_TAG = 'v0.1.2';
  var FALLBACK_VER = '0.1.2';

  var I18N = {
    zh: {
      pageTitle: 'NotepadRS — 为速度而生的跨平台 Rust 文本与代码编辑器',
      'nav.showcase': '界面预览',
      'nav.benchmarks': '性能实测',
      'nav.features': '核心功能',
      'nav.download': '下载安装',
      'nav.arch': '技术架构',
      'nav.sponsor': '赞助支持',
      'hero.eyebrow': '纯 Rust 编写 · GPL-3.0 开源 · Windows / Ubuntu / macOS',
      'hero.title': '为速度而生的跨平台<br />文本与代码编辑器',
      'hero.subtitle':
        '从零用 Rust 复刻并全面进化的 Notepad-- 现代替代版。内置零拷贝 Rope 引擎、GB 级内存映射大文件浏览、65+ 语言高亮、文件/目录/二进制三合一对比、十六进制编辑与 Lua 5.4 插件——原生安装包仅约 6 MB。',
      'hero.allPlatforms': '查看全部平台',
      'hero.viewSource': '查看源码',
      'hero.metaDefault': '当前版本 {ver} · 无 Electron · 零运行时依赖',
      'hero.metaLangs': '简体中文 / English / Русский',
      'hero.metaThemes': '18 套内置主题',
      'shot.compare.tab': '左右文件对比 · Monokai',
      'shot.compare.caption': '文件对比模式 — 字符级行内高亮、双向 Hunk 同步、双击原地编辑与差异缩略图',
      'shot.editor.tab': '代码编辑与目录树 · 浅色主题',
      'shot.editor.caption': '主编辑界面 — 文件夹资源管理器、语法高亮、代码折叠、书签栏与全中文交互',
      'shot.hex.tab': '十六进制编辑器 · Deep Black',
      'shot.hex.caption': '十六进制编辑模式 — 16 字节 Hex + ASCII 双栏视图、字节级修改与撤销栈',
      'shot.zoom': '查看大图',
      'bench.kicker': '实测性能基准',
      'bench.title': '原生 Rust 速度，百万字符仍如丝般流畅',
      'bench.desc':
        '以下数据均来自工作区 Release 模式自动化性能基准测试（<code>cargo test --release --test perf_and_scale</code>）。',
      'bench.m1.name': '32 MB 大文件建索引',
      'bench.m1.detail': '368,641 行 Mmap 分块索引 + SIMD <code>memchr</code> 换行扫描',
      'bench.m2.name': '32 MB 全文检索 & 跳转',
      'bench.m2.detail': '基于 <code>memmem</code> 块级预过滤，毫秒级直达任意行号',
      'bench.m3.name': '10 万行文本加载',
      'bench.m3.detail': '<code>ropey::Rope</code> B-Tree 结构，打开十万行代码毫无卡顿',
      'bench.m4.name': '文件中部 Rope 插入',
      'bench.m4.detail': '零拷贝编辑与单行 Galley 渲染缓存，键入零延迟',
      'bench.m5.name': '10 万行全量排序',
      'bench.m5.detail': '内置 15 种行变换、去重、数值与字典排序一气呵成',
      'bench.m6.name': '单文件原生安装包',
      'bench.m6.detail': '无浏览器内核、无额外运行库，双击即开即用',
      'feat.kicker': '全功能 1:1 复刻与增强',
      'feat.title': '一个轻量编辑器，覆盖开发与文本处理全场景',
      'feat.desc':
        '完整承袭 Notepad-- 经典交互习惯，同时针对现代代码编辑体验与超大文件处理进行了深度架构重构。',
      'feat.f1.title': 'GB 级分级大文件引擎',
      'feat.f1.desc':
        '自动按文件体积切换普通编辑、1 MB 分块 Mmap 索引、超大流式查看与超长行分片模式，配合万能文本处理器与流式编码转换，轻松驾驭数 GB 日志。',
      'feat.f2.title': '65+ 语法高亮 & 18 套主题',
      'feat.f2.desc':
        '每 64 行建立增量多行语法检查点缓存，准确高亮跨行注释与字符串；支持 18 套内置主题即时预览、TOML 导入导出、多级代码折叠与自定义语言。',
      'feat.f3.title': '文件 / 目录 / 二进制三合一对比',
      'feat.f3.desc':
        '内置左右并排文件对比、按视口懒加载字符级行内 Diff、双击原地编辑、左右 Hunk 双向同步、差异缩略图，以及递归文件夹对比与单向/双向同步。',
      'feat.f4.title': '交互式十六进制编辑器',
      'feat.f4.desc':
        '16 字节 Hex + ASCII 同步双栏视图，支持字节级原地编辑、完整撤销/重做历史、Hex 与 ASCII 双向检索以及二进制范围对比。',
      'feat.f5.title': '多光标、列块与 CJK 智能折行',
      'feat.f5.desc':
        '支持 Ctrl+Click 多光标、实时列块输入与列块编号、水平/垂直分屏、CJK 双宽感知自动换行与完整 IME 输入法、括号自动闭合和 Ctrl+Space 词条补全。',
      'feat.f6.title': 'SIMD 搜索 & 后台异步目录检索',
      'feat.f6.desc':
        '普通 / 扩展转义 / 正则捕获组替换，支持保留大小写、仅选区内搜索、5 色高亮标记、多关键词批量替换，以及带进度条和取消按钮的多线程目录查找。',
      'feat.f7.title': '内嵌 Lua 5.4 插件 & 宏录制',
      'feat.f7.desc':
        '内置安全沙箱 Lua 5.4 运行时与脚本控制台，无需编译动态库即可编写跨平台文本扩展；支持键盘宏录制、多次循环回放与本地配置保存。',
      'feat.f8.title': '编码工具箱、实时预览与三语界面',
      'feat.f8.desc':
        '12 种编码精准识别与批量转换、Markdown 实时预览、JSON/XML/JS 格式化、HTML 导出打印、哈希与 Base64 工具、外部文件监听、单实例 IPC 与中/英/俄三语界面。',
      'dl.kicker': '立即体验',
      'dl.title': '下载 NotepadRS',
      'dl.desc': '由 GitHub Actions 官方三端自动编译产出，支持安装程序与免安装便携包两种形式。',
      'dl.recommended': '当前系统',
      'dl.win.sub': 'Windows 10 / 11 (x64)',
      'dl.win.note': '安装程序内置资源管理器右键菜单集成、桌面快捷方式与可选 PATH 配置。',
      'dl.win.setup': '安装程序 (.exe)',
      'dl.win.zip': '免安装便携版 (.zip)',
      'dl.linux.sub': 'Ubuntu / Debian (x86_64)',
      'dl.linux.note': '支持 X11 与 Wayland，<code>.deb</code> 安装包自动注册应用菜单图标与示例插件。',
      'dl.linux.deb': 'Debian / Ubuntu (.deb)',
      'dl.linux.tar': '通用便携包 (.tar.gz)',
      'dl.mac.sub': 'macOS 12+ (Apple Silicon & Intel)',
      'dl.mac.note': '标准 <code>.dmg</code> 镜像包，打开后将 <code>NotepadRS.app</code> 拖入 Applications 即可使用。',
      'dl.mac.arm64': 'Apple Silicon (arm64 .dmg)',
      'dl.mac.x64': 'Intel Mac (x64 .dmg)',
      'dl.sha256': '下载 SHA256SUMS.txt 校验文件',
      'dl.allReleases': '查看 GitHub Releases 发布说明与历史版本',
      'arch.kicker': '10-Crate 模块化工作区',
      'arch.title': '清晰解耦的纯 Rust 工程架构',
      'arch.desc':
        '核心文本、搜索、高亮、大文件、十六进制、对比、工具集、插件与配置全部拆分为独立无 GUI 依赖的 Rust 库，易于独立单元测试、基准压测与二次扩展。',
      'arch.buildTitle': '从源码编译运行',
      'arch.docArch': '架构文档 →',
      'arch.docPlugin': 'Lua 插件开发指南 →',
      'arch.docChangelog': '更新日志 →',
      'crate.app': 'egui/eframe 桌面宿主',
      'crate.core': 'Rope 文档、撤销与编码',
      'crate.syntax': '65+ 语言 & 18 套主题',
      'crate.search': 'SIMD 与多线程目录检索',
      'crate.bigfile': 'Mmap 分块与流式大文件',
      'crate.diff': '文件与目录对比同步',
      'crate.hex': '十六进制编辑与对比',
      'crate.tools': '哈希、Markdown 与批处理',
      'crate.plugin': 'Lua 5.4 沙箱插件引擎',
      'crate.config': '配置、快捷键与 IPC',
      'sponsor.kicker': '用爱发电 · 补充算力',
      'sponsor.title': '觉得好用？赞助一点 Token 吧',
      'sponsor.desc1':
        'NotepadRS 遵循 GPL-3.0 协议永久免费开源、无广告、无捆绑。从零用 Rust 复刻并持续打磨性能、三端打包与社区 Issue 修复，背后少不了持续投入的时间与不断燃烧的 AI Token 额度。',
      'sponsor.desc2':
        '如果这个轻量快捷的编辑器在日常编码、看大日志或对比文件时帮你省下了时间，欢迎扫描右侧微信收款码随意投喂一点 Token，给作者补充“算力弹药”；当然，点个 GitHub Star、提个 Issue 或 PR 同样是莫大的鼓励！',
      'sponsor.perk1': '⚡ 补充 AI 模型 Token 额度',
      'sponsor.perk2': '🛠 加速新功能与 Issue 修复',
      'sponsor.perk3': '💚 永久免费 · GPL-3.0 开源',
      'sponsor.note': '自愿赞助，金额随意，每一份心意都会化作更流畅的代码与更快的版本迭代。',
      'sponsor.qrCaption': '微信扫一扫 · 投喂一点 Token',
      'sponsor.qrHint': '点击二维码可放大查看',
      'sponsor.lightboxCaption': '微信扫一扫 · 赞助 NotepadRS 一点 AI Token 额度（感谢支持 ❤️）',
      'footer.copy':
        '基于 GPL-3.0 协议开源，致敬国产优秀开源编辑器 <a href="https://github.com/cxasm/notepad--" target="_blank" rel="noopener noreferrer">cxasm/notepad--</a>。',
      'common.copy': '复制',
      'common.copied': '已复制',
      'cta.windows': '下载 Windows 安装包 (x64 .exe)',
      'cta.linux': '下载 Ubuntu 安装包 (.deb)',
      'cta.macos': '下载 macOS 安装包 (Apple Silicon .dmg)',
      'cta.default': '下载 NotepadRS {ver}',
    },
    en: {
      pageTitle: 'NotepadRS — Cross-Platform High-Performance Rust Text Editor',
      'nav.showcase': 'Showcase',
      'nav.benchmarks': 'Benchmarks',
      'nav.features': 'Features',
      'nav.download': 'Download',
      'nav.arch': 'Architecture',
      'nav.sponsor': 'Sponsor',
      'hero.eyebrow': '100% Rust · GPL-3.0 Open Source · Windows / Ubuntu / macOS',
      'hero.title': 'A Cross-Platform Text & Code<br />Editor Built for Speed',
      'hero.subtitle':
        'A ground-up Rust reimplementation inspired by Notepad--. Zero-copy Rope engine, GB-scale mmap big-file viewing, 65+ languages, built-in file/directory/binary diff, hex editor, and Lua 5.4 plugins — all inside a ~6 MB native installer.',
      'hero.allPlatforms': 'All Platforms',
      'hero.viewSource': 'Source Code',
      'hero.metaDefault': 'Latest {ver} · Zero Electron · No Runtime Needed',
      'hero.metaLangs': 'Chinese / English / Russian UI',
      'hero.metaThemes': '18 Built-in Themes',
      'shot.compare.tab': 'Side-by-Side Diff · Monokai',
      'shot.compare.caption':
        'File Compare — Lazy character-level inline highlights, bidirectional hunk sync, in-place line edit, and diff minimap',
      'shot.editor.tab': 'Code Editor & Explorer · Light',
      'shot.editor.caption':
        'Main Editor — Workspace folder tree, incremental syntax highlighting, folding, bookmarks, and CJK typography',
      'shot.hex.tab': 'Hex & Binary Editor · Deep Black',
      'shot.hex.caption':
        'Hex Editor — Synchronized 16-byte Hex + ASCII view with byte-level patching, undo/redo, and binary search',
      'shot.zoom': 'Zoom',
      'bench.kicker': 'Verified Benchmarks',
      'bench.title': 'Native Rust speed, effortless on huge files',
      'bench.desc':
        'Measured directly via workspace Release benchmarks (<code>cargo test --release --test perf_and_scale</code>).',
      'bench.m1.name': '32 MB Big-File Indexing',
      'bench.m1.detail': '368,641 lines indexed with 1 MB mmap blocks + SIMD <code>memchr</code>',
      'bench.m2.name': '32 MB Full-File Search',
      'bench.m2.detail': 'Block pre-filtering via <code>memmem</code> and 1 ms line jumping',
      'bench.m3.name': '100k-Line File Load',
      'bench.m3.detail': '<code>ropey::Rope</code> B-Tree loads 100,000 lines instantaneously',
      'bench.m4.name': 'Mid-File Rope Insert',
      'bench.m4.detail': 'Zero-copy Rope edits plus per-line Galley cache for crisp input latency',
      'bench.m5.name': '100k-Line Full Sort',
      'bench.m5.detail': '15 built-in line operations, deduplication, and lexicographic/numeric sorts',
      'bench.m6.name': 'Native Installer Footprint',
      'bench.m6.detail': 'No bundled browser engine, no external runtime dependencies',
      'feat.kicker': 'Full Feature Parity & Beyond',
      'feat.title': 'One lightweight editor for code, logs, diffs, and binary files',
      'feat.desc':
        'Familiar Notepad-- workflow re-engineered from the ground up with modern Rust concurrency and ergonomics.',
      'feat.f1.title': 'Tiered GB-Scale Big-File Engine',
      'feat.f1.desc':
        'Automatically switches between normal Rope editing, 1 MB mmap indexing, streaming view, and chunked huge-line mode — plus streaming encoding conversion and regex replace.',
      'feat.f2.title': '65+ Languages & 18 Themes',
      'feat.f2.desc':
        '64-line incremental multi-line syntax checkpoint cache keeps block comments and docstrings accurate; includes 18 live-preview themes, TOML import/export, and multi-level folding.',
      'feat.f3.title': 'File, Directory & Binary Diff',
      'feat.f3.desc':
        'Side-by-side compare with lazy viewport inline highlights, double-click in-place line editing, Left ↔ Right hunk sync, diff minimap, and recursive directory comparison.',
      'feat.f4.title': 'Interactive Hex Editor',
      'feat.f4.desc':
        'Synchronized 16-byte Hex and ASCII columns with byte-level patching, full undo/redo stack, Hex/ASCII search, and binary range diffing.',
      'feat.f5.title': 'Multi-Cursor, Column Edit & CJK Wrap',
      'feat.f5.desc':
        'Ctrl+Click multi-cursor, live column block typing and numbering, horizontal/vertical split views, CJK-aware visual word wrap, full IME support, auto-close brackets, and word autocomplete.',
      'feat.f6.title': 'SIMD Search & Async Dir Find',
      'feat.f6.desc':
        'Normal, Extended, and Regex ($1 capture) replace with Preserve Case, In Selection, 5 mark styles, batch rules, and non-blocking parallel directory search with live cancellation.',
      'feat.f7.title': 'Embedded Lua 5.4 Plugins & Macros',
      'feat.f7.desc':
        'Sandboxed Lua 5.4 engine with built-in scratch console and 4 bundled example plugins — extend the editor with plain Lua scripts plus keyboard macro recording and multi-run playback.',
      'feat.f8.title': 'Encoding Suite, Preview & i18n',
      'feat.f8.desc':
        '12 encodings with batch conversion, live Markdown preview, JSON/XML/JS formatters, HTML export & print, hash/Base64 tools, external file watcher, single-instance IPC, and ZH/EN/RU UI.',
      'dl.kicker': 'Get Started',
      'dl.title': 'Download NotepadRS',
      'dl.desc': 'Built and packaged cleanly via GitHub Actions for Windows, Ubuntu, and macOS.',
      'dl.recommended': 'Detected OS',
      'dl.win.sub': 'Windows 10 / 11 (x64)',
      'dl.win.note': 'Installer includes Explorer context menu integration, desktop shortcut, and optional user PATH.',
      'dl.win.setup': 'Setup Installer (.exe)',
      'dl.win.zip': 'Portable Archive (.zip)',
      'dl.linux.sub': 'Ubuntu / Debian (x86_64)',
      'dl.linux.note': 'Works on X11 and Wayland. The <code>.deb</code> package registers desktop icon and example plugins.',
      'dl.linux.deb': 'Debian / Ubuntu (.deb)',
      'dl.linux.tar': 'Portable Tarball (.tar.gz)',
      'dl.mac.sub': 'macOS 12+ (Apple Silicon & Intel)',
      'dl.mac.note': 'Standard <code>.dmg</code> image — open and drag <code>NotepadRS.app</code> into Applications.',
      'dl.mac.arm64': 'Apple Silicon (arm64 .dmg)',
      'dl.mac.x64': 'Intel Mac (x64 .dmg)',
      'dl.sha256': 'Download SHA256SUMS.txt',
      'dl.allReleases': 'View Release Notes & All Versions on GitHub',
      'arch.kicker': '10-Crate Modular Workspace',
      'arch.title': 'Clean, Decoupled Pure-Rust Architecture',
      'arch.desc':
        'Editing, search, syntax, big-file, hex, diff, utilities, plugins, and config live in independent headless Rust crates that can be tested and benchmarked in isolation.',
      'arch.buildTitle': 'Build from Source',
      'arch.docArch': 'Architecture Docs →',
      'arch.docPlugin': 'Lua Plugin Guide →',
      'arch.docChangelog': 'Changelog →',
      'crate.app': 'egui/eframe desktop host',
      'crate.core': 'Rope doc, undo & encodings',
      'crate.syntax': '65+ languages & 18 themes',
      'crate.search': 'SIMD & parallel dir search',
      'crate.bigfile': 'Mmap blocks & streaming IO',
      'crate.diff': 'File & directory diff/sync',
      'crate.hex': 'Hex editing & binary diff',
      'crate.tools': 'Hashes, Markdown & batch ops',
      'crate.plugin': 'Sandboxed Lua 5.4 runtime',
      'crate.config': 'Settings, shortcuts & IPC',
      'sponsor.kicker': 'Fuel Open Source',
      'sponsor.title': 'Enjoying NotepadRS? Sponsor Some Tokens',
      'sponsor.desc1':
        'NotepadRS is 100% free and open source under GPL-3.0 — no ads, no bloat. Building a pure-Rust cross-platform editor, polishing performance, and resolving community issues takes both time and a steady burn of AI coding tokens.',
      'sponsor.desc2':
        'If this fast little editor saves you time on code, massive logs, or file diffs, feel free to scan the WeChat Pay QR code to sponsor a few tokens and keep the momentum going. A GitHub Star, issue report, or PR is equally appreciated!',
      'sponsor.perk1': '⚡ Fuel AI Coding Tokens',
      'sponsor.perk2': '🛠 Faster Fixes & Features',
      'sponsor.perk3': '💚 Free Forever · GPL-3.0',
      'sponsor.note': 'Completely optional, any amount helps — every bit turns into cleaner code and faster releases.',
      'sponsor.qrCaption': 'WeChat Pay · Sponsor Some Tokens',
      'sponsor.qrHint': 'Click QR code to enlarge',
      'sponsor.lightboxCaption': 'Scan with WeChat Pay · Sponsor AI tokens for NotepadRS (thank you ❤️)',
      'footer.copy':
        'Open-sourced under GPL-3.0, inspired by <a href="https://github.com/cxasm/notepad--" target="_blank" rel="noopener noreferrer">cxasm/notepad--</a>.',
      'common.copy': 'Copy',
      'common.copied': 'Copied',
      'cta.windows': 'Download for Windows (x64 .exe)',
      'cta.linux': 'Download for Ubuntu (.deb)',
      'cta.macos': 'Download for macOS (Apple Silicon .dmg)',
      'cta.default': 'Download NotepadRS {ver}',
    },
  };

  var SHOTS = {
    compare: 'screenshots/compare_monokai.png',
    editor: 'screenshots/editor_light.png',
    hex: 'screenshots/hex_deepblack.png',
  };

  var state = {
    lang: detectInitialLang(),
    shot: 'compare',
    os: detectOS(),
    releaseTag: FALLBACK_TAG,
    assets: {
      'win-setup': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-windows-x64-setup.exe',
        size: '5.8 MB',
      },
      'win-zip': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-windows-x64-portable.zip',
        size: '5.4 MB',
      },
      'linux-deb': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-ubuntu-amd64.deb',
        size: '5.6 MB',
      },
      'linux-tar': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-linux-amd64.tar.gz',
        size: '7.1 MB',
      },
      'mac-arm64': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-macos-arm64.dmg',
        size: '5.6 MB',
      },
      'mac-x64': {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/notepad-rs-' + FALLBACK_VER + '-macos-x64.dmg',
        size: '6.0 MB',
      },
      sha256: {
        url: 'https://github.com/' + REPO + '/releases/download/' + FALLBACK_TAG + '/SHA256SUMS.txt',
        size: '',
      },
    },
  };

  function detectInitialLang() {
    var saved = localStorage.getItem('notepadrs-lang');
    if (saved === 'zh' || saved === 'en') return saved;
    var navLang = (navigator.language || 'zh').toLowerCase();
    return navLang.indexOf('zh') === 0 ? 'zh' : 'en';
  }

  function detectOS() {
    var ua = (navigator.userAgent || '').toLowerCase();
    var platform = ((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '').toLowerCase();
    if (platform.indexOf('win') !== -1 || ua.indexOf('windows') !== -1) return 'windows';
    if (platform.indexOf('mac') !== -1 || ua.indexOf('mac os') !== -1) return 'macos';
    if (platform.indexOf('linux') !== -1 || ua.indexOf('linux') !== -1 || ua.indexOf('ubuntu') !== -1) return 'linux';
    return 'unknown';
  }

  function formatSize(bytes) {
    if (!bytes || bytes <= 0) return '';
    return (bytes / (1024 * 1024)).toFixed(1) + ' MB';
  }

  function t(key) {
    var dict = I18N[state.lang] || I18N.zh;
    var raw = dict[key] !== undefined ? dict[key] : I18N.zh[key] || key;
    return raw.replace(/\{ver\}/g, state.releaseTag);
  }

  function applyI18n() {
    document.documentElement.lang = state.lang === 'zh' ? 'zh-CN' : 'en';
    document.title = t('pageTitle');
    var langBtn = document.getElementById('lang-toggle');
    if (langBtn) langBtn.textContent = state.lang === 'zh' ? 'EN' : '中文';

    var nodes = document.querySelectorAll('[data-i18n]');
    for (var i = 0; i < nodes.length; i++) {
      var el = nodes[i];
      var key = el.getAttribute('data-i18n');
      var val = t(key);
      if (val.indexOf('<') !== -1) {
        el.innerHTML = val;
      } else {
        el.textContent = val;
      }
    }

    updateShot(state.shot);
    updateDownloadUI();
  }

  function updateShot(shotKey) {
    state.shot = SHOTS[shotKey] ? shotKey : 'compare';
    var img = document.getElementById('shot-image');
    var caption = document.getElementById('shot-caption');
    if (img) {
      img.src = SHOTS[state.shot];
      img.alt = t('shot.' + state.shot + '.caption');
    }
    if (caption) {
      caption.textContent = t('shot.' + state.shot + '.caption');
    }

    var tabs = document.querySelectorAll('.showcase-tab');
    for (var i = 0; i < tabs.length; i++) {
      var active = tabs[i].getAttribute('data-shot') === state.shot;
      tabs[i].classList.toggle('is-active', active);
      tabs[i].setAttribute('aria-selected', active ? 'true' : 'false');
    }
  }

  function updateDownloadUI() {
    var tagEls = document.querySelectorAll('[data-release-tag]');
    for (var i = 0; i < tagEls.length; i++) {
      tagEls[i].textContent = state.releaseTag;
    }

    Object.keys(state.assets).forEach(function (key) {
      var info = state.assets[key];
      var link = document.querySelector('[data-asset="' + key + '"]');
      if (link && info.url) link.setAttribute('href', info.url);
      var sizeEl = document.querySelector('[data-size="' + key + '"]');
      if (sizeEl && info.size) sizeEl.textContent = info.size;
    });

    var cleanVer = state.releaseTag.replace(/^v/, '');
    var aptCmd = document.getElementById('apt-cmd');
    if (aptCmd) {
      aptCmd.textContent = 'sudo apt install ./notepad-rs-' + cleanVer + '-ubuntu-amd64.deb';
    }

    // Highlight detected OS card & wire primary hero button
    var cards = document.querySelectorAll('[data-os-card]');
    for (var j = 0; j < cards.length; j++) {
      var isMatch = cards[j].getAttribute('data-os-card') === state.os;
      cards[j].classList.toggle('is-detected', isMatch);
      var badge = cards[j].querySelector('.recommended-tag');
      if (badge) badge.hidden = !isMatch;
    }

    var primaryBtn = document.getElementById('hero-primary-download');
    var primaryLabel = document.getElementById('hero-download-label');
    if (primaryBtn && primaryLabel) {
      if (state.os === 'windows') {
        primaryBtn.href = state.assets['win-setup'].url;
        primaryLabel.textContent = t('cta.windows');
      } else if (state.os === 'linux') {
        primaryBtn.href = state.assets['linux-deb'].url;
        primaryLabel.textContent = t('cta.linux');
      } else if (state.os === 'macos') {
        primaryBtn.href = state.assets['mac-arm64'].url;
        primaryLabel.textContent = t('cta.macos');
      } else {
        primaryBtn.href = '#download';
        primaryLabel.textContent = t('cta.default');
      }
    }
  }

  function hydrateFromGitHub() {
    fetch('https://api.github.com/repos/' + REPO + '/releases/latest')
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (rel) {
        if (!rel || !rel.tag_name || !Array.isArray(rel.assets)) return;
        state.releaseTag = rel.tag_name;
        var relLink = document.getElementById('release-page-link');
        if (relLink && rel.html_url) relLink.href = rel.html_url;

        rel.assets.forEach(function (a) {
          var name = a.name || '';
          var url = a.browser_download_url;
          var size = formatSize(a.size);
          if (name.endsWith('-windows-x64-setup.exe')) state.assets['win-setup'] = { url: url, size: size };
          else if (name.endsWith('-windows-x64-portable.zip')) state.assets['win-zip'] = { url: url, size: size };
          else if (name.endsWith('-ubuntu-amd64.deb')) state.assets['linux-deb'] = { url: url, size: size };
          else if (name.endsWith('-linux-amd64.tar.gz')) state.assets['linux-tar'] = { url: url, size: size };
          else if (name.endsWith('-macos-arm64.dmg')) state.assets['mac-arm64'] = { url: url, size: size };
          else if (name.endsWith('-macos-x64.dmg')) state.assets['mac-x64'] = { url: url, size: size };
          else if (name === 'SHA256SUMS.txt') state.assets.sha256 = { url: url, size: '' };
        });

        applyI18n();
      })
      .catch(function () { /* keep static fallback */ });

    fetch('https://api.github.com/repos/' + REPO)
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (repo) {
        if (!repo || typeof repo.stargazers_count !== 'number') return;
        var el = document.getElementById('gh-stars');
        if (el) {
          el.textContent = '★ ' + repo.stargazers_count;
          el.hidden = false;
        }
      })
      .catch(function () { /* ignore */ });
  }

  function bindEvents() {
    var langBtn = document.getElementById('lang-toggle');
    if (langBtn) {
      langBtn.addEventListener('click', function () {
        state.lang = state.lang === 'zh' ? 'en' : 'zh';
        localStorage.setItem('notepadrs-lang', state.lang);
        applyI18n();
      });
    }

    var themeBtn = document.getElementById('theme-toggle');
    if (themeBtn) {
      themeBtn.addEventListener('click', function () {
        var cur = document.documentElement.getAttribute('data-theme') || 'light';
        var next = cur === 'dark' ? 'light' : 'dark';
        document.documentElement.setAttribute('data-theme', next);
        localStorage.setItem('notepadrs-theme', next);
      });
    }

    var tabs = document.querySelectorAll('.showcase-tab');
    for (var i = 0; i < tabs.length; i++) {
      tabs[i].addEventListener('click', function (ev) {
        updateShot(ev.currentTarget.getAttribute('data-shot'));
      });
    }

    // Lightbox
    var lightbox = document.getElementById('lightbox');
    var lbImg = document.getElementById('lightbox-img');
    var lbCaption = document.getElementById('lightbox-caption');
    var showLightbox = function (src, caption) {
      if (!lightbox || !lbImg) return;
      lbImg.src = src;
      lbImg.alt = caption;
      if (lbCaption) lbCaption.textContent = caption;
      lightbox.hidden = false;
      document.body.style.overflow = 'hidden';
    };
    var openShotLightbox = function () {
      showLightbox(SHOTS[state.shot], t('shot.' + state.shot + '.caption'));
    };
    var closeLightbox = function () {
      if (!lightbox) return;
      lightbox.hidden = true;
      document.body.style.overflow = '';
    };

    var stage = document.querySelector('.window-stage');
    var zoomBtn = document.getElementById('shot-zoom-btn');
    var sponsorQrBtn = document.getElementById('sponsor-qr-btn');
    var closeBtn = document.getElementById('lightbox-close');
    if (stage) stage.addEventListener('click', openShotLightbox);
    if (zoomBtn) zoomBtn.addEventListener('click', openShotLightbox);
    if (sponsorQrBtn) {
      sponsorQrBtn.addEventListener('click', function () {
        showLightbox('wechat-pay.jpg', t('sponsor.lightboxCaption'));
      });
    }
    if (closeBtn) closeBtn.addEventListener('click', closeLightbox);
    if (lightbox) {
      lightbox.addEventListener('click', function (ev) {
        if (ev.target === lightbox) closeLightbox();
      });
    }
    document.addEventListener('keydown', function (ev) {
      if (ev.key === 'Escape' && lightbox && !lightbox.hidden) closeLightbox();
    });

    // Copy buttons
    var copyBtns = document.querySelectorAll('[data-copy-target]');
    for (var c = 0; c < copyBtns.length; c++) {
      copyBtns[c].addEventListener('click', function (ev) {
        var btn = ev.currentTarget;
        var target = document.getElementById(btn.getAttribute('data-copy-target'));
        if (!target || !navigator.clipboard) return;
        navigator.clipboard.writeText(target.textContent.trim()).then(function () {
          btn.textContent = t('common.copied');
          setTimeout(function () {
            btn.textContent = t('common.copy');
          }, 1800);
        });
      });
    }
  }

  bindEvents();
  applyI18n();
  hydrateFromGitHub();
})();
