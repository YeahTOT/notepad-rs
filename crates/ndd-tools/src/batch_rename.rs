//! Batch File Renamer matching Notepad-- `ReNameBatchWin`:
//! add/delete prefix, add/delete suffix, lowercase/uppercase filename,
//! change extension, extension filter, recursive child dir option, and dry-run preview.

use crate::ToolsError;
use std::fs;
use std::path::PathBuf;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default)]
pub struct BatchRenameOptions {
    pub root_dir: PathBuf,
    pub add_prefix: String,
    pub del_prefix: String,
    pub add_suffix: String,
    pub del_suffix: String,
    pub lower_name: bool,
    pub upper_name: bool,
    pub modify_ext_to: Option<String>,
    pub filter_exts: Vec<String>,
    pub recursive: bool,
}

#[derive(Debug, Clone)]
pub struct RenamePreview {
    pub original: PathBuf,
    pub target: PathBuf,
}

pub fn preview_batch_rename(opts: &BatchRenameOptions) -> Vec<RenamePreview> {
    let filter_exts: Vec<String> = opts
        .filter_exts
        .iter()
        .flat_map(|s| s.split([';', ',', ' ']))
        .map(|s| {
            s.trim()
                .trim_start_matches('*')
                .trim_start_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();

    let mut walker = WalkDir::new(&opts.root_dir);
    if !opts.recursive {
        walker = walker.max_depth(1);
    }

    let mut previews = Vec::new();
    for entry in walker.into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let cur_ext = path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !filter_exts.is_empty() && !filter_exts.iter().any(|f| f.eq_ignore_ascii_case(&cur_ext))
        {
            continue;
        }

        let mut stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();

        if !opts.del_prefix.is_empty() {
            if let Some(rest) = stem.strip_prefix(&opts.del_prefix) {
                stem = rest.to_owned();
            }
        }
        if !opts.del_suffix.is_empty() {
            if let Some(rest) = stem.strip_suffix(&opts.del_suffix) {
                stem = rest.to_owned();
            }
        }
        if !opts.add_prefix.is_empty() {
            stem = format!("{}{}", opts.add_prefix, stem);
        }
        if !opts.add_suffix.is_empty() {
            stem.push_str(&opts.add_suffix);
        }
        if opts.lower_name {
            stem = stem.to_lowercase();
        } else if opts.upper_name {
            stem = stem.to_uppercase();
        }

        let final_ext = match &opts.modify_ext_to {
            Some(ext) if !ext.trim().is_empty() => ext.trim().trim_start_matches('.').to_owned(),
            _ => cur_ext,
        };
        let new_name = if final_ext.is_empty() {
            stem
        } else {
            format!("{stem}.{final_ext}")
        };
        let target = path.with_file_name(new_name);
        if target != path {
            previews.push(RenamePreview {
                original: path,
                target,
            });
        }
    }
    previews.sort_by(|a, b| a.original.cmp(&b.original));
    previews
}

pub fn execute_batch_rename(previews: &[RenamePreview]) -> Result<usize, ToolsError> {
    let mut renamed = 0usize;
    for item in previews {
        if item.original.exists() && item.original != item.target {
            fs::rename(&item.original, &item.target)?;
            renamed += 1;
        }
    }
    Ok(renamed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rename_prefix_suffix_case_and_ext() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("OLD_File.TXT"), "x").unwrap();
        let opts = BatchRenameOptions {
            root_dir: dir.path().to_path_buf(),
            del_prefix: "OLD_".into(),
            add_prefix: "new_".into(),
            add_suffix: "_v2".into(),
            lower_name: true,
            modify_ext_to: Some("md".into()),
            ..Default::default()
        };
        let previews = preview_batch_rename(&opts);
        assert_eq!(previews.len(), 1);
        assert_eq!(
            previews[0].target.file_name().unwrap().to_str().unwrap(),
            "new_file_v2.md"
        );
        assert_eq!(execute_batch_rename(&previews).unwrap(), 1);
        assert!(dir.path().join("new_file_v2.md").exists());
    }
}
