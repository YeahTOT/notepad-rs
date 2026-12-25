//! Markdown AST converter producing structured render blocks for live Markdown preview.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    CodeBlock {
        language: String,
        code: String,
    },
    BlockQuote(String),
    ListItem {
        ordered: bool,
        index: usize,
        text: String,
    },
    HorizontalRule,
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MarkdownBlock> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(input, opts);
    let mut blocks = Vec::new();
    let mut buf = String::new();
    let mut heading_level: Option<u8> = None;
    let mut in_code_lang: Option<String> = None;
    let mut in_quote = false;
    let mut list_ordered_stack: Vec<(bool, usize)> = Vec::new();
    let mut in_list_item = false;
    let mut in_table = false;
    let mut in_table_head = false;
    let mut cur_headers: Vec<String> = Vec::new();
    let mut cur_rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_cell = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                buf.clear();
                heading_level = Some(level as u8);
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = heading_level.take() {
                    blocks.push(MarkdownBlock::Heading {
                        level,
                        text: buf.trim().to_owned(),
                    });
                    buf.clear();
                }
            }
            Event::Start(Tag::Paragraph) => {
                if !in_list_item && !in_quote {
                    buf.clear();
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !in_list_item && !in_quote {
                    let t = buf.trim().to_owned();
                    if !t.is_empty() {
                        blocks.push(MarkdownBlock::Paragraph(t));
                    }
                    buf.clear();
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                buf.clear();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                in_code_lang = Some(lang);
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(language) = in_code_lang.take() {
                    blocks.push(MarkdownBlock::CodeBlock {
                        language,
                        code: buf.trim_end_matches('\n').to_owned(),
                    });
                    buf.clear();
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                buf.clear();
                in_quote = true;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                in_quote = false;
                let t = buf.trim().to_owned();
                if !t.is_empty() {
                    blocks.push(MarkdownBlock::BlockQuote(t));
                }
                buf.clear();
            }
            Event::Start(Tag::List(first)) => {
                let ordered = first.is_some();
                let start = first.unwrap_or(1) as usize;
                list_ordered_stack.push((ordered, start));
            }
            Event::End(TagEnd::List(_)) => {
                list_ordered_stack.pop();
            }
            Event::Start(Tag::Item) => {
                buf.clear();
                in_list_item = true;
            }
            Event::End(TagEnd::Item) => {
                in_list_item = false;
                let (ordered, idx) = if let Some((ord, cnt)) = list_ordered_stack.last_mut() {
                    let cur = *cnt;
                    *cnt += 1;
                    (*ord, cur)
                } else {
                    (false, 0)
                };
                blocks.push(MarkdownBlock::ListItem {
                    ordered,
                    index: idx,
                    text: buf.trim().to_owned(),
                });
                buf.clear();
            }
            Event::Start(Tag::Table(_)) => {
                in_table = true;
                cur_headers.clear();
                cur_rows.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                blocks.push(MarkdownBlock::Table {
                    headers: std::mem::take(&mut cur_headers),
                    rows: std::mem::take(&mut cur_rows),
                });
            }
            Event::Start(Tag::TableHead) => {
                in_table_head = true;
                cur_row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                in_table_head = false;
                cur_headers = std::mem::take(&mut cur_row);
            }
            Event::Start(Tag::TableRow) => {
                cur_row.clear();
            }
            Event::End(TagEnd::TableRow) => {
                if !in_table_head {
                    cur_rows.push(std::mem::take(&mut cur_row));
                }
            }
            Event::Start(Tag::TableCell) => {
                cur_cell.clear();
            }
            Event::End(TagEnd::TableCell) => {
                cur_row.push(cur_cell.trim().to_owned());
                cur_cell.clear();
            }
            Event::Rule => blocks.push(MarkdownBlock::HorizontalRule),
            Event::Text(t) | Event::Code(t) => {
                if in_table {
                    cur_cell.push_str(&t);
                } else {
                    buf.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_table {
                    cur_cell.push(' ');
                } else {
                    buf.push('\n');
                }
            }
            Event::TaskListMarker(checked) => {
                buf.push_str(if checked { "[x] " } else { "[ ] " });
            }
            _ => {}
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_headings_code_and_tables() {
        let md = "# Title\n\nHello world\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(blocks[0], MarkdownBlock::Heading { level: 1, .. }));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, MarkdownBlock::CodeBlock { .. })));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, MarkdownBlock::Table { .. })));
    }
}
