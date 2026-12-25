//! Side-by-side line diff with inline character highlights, configurable Notepad--
//! compare rules (`FileCmpRuleWin`), diff hunks, and Left <-> Right chunk synchronization.

use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

/// Whitespace normalization rules matching `src/filecmprulewin.ui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WhitespaceRule {
    #[default]
    Exact,
    IgnoreLeading,
    IgnoreTrailing,
    IgnoreAll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDiffRules {
    pub whitespace: WhitespaceRule,
    pub blank_lines_participate: bool,
    pub case_sensitive: bool,
    pub similarity_threshold: f32,
}

impl Default for FileDiffRules {
    fn default() -> Self {
        Self {
            whitespace: WhitespaceRule::Exact,
            blank_lines_participate: true,
            case_sensitive: true,
            similarity_threshold: 0.4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRowKind {
    Equal,
    Modified,
    LeftOnly,
    RightOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSegment {
    pub text: String,
    pub changed: bool,
}

/// Maximum line length (bytes) for character-level inline diff; longer lines fall back to whole-line highlight.
pub const MAX_INLINE_DIFF_CHARS: usize = 4096;

#[derive(Debug, Clone)]
pub struct AlignedDiffRow {
    pub left_line_no: Option<usize>,
    pub right_line_no: Option<usize>,
    pub left_text: String,
    pub right_text: String,
    pub left_inline: Vec<InlineSegment>,
    pub right_inline: Vec<InlineSegment>,
    pub inline_computed: bool,
    pub kind: DiffRowKind,
    pub hunk_id: Option<usize>,
}

impl AlignedDiffRow {
    /// Lazily compute character-level inline highlights for `Modified` rows on first visibility.
    /// Guards against quadratic blowup on huge minified lines (> `MAX_INLINE_DIFF_CHARS`).
    pub fn ensure_inline_diff(&mut self) {
        if self.inline_computed {
            return;
        }
        self.inline_computed = true;
        if self.kind == DiffRowKind::Modified {
            if self.left_text.len() > MAX_INLINE_DIFF_CHARS
                || self.right_text.len() > MAX_INLINE_DIFF_CHARS
            {
                self.left_inline = vec![InlineSegment {
                    text: self.left_text.clone(),
                    changed: true,
                }];
                self.right_inline = vec![InlineSegment {
                    text: self.right_text.clone(),
                    changed: true,
                }];
            } else {
                let (li, ri) = inline_char_diff(&self.left_text, &self.right_text);
                self.left_inline = li;
                self.right_inline = ri;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffHunk {
    pub id: usize,
    pub start_row: usize,
    pub end_row: usize,
}

#[derive(Debug, Clone)]
pub struct FileDiffResult {
    pub rows: Vec<AlignedDiffRow>,
    pub hunks: Vec<DiffHunk>,
    pub equal_lines: usize,
    pub modified_lines: usize,
    pub left_only_lines: usize,
    pub right_only_lines: usize,
}

impl FileDiffResult {
    /// Ensure inline character diffs are computed for the visible row slice `range`.
    pub fn ensure_inline_range(&mut self, range: std::ops::Range<usize>) {
        let len = self.rows.len();
        let start = range.start.min(len);
        let end = range.end.min(len);
        for row in &mut self.rows[start..end] {
            row.ensure_inline_diff();
        }
    }
}

fn normalize_for_compare(line: &str, rules: &FileDiffRules) -> String {
    let ws = match rules.whitespace {
        WhitespaceRule::Exact => line.to_owned(),
        WhitespaceRule::IgnoreLeading => line.trim_start().to_owned(),
        WhitespaceRule::IgnoreTrailing => line.trim_end().to_owned(),
        WhitespaceRule::IgnoreAll => line.chars().filter(|c| !c.is_whitespace()).collect(),
    };
    if rules.case_sensitive {
        ws
    } else {
        ws.to_lowercase()
    }
}

fn inline_char_diff(left: &str, right: &str) -> (Vec<InlineSegment>, Vec<InlineSegment>) {
    let diff = TextDiff::from_chars(left, right);
    let mut l_segs: Vec<InlineSegment> = Vec::new();
    let mut r_segs: Vec<InlineSegment> = Vec::new();

    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                push_seg(&mut l_segs, change.value(), false);
                push_seg(&mut r_segs, change.value(), false);
            }
            ChangeTag::Delete => push_seg(&mut l_segs, change.value(), true),
            ChangeTag::Insert => push_seg(&mut r_segs, change.value(), true),
        }
    }
    (l_segs, r_segs)
}

fn push_seg(segs: &mut Vec<InlineSegment>, text: &str, changed: bool) {
    if let Some(last) = segs.last_mut() {
        if last.changed == changed {
            last.text.push_str(text);
            return;
        }
    }
    segs.push(InlineSegment {
        text: text.to_owned(),
        changed,
    });
}

/// Compute aligned side-by-side file diff with inline character highlights and hunk boundaries.
pub fn diff_texts(left_raw: &str, right_raw: &str, rules: &FileDiffRules) -> FileDiffResult {
    let left_lines: Vec<&str> = if left_raw.is_empty() {
        Vec::new()
    } else {
        left_raw
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect()
    };
    let right_lines: Vec<&str> = if right_raw.is_empty() {
        Vec::new()
    } else {
        right_raw
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect()
    };

    let left_norm: Vec<String> = left_lines
        .iter()
        .map(|l| normalize_for_compare(l, rules))
        .collect();
    let right_norm: Vec<String> = right_lines
        .iter()
        .map(|l| normalize_for_compare(l, rules))
        .collect();

    let left_refs: Vec<&str> = left_norm.iter().map(String::as_str).collect();
    let right_refs: Vec<&str> = right_norm.iter().map(String::as_str).collect();
    let diff = TextDiff::from_slices(&left_refs, &right_refs);

    let mut rows = Vec::new();
    let mut hunks = Vec::new();
    let mut equal_lines = 0usize;
    let mut modified_lines = 0usize;
    let mut left_only_lines = 0usize;
    let mut right_only_lines = 0usize;

    let mut l_idx = 0usize;
    let mut r_idx = 0usize;

    for op in diff.ops() {
        match op {
            similar::DiffOp::Equal { len, .. } => {
                for _ in 0..*len {
                    let lt = left_lines[l_idx].to_owned();
                    let rt = right_lines[r_idx].to_owned();
                    rows.push(AlignedDiffRow {
                        left_line_no: Some(l_idx + 1),
                        right_line_no: Some(r_idx + 1),
                        left_inline: vec![InlineSegment {
                            text: lt.clone(),
                            changed: false,
                        }],
                        right_inline: vec![InlineSegment {
                            text: rt.clone(),
                            changed: false,
                        }],
                        inline_computed: true,
                        left_text: lt,
                        right_text: rt,
                        kind: DiffRowKind::Equal,
                        hunk_id: None,
                    });
                    l_idx += 1;
                    r_idx += 1;
                    equal_lines += 1;
                }
            }
            similar::DiffOp::Delete { old_len, .. } => {
                let hunk_id = hunks.len();
                let start_row = rows.len();
                for _ in 0..*old_len {
                    let lt = left_lines[l_idx].to_owned();
                    let is_blank_ignored = !rules.blank_lines_participate && lt.trim().is_empty();
                    let kind = if is_blank_ignored {
                        equal_lines += 1;
                        DiffRowKind::Equal
                    } else {
                        left_only_lines += 1;
                        DiffRowKind::LeftOnly
                    };
                    rows.push(AlignedDiffRow {
                        left_line_no: Some(l_idx + 1),
                        right_line_no: None,
                        left_inline: vec![InlineSegment {
                            text: lt.clone(),
                            changed: kind != DiffRowKind::Equal,
                        }],
                        right_inline: Vec::new(),
                        inline_computed: true,
                        left_text: lt,
                        right_text: String::new(),
                        kind,
                        hunk_id: if kind == DiffRowKind::Equal {
                            None
                        } else {
                            Some(hunk_id)
                        },
                    });
                    l_idx += 1;
                }
                if rows.len() > start_row && rows[start_row..].iter().any(|r| r.hunk_id.is_some()) {
                    hunks.push(DiffHunk {
                        id: hunk_id,
                        start_row,
                        end_row: rows.len(),
                    });
                }
            }
            similar::DiffOp::Insert { new_len, .. } => {
                let hunk_id = hunks.len();
                let start_row = rows.len();
                for _ in 0..*new_len {
                    let rt = right_lines[r_idx].to_owned();
                    let is_blank_ignored = !rules.blank_lines_participate && rt.trim().is_empty();
                    let kind = if is_blank_ignored {
                        equal_lines += 1;
                        DiffRowKind::Equal
                    } else {
                        right_only_lines += 1;
                        DiffRowKind::RightOnly
                    };
                    rows.push(AlignedDiffRow {
                        left_line_no: None,
                        right_line_no: Some(r_idx + 1),
                        left_inline: Vec::new(),
                        right_inline: vec![InlineSegment {
                            text: rt.clone(),
                            changed: kind != DiffRowKind::Equal,
                        }],
                        inline_computed: true,
                        left_text: String::new(),
                        right_text: rt,
                        kind,
                        hunk_id: if kind == DiffRowKind::Equal {
                            None
                        } else {
                            Some(hunk_id)
                        },
                    });
                    r_idx += 1;
                }
                if rows.len() > start_row && rows[start_row..].iter().any(|r| r.hunk_id.is_some()) {
                    hunks.push(DiffHunk {
                        id: hunk_id,
                        start_row,
                        end_row: rows.len(),
                    });
                }
            }
            similar::DiffOp::Replace {
                old_len, new_len, ..
            } => {
                let hunk_id = hunks.len();
                let start_row = rows.len();
                let paired = (*old_len).min(*new_len);
                for _ in 0..paired {
                    let lt = left_lines[l_idx].to_owned();
                    let rt = right_lines[r_idx].to_owned();
                    rows.push(AlignedDiffRow {
                        left_line_no: Some(l_idx + 1),
                        right_line_no: Some(r_idx + 1),
                        left_text: lt,
                        right_text: rt,
                        // Lazily computed on first visible render via `ensure_inline_diff()`.
                        left_inline: Vec::new(),
                        right_inline: Vec::new(),
                        inline_computed: false,
                        kind: DiffRowKind::Modified,
                        hunk_id: Some(hunk_id),
                    });
                    l_idx += 1;
                    r_idx += 1;
                    modified_lines += 1;
                }
                for _ in paired..*old_len {
                    let lt = left_lines[l_idx].to_owned();
                    rows.push(AlignedDiffRow {
                        left_line_no: Some(l_idx + 1),
                        right_line_no: None,
                        left_inline: vec![InlineSegment {
                            text: lt.clone(),
                            changed: true,
                        }],
                        right_inline: Vec::new(),
                        inline_computed: true,
                        left_text: lt,
                        right_text: String::new(),
                        kind: DiffRowKind::LeftOnly,
                        hunk_id: Some(hunk_id),
                    });
                    l_idx += 1;
                    left_only_lines += 1;
                }
                for _ in paired..*new_len {
                    let rt = right_lines[r_idx].to_owned();
                    rows.push(AlignedDiffRow {
                        left_line_no: None,
                        right_line_no: Some(r_idx + 1),
                        left_inline: Vec::new(),
                        right_inline: vec![InlineSegment {
                            text: rt.clone(),
                            changed: true,
                        }],
                        inline_computed: true,
                        left_text: String::new(),
                        right_text: rt,
                        kind: DiffRowKind::RightOnly,
                        hunk_id: Some(hunk_id),
                    });
                    r_idx += 1;
                    right_only_lines += 1;
                }
                hunks.push(DiffHunk {
                    id: hunk_id,
                    start_row,
                    end_row: rows.len(),
                });
            }
        }
    }

    FileDiffResult {
        rows,
        hunks,
        equal_lines,
        modified_lines,
        left_only_lines,
        right_only_lines,
    }
}

/// Apply hunk `hunk_id` from Left to Right, producing updated right-side text.
pub fn sync_hunk_left_to_right(diff: &FileDiffResult, hunk_id: usize) -> String {
    let mut out = Vec::new();
    for row in &diff.rows {
        if row.hunk_id == Some(hunk_id) {
            if row.left_line_no.is_some() {
                out.push(row.left_text.as_str());
            }
        } else if row.right_line_no.is_some() {
            out.push(row.right_text.as_str());
        }
    }
    out.join("\n")
}

/// Apply hunk `hunk_id` from Right to Left, producing updated left-side text.
pub fn sync_hunk_right_to_left(diff: &FileDiffResult, hunk_id: usize) -> String {
    let mut out = Vec::new();
    for row in &diff.rows {
        if row.hunk_id == Some(hunk_id) {
            if row.right_line_no.is_some() {
                out.push(row.right_text.as_str());
            }
        } else if row.left_line_no.is_some() {
            out.push(row.left_text.as_str());
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_inline_and_hunk_sync() {
        let left = "line1\nhello world\nonly left\nline4";
        let right = "line1\nhello rust\nline4";
        let res = diff_texts(left, right, &FileDiffRules::default());
        assert_eq!(res.equal_lines, 2);
        assert_eq!(res.modified_lines, 1);
        assert_eq!(res.left_only_lines, 1);
        assert_eq!(res.hunks.len(), 1);

        let synced_right = sync_hunk_left_to_right(&res, 0);
        assert_eq!(synced_right, left);

        let synced_left = sync_hunk_right_to_left(&res, 0);
        assert_eq!(synced_left, right);
    }

    #[test]
    fn whitespace_ignore_rules() {
        let left = "  foo\nbar  ";
        let right = "foo\nbar";
        let rules = FileDiffRules {
            whitespace: WhitespaceRule::IgnoreAll,
            ..Default::default()
        };
        let res = diff_texts(left, right, &rules);
        assert_eq!(res.hunks.len(), 0);
        assert_eq!(res.equal_lines, 2);
    }

    #[test]
    fn lazy_inline_diff_and_long_line_guard() {
        let mut res = diff_texts("hello world", "hello rust", &FileDiffRules::default());
        assert_eq!(res.rows.len(), 1);
        assert!(!res.rows[0].inline_computed);
        assert!(res.rows[0].left_inline.is_empty());

        res.ensure_inline_range(0..1);
        assert!(res.rows[0].inline_computed);
        assert!(res.rows[0]
            .left_inline
            .iter()
            .any(|s| !s.changed && s.text.contains("hello")));
        assert!(res.rows[0].left_inline.iter().any(|s| s.changed));

        // Guard > MAX_INLINE_DIFF_CHARS falls back cleanly in O(1)
        let huge_a = "a".repeat(MAX_INLINE_DIFF_CHARS + 100);
        let huge_b = "b".repeat(MAX_INLINE_DIFF_CHARS + 100);
        let mut huge_res = diff_texts(&huge_a, &huge_b, &FileDiffRules::default());
        huge_res.ensure_inline_range(0..1);
        assert!(huge_res.rows[0].inline_computed);
        assert_eq!(huge_res.rows[0].left_inline.len(), 1);
        assert!(huge_res.rows[0].left_inline[0].changed);
    }
}
