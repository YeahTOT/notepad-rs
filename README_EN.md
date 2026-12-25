# NotepadRS (`notepad-rs`)

[简体中文](README.md) | [English](README_EN.md)

A 100% Rust, cross-platform, high-performance, open-source text and code editor delivering 1:1 feature parity with [cxasm/notepad--](https://github.com/cxasm/notepad--), licensed under **GPL-3.0-or-later**.

---

## Screenshots

| Light Editor + Folder Explorer | Monokai Side-by-Side File Compare | Deep Black Hex Editor |
| :---: | :---: | :---: |
| ![Editor Light](docs/screenshots/editor_light.png) | ![File Compare Monokai](docs/screenshots/compare_monokai.png) | ![Hex Editor](docs/screenshots/hex_deepblack.png) |

---

## Key Features

- **Pure-Rust Cross-Platform GUI**: Built with `eframe` / `egui` (OpenGL), zero Qt / GTK / Electron runtime dependencies, automatic CJK + Monospace font discovery, and Chinese / English / Russian UI localization.
- **High-Performance Virtualized Code Editor**: Backed by `ropey::Rope`, rendering only visible viewport lines at 60 FPS with line numbers, bookmarks gutter, modified-line change bars, multi-level code folding (`Alt+1..8`), indent guides, visible whitespace/EOL badges, bracket matching, clickable URLs, and 5-color mark styles.
- **Complete Text Editing Suite**: Unlimited grouped undo/redo, 6 blank-character operations, 8 case conversions, 15 line operations, line/block commenting (`Ctrl+Q`, `Ctrl+K`), rectangular column selection (`Alt+Drag`), and Column Block Editor (`Alt+X`, text or decimal/hex/octal/binary sequences).
- **Search, Replace, Directory Search & Batch Find**: 4-tab floating window (Find / Replace / Find in Files / Mark) supporting Normal, Extended (`\n`, `\r`, `\t`, `\0`, `\xHH`), and Regex (`$1` capture replacement), Rayon parallel directory search/replace with glob/regex/size/binary filters, plus Multi-Keyword Batch Find/Replace with import/export.
- **Big-File & Universal Text Processor**: Tiered file opening (Normal, 1 MB block-indexed `mmap`, Super-Big streaming, Huge-Line chunked), `O(log B)` goto-line, streaming encoding converter & regex replacer, and Universal Text Processor with 18+ batch transforms.
- **Binary / Hex Editor**: Full-load (<1 MB) and paginated `mmap` (>1 MB) hex+ASCII grid with arbitrary offset jump, hex/ASCII search, byte-level editing with undo/redo, and in-place save.
- **Built-in Compare Suite**: Side-by-side File Diff (inline char diff, whitespace/case/blank rules, Left ↔ Right hunk sync, visual diff overview minimap, paste-to-compare), Recursive Directory Diff (regex filter, copy sync, delete unique files), and Binary Range Diff.
- **65+ Languages & 18 Built-in Themes**: Full A–Z language catalog, user-defined languages, custom file extension bindings, and all 18 Notepad-- light & dark themes with TOML import/export.
- **Macros, Embedded Lua 5.4 Plugins & Utilities**: Macro record/replay/multi-run/save, Lua 5.4 plugin manager + scratch console + 4 bundled plugins, MD4/MD5/SHA-1/SHA-256/SHA3-256/Keccak-256 hash calculator, Base64/URL tool, JSON/XML/JS formatter & minifier, Batch Encoding Converter, Batch File Renamer with preview, Live Markdown Preview, `Tail -f` monitoring, Customizable Shortcut Manager (45+ shortcuts), and Session Recovery.

---

## Quick Start

```bash
# Build & launch
cargo run --release --bin notepad-rs

# Launch CLI utilities directly
cargo run --release --bin notepad-rs -- src/main.rs --line 20 --theme monokai
cargo run --release --bin notepad-rs -- --diff old.rs new.rs
cargo run --release --bin notepad-rs -- --dir-diff dir_left dir_right
cargo run --release --bin notepad-rs -- --hex binary.elf

# Verify formatting, lints, and all tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --release --workspace
```

---

## Packaging & Automated Releases (Ubuntu / Windows / macOS)

Tri-platform packaging scripts live under `packaging/`, wired to `.github/workflows/release.yml` (triggered on `v*` tags or manual `workflow_dispatch`) and `.github/workflows/ci.yml`:

- **Ubuntu (x86_64)**: `.deb` installer (with `.desktop` entry, icon, MIME associations, and bundled plugins) + `.tar.gz` portable archive via `./packaging/linux/package-deb.sh`
- **Windows (x64)**: Inno Setup `.exe` installer (with optional Explorer right-click menu) + portable `.zip` via `.\packaging\windows\package-windows.ps1`
- **macOS (Apple Silicon arm64 & Intel x64)**: `.app` bundle + Retina `.icns` + `.dmg` disk image via `./packaging/macos/package-macos.sh`

---

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [Lua Plugin Development Guide](docs/PLUGIN_GUIDE.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## License

GNU General Public License v3.0 or later ([LICENSE](LICENSE)).

---

## Sponsor · Fuel Some Tokens

**NotepadRS** is 100% free and open source under GPL-3.0 — no ads, no bloat. Building and maintaining a cross-platform Rust editor, fixing community issues, and keeping releases polished takes both time and a steady stream of **AI coding tokens**.

If NotepadRS saves you time when editing code, inspecting huge logs, or comparing files, feel free to sponsor a few tokens via WeChat Pay below to keep the momentum going. Starring the repo, reporting issues, or opening PRs is equally appreciated!

<div align="center">
  <img src="site/wechat-pay.jpg" alt="WeChat Pay QR - Sponsor NotepadRS" width="240" />
  <br />
  <sub>Scan with WeChat Pay · Sponsor some AI tokens (completely optional, thank you ❤️)</sub>
</div>
