//! Dockable side & bottom panels matching Notepad--:
//! - Workspace Folder Explorer Tree (Left)
//! - Open File List Panel (Left)
//! - Markdown Live Preview Split Pane (Right)
//! - Search Results Dock Panel with clickable jump-to-line (Bottom)

use crate::fonts::to_color32;
use crate::tabs::TabContent;
use egui::{CornerRadius, RichText, ScrollArea, Stroke, Ui};
use ndd_config::I18n;
use ndd_search::SearchMatch;
use ndd_syntax::Theme;
use ndd_tools::MarkdownBlock;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Search result group displayed in the bottom Search Results dock.
#[derive(Debug, Clone)]
pub struct SearchResultGroup {
    pub title: String,
    pub path: Option<PathBuf>,
    pub tab_index: Option<usize>,
    pub matches: Vec<SearchMatch>,
}

/// Actions triggered from dockable panels.
pub enum PanelAction {
    OpenFile(PathBuf),
    SelectTab(usize),
    CloseTab(usize),
    JumpToMatch {
        path: Option<PathBuf>,
        tab_index: Option<usize>,
        line: usize,
        col: usize,
        len: usize,
    },
    ChooseWorkspaceFolder,
}

/// Render the Open File List side panel.
pub fn render_file_list_panel(
    ui: &mut Ui,
    tabs: &[TabContent],
    active_tab: usize,
    theme: &Theme,
    tr: I18n,
) -> Vec<PanelAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    ui.horizontal(|ui| {
        let heading = if tr.is_zh() {
            format!("已打开文件 ({})", tabs.len())
        } else {
            format!("Open Files ({})", tabs.len())
        };
        ui.label(RichText::new(heading).strong().color(to_color32(p.accent)));
    });
    ui.separator();

    ScrollArea::vertical()
        .id_salt("open_file_list_scroll")
        .show(ui, |ui| {
            for (idx, tab) in tabs.iter().enumerate() {
                let dirty = if tab.is_modified() { "● " } else { "" };
                let label = format!("{dirty}{}", tab.title_localized(tr));
                ui.horizontal(|ui| {
                    let resp = ui.selectable_label(idx == active_tab, label);
                    if resp.clicked() {
                        actions.push(PanelAction::SelectTab(idx));
                    }
                    if let Some(path) = tab.file_path() {
                        resp.on_hover_text(path.display().to_string());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text(tr.pick("关闭标签页", "Close tab"))
                            .clicked()
                        {
                            actions.push(PanelAction::CloseTab(idx));
                        }
                    });
                });
            }
        });

    actions
}

/// Render the collapsible Workspace Folder Explorer tree.
pub fn render_folder_tree_panel(
    ui: &mut Ui,
    workspace_folder: Option<&PathBuf>,
    filter: &mut String,
    expanded_dirs: &mut HashSet<PathBuf>,
    theme: &Theme,
    tr: I18n,
) -> Vec<PanelAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr.pick("资源管理器", "Explorer"))
                .strong()
                .color(to_color32(p.accent)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button(tr.pick("打开文件夹", "Open Folder"))
                .clicked()
            {
                actions.push(PanelAction::ChooseWorkspaceFolder);
            }
        });
    });

    if let Some(root) = workspace_folder {
        ui.label(
            RichText::new(
                root.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.display().to_string()),
            )
            .small()
            .color(to_color32(p.gutter_fg)),
        );
        ui.add(
            egui::TextEdit::singleline(filter)
                .desired_width(f32::INFINITY)
                .hint_text(tr.pick("筛选文件...", "Filter files...")),
        );
        ui.separator();

        let filter_lower = filter.trim().to_ascii_lowercase();
        ScrollArea::both()
            .id_salt("workspace_tree_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                render_dir_node(ui, root, 0, &filter_lower, expanded_dirs, &mut actions);
            });
    } else {
        ui.add_space(12.0);
        ui.label(tr.pick("尚未打开文件夹。", "No folder opened."));
        if ui
            .button(tr.pick("打开工作区文件夹...", "Open Workspace Folder..."))
            .clicked()
        {
            actions.push(PanelAction::ChooseWorkspaceFolder);
        }
    }

    actions
}

fn render_dir_node(
    ui: &mut Ui,
    dir: &Path,
    depth: usize,
    filter_lower: &str,
    expanded: &mut HashSet<PathBuf>,
    actions: &mut Vec<PanelAction>,
) {
    if depth > 6 {
        return;
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            dirs.push((name, path));
        } else {
            if !filter_lower.is_empty() && !name.to_ascii_lowercase().contains(filter_lower) {
                continue;
            }
            files.push((name, path));
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    files.sort_by_key(|a| a.0.to_lowercase());

    let indent = (depth as f32) * 12.0;
    for (name, path) in dirs {
        let is_open = expanded.contains(&path);
        ui.horizontal(|ui| {
            ui.add_space(indent);
            let arrow = if is_open { "▼" } else { "▶" };
            if ui
                .selectable_label(false, format!("{arrow} {name}/"))
                .clicked()
                && !expanded.remove(&path)
            {
                expanded.insert(path.clone());
            }
        });
        if is_open {
            render_dir_node(ui, &path, depth + 1, filter_lower, expanded, actions);
        }
    }

    for (name, path) in files {
        ui.horizontal(|ui| {
            ui.add_space(indent + 12.0);
            let resp = ui.selectable_label(false, name);
            if resp.clicked() || resp.double_clicked() {
                actions.push(PanelAction::OpenFile(path.clone()));
            }
        });
    }
}

/// Render Markdown Live Preview split pane from revision-cached AST blocks
/// (skips auto-render >10 MB like Notepad-- v3.9.3 and performs zero per-frame parsing).
pub fn render_markdown_preview(
    ui: &mut Ui,
    too_large: bool,
    blocks: &[MarkdownBlock],
    theme: &Theme,
    tr: I18n,
) {
    let p = &theme.palette;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr.pick("Markdown 实时预览", "Markdown Preview"))
                .strong()
                .color(to_color32(p.accent)),
        );
    });
    ui.separator();

    if too_large {
        ui.label(tr.loc(
            "文件超过 10 MB，为保证性能已自动禁用 Markdown 实时预览。",
            "Markdown preview disabled for files larger than 10 MB to protect performance.",
            "Предпросмотр Markdown отключён для файлов больше 10 МБ.",
        ));
        return;
    }

    ScrollArea::vertical()
        .id_salt("markdown_preview_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for block in blocks {
                match block {
                    MarkdownBlock::Heading { level, text } => {
                        let sz = match level {
                            1 => 24.0,
                            2 => 20.0,
                            3 => 17.0,
                            _ => 15.0,
                        };
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(text)
                                .size(sz)
                                .strong()
                                .color(to_color32(p.accent)),
                        );
                        if *level <= 2 {
                            ui.separator();
                        }
                    }
                    MarkdownBlock::Paragraph(text) => {
                        ui.label(RichText::new(text).size(14.0).color(to_color32(p.fg)));
                        ui.add_space(4.0);
                    }
                    MarkdownBlock::CodeBlock { language, code } => {
                        egui::Frame::NONE
                            .fill(to_color32(p.gutter_bg))
                            .stroke(Stroke::new(1.0_f32, to_color32(p.border)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                if !language.is_empty() {
                                    ui.label(
                                        RichText::new(language)
                                            .small()
                                            .color(to_color32(p.gutter_fg)),
                                    );
                                }
                                ui.label(
                                    RichText::new(code)
                                        .monospace()
                                        .size(13.0)
                                        .color(to_color32(p.string)),
                                );
                            });
                        ui.add_space(4.0);
                    }
                    MarkdownBlock::BlockQuote(text) => {
                        egui::Frame::NONE
                            .fill(to_color32(p.current_line_bg))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("│ {text}"))
                                        .italics()
                                        .color(to_color32(p.comment)),
                                );
                            });
                        ui.add_space(4.0);
                    }
                    MarkdownBlock::ListItem {
                        ordered,
                        index,
                        text,
                    } => {
                        let bullet = if *ordered {
                            format!("{index}. ")
                        } else {
                            "• ".into()
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(10.0);
                            ui.label(RichText::new(bullet).strong().color(to_color32(p.accent)));
                            ui.label(RichText::new(text).size(14.0));
                        });
                    }
                    MarkdownBlock::HorizontalRule => {
                        ui.separator();
                    }
                    MarkdownBlock::Table { headers, rows } => {
                        egui::Grid::new(("md_tbl", headers.join(",")))
                            .striped(true)
                            .show(ui, |ui| {
                                for h in headers {
                                    ui.strong(h);
                                }
                                ui.end_row();
                                for r in rows {
                                    for c in r {
                                        ui.label(c);
                                    }
                                    ui.end_row();
                                }
                            });
                        ui.add_space(6.0);
                    }
                }
            }
        });
}

/// Render the bottom dockable Search Results panel with Expand All / Collapse All, live filter,
/// and virtualized `show_rows` rendering so tens of thousands of hits stay at smooth 60+ FPS.
#[allow(clippy::too_many_arguments)]
pub fn render_search_results_panel(
    ui: &mut Ui,
    query_label: &str,
    groups: &[SearchResultGroup],
    filter: &mut String,
    expand_override: &mut Option<bool>,
    collapsed_groups: &mut HashSet<usize>,
    theme: &Theme,
    tr: I18n,
    open_flag: &mut bool,
    clear_clicked: &mut bool,
) -> Vec<PanelAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;
    let total_hits: usize = groups.iter().map(|g| g.matches.len()).sum();

    ui.horizontal(|ui| {
        let heading = if tr.is_zh() {
            format!(
                "查找结果 — \"{query_label}\"（共 {total_hits} 处匹配，涉及 {} 个文件）",
                groups.len()
            )
        } else if tr.is_ru() {
            format!(
                "Результаты поиска — \"{query_label}\" ({total_hits} совп. в {} файлах)",
                groups.len()
            )
        } else {
            format!(
                "Search Results — \"{query_label}\" ({total_hits} hits in {} files)",
                groups.len()
            )
        };
        ui.label(RichText::new(heading).strong().color(to_color32(p.accent)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(tr.pick("关闭", "Close")).clicked() {
                *open_flag = false;
            }
            if ui.small_button(tr.pick("清空", "Clear")).clicked() {
                *clear_clicked = true;
            }
            if ui
                .small_button(tr.pick("全部折叠", "Collapse All"))
                .clicked()
            {
                *expand_override = Some(false);
            }
            if ui.small_button(tr.pick("全部展开", "Expand All")).clicked() {
                *expand_override = Some(true);
            }
            ui.add(
                egui::TextEdit::singleline(filter)
                    .desired_width(150.0)
                    .hint_text(tr.pick("筛选结果...", "Filter results...")),
            );
        });
    });
    ui.separator();

    if let Some(expand_all) = expand_override.take() {
        if expand_all {
            collapsed_groups.clear();
        } else {
            collapsed_groups.extend(0..groups.len());
        }
    }

    let fl = filter.trim().to_ascii_lowercase();

    enum SearchDockRow<'a> {
        GroupHeader {
            group_idx: usize,
            title: &'a str,
            hit_count: usize,
            expanded: bool,
        },
        MatchItem {
            group_idx: usize,
            m: &'a SearchMatch,
        },
    }

    let mut rows: Vec<SearchDockRow<'_>> = Vec::with_capacity(groups.len() + total_hits.min(4096));
    for (g_idx, group) in groups.iter().enumerate() {
        let title_matches = fl.is_empty() || group.title.to_ascii_lowercase().contains(&fl);
        let expanded = !collapsed_groups.contains(&g_idx);
        if title_matches {
            if group.matches.is_empty() {
                continue;
            }
            rows.push(SearchDockRow::GroupHeader {
                group_idx: g_idx,
                title: &group.title,
                hit_count: group.matches.len(),
                expanded,
            });
            if expanded {
                for m in &group.matches {
                    rows.push(SearchDockRow::MatchItem {
                        group_idx: g_idx,
                        m,
                    });
                }
            }
        } else {
            let matching_indices: Vec<&SearchMatch> = group
                .matches
                .iter()
                .filter(|m| m.line_preview.to_ascii_lowercase().contains(&fl))
                .collect();
            if matching_indices.is_empty() {
                continue;
            }
            rows.push(SearchDockRow::GroupHeader {
                group_idx: g_idx,
                title: &group.title,
                hit_count: matching_indices.len(),
                expanded,
            });
            if expanded {
                for m in matching_indices {
                    rows.push(SearchDockRow::MatchItem {
                        group_idx: g_idx,
                        m,
                    });
                }
            }
        }
    }

    let row_height = 19.0;
    let mut toggle_group: Option<usize> = None;

    ScrollArea::both()
        .id_salt("search_results_dock_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, rows.len(), |ui, row_range| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for row in &rows[row_range] {
                match *row {
                    SearchDockRow::GroupHeader {
                        group_idx,
                        title,
                        hit_count,
                        expanded,
                    } => {
                        let arrow = if expanded { "▼" } else { "▶" };
                        let header = if tr.is_zh() {
                            format!("{arrow} {title}（{hit_count} 处匹配）")
                        } else if tr.is_ru() {
                            format!("{arrow} {title} ({hit_count} совп.)")
                        } else {
                            format!("{arrow} {title} ({hit_count} hits)")
                        };
                        if ui
                            .selectable_label(false, RichText::new(header).strong())
                            .clicked()
                        {
                            toggle_group = Some(group_idx);
                        }
                    }
                    SearchDockRow::MatchItem { group_idx, m } => {
                        let label = if tr.is_zh() {
                            format!("  第 {:>5} 行:  {}", m.line + 1, m.line_preview)
                        } else if tr.is_ru() {
                            format!("  Стр. {:>5}:  {}", m.line + 1, m.line_preview)
                        } else {
                            format!("  Line {:>5}:  {}", m.line + 1, m.line_preview)
                        };
                        if ui
                            .selectable_label(false, RichText::new(label).monospace().size(12.5))
                            .clicked()
                        {
                            let group = &groups[group_idx];
                            actions.push(PanelAction::JumpToMatch {
                                path: group.path.clone(),
                                tab_index: group.tab_index,
                                line: m.line,
                                col: m.col,
                                len: m.char_end.saturating_sub(m.char_start),
                            });
                        }
                    }
                }
            }
        });

    if let Some(g_idx) = toggle_group {
        if !collapsed_groups.remove(&g_idx) {
            collapsed_groups.insert(g_idx);
        }
    }

    actions
}
