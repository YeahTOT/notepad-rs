//! Embedded Lua 5.4 plugin engine for Notepad-- RS.
//! Plugins are `.lua` scripts exposing `plugin_info()` and `run(ndd, action_id)`,
//! giving full safe access to the active document, selection, lines, cursor,
//! notifications, and new tab creation.

use mlua::{Lua, Table};
use ndd_core::Document;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Lua runtime error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("Plugin not found: {0}")]
    NotFound(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginActionMeta {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub comment: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub actions: Vec<PluginActionMeta>,
}

/// Side-effects returned to the editor host after executing a plugin action.
#[derive(Debug, Default, Clone)]
pub struct PluginRunOutcome {
    pub notifications: Vec<String>,
    pub new_tabs: Vec<(String, String)>,
    pub modified_document: bool,
}

#[derive(Default)]
struct HostSharedState {
    text: String,
    selection: String,
    sel_start: usize,
    sel_end: usize,
    cursor_line: usize,
    cursor_col: usize,
    language: String,
    title: String,
    text_changed: bool,
    selection_replaced: Option<String>,
    notifications: Vec<String>,
    new_tabs: Vec<(String, String)>,
}

/// Manages discovery, metadata, enablement, and safe execution of Lua plugins.
#[derive(Debug, Default, Clone)]
pub struct PluginManager {
    pub plugin_dirs: Vec<PathBuf>,
    pub plugins: Vec<PluginMeta>,
}

impl PluginManager {
    pub fn new(plugin_dirs: Vec<PathBuf>) -> Self {
        let mut mgr = Self {
            plugin_dirs,
            plugins: Vec::new(),
        };
        mgr.reload();
        mgr
    }

    /// Scan all configured plugin directories for `.lua` scripts and read their metadata.
    pub fn reload(&mut self) {
        let disabled_ids: std::collections::HashSet<String> = self
            .plugins
            .iter()
            .filter(|p| !p.enabled)
            .map(|p| p.id.clone())
            .collect();
        self.plugins.clear();

        let mut seen = std::collections::HashSet::new();
        for dir in &self.plugin_dirs {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("lua"))
                .collect();
            paths.sort();

            for path in paths {
                if let Ok(mut meta) = inspect_lua_plugin(&path) {
                    if seen.insert(meta.id.clone()) {
                        if disabled_ids.contains(&meta.id) {
                            meta.enabled = false;
                        }
                        self.plugins.push(meta);
                    }
                }
            }
        }
    }

    /// Run a plugin action against `doc`, applying document mutations as a single undoable edit.
    pub fn run_action(
        &self,
        plugin_id: &str,
        action_id: &str,
        doc: &mut Document,
    ) -> Result<PluginRunOutcome, PluginError> {
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.id == plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        let script = fs::read_to_string(&plugin.path)?;
        run_lua_script(&script, action_id, doc)
    }

    /// Run an ad-hoc Lua script directly against `doc` (used for scratch Lua scripting).
    pub fn run_inline_script(
        &self,
        script: &str,
        doc: &mut Document,
    ) -> Result<PluginRunOutcome, PluginError> {
        run_lua_script(script, "default", doc)
    }
}

fn inspect_lua_plugin(path: &Path) -> Result<PluginMeta, PluginError> {
    let source = fs::read_to_string(path)?;
    let lua = Lua::new();
    lua.load(&source).exec()?;

    let fallback_id = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "plugin".into());

    let mut meta = PluginMeta {
        id: fallback_id.clone(),
        name: fallback_id.clone(),
        version: "1.0.0".into(),
        author: "Community".into(),
        comment: String::new(),
        path: path.to_path_buf(),
        enabled: true,
        actions: vec![PluginActionMeta {
            id: "default".into(),
            label: format!("Run {fallback_id}"),
        }],
    };

    if let Ok(info_fn) = lua.globals().get::<mlua::Function>("plugin_info") {
        if let Ok(tbl) = info_fn.call::<Table>(()) {
            if let Ok(v) = tbl.get::<String>("id") {
                meta.id = v;
            }
            if let Ok(v) = tbl.get::<String>("name") {
                meta.name = v;
            }
            if let Ok(v) = tbl.get::<String>("version") {
                meta.version = v;
            }
            if let Ok(v) = tbl.get::<String>("author") {
                meta.author = v;
            }
            if let Ok(v) = tbl.get::<String>("comment") {
                meta.comment = v;
            }
            if let Ok(actions_tbl) = tbl.get::<Table>("actions") {
                let mut acts = Vec::new();
                for pair in actions_tbl.sequence_values::<Table>().flatten() {
                    let id = pair
                        .get::<String>("id")
                        .unwrap_or_else(|_| "default".into());
                    let label = pair.get::<String>("label").unwrap_or_else(|_| id.clone());
                    acts.push(PluginActionMeta { id, label });
                }
                if !acts.is_empty() {
                    meta.actions = acts;
                }
            }
        }
    }
    Ok(meta)
}

fn run_lua_script(
    source: &str,
    action_id: &str,
    doc: &mut Document,
) -> Result<PluginRunOutcome, PluginError> {
    let (a, b) = doc.selection.ordered();
    let sel_start = doc.pos_to_char(a);
    let sel_end = doc.pos_to_char(b);
    let shared = Arc::new(Mutex::new(HostSharedState {
        text: doc.text(),
        selection: doc.selected_text(),
        sel_start,
        sel_end,
        cursor_line: doc.selection.head.line + 1,
        cursor_col: doc.selection.head.col + 1,
        language: doc.language_id.clone(),
        title: doc.title.clone(),
        ..Default::default()
    }));

    let lua = Lua::new();
    let ndd = lua.create_table()?;

    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_text",
            lua.create_function(move |_, ()| Ok(st.lock().unwrap().text.clone()))?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "set_text",
            lua.create_function(move |_, s: String| {
                let mut g = st.lock().unwrap();
                g.text = s;
                g.text_changed = true;
                g.selection_replaced = None;
                Ok(())
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_selection",
            lua.create_function(move |_, ()| Ok(st.lock().unwrap().selection.clone()))?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "replace_selection",
            lua.create_function(move |_, s: String| {
                let mut g = st.lock().unwrap();
                g.selection_replaced = Some(s);
                Ok(())
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "line_count",
            lua.create_function(move |_, ()| {
                let g = st.lock().unwrap();
                Ok(g.text.split('\n').count())
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_line",
            lua.create_function(move |_, line_1based: usize| {
                let g = st.lock().unwrap();
                let line = g
                    .text
                    .split('\n')
                    .nth(line_1based.saturating_sub(1))
                    .unwrap_or("")
                    .to_owned();
                Ok(line)
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_cursor",
            lua.create_function(move |_, ()| {
                let g = st.lock().unwrap();
                Ok((g.cursor_line, g.cursor_col))
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_language",
            lua.create_function(move |_, ()| Ok(st.lock().unwrap().language.clone()))?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "get_title",
            lua.create_function(move |_, ()| Ok(st.lock().unwrap().title.clone()))?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "notify",
            lua.create_function(move |_, msg: String| {
                st.lock().unwrap().notifications.push(msg);
                Ok(())
            })?,
        )?;
    }
    {
        let st = Arc::clone(&shared);
        ndd.set(
            "new_tab",
            lua.create_function(move |_, (title, content): (String, String)| {
                st.lock().unwrap().new_tabs.push((title, content));
                Ok(())
            })?,
        )?;
    }

    lua.globals().set("ndd", ndd.clone())?;
    lua.load(source).exec()?;

    if let Ok(run_fn) = lua.globals().get::<mlua::Function>("run") {
        run_fn.call::<()>((ndd, action_id.to_owned()))?;
    }

    let state = shared.lock().unwrap();
    let mut modified_document = false;
    if state.text_changed {
        modified_document = doc.set_full_text(&state.text);
    } else if let Some(ref repl) = state.selection_replaced {
        modified_document = doc.replace_char_range(state.sel_start, state.sel_end, repl);
    }

    Ok(PluginRunOutcome {
        notifications: state.notifications.clone(),
        new_tabs: state.new_tabs.clone(),
        modified_document,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn discover_and_execute_lua_plugin() {
        let dir = tempdir().unwrap();
        let script = r#"
function plugin_info()
    return {
        id = "upper_demo",
        name = "Uppercase Demo",
        version = "1.0.0",
        author = "Test",
        comment = "Uppercases document",
        actions = { { id = "up", label = "To Upper" } }
    }
end
function run(ndd, action_id)
    if action_id == "up" then
        ndd.set_text(string.upper(ndd.get_text()))
        ndd.notify("Done!")
    end
end
"#;
        fs::write(dir.path().join("upper_demo.lua"), script).unwrap();

        let mgr = PluginManager::new(vec![dir.path().to_path_buf()]);
        assert_eq!(mgr.plugins.len(), 1);
        assert_eq!(mgr.plugins[0].name, "Uppercase Demo");

        let mut doc = Document::from_text("a.txt", "hello lua", "txt");
        let outcome = mgr.run_action("upper_demo", "up", &mut doc).unwrap();
        assert!(outcome.modified_document);
        assert_eq!(doc.text(), "HELLO LUA");
        assert_eq!(outcome.notifications, vec!["Done!"]);
    }
}
