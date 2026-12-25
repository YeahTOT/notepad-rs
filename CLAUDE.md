# CLAUDE.md

Notes for coding agents working in this repository.

## Development commands

Run from the workspace root. Use current stable Rust with `rustfmt` and `clippy` installed. The build needs a native C toolchain for vendored Lua 5.4, but no separate Lua installation. Workspace tests and Clippy compile the desktop dependencies without launching the editor.

[CI](.github/workflows/ci.yml) runs Clippy and tests on Linux, Windows, and macOS. Its Ubuntu setup installs `pkg-config`, `libx11-dev`, `libxcb1-dev`, `libxkbcommon-dev`, and `libssl-dev`.

| Task | Command |
| --- | --- |
| Build the desktop binary | `cargo build -p ndd-app --bin notepad-rs` |
| Launch an optimized build | `cargo run --release --bin notepad-rs` |
| Check formatting | `cargo fmt --all -- --check` |
| Lint (warnings are errors) | `cargo clippy --workspace --all-targets -- -D warnings` |
| Test the workspace | `cargo test --workspace` |
| Run exactly one unit test | `cargo test -p ndd-bigfile --lib reader::tests::big_file_indexed_goto_and_search -- --exact` |
| Run the large-file performance tests | `cargo test --release -p ndd-bigfile --test perf_and_scale -- --nocapture` |

Pass app arguments after Cargo's `--`. The `--diff`, `--dir-diff`, and `--hex` options open GUI views, not headless commands. For a clean GUI check, append `-- --clean` to the launch command to skip loading and saving preferences and sessions; it does not disable plugins or ordinary file operations.

## Architecture

- **Desktop host:** `crates/ndd-app` builds `notepad-rs` on eframe/egui with the Glow backend. `main.rs` parses arguments and launches `NotepadApp` in `app.rs`. The app owns tabs and routes menu, shortcut, panel, and dialog actions to the tab backends. Put reusable algorithms in the library crates, not in GUI handlers.
- **Editable text and rendering:** `Document` in `ndd-core` owns the rope, selection, undo history, and revision. Text is normalized to LF internally and saved with the document's stored encoding and line ending. `editor_widget.rs` lays out the viewport over folded document lines and caches syntax spans by document revision and language. Document positions count Unicode characters; per-line syntax spans use UTF-8 byte offsets and the widget computes visual columns separately.
- **Opening files:** `ndd-app/src/actions.rs` uses `ndd-bigfile` to recommend an open mode and chooses among the `TabContent` variants defined in `tabs.rs`. Normal text uses `Document`. Large text uses a read-only `BigFileReader` (indexed mmap, streaming, or chunked huge lines); hex uses a separate byte-oriented `HexDocument`. Isolate any `unsafe` needed for memory mapping with a local `#[allow(unsafe_code)]` and a safety rationale.
- **Persistence:** `ndd-config` stores preferences in `notepad-rs/config.toml` under the OS config directory. With session restoration enabled, the app writes text-tab metadata to `session/session.json` next to the settings and saves dirty text as drafts on exit. On launch it restores them before opening CLI paths. Periodic autosave instead writes modified file-backed tabs to their own files.
- **Lua plugins:** The app discovers scripts in the per-user plugin directory and `plugins/examples` relative to the working or executable directory. `ndd-plugin` reads `plugin_info()` and runs actions against a snapshot of the active text document through the `ndd` API. A successful action can commit one undoable edit; the app handles notifications and new tabs. See [the plugin guide](docs/PLUGIN_GUIDE.md) for the API.
