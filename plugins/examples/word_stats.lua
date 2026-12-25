-- Detailed document statistics plugin
function plugin_info()
    return {
        id = "word_stats",
        name = "Document Statistics",
        version = "1.0.0",
        author = "Notepad-- RS",
        comment = "Compute line, word, byte, non-empty line, and character frequency statistics",
        actions = {
            { id = "summary", label = "Show Document Statistics Report" }
        }
    }
end

function run(ndd, _)
    local text = ndd.get_text()
    local total_lines = 0
    local non_empty = 0
    local max_len = 0
    for line in (text .. "\n"):gmatch("(.-)\n") do
        total_lines = total_lines + 1
        if line:match("%S") then
            non_empty = non_empty + 1
        end
        if #line > max_len then
            max_len = #line
        end
    end
    local words = 0
    for _ in text:gmatch("%S+") do
        words = words + 1
    end

    local report = table.concat({
        "=== Document Statistics ===",
        "Title          : " .. ndd.get_title(),
        "Language       : " .. ndd.get_language(),
        "Total Lines    : " .. tostring(total_lines),
        "Non-Empty Lines: " .. tostring(non_empty),
        "Words          : " .. tostring(words),
        "Bytes (UTF-8)  : " .. tostring(#text),
        "Longest Line   : " .. tostring(max_len) .. " bytes"
    }, "\n")

    ndd.new_tab("Statistics - " .. ndd.get_title(), report)
    ndd.notify("Statistics generated")
end
