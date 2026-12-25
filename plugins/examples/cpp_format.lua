-- C/C++ brace-based auto-indenter plugin (matching Notepad-- v3.9.3 Lua cpp formatter)
function plugin_info()
    return {
        id = "cpp_format",
        name = "C/C++ Formatter",
        version = "1.0.0",
        author = "Notepad-- RS",
        comment = "Auto-indent C/C++/Rust/Java/JS brace blocks cleanly",
        actions = {
            { id = "indent_4", label = "Format Brace Indent (4 spaces)" },
            { id = "indent_2", label = "Format Brace Indent (2 spaces)" }
        }
    }
end

function run(ndd, action_id)
    local step = (action_id == "indent_2") and "  " or "    "
    local text = ndd.get_text()
    local depth = 0
    local out = {}

    for line in (text .. "\n"):gmatch("(.-)\n") do
        local trimmed = line:match("^%s*(.-)%s*$")
        if trimmed == "" then
            table.insert(out, "")
        else
            local starts_close = trimmed:sub(1, 1) == "}" or trimmed:sub(1, 1) == "]"
            if starts_close and depth > 0 then
                depth = depth - 1
            end
            table.insert(out, string.rep(step, depth) .. trimmed)
            local opens = 0
            local closes = 0
            for c in trimmed:gmatch("[{}]") do
                if c == "{" then opens = opens + 1
                elseif c == "}" then closes = closes + 1
                end
            end
            if starts_close then
                closes = math.max(0, closes - 1)
            end
            depth = math.max(0, depth + opens - closes)
        end
    end

    ndd.set_text(table.concat(out, "\n"))
    ndd.notify("Formatted " .. tostring(#out) .. " lines")
end
