//! Integration tests validating all bundled example Lua plugins under `plugins/examples/`.

use ndd_core::Document;
use ndd_plugin::PluginManager;
use std::path::PathBuf;

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("plugins/examples")
}

#[test]
fn all_bundled_lua_plugins_discover_and_execute() {
    let dir = examples_dir();
    let mgr = PluginManager::new(vec![dir]);
    assert!(
        mgr.plugins.len() >= 4,
        "expected at least 4 bundled Lua plugins, found {}",
        mgr.plugins.len()
    );

    // 1. cpp_format.lua
    let mut cpp_doc = Document::from_text(
        "demo.cpp",
        "int main() {\nint x = 1;\nif (x) {\nx++;\n}\n}",
        "cpp",
    );
    let out = mgr
        .run_action("cpp_format", "indent_4", &mut cpp_doc)
        .unwrap();
    assert!(out.modified_document);
    assert!(cpp_doc.text().contains("    int x = 1;"));
    assert!(cpp_doc.text().contains("        x++;"));

    // 2. line_filter.lua
    let mut log_doc = Document::from_text(
        "app.log",
        "INFO boot\nERROR disk full\nWARN high mem\nINFO ok",
        "txt",
    );
    let out = mgr
        .run_action("line_filter", "extract_errors", &mut log_doc)
        .unwrap();
    assert_eq!(out.new_tabs.len(), 1);
    assert!(out.new_tabs[0].1.contains("ERROR disk full"));
    assert!(out.new_tabs[0].1.contains("WARN high mem"));
    assert!(!out.new_tabs[0].1.contains("INFO boot"));

    // 3. word_stats.lua
    let mut stats_doc = Document::from_text("note.txt", "hello rust notepad\nsecond line", "txt");
    let out = mgr
        .run_action("word_stats", "summary", &mut stats_doc)
        .unwrap();
    assert_eq!(out.new_tabs.len(), 1);
    assert!(out.new_tabs[0].1.contains("Total Lines    : 2"));
    assert!(out.new_tabs[0].1.contains("Words          : 5"));

    // 4. table_helper.lua
    let mut csv_doc = Document::from_text("data.csv", "Name,Lang,Speed\nNddRS,Rust,Fast", "txt");
    let out = mgr
        .run_action("table_helper", "csv_to_md", &mut csv_doc)
        .unwrap();
    assert_eq!(out.new_tabs.len(), 1);
    assert!(out.new_tabs[0].1.contains("| Name | Lang | Speed |"));
    assert!(out.new_tabs[0].1.contains("| --- | --- | --- |"));
    assert!(out.new_tabs[0].1.contains("| NddRS | Rust | Fast |"));
}
