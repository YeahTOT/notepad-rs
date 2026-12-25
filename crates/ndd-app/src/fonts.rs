//! Automatic cross-platform system font discovery (CJK + Monospace + UI Sans)
//! and polished egui theme styling derived from all 18 Notepad-- color themes.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use ndd_syntax::{RgbColor, Theme};
use std::sync::Arc;

pub fn to_color32(c: RgbColor) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

pub fn to_color32_alpha(c: RgbColor, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, a)
}

/// Load crisp system monospace, UI sans, and CJK fonts so both code and Chinese/Russian/English
/// UI text render cleanly across Linux, Windows, and macOS without missing-glyph tofu boxes.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let mono_candidates = [
        "JetBrains Mono",
        "Fira Code",
        "Cascadia Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Consolas",
        "Menlo",
        "Ubuntu Mono",
        "FreeMono",
    ];
    let sans_candidates = [
        "Inter",
        "Segoe UI",
        "Noto Sans",
        "Ubuntu",
        "DejaVu Sans",
        "Liberation Sans",
        "FreeSans",
    ];
    let cjk_candidates = [
        "Noto Sans CJK SC",
        "Noto Sans Mono CJK SC",
        "Microsoft YaHei",
        "PingFang SC",
        "WenQuanYi Micro Hei",
        "Source Han Sans SC",
        "Droid Sans Fallback",
        "AR PL UMing CN",
    ];

    if let Some((name, data)) = find_font_data(&db, &mono_candidates) {
        fonts.font_data.insert(name.clone(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }

    if let Some((name, data)) = find_font_data(&db, &sans_candidates) {
        fonts.font_data.insert(name.clone(), Arc::new(data));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }

    if let Some((name, data)) = find_font_data(&db, &cjk_candidates) {
        fonts.font_data.insert(name.clone(), Arc::new(data));
        // Insert CJK fallback right after primary font in BOTH Proportional and Monospace.
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        let insert_idx = 1.min(prop.len());
        prop.insert(insert_idx, name.clone());

        let mono = fonts.families.entry(FontFamily::Monospace).or_default();
        let mono_idx = 1.min(mono.len());
        mono.insert(mono_idx, name);
    }

    ctx.set_fonts(fonts);
}

fn find_font_data(db: &fontdb::Database, preferred: &[&str]) -> Option<(String, FontData)> {
    for &wanted in preferred {
        for face in db.faces() {
            if face.weight != fontdb::Weight::NORMAL || face.style != fontdb::Style::Normal {
                continue;
            }
            let matched = face
                .families
                .iter()
                .any(|(fam, _)| fam.eq_ignore_ascii_case(wanted));
            if !matched {
                continue;
            }
            if let Some(bytes) = load_face_bytes(db, face.id) {
                let mut fd = FontData::from_owned(bytes);
                fd.index = face.index;
                return Some((wanted.to_owned(), fd));
            }
        }
    }
    None
}

fn load_face_bytes(db: &fontdb::Database, id: fontdb::ID) -> Option<Vec<u8>> {
    let face = db.face(id)?;
    match &face.source {
        fontdb::Source::File(path) => {
            // Skip .ttc font collections larger than 30 MB if needed, or load cleanly.
            // Note: egui/ab_glyph supports TTF/OTF directly; prefer non-TTC or extract cleanly.
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "ttf" || ext == "otf" {
                return std::fs::read(path).ok();
            }
            // Also try .ttc via fontdb face_index check: ab_glyph handles ttf/otf cleanly;
            // if only ttc is available, let's still allow it via FontData::from_owned with index!
            if ext == "ttc" {
                return std::fs::read(path).ok();
            }
            None
        }
        fontdb::Source::Binary(data) => Some(data.as_ref().as_ref().to_vec()),
        fontdb::Source::SharedFile(_, data) => Some(data.as_ref().as_ref().to_vec()),
    }
}

/// Apply one of the 18 Notepad-- themes onto egui's global visuals with refined spacing & rounding.
pub fn apply_theme_visuals(ctx: &egui::Context, theme: &Theme) {
    let p = &theme.palette;
    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    let bg = to_color32(p.bg);
    let fg = to_color32(p.fg);
    let panel_bg = to_color32(p.panel_bg);
    let toolbar_bg = to_color32(p.toolbar_bg);
    let border = to_color32(p.border);
    let accent = to_color32(p.accent);

    visuals.panel_fill = panel_bg;
    visuals.window_fill = panel_bg;
    visuals.extreme_bg_color = bg;
    visuals.faint_bg_color = toolbar_bg;
    visuals.override_text_color = Some(fg);
    visuals.window_stroke = Stroke::new(1.0_f32, border);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = to_color32(p.selection_bg);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    visuals.hyperlink_color = to_color32(p.url_fg);

    visuals.widgets.noninteractive.bg_fill = panel_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, fg);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    visuals.widgets.inactive.bg_fill = toolbar_bg;
    visuals.widgets.inactive.weak_bg_fill = toolbar_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, fg);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    let hover_bg = if p.is_dark {
        Color32::from_rgb(
            p.toolbar_bg.r.saturating_add(20),
            p.toolbar_bg.g.saturating_add(22),
            p.toolbar_bg.b.saturating_add(28),
        )
    } else {
        Color32::from_rgb(
            p.toolbar_bg.r.saturating_sub(14),
            p.toolbar_bg.g.saturating_sub(12),
            p.toolbar_bg.b.saturating_sub(8),
        )
    };
    visuals.widgets.hovered.bg_fill = hover_bg;
    visuals.widgets.hovered.weak_bg_fill = hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, fg);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = to_color32_alpha(p.accent, 60);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, fg);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(7.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(12);

    // Use solid (non-floating) scrollbars so hovering near panel edges never triggers
    // floating scrollbar width animations that fight panel resize grab handles.
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 8.0;
    scroll.bar_inner_margin = 3.0;
    scroll.bar_outer_margin = 1.0;
    scroll.dormant_handle_opacity = 0.45;
    scroll.active_handle_opacity = 0.72;
    scroll.interact_handle_opacity = 0.92;
    scroll.dormant_background_opacity = 0.12;
    scroll.active_background_opacity = 0.25;
    scroll.interact_background_opacity = 0.35;
    style.spacing.scroll = scroll;
    style.interaction.resize_grab_radius_side = 4.0;

    ctx.set_style(style);
}

/// Generate a crisp 64x64 RGBA window icon for NotepadRS.
pub fn build_app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let dx = (x as f32 - 31.5).abs();
            let dy = (y as f32 - 31.5).abs();
            let in_rounded_box = dx <= 28.0
                && dy <= 28.0
                && ((dx - 20.0).max(0.0).hypot((dy - 20.0).max(0.0)) <= 8.0);
            if !in_rounded_box {
                continue;
            }
            // Deep blue-indigo gradient background
            let t = y as f32 / size as f32;
            let mut r = (30.0 + t * 25.0) as u8;
            let mut g = (95.0 - t * 20.0) as u8;
            let mut b = (225.0 - t * 40.0) as u8;

            // Paint stylized "N--" bars in crisp white + accent cyan
            let in_left_stem = (13..=19).contains(&x) && (16..=48).contains(&y);
            let in_right_stem = (31..=37).contains(&x) && (16..=48).contains(&y);
            let diag = ((x as i32 - 16) * 32 - (y as i32 - 16) * 18).abs() <= 48
                && (15..=35).contains(&x)
                && (16..=48).contains(&y);
            let in_minus1 = (41..=51).contains(&x) && (26..=30).contains(&y);
            let in_minus2 = (41..=51).contains(&x) && (36..=40).contains(&y);

            if in_left_stem || in_right_stem || diag {
                r = 255;
                g = 255;
                b = 255;
            } else if in_minus1 || in_minus2 {
                r = 125;
                g = 235;
                b = 255;
            }

            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
