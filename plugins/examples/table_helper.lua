-- CSV / Markdown Table helper plugin
function plugin_info()
    return {
        id = "table_helper",
        name = "CSV to Markdown Table",
        version = "1.0.0",
        author = "Notepad-- RS",
        comment = "Convert CSV text or selection into a formatted Markdown table",
        actions = {
            { id = "csv_to_md", label = "Convert CSV to Markdown Table" }
        }
    }
end

function run(ndd, _)
    local sel = ndd.get_selection()
    local src = (#sel > 0) and sel or ndd.get_text()
    local rows = {}
    for line in (src .. "\n"):gmatch("(.-)\n") do
        local trimmed = line:match("^%s*(.-)%s*$")
        if trimmed ~= "" then
            local cols = {}
            for cell in (trimmed .. ","):gmatch("(.-),") do
                table.insert(cols, cell:match("^%s*(.-)%s*$"))
            end
            table.insert(rows, cols)
        end
    end
    if #rows == 0 then
        ndd.notify("No CSV rows found")
        return
    end
    local out = {}
    table.insert(out, "| " .. table.concat(rows[1], " | ") .. " |")
    local sep = {}
    for _ = 1, #rows[1] do
        table.insert(sep, "---")
    end
    table.insert(out, "| " .. table.concat(sep, " | ") .. " |")
    for i = 2, #rows do
        table.insert(out, "| " .. table.concat(rows[i], " | ") .. " |")
    end
    local result = table.concat(out, "\n")
    if #sel > 0 then
        ndd.replace_selection(result)
    else
        ndd.new_tab("Table.md", result)
    end
    ndd.notify("Converted " .. tostring(#rows) .. " CSV rows")
end
