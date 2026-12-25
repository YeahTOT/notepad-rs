# Lua Plugin Development Guide

Notepad-- RS embeds a **Lua 5.4** runtime (`mlua`) so users and contributors can extend the editor with cross-platform scripts without compiling native dynamic libraries.

## Plugin Discovery Locations

Plugins are `.lua` files loaded automatically from:
1. Per-user plugins directory:
   - Linux: `~/.config/notepad-rs/plugins/`
   - Windows: `%APPDATA%\notepad-rs\plugins\`
   - macOS: `~/Library/Application Support/notepad-rs/plugins/`
2. Bundled examples directory: `plugins/examples/`

Use **Plugins → Reload Plugins** or the **Plugin Manager** window to reload scripts at runtime without restarting the editor.

## Plugin Structure

Each `.lua` file defines `plugin_info()` and `run(ndd, action_id)`:

```lua
function plugin_info()
    return {
        id = "my_plugin",
        name = "My Custom Plugin",
        version = "1.0.0",
        author = "Your Name",
        comment = "Brief description shown in Plugin Manager",
        actions = {
            { id = "action_a", label = "Do Action A" },
            { id = "action_b", label = "Do Action B" }
        }
    }
end

function run(ndd, action_id)
    if action_id == "action_a" then
        local text = ndd.get_text()
        ndd.set_text(string.upper(text))
        ndd.notify("Converted document to uppercase!")
    end
end
```

## Host `ndd` API Reference

| Function | Description |
| :--- | :--- |
| `ndd.get_text() -> string` | Returns the full UTF-8 text of the active document |
| `ndd.set_text(s)` | Replaces the active document text as a single undoable edit |
| `ndd.get_selection() -> string` | Returns the currently selected text (empty string if none) |
| `ndd.replace_selection(s)` | Replaces the current selection (or inserts at caret) |
| `ndd.line_count() -> integer` | Returns total line count of the active document |
| `ndd.get_line(n) -> string` | Returns the 1-based line `n` without trailing newline |
| `ndd.get_cursor() -> (line, col)` | Returns current 1-based `(line, col)` caret position |
| `ndd.get_language() -> string` | Returns the active language identifier (e.g. `"rust"`, `"cpp"`) |
| `ndd.get_title() -> string` | Returns the active document tab title |
| `ndd.notify(msg)` | Displays a status bar toast notification |
| `ndd.new_tab(title, content)` | Opens a new document tab populated with `content` |

## Bundled Examples

See `plugins/examples/`:
- `cpp_format.lua`: Brace-based auto-indenter (2 or 4 spaces)
- `line_filter.lua`: Extract `ERROR`/`WARN` lines, strip comments, or number lines
- `word_stats.lua`: Generate line/word/byte statistics in a new tab
- `table_helper.lua`: Convert CSV text or selection into a Markdown table
