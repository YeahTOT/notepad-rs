-- Conditional Lua line filter plugin (matching Notepad-- v3.9.3 Lua line filter)
function plugin_info()
    return {
        id = "line_filter",
        name = "Line Filter Tools",
        version = "1.0.0",
        author = "Notepad-- RS",
        comment = "Extract non-empty, comment, or error/warn log lines into a new tab",
        actions = {
            { id = "extract_errors", label = "Extract ERROR/WARN Lines to New Tab" },
            { id = "strip_comments", label = "Remove // and # Comment Lines" },
            { id = "number_lines", label = "Prefix All Lines with Line Numbers" }
        }
    }
end

function run(ndd, action_id)
    local text = ndd.get_text()
    local lines = {}
    for line in (text .. "\n"):gmatch("(.-)\n") do
        table.insert(lines, line)
    end

    if action_id == "extract_errors" then
        local hits = {}
        for i, line in ipairs(lines) do
            local up = string.upper(line)
            if up:find("ERROR", 1, true) or up:find("WARN", 1, true) or up:find("FATAL", 1, true) then
                table.insert(hits, string.format("L%d: %s", i, line))
            end
        end
        ndd.new_tab("Filtered_Errors.log", table.concat(hits, "\n"))
        ndd.notify("Extracted " .. tostring(#hits) .. " matching lines")
    elseif action_id == "strip_comments" then
        local kept = {}
        for _, line in ipairs(lines) do
            local t = line:match("^%s*(.-)$")
            if not (t:sub(1, 2) == "//" or t:sub(1, 1) == "#") then
                table.insert(kept, line)
            end
        end
        ndd.set_text(table.concat(kept, "\n"))
        ndd.notify("Removed comment lines (" .. tostring(#lines - #kept) .. " removed)")
    elseif action_id == "number_lines" then
        local out = {}
        for i, line in ipairs(lines) do
            table.insert(out, string.format("%4d | %s", i, line))
        end
        ndd.set_text(table.concat(out, "\n"))
        ndd.notify("Numbered " .. tostring(#out) .. " lines")
    end
end
