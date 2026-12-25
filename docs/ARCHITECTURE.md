# Notepad-- RS Architecture

Notepad-- RS is structured as a modular Cargo workspace of 10 crates so every editing, search, diff, big-file, hex, syntax, plugin, and configuration subsystem can be tested, benchmarked, and reused independently of the GUI layer.

```mermaid
flowchart LR
  App["ndd-app (eframe/egui GUI + Virtualized Editor)"] --> Core["ndd-core (Rope, Undo, Encodings, Transforms, Macros)"]
  App --> Search["ndd-search (Find/Replace, Rayon DirSearch, Batch)"]
  App --> Syntax["ndd-syntax (65+ Languages, 18 Themes, Folding)"]
  App --> Big["ndd-bigfile (mmap Indexed, Streaming, Universal Proc)"]
  App --> Hex["ndd-hex (Paginated mmap Hex Editor & BinDiff)"]
  App --> Diff["ndd-diff (File Diff + Inline + Recursive Dir Diff)"]
  App --> Tools["ndd-tools (Hash, Base64/URL, Batch Encode/Rename, MD)"]
  App --> Plugin["ndd-plugin (Embedded Lua 5.4 Runtime)"]
  App --> Config["ndd-config (TOML Settings, Session, Shortcuts, i18n)"]

  Search --> Core
  Syntax --> Core
  Big --> Core
  Diff --> Core
  Tools --> Core
  Plugin --> Core
  Config --> Core
  Config --> Syntax
```

## Performance Design

1. **O(log N) Text Storage (`ropey::Rope`)**: All editable documents store UTF-8 text in a B-tree rope normalized to `\n`, allowing microsecond edits in the middle of 100,000-line files while preserving original `CRLF`/`LF`/`CR` line endings and character encodings on save.
2. **Viewport Virtualization**: The custom editor widget (`crates/ndd-app/src/editor_widget.rs`) calculates the visible row range from the scroll viewport and lays out only the ~40–60 visible lines per frame, caching per-line syntax spans keyed on `(doc.revision(), language_id)`.
3. **Tiered Big-File Engine (`crates/ndd-bigfile`)**:
   - `<= 100 MB`: Normal editable mode (auto-disables syntax highlighting & wrap above 40 MB).
   - `100 MB – 8 GB`: `memmap2` read-only indexed mode building 1 MB newline-aligned `BlockIndex` entries for `O(log B)` goto-line and streaming search without materializing the file in heap memory.
   - `> 8 GB`: Zero-scan streaming page mode with arbitrary byte-offset navigation.
   - Single huge line (`> 64 KB` without newline): Automatic fixed-width chunk slicing so minified JSON/SQL files remain responsive.
4. **Overlay Patch Hex Editing (`crates/ndd-hex`)**: Large binary files (>1 MB) remain memory-mapped while edits are stored in a `BTreeMap<u64, u8>` overlay with full undo/redo and atomic/in-place flush on save.
5. **Parallel Directory Search (`crates/ndd-search`)**: Directory scanning filters hidden/binary/size-exceeded entries upfront and parallelizes file decoding and regex matching across CPU cores with `rayon`.
