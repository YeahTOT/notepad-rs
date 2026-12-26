# Changelog

All notable changes to **NotepadRS** (`notepad-rs`) are documented in this file.

## [0.1.4] - 2026-12-26

### Fixed
- **Large file responsiveness after idle periods (#6, #7)**. External file checks and page reads now run in the background so slow storage does not block scrolling or clicks. The viewer keeps the previous page visible on read errors and offers a retry button. Rapid navigation displays the latest requested page.

### Performance
- Idle windows stop sending unchanged titles, and the caret stops blinking while the window is unfocused. The editor also skips rebuilding the full line map when no lines are folded.

### Maintenance
- Added eight regression tests for idle windows, scrolling and clicking after a simulated 12-hour focus gap, delayed file checks, page retries, and wakeups for scheduled work and files opened from another instance.

## [0.1.3] - 2026-12-25

### Fixed
- **CJK Selection, Search Highlight & Caret Alignment on Windows (#4, #5)**: Derive exact per-character X-offset tables (`char_x: Arc<[f32]>`) directly from `galley.rows[0].glyphs` (keyed by theme, font size, `pixels_per_point`, tab width, and visible whitespace) and align pointer hit-testing, drag/column/multi-cursor selections, search/mark highlights, brace matching, indent guides, and caret positioning so mixed CJK/ASCII lines never drift or clip half a glyph.

### Changed
- **Website & README**: Default the official website (`https://yeahtot.github.io/notepad-rs/`) to light theme and add an optional WeChat Pay token-sponsor section on both the website and repository READMEs.

### Maintenance
- **CJK Galley Alignment Regression Tests (#5)**: Added 3 unit and headless editor tests covering non-2x CJK glyph advances, tabs/visible whitespace/gapped syntax spans, zero-width characters, and headless drag selection.

## [0.1.2] - 2026-12-25

### Fixed
- **Ctrl + Mouse Wheel & Trackpad Pinch Font Zoom (#1, #3)**: Read raw `Event::MouseWheel` (with `Ctrl`/`Cmd`) and `Event::Zoom` events directly instead of relying on egui's redirected `smooth_scroll_delta`, and disable egui's global keyboard UI zoom so `Ctrl+Wheel`, `Ctrl+=`, `Ctrl+-`, and `Ctrl+0` consistently zoom the editor font size.
- **Panel Resize Edge Cursor Flicker (#2, #3)**: Switch scrollbars from floating to stable solid style (`ScrollStyle::solid()`), reserve a 4px `CentralPanel` buffer margin along adjacent resizable panel edges, and prevent the editor canvas from overwriting active resize cursors (`ResizeVertical`/`ResizeHorizontal`).

### Performance
- **Virtualized Search Results Dock (#3)**: Render the bottom search results panel with `ScrollArea::both().show_rows` and single-line `TextWrapMode::Extend`, eliminating resize lag and layout jumps even with tens of thousands of search matches.

### Maintenance
- **Rust 1.95+ Clippy Compatibility & Regression Tests (#3)**: Add explicit `f32` type suffixes for `Stroke::new` literals across `ndd-app` and add headless regression tests for `Ctrl+Wheel`/pinch zoom and resize-edge cursor stability.

## [0.1.1] - 2026-12-25

### Added
- **Cross-Platform Auto-Updater**: Silent startup GitHub Releases check (12-hour interval, configurable & toggleable OFF in **Preferences → Software Updates**, update banner, and Update dialog), manual **Help → Check for Updates...**, live progress bar & cancellation, strict `SHA256SUMS.txt` integrity verification, skip-version memory, and one-click installer launch.
- **Official Product Website**: Responsive bilingual (ZH/EN) static landing page deployed to GitHub Pages (`https://yeahtot.github.io/notepad-rs/`) with OS auto-detection and live GitHub Releases synchronization.
- **Windows Embedded PE Icon**: Pure-Rust `build.rs` embeds multi-resolution (16–256px) anti-aliased Win32 `RT_ICON` / `RT_GROUP_ICON` resources directly into `notepad-rs.exe`, plus explicit `notepad-rs.ico` binding in Inno Setup shortcuts and Explorer context menus.

### Changed
- Unified application display name to **NotepadRS** across UI chrome, dialogs, i18n, and installers.

## [0.1.0] - 2026-12-25

### Added
- **Workspace Architecture**: Clean 10-crate Rust workspace (`ndd-core`, `ndd-search`, `ndd-syntax`, `ndd-bigfile`, `ndd-hex`, `ndd-diff`, `ndd-tools`, `ndd-plugin`, `ndd-config`, `ndd-app`).
- **Core Text Editor (`ndd-core` & `ndd-app`)**:
  - `ropey::Rope`-backed virtualized editor canvas with CJK/Monospace auto font loading.
  - Line numbers, bookmark gutter (10 bookmark operations), line change-history bars, multi-level code folding (`Alt+1..8` / `Alt+Shift+1..8`), indent guides, visible whitespace/EOL badges, bracket matching, smart word highlighting, 5-color mark styles, clickable URLs, and `tail -f` live file monitoring.
  - Complete Edit suite: 6 blank operations, 8 case conversions, 15 line operations, line/block commenting, rectangular column selection, Column Block Editor (`Alt+X`), JSON/XML/JS formatters & minifiers, and Macro Recorder/Multi-Run/Save.
  - Full encoding detection & conversion (12 encodings) and EOL conversion (`CRLF` / `LF` / `CR`).
- **Search & Replace (`ndd-search`)**:
  - 4-tab floating window (Find / Replace / Find in Files / Mark) supporting Normal, Extended, and Regex (`$1` capture replacement) modes.
  - Rayon parallel Directory Search & Replace with skip dirs, extension/regex filters, binary/hidden skip, and size limits.
  - Multi-keyword Batch Find / Replace / Mark with import/export and swap.
- **Syntax & Themes (`ndd-syntax`)**:
  - 65+ languages matching Notepad--'s A–Z language menu, custom extension bindings, and user-defined languages.
  - All 18 Notepad-- built-in themes with live preview and TOML import/export.
- **Big Files & Hex (`ndd-bigfile`, `ndd-hex`)**:
  - Tiered file open modes (Normal, 1 MB `mmap` block-indexed, Super-Big streaming, Huge-Line chunked, Hex).
  - Big File streaming encoding converter & regex replacer + Universal Text Processor (18+ transforms).
  - Interactive 16-byte Hex + ASCII editor with byte-level patching, undo/redo, search, and binary range comparison.
- **Compare Suite (`ndd-diff`)**:
  - Side-by-side File Compare with inline character-level highlights, Left ↔ Right hunk sync, compare rules, paste-to-compare, and visual diff minimap.
  - Recursive Directory Compare with filename regex filter, status filters, copy sync, and unique-file deletion.
- **Tools, Plugins & Config (`ndd-tools`, `ndd-plugin`, `ndd-config`)**:
  - MD4/MD5/SHA-1/SHA-256/SHA3-256/Keccak-256 calculator, Base64/URL tool, Batch Encoding Converter, Batch File Renamer with preview, and Live Markdown Preview.
  - Embedded Lua 5.4 plugin runtime (`mlua`) with Plugin Manager, scratch Lua console, and 4 bundled example plugins.
  - TOML config persistence, session/crash recovery, 45+ customizable shortcuts with conflict checks, and Chinese / English / Russian i18n.
