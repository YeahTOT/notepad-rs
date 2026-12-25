//! Crisp procedurally painted vector toolbar icons that scale cleanly to
//! 24 / 36 / 48 px and adapt automatically to all 18 light & dark themes.

use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolIcon {
    NewFile,
    OpenFile,
    Save,
    SaveAll,
    Close,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    Replace,
    Mark,
    ClearMark,
    ZoomIn,
    ZoomOut,
    WordWrap,
    Whitespace,
    IndentGuide,
    TailF,
    MacroRec,
    MacroStop,
    MacroPlay,
    FileCompare,
    DirCompare,
    BinCompare,
    FolderTree,
    FileList,
    Markdown,
    HexPrev,
    HexNext,
    HexGoto,
}

/// Draw a clean hoverable vector icon button with tooltip and optional active toggle state.
pub fn icon_button(
    ui: &mut Ui,
    icon: ToolIcon,
    size_px: f32,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let btn_size = vec2(size_px + 8.0, size_px + 6.0);
    let (rect, response) = ui.allocate_exact_size(
        btn_size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );

    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let bg = if !enabled {
            Color32::TRANSPARENT
        } else if active {
            visuals.selection.bg_fill
        } else if response.hovered() {
            visuals.widgets.hovered.bg_fill
        } else {
            Color32::TRANSPARENT
        };
        let border = if active {
            Stroke::new(1.0_f32, visuals.selection.stroke.color)
        } else if response.hovered() && enabled {
            visuals.widgets.hovered.bg_stroke
        } else {
            Stroke::NONE
        };

        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            bg,
            border,
            egui::StrokeKind::Inside,
        );

        let fg = if !enabled {
            visuals.text_color().gamma_multiply(0.35)
        } else if active {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let accent = visuals.selection.stroke.color;
        let inner = rect.shrink2(vec2(5.0, 4.0));
        paint_icon(ui.painter(), icon, inner, fg, accent);
    }

    response.on_hover_text(tooltip)
}

fn paint_icon(p: &egui::Painter, icon: ToolIcon, r: Rect, fg: Color32, accent: Color32) {
    let s = Stroke::new((r.width() * 0.095).clamp(1.2, 2.2), fg);
    let sa = Stroke::new((r.width() * 0.11).clamp(1.4, 2.4), accent);
    let c = r.center();
    let w = r.width();
    let h = r.height();

    let pt = |nx: f32, ny: f32| pos2(r.left() + nx * w, r.top() + ny * h);

    match icon {
        ToolIcon::NewFile => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.2, 0.1), pt(0.8, 0.9)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(0.5, 0.35), pt(0.5, 0.68)], sa);
            p.line_segment([pt(0.34, 0.52), pt(0.66, 0.52)], sa);
        }
        ToolIcon::OpenFile => {
            let pts = vec![
                pt(0.1, 0.28),
                pt(0.4, 0.28),
                pt(0.48, 0.38),
                pt(0.9, 0.38),
                pt(0.84, 0.85),
                pt(0.12, 0.85),
                pt(0.1, 0.28),
            ];
            p.add(egui::Shape::line(pts, s));
        }
        ToolIcon::Save => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.15, 0.14), pt(0.85, 0.86)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_max(pt(0.3, 0.15), pt(0.66, 0.42)),
                CornerRadius::same(1),
                accent,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.28, 0.55), pt(0.72, 0.85)),
                CornerRadius::same(1),
                s,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::SaveAll => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.24, 0.1), pt(0.88, 0.74)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.12, 0.26), pt(0.74, 0.88)),
                CornerRadius::same(2),
                sa,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::Close => {
            p.line_segment([pt(0.24, 0.24), pt(0.76, 0.76)], s);
            p.line_segment([pt(0.76, 0.24), pt(0.24, 0.76)], s);
        }
        ToolIcon::Undo => {
            p.line_segment([pt(0.22, 0.42), pt(0.68, 0.42)], s);
            p.line_segment([pt(0.68, 0.42), pt(0.8, 0.58)], s);
            p.line_segment([pt(0.8, 0.58), pt(0.64, 0.78)], s);
            p.line_segment([pt(0.22, 0.42), pt(0.4, 0.24)], s);
            p.line_segment([pt(0.22, 0.42), pt(0.4, 0.6)], s);
        }
        ToolIcon::Redo => {
            p.line_segment([pt(0.78, 0.42), pt(0.32, 0.42)], s);
            p.line_segment([pt(0.32, 0.42), pt(0.2, 0.58)], s);
            p.line_segment([pt(0.2, 0.58), pt(0.36, 0.78)], s);
            p.line_segment([pt(0.78, 0.42), pt(0.6, 0.24)], s);
            p.line_segment([pt(0.78, 0.42), pt(0.6, 0.6)], s);
        }
        ToolIcon::Cut => {
            p.circle_stroke(pt(0.3, 0.72), w * 0.14, s);
            p.circle_stroke(pt(0.7, 0.72), w * 0.14, s);
            p.line_segment([pt(0.36, 0.6), pt(0.72, 0.16)], s);
            p.line_segment([pt(0.64, 0.6), pt(0.28, 0.16)], s);
        }
        ToolIcon::Copy => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.32, 0.12), pt(0.85, 0.72)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.15, 0.28), pt(0.68, 0.88)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::Paste => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.2, 0.2), pt(0.8, 0.88)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_max(pt(0.36, 0.1), pt(0.64, 0.26)),
                CornerRadius::same(2),
                accent,
            );
        }
        ToolIcon::Find => {
            p.circle_stroke(pt(0.44, 0.44), w * 0.26, s);
            p.line_segment([pt(0.64, 0.64), pt(0.86, 0.86)], sa);
        }
        ToolIcon::Replace => {
            p.line_segment([pt(0.16, 0.34), pt(0.8, 0.34)], sa);
            p.line_segment([pt(0.65, 0.2), pt(0.82, 0.34)], sa);
            p.line_segment([pt(0.65, 0.48), pt(0.82, 0.34)], sa);
            p.line_segment([pt(0.84, 0.68), pt(0.2, 0.68)], s);
            p.line_segment([pt(0.35, 0.54), pt(0.18, 0.68)], s);
            p.line_segment([pt(0.35, 0.82), pt(0.18, 0.68)], s);
        }
        ToolIcon::Mark => {
            p.rect_filled(
                Rect::from_min_max(pt(0.14, 0.68), pt(0.86, 0.86)),
                CornerRadius::same(2),
                Color32::from_rgb(245, 190, 45),
            );
            p.line_segment([pt(0.28, 0.62), pt(0.68, 0.16)], s);
            p.line_segment([pt(0.42, 0.64), pt(0.8, 0.26)], s);
        }
        ToolIcon::ClearMark => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.14, 0.68), pt(0.86, 0.86)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(0.26, 0.2), pt(0.74, 0.58)], sa);
            p.line_segment([pt(0.74, 0.2), pt(0.26, 0.58)], sa);
        }
        ToolIcon::ZoomIn => {
            p.circle_stroke(pt(0.44, 0.44), w * 0.27, s);
            p.line_segment([pt(0.64, 0.64), pt(0.86, 0.86)], s);
            p.line_segment([pt(0.44, 0.3), pt(0.44, 0.58)], sa);
            p.line_segment([pt(0.3, 0.44), pt(0.58, 0.44)], sa);
        }
        ToolIcon::ZoomOut => {
            p.circle_stroke(pt(0.44, 0.44), w * 0.27, s);
            p.line_segment([pt(0.64, 0.64), pt(0.86, 0.86)], s);
            p.line_segment([pt(0.3, 0.44), pt(0.58, 0.44)], sa);
        }
        ToolIcon::WordWrap => {
            p.line_segment([pt(0.14, 0.24), pt(0.86, 0.24)], s);
            p.line_segment([pt(0.14, 0.5), pt(0.78, 0.5)], sa);
            p.line_segment([pt(0.78, 0.5), pt(0.78, 0.74)], sa);
            p.line_segment([pt(0.78, 0.74), pt(0.54, 0.74)], sa);
            p.line_segment([pt(0.64, 0.64), pt(0.52, 0.74)], sa);
            p.line_segment([pt(0.64, 0.84), pt(0.52, 0.74)], sa);
            p.line_segment([pt(0.14, 0.76), pt(0.38, 0.76)], s);
        }
        ToolIcon::Whitespace => {
            // Pilcrow ¶ symbol
            p.line_segment([pt(0.52, 0.16), pt(0.52, 0.86)], s);
            p.line_segment([pt(0.7, 0.16), pt(0.7, 0.86)], s);
            p.line_segment([pt(0.34, 0.16), pt(0.82, 0.16)], s);
            p.circle_stroke(pt(0.38, 0.34), w * 0.16, s);
        }
        ToolIcon::IndentGuide => {
            p.line_segment([pt(0.24, 0.14), pt(0.24, 0.86)], sa);
            p.line_segment([pt(0.44, 0.28), pt(0.86, 0.28)], s);
            p.line_segment([pt(0.44, 0.52), pt(0.78, 0.52)], s);
            p.line_segment([pt(0.44, 0.76), pt(0.86, 0.76)], s);
        }
        ToolIcon::TailF => {
            // Eye / live monitor wave
            p.circle_stroke(c, w * 0.32, s);
            p.circle_filled(c, w * 0.12, accent);
        }
        ToolIcon::MacroRec => {
            p.circle_filled(c, w * 0.28, Color32::from_rgb(225, 60, 60));
        }
        ToolIcon::MacroStop => {
            p.rect_filled(
                Rect::from_center_size(c, vec2(w * 0.48, h * 0.48)),
                CornerRadius::same(2),
                Color32::from_rgb(225, 60, 60),
            );
        }
        ToolIcon::MacroPlay => {
            let tri = vec![pt(0.28, 0.18), pt(0.82, 0.5), pt(0.28, 0.82)];
            p.add(egui::Shape::convex_polygon(
                tri,
                Color32::from_rgb(46, 175, 95),
                Stroke::NONE,
            ));
        }
        ToolIcon::FileCompare => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.1, 0.16), pt(0.45, 0.84)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.55, 0.16), pt(0.9, 0.84)),
                CornerRadius::same(2),
                sa,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(0.44, 0.5), pt(0.56, 0.5)], sa);
        }
        ToolIcon::DirCompare => {
            p.rect_stroke(
                Rect::from_min_max(pt(0.1, 0.24), pt(0.46, 0.8)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.54, 0.24), pt(0.9, 0.8)),
                CornerRadius::same(2),
                sa,
                egui::StrokeKind::Inside,
            );
            p.line_segment([pt(0.12, 0.24), pt(0.32, 0.16)], s);
            p.line_segment([pt(0.56, 0.24), pt(0.76, 0.16)], sa);
        }
        ToolIcon::BinCompare => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "01",
                egui::FontId::monospace((h * 0.52).clamp(9.0, 18.0)),
                accent,
            );
            p.rect_stroke(
                r.shrink(1.0),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::FolderTree => {
            p.line_segment([pt(0.2, 0.16), pt(0.2, 0.84)], s);
            p.line_segment([pt(0.2, 0.34), pt(0.44, 0.34)], s);
            p.line_segment([pt(0.2, 0.68), pt(0.44, 0.68)], s);
            p.rect_filled(
                Rect::from_min_max(pt(0.48, 0.24), pt(0.88, 0.44)),
                CornerRadius::same(2),
                accent,
            );
            p.rect_stroke(
                Rect::from_min_max(pt(0.48, 0.58), pt(0.88, 0.78)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::FileList => {
            for y in [0.24, 0.5, 0.76] {
                p.circle_filled(pt(0.2, y), w * 0.06, accent);
                p.line_segment([pt(0.34, y), pt(0.86, y)], s);
            }
        }
        ToolIcon::Markdown => {
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                "MD",
                egui::FontId::monospace((h * 0.46).clamp(8.5, 16.0)),
                fg,
            );
            p.rect_stroke(
                r.shrink(1.0),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Inside,
            );
        }
        ToolIcon::HexPrev => {
            let tri = vec![pt(0.72, 0.2), pt(0.26, 0.5), pt(0.72, 0.8)];
            p.add(egui::Shape::line(tri, s));
        }
        ToolIcon::HexNext => {
            let tri = vec![pt(0.28, 0.2), pt(0.74, 0.5), pt(0.28, 0.8)];
            p.add(egui::Shape::line(tri, s));
        }
        ToolIcon::HexGoto => {
            let pts: Vec<Pos2> = vec![pt(0.18, 0.5), pt(0.78, 0.5)];
            p.add(egui::Shape::line(pts, sa));
            p.line_segment([pt(0.56, 0.26), pt(0.8, 0.5)], sa);
            p.line_segment([pt(0.56, 0.74), pt(0.8, 0.5)], sa);
        }
    }
}
