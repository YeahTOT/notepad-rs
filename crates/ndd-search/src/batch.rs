//! Multi-keyword Batch Find / Replace / Mark matching Notepad--'s `BatchFindReplace` tool.

use crate::engine::{find_all, replace_all_in_document, SearchError, SearchMatch, SearchOptions};
use ndd_core::{Document, MarkStyle};

#[derive(Debug, Clone)]
pub struct BatchMatch {
    pub keyword: String,
    pub matches: Vec<SearchMatch>,
}

/// Split whitespace/newline-separated keywords just like Notepad--'s BatchFindReplace.
pub fn parse_keywords(input: &str) -> Vec<String> {
    input
        .split_whitespace()
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Find occurrences of every keyword in `text`.
pub fn batch_find(
    text: &str,
    keywords: &[String],
    match_case: bool,
) -> Result<Vec<BatchMatch>, SearchError> {
    let mut results = Vec::new();
    for kw in keywords {
        if kw.is_empty() {
            continue;
        }
        let opts = SearchOptions {
            query: kw.clone(),
            match_case,
            ..Default::default()
        };
        let matches = find_all(text, &opts)?;
        if !matches.is_empty() {
            results.push(BatchMatch {
                keyword: kw.clone(),
                matches,
            });
        }
    }
    Ok(results)
}

/// Replace paired `find_keywords[i] -> replace_keywords[i]` sequentially inside `doc`.
pub fn batch_replace(
    doc: &mut Document,
    find_keywords: &[String],
    replace_keywords: &[String],
    match_case: bool,
) -> Result<usize, SearchError> {
    doc.begin_undo_group();
    let mut total = 0usize;
    for (i, kw) in find_keywords.iter().enumerate() {
        if kw.is_empty() {
            continue;
        }
        let repl = replace_keywords.get(i).cloned().unwrap_or_default();
        let opts = SearchOptions {
            query: kw.clone(),
            replace: repl,
            match_case,
            ..Default::default()
        };
        total += replace_all_in_document(doc, &opts)?;
    }
    doc.end_undo_group();
    Ok(total)
}

/// Mark all keywords using rotating Notepad-- mark styles `Style1..Style5`.
pub fn batch_mark(doc: &mut Document, keywords: &[String]) -> usize {
    let mut total = 0usize;
    for (idx, kw) in keywords.iter().enumerate() {
        let style = MarkStyle::USER_STYLES[idx % MarkStyle::USER_STYLES.len()];
        total += doc.mark_word_occurrences(kw, style);
    }
    total
}

/// Serialize keyword pairs as `find\treplace` lines for Export.
pub fn export_batch_pairs(find_keywords: &[String], replace_keywords: &[String]) -> String {
    let len = find_keywords.len().max(replace_keywords.len());
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let f = find_keywords.get(i).map(String::as_str).unwrap_or("");
        let r = replace_keywords.get(i).map(String::as_str).unwrap_or("");
        out.push(format!("{f}\t{r}"));
    }
    out.join("\n")
}

/// Parse `find\treplace` lines for Import.
pub fn import_batch_pairs(content: &str) -> (Vec<String>, Vec<String>) {
    let mut finds = Vec::new();
    let mut repls = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((f, r)) = trimmed.split_once('\t') {
            finds.push(f.trim().to_owned());
            repls.push(r.trim().to_owned());
        } else if let Some((f, r)) = trimmed.split_once(' ') {
            finds.push(f.trim().to_owned());
            repls.push(r.trim().to_owned());
        } else {
            finds.push(trimmed.to_owned());
            repls.push(String::new());
        }
    }
    (finds, repls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_replace_and_export_import() {
        let mut doc = Document::from_text("b.txt", "alpha beta gamma", "txt");
        let finds = vec!["alpha".into(), "gamma".into()];
        let repls = vec!["ONE".into(), "THREE".into()];
        let n = batch_replace(&mut doc, &finds, &repls, true).unwrap();
        assert_eq!(n, 2);
        assert_eq!(doc.text(), "ONE beta THREE");

        let serialized = export_batch_pairs(&finds, &repls);
        let (f2, r2) = import_batch_pairs(&serialized);
        assert_eq!(f2, finds);
        assert_eq!(r2, repls);
    }
}
