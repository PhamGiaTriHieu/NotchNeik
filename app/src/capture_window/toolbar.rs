//! Thanh công cụ chụp màn hình kính tối hiện đại, nút OCR và popup OCR đồng bộ phong cách.

use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::services::ocr::{self, OcrDownloadProgress, OcrResult};
use crate::ui::{wid, wid_n, CursorKind, Ui};
use notchneik_core::capture::raster::{AnnotationKind, BlurMode, BubbleStyle, DrawTool};
use notchneik_core::capture::state::{compute_editor_ocr_popup_pos, Corner, EditorState, OcrTextEditor, PRESET_COLORS};
use notchneik_core::geom::{palette, Color, Point, Rect};
use notchneik_core::updater::format_bytes;

pub const BAR_W: f32 = 448.0;
pub const OCR_W: f32 = 108.0;
pub const OCR_H: f32 = 30.0;
const OCR_POPUP_W: f32 = 408.0;
const OCR_POPUP_H: f32 = 292.0;
const OCR_POPUP_COMPACT_H: f32 = 178.0;

pub fn ocr_text_style() -> TextStyle {
    TextStyle::new(12.5).wrap().line_spacing(1.38).top()
}

#[derive(Clone, Debug)]
pub enum TbCmd {
    Copy,
    Save,
    AddToShelf,
    RecordVideo,
    Cancel,
    Ocr,
    SelectOcrLang(crate::services::ocr::OcrLangChoice),
    DownloadOcrPack(crate::services::ocr::OcrLangPack),
    CancelOcrDownloadPrompt,
    CopyOcrText(String),
    CopyOcrAndClose(String),
    CloseOcr,
    ToggleLoupe,
    ResetSteps,
    Undo,
    Redo,
    ClearAll,
}

pub struct TbOutput {
    pub cmd: Option<TbCmd>,
    pub ui_rects: Vec<Rect>,
    pub tb_rect: Rect,
    pub ocr_text_box: Option<Rect>,
    pub ocr_text_inner: Option<Rect>,
}

fn bar_h(show_attr: bool) -> f32 {
    if show_attr {
        108.0
    } else {
        75.0
    }
}

fn tool_icon(tool: DrawTool) -> Icon {
    match tool {
        DrawTool::Select => Icon::Cursor,
        DrawTool::Rect => Icon::Square,
        DrawTool::Ellipse => Icon::Circle,
        DrawTool::Arrow => Icon::ArrowUpRight,
        DrawTool::Line => Icon::Slash,
        DrawTool::Pen => Icon::Pen,
        DrawTool::Highlighter => Icon::Highlighter,
        DrawTool::Text => Icon::Type,
        DrawTool::SpeechBubble => Icon::Bubble,
        DrawTool::StepNumber => Icon::Hash,
        DrawTool::Blur => Icon::Blur,
    }
}

fn tool_tip(tool: DrawTool) -> &'static str {
    match tool {
        DrawTool::Select => notchneik_core::t!("Select / Move (V)", "Chọn / Di chuyển (V)"),
        DrawTool::Rect => notchneik_core::t!("Rectangle (R)", "Hình chữ nhật (R)"),
        DrawTool::Ellipse => notchneik_core::t!("Ellipse (O)", "Elip / Tròn (O)"),
        DrawTool::Arrow => notchneik_core::t!("Arrow (A)", "Mũi tên (A)"),
        DrawTool::Line => notchneik_core::t!("Line (L)", "Đường thẳng (L)"),
        DrawTool::Pen => notchneik_core::t!("Freehand pen (P)", "Bút vẽ tự do (P)"),
        DrawTool::Highlighter => notchneik_core::t!("Highlighter (H)", "Bút dạ quang (H)"),
        DrawTool::Text => notchneik_core::t!("Text (T)", "Chèn chữ (T)"),
        DrawTool::SpeechBubble => notchneik_core::t!("Speech bubble (S)", "Bong bóng thoại (S)"),
        DrawTool::StepNumber => notchneik_core::t!("Step number (N)", "Đánh số bước (N)"),
        DrawTool::Blur => notchneik_core::t!("Blur / Mosaic (B)", "Che mờ / Mosaic (B)"),
    }
}

fn rgb_color(rgb: u32) -> Color {
    Color::rgba(
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        1.0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    ui: &mut Ui,
    state: &mut EditorState,
    vp_w: f32,
    vp_h: f32,
    toolbar_pos: Option<(f32, f32)>,
    show_shelf_btn: bool,
    loupe_enabled: bool,
    ocr_popup_open: bool,
    ocr_choice: crate::services::ocr::OcrLangChoice,
    ocr_result: &Option<OcrResult>,
    ocr_error: &Option<String>,
    ocr_download: &Option<OcrDownloadProgress>,
    ocr_editor: &OcrTextEditor,
    ocr_editing: bool,
    ocr_copied_flash: bool,
    ocr_scroll: &mut f32,
    ocr_scroll_to_caret: &mut bool,
) -> TbOutput {
    let mut cmd = None;
    let mut ui_rects = Vec::with_capacity(3);
    let mut hovered_tip: Option<(f32, &'static str)> = None;
    let mut ocr_text_box = None;
    let mut ocr_text_inner = None;

    let selected_kind = state.selected_ann_id.and_then(|id| state.annotation(id)).map(|a| match &a.kind {
        AnnotationKind::Blur { mode, strength, .. } => (true, false, Some((*mode, *strength)), None),
        AnnotationKind::SpeechBubble { style, .. } => (false, true, None, Some(*style)),
        _ => (false, false, None, None),
    });
    let show_blur_opts = state.tool == DrawTool::Blur || selected_kind.is_some_and(|k| k.0);
    let show_bubble_opts = state.tool == DrawTool::SpeechBubble || selected_kind.is_some_and(|k| k.1);
    let show_step_opts = state.tool == DrawTool::StepNumber;
    let show_attr = state.tool != DrawTool::Select || state.selected_ann_id.is_some();
    let bh = bar_h(show_attr);

    let (tb_x, tb_y) = match toolbar_pos {
        Some((px, py)) => (
            px.clamp(4.0, (vp_w - BAR_W - 4.0).max(4.0)),
            py.clamp(4.0, (vp_h - bh - 4.0).max(4.0)),
        ),
        None => state
            .corner_anchor(Corner::BottomRight, vp_w, vp_h, BAR_W, bh)
            .unwrap_or((16.0, 16.0)),
    };
    let (ox, oy) = state
        .corner_anchor(Corner::TopRight, vp_w, vp_h, OCR_W, OCR_H)
        .unwrap_or((16.0, 16.0));
    let tb_rect = Rect::new(tb_x, tb_y, BAR_W, bh);
    let ocr_rect = Rect::new(ox, oy, OCR_W, OCR_H);
    ui_rects.push(tb_rect);
    ui_rects.push(ocr_rect);

    // --- 1. Nút Đọc chữ (OCR) nổi góc trên-phải ---
    ui.c.fill_rrect(ocr_rect.offset(0.0, 4.0), OCR_H / 2.0, Color::black(0.36));
    ui.c.fill_rrect(ocr_rect, OCR_H / 2.0, Color::rgba(0.06, 0.08, 0.12, 0.94));
    let ocr_resp = ui.interact(wid("cap.ocr"), ocr_rect, CursorKind::Hand);
    if ocr_resp.hovered || state.ocr_busy {
        ui.c.fill_rrect_gradient(
            ocr_rect,
            OCR_H / 2.0,
            palette::AURORA_CYAN.with_alpha(0.18),
            palette::AURORA_VIOLET.with_alpha(0.18),
            true,
        );
        ui.c.stroke_rrect_gradient(
            ocr_rect.inset(0.5, 0.5),
            (OCR_H - 1.0) / 2.0,
            palette::AURORA_CYAN.with_alpha(0.75),
            palette::AURORA_VIOLET.with_alpha(0.75),
            1.0,
        );
    } else {
        ui.c.stroke_rrect(ocr_rect.inset(0.5, 0.5), (OCR_H - 1.0) / 2.0, Color::white(0.22), 1.0);
    }
    ui.c.icon(
        Icon::ScanText,
        Rect::from_center(Point::new(ocr_rect.x + 16.0, ocr_rect.center().y), 14.0, 14.0),
        palette::AURORA_CYAN,
    );
    let ocr_lbl = if state.ocr_busy {
        notchneik_core::t!("Reading…", "Đang đọc…")
    } else {
        notchneik_core::t!("OCR Text", "Đọc chữ")
    };
    ui.c.text(
        ocr_lbl,
        Rect::new(ocr_rect.x + 28.0, ocr_rect.y, ocr_rect.w - 36.0, ocr_rect.h),
        &TextStyle::new(11.0).weight(Weight::Semibold),
    );
    if ocr_resp.clicked {
        cmd = Some(TbCmd::Ocr);
    }

    // --- 1b. Nút Quay video MP4 nhanh bên trái nút OCR ---
    let rec_w = 66.0;
    let rec_rect = Rect::new(ocr_rect.x - rec_w - 8.0, oy, rec_w, OCR_H);
    ui_rects.push(rec_rect);
    ui.c.fill_rrect(rec_rect.offset(0.0, 4.0), OCR_H / 2.0, Color::black(0.36));
    ui.c.fill_rrect(rec_rect, OCR_H / 2.0, Color::rgba(0.06, 0.08, 0.12, 0.94));
    let rec_resp = ui.interact(wid("cap.rec"), rec_rect, CursorKind::Hand);
    if rec_resp.hovered {
        ui.c.fill_rrect(rec_rect, OCR_H / 2.0, palette::RED.with_alpha(0.20));
        ui.c.stroke_rrect(rec_rect.inset(0.5, 0.5), (OCR_H - 1.0) / 2.0, palette::RED.with_alpha(0.75), 1.0);
        hovered_tip = Some((
            rec_rect.center().x,
            notchneik_core::t!("Record selected area as MP4", "Quay video MP4 vùng đã chọn"),
        ));
    } else {
        ui.c.stroke_rrect(rec_rect.inset(0.5, 0.5), (OCR_H - 1.0) / 2.0, Color::white(0.22), 1.0);
    }
    ui.c.icon(
        Icon::Video,
        Rect::from_center(Point::new(rec_rect.x + 16.0, rec_rect.center().y), 14.0, 14.0),
        palette::RED,
    );
    ui.c.text(
        "MP4",
        Rect::new(rec_rect.x + 28.0, rec_rect.y, rec_rect.w - 34.0, rec_rect.h),
        &TextStyle::new(11.0).weight(Weight::Semibold),
    );
    if rec_resp.clicked {
        cmd = Some(TbCmd::RecordVideo);
    }

    // --- 2. Dock công cụ chính (gọn gàng, kéo di chuyển tùy ý) ---
    ui.c.fill_rrect(tb_rect.offset(0.0, 5.0), 12.0, Color::black(0.42));
    ui.c.fill_rrect(tb_rect, 12.0, Color::rgba(0.06, 0.08, 0.12, 0.94));
    ui.c.stroke_rrect_gradient(
        tb_rect.inset(0.5, 0.5),
        11.5,
        Color::white(0.24),
        palette::AURORA_CYAN.with_alpha(0.24),
        1.0,
    );

    // Hàng 1: Tay nắm kéo + Công cụ vẽ phân nhóm sát nhau + Hoàn tác / Làm lại / Xóa hết.
    let btn = 26.0;
    let gap = 1.5;
    let y1 = tb_rect.y + 8.0;
    let grip_r = Rect::new(tb_rect.x + 6.0, y1, 12.0, btn);
    let grip_resp = ui.interact(wid("cap.tb.drag"), grip_r, CursorKind::Hand);
    let dot_col = Color::white(if grip_resp.hovered { 0.65 } else { 0.28 });
    for row_i in 0..3 {
        let dy = grip_r.y + 7.5 + row_i as f32 * 5.5;
        for col_i in 0..2 {
            let dx = grip_r.x + 3.5 + col_i as f32 * 5.0;
            ui.c.fill_circle(Point::new(dx, dy), 1.1, dot_col);
        }
    }
    if grip_resp.hovered {
        hovered_tip = Some((
            grip_r.center().x,
            notchneik_core::t!("Drag toolbar", "Kéo để di chuyển thanh công cụ"),
        ));
    }

    let sep = |ui: &mut Ui, x: &mut f32, y: f32| {
        *x += 2.5;
        ui.c.line(Point::new(*x, y + 5.0), Point::new(*x, y + btn - 5.0), Color::white(0.14), 1.0);
        *x += 2.5;
    };
    let mut x = tb_rect.x + 22.0;
    let groups: [&[DrawTool]; 4] = [
        &[DrawTool::Select],
        &[DrawTool::Rect, DrawTool::Ellipse, DrawTool::Arrow, DrawTool::Line],
        &[DrawTool::Pen, DrawTool::Highlighter],
        &[DrawTool::Text, DrawTool::SpeechBubble, DrawTool::StepNumber, DrawTool::Blur],
    ];
    let mut tool_idx = 0u64;
    for (gi, grp) in groups.iter().enumerate() {
        if gi > 0 {
            sep(ui, &mut x, y1);
        }
        for &t in *grp {
            let r = Rect::new(x, y1, btn, btn);
            let resp = ui.interact(wid_n("cap.tool", tool_idx), r, CursorKind::Hand);
            let active = state.tool == t;
            if active {
                ui.c.fill_rrect_gradient(
                    r,
                    6.5,
                    palette::AURORA_CYAN.with_alpha(0.26),
                    palette::AURORA_VIOLET.with_alpha(0.22),
                    true,
                );
                ui.c.stroke_rrect_gradient(
                    r.inset(0.5, 0.5),
                    6.0,
                    palette::AURORA_CYAN.with_alpha(0.85),
                    palette::AURORA_VIOLET.with_alpha(0.65),
                    1.0,
                );
            } else if resp.hovered {
                ui.c.fill_rrect(r, 6.5, Color::white(0.11));
            }
            if resp.hovered {
                hovered_tip = Some((r.center().x, tool_tip(t)));
            }
            ui.c.icon(
                tool_icon(t),
                Rect::from_center(r.center(), 14.5, 14.5),
                if active { palette::AURORA_CYAN } else { palette::TEXT },
            );
            if resp.clicked {
                state.set_tool(t);
            }
            x += btn + gap;
            tool_idx += 1;
        }
    }

    // Lịch sử bên phải hàng 1.
    let mut hx = tb_rect.right() - 8.0 - (3.0 * btn + 2.0 * gap);
    ui.c.line(
        Point::new(hx - 4.5, y1 + 5.0),
        Point::new(hx - 4.5, y1 + btn - 5.0),
        Color::white(0.14),
        1.0,
    );
    let hist_items = [
        (
            "cap.undo",
            Icon::Undo,
            state.can_undo(),
            0u8,
            notchneik_core::t!("Undo (Ctrl+Z)", "Hoàn tác (Ctrl+Z)"),
        ),
        (
            "cap.redo",
            Icon::Redo,
            state.can_redo(),
            1u8,
            notchneik_core::t!("Redo (Ctrl+Y)", "Làm lại (Ctrl+Y)"),
        ),
        (
            "cap.clear",
            Icon::Trash,
            !state.annotations.is_empty(),
            2u8,
            notchneik_core::t!("Clear all", "Xóa tất cả chú thích"),
        ),
    ];
    for (id, icon, enabled, act, tip) in hist_items {
        let r = Rect::new(hx, y1, btn, btn);
        let resp = if enabled {
            ui.interact(wid(id), r, CursorKind::Hand)
        } else {
            Default::default()
        };
        if resp.hovered {
            let hover_bg = if act == 2 {
                palette::RED.with_alpha(0.22)
            } else {
                Color::white(0.11)
            };
            ui.c.fill_rrect(r, 6.5, hover_bg);
            hovered_tip = Some((r.center().x, tip));
        }
        let icon_col = if !enabled {
            Color::white(0.24)
        } else if act == 2 && resp.hovered {
            palette::RED
        } else {
            palette::TEXT
        };
        ui.c.icon(icon, Rect::from_center(r.center(), 14.0, 14.0), icon_col);
        if resp.clicked {
            cmd = Some(match act {
                0 => TbCmd::Undo,
                1 => TbCmd::Redo,
                _ => TbCmd::ClearAll,
            });
        }
        hx += btn + gap;
    }

    // Hàng 2 (ngữ cảnh): nằm trong khay tối bo tròn gọn gàng.
    let mut y_actions = y1 + btn + 7.0;
    if show_attr {
        let tray = Rect::new(tb_rect.x + 8.0, y1 + btn + 6.0, tb_rect.w - 16.0, 28.0);
        ui.c.fill_rrect(tray, 7.5, Color::white(0.05));
        ui.c.stroke_rrect(tray, 7.5, Color::white(0.08), 1.0);

        let mut ax = tray.x + 7.0;
        let cy = tray.center().y;
        // 8 chấm màu.
        for (i, &rgb) in PRESET_COLORS.iter().enumerate() {
            let r = Rect::from_center(Point::new(ax + 8.0, cy), 17.0, 17.0);
            let resp = ui.interact(wid_n("cap.col", i as u64), r, CursorKind::Hand);
            if state.current_color == rgb {
                ui.c.stroke_circle(r.center(), 7.8, palette::AURORA_CYAN, 1.4);
                ui.c.fill_circle(r.center(), 5.8, rgb_color(rgb));
            } else {
                ui.c.fill_circle(r.center(), 5.8, rgb_color(rgb));
                if rgb == 0x111827 || resp.hovered {
                    ui.c.stroke_circle(r.center(), 6.4, Color::white(if resp.hovered { 0.6 } else { 0.25 }), 1.0);
                }
            }
            if resp.clicked {
                state.set_color(rgb);
            }
            ax += 18.0;
        }

        // Vạch chia + 4 cỡ S / M / L / XL.
        ax += 3.0;
        ui.c.line(Point::new(ax, cy - 7.0), Point::new(ax, cy + 7.0), Color::white(0.14), 1.0);
        ax += 6.0;
        let sz_pill = Rect::new(ax, cy - 10.0, 92.0, 20.0);
        ui.c.fill_rrect(sz_pill, 5.5, Color::black(0.28));
        for (lvl, lbl) in [(0u8, "S"), (1, "M"), (2, "L"), (3, "XL")] {
            let r = Rect::new(sz_pill.x + 2.0 + f32::from(lvl) * 22.0, sz_pill.y + 1.5, 21.0, 17.0);
            let resp = ui.interact(wid_n("cap.sz", u64::from(lvl)), r, CursorKind::Hand);
            let active = state.size_level == lvl;
            if active {
                ui.c.fill_rrect(r, 4.5, palette::AURORA_CYAN.with_alpha(0.28));
            } else if resp.hovered {
                ui.c.fill_rrect(r, 4.5, Color::white(0.10));
            }
            ui.c.text(
                lbl,
                r,
                &TextStyle::new(9.5)
                    .weight(Weight::Semibold)
                    .color(if active { palette::AURORA_CYAN } else { palette::TEXT_DIM })
                    .center(),
            );
            if resp.clicked {
                state.set_size_level(lvl);
            }
        }
        ax = sz_pill.right() + 7.0;

        if show_blur_opts {
            let cur_mode = selected_kind.and_then(|k| k.2).map(|(m, _)| m).unwrap_or(state.blur_mode);
            let cur_str = selected_kind.and_then(|k| k.2).map(|(_, s)| s).unwrap_or(state.blur_strength);
            ui.c.line(
                Point::new(ax - 3.0, cy - 7.0),
                Point::new(ax - 3.0, cy + 7.0),
                Color::white(0.14),
                1.0,
            );
            ax += 2.0;
            let mut new_mode = None;
            for (i, (m, lbl, w)) in [
                (BlurMode::Mosaic, notchneik_core::t!("Mosaic", "Ô vuông"), 48.0),
                (BlurMode::BoxBlur, notchneik_core::t!("Blur", "Mờ mịn"), 46.0),
            ]
            .iter()
            .enumerate()
            {
                let r = Rect::new(ax, cy - 9.5, *w, 19.0);
                let resp = ui.interact(wid_n("cap.blurm", i as u64), r, CursorKind::Hand);
                let active = cur_mode == *m;
                ui.c.fill_rrect(
                    r,
                    5.0,
                    if active {
                        palette::AURORA_CYAN.with_alpha(0.28)
                    } else {
                        Color::white(0.06)
                    },
                );
                ui.c.text(
                    lbl,
                    r,
                    &TextStyle::new(9.5)
                        .weight(Weight::Semibold)
                        .color(if active { palette::AURORA_CYAN } else { palette::TEXT_DIM })
                        .center(),
                );
                if resp.clicked {
                    new_mode = Some(*m);
                }
                ax += *w + 3.0;
            }
            let mut new_str = None;
            for (lvl, lbl) in [(0u8, "1"), (1, "2"), (2, "3")] {
                let r = Rect::new(ax, cy - 9.5, 19.0, 19.0);
                let resp = ui.interact(wid_n("cap.blurs", u64::from(lvl)), r, CursorKind::Hand);
                let active = cur_str == lvl;
                ui.c.fill_rrect(
                    r,
                    5.0,
                    if active {
                        palette::AURORA_VIOLET.with_alpha(0.32)
                    } else {
                        Color::white(0.06)
                    },
                );
                ui.c.text(
                    lbl,
                    r,
                    &TextStyle::new(9.5)
                        .weight(Weight::Semibold)
                        .color(if active { Color::white(1.0) } else { palette::TEXT_DIM })
                        .center(),
                );
                if resp.clicked {
                    new_str = Some(lvl);
                }
                ax += 21.0;
            }
            if let Some(m) = new_mode {
                state.blur_mode = m;
                if let Some(id) = state.selected_ann_id {
                    if matches!(state.annotation(id).map(|a| &a.kind), Some(AnnotationKind::Blur { mode, .. }) if *mode != m) {
                        state.snapshot();
                        if let Some(ann) = state.annotation_mut(id) {
                            if let AnnotationKind::Blur { mode, .. } = &mut ann.kind {
                                *mode = m;
                            }
                        }
                    }
                }
            }
            if let Some(s) = new_str {
                state.blur_strength = s;
                if let Some(id) = state.selected_ann_id {
                    if matches!(state.annotation(id).map(|a| &a.kind), Some(AnnotationKind::Blur { strength, .. }) if *strength != s) {
                        state.snapshot();
                        if let Some(ann) = state.annotation_mut(id) {
                            if let AnnotationKind::Blur { strength, .. } = &mut ann.kind {
                                *strength = s;
                            }
                        }
                    }
                }
            }
        } else if show_bubble_opts {
            let cur_style = selected_kind.and_then(|k| k.3).unwrap_or(state.bubble_style);
            ui.c.line(
                Point::new(ax - 3.0, cy - 7.0),
                Point::new(ax - 3.0, cy + 7.0),
                Color::white(0.14),
                1.0,
            );
            ax += 2.0;
            for (i, (s, lbl)) in [
                (BubbleStyle::Light, notchneik_core::t!("Light", "Sáng")),
                (BubbleStyle::Accent, notchneik_core::t!("Color", "Màu")),
                (BubbleStyle::Dark, notchneik_core::t!("Dark", "Tối")),
            ]
            .iter()
            .enumerate()
            {
                let r = Rect::new(ax, cy - 9.5, 44.0, 19.0);
                let resp = ui.interact(wid_n("cap.bstyle", i as u64), r, CursorKind::Hand);
                let active = cur_style == *s;
                ui.c.fill_rrect(
                    r,
                    5.0,
                    if active {
                        palette::AURORA_CYAN.with_alpha(0.28)
                    } else {
                        Color::white(0.06)
                    },
                );
                ui.c.text(
                    lbl,
                    r,
                    &TextStyle::new(9.5)
                        .weight(Weight::Semibold)
                        .color(if active { palette::AURORA_CYAN } else { palette::TEXT_DIM })
                        .center(),
                );
                if resp.clicked {
                    state.bubble_style = *s;
                    if let Some(id) = state.selected_ann_id {
                        if matches!(state.annotation(id).map(|a| &a.kind), Some(AnnotationKind::SpeechBubble { style, .. }) if *style != *s)
                        {
                            state.snapshot();
                            if let Some(ann) = state.annotation_mut(id) {
                                if let AnnotationKind::SpeechBubble { style, .. } = &mut ann.kind {
                                    *style = *s;
                                }
                            }
                        }
                    }
                }
                ax += 47.0;
            }
        } else if show_step_opts {
            ui.c.line(
                Point::new(ax - 3.0, cy - 7.0),
                Point::new(ax - 3.0, cy + 7.0),
                Color::white(0.14),
                1.0,
            );
            ax += 2.0;
            let next_lbl = format!("#{}", state.next_step);
            ui.c.text(
                &next_lbl,
                Rect::new(ax + 2.0, cy - 9.5, 24.0, 19.0),
                &TextStyle::new(10.5).weight(Weight::Bold).color(palette::AURORA_CYAN).tabular(),
            );
            let rr = Rect::new(ax + 28.0, cy - 9.5, 66.0, 19.0);
            let resp = ui.interact(wid("cap.stepreset"), rr, CursorKind::Hand);
            ui.c.fill_rrect(rr, 5.0, Color::white(if resp.hovered { 0.14 } else { 0.06 }));
            ui.c.text(
                notchneik_core::t!("Reset 1", "Đặt lại 1"),
                rr,
                &TextStyle::new(9.5).weight(Weight::Semibold).center(),
            );
            if resp.clicked {
                cmd = Some(TbCmd::ResetSteps);
            }
        }

        y_actions = tray.bottom() + 6.0;
    } else {
        ui.c.line(
            Point::new(tb_rect.x + 8.0, y_actions - 3.5),
            Point::new(tb_rect.right() - 8.0, y_actions - 3.5),
            Color::white(0.09),
            1.0,
        );
    }

    // Hàng 3: Kính lúp bên trái · Hủy / Kệ tệp / Lưu / Sao chép gọn gàng bên phải.
    let loupe_r = Rect::new(tb_rect.x + 8.0, y_actions, 56.0, 26.0);
    let loupe_resp = ui.interact(wid("cap.loupe"), loupe_r, CursorKind::Hand);
    if loupe_enabled {
        ui.c.fill_rrect(loupe_r, 7.0, palette::AURORA_CYAN.with_alpha(0.18));
        ui.c.stroke_rrect(loupe_r, 7.0, palette::AURORA_CYAN.with_alpha(0.55), 1.0);
    } else {
        ui.c.fill_rrect(loupe_r, 7.0, Color::white(if loupe_resp.hovered { 0.12 } else { 0.06 }));
    }
    let lcol = if loupe_enabled { palette::AURORA_CYAN } else { palette::TEXT_DIM };
    ui.c.icon(
        Icon::Loupe,
        Rect::from_center(Point::new(loupe_r.x + 14.0, loupe_r.center().y), 13.0, 13.0),
        lcol,
    );
    let ltxt = format!("{}×", state.loupe_zoom);
    ui.c.text(
        &ltxt,
        Rect::new(loupe_r.x + 22.0, loupe_r.y, loupe_r.w - 26.0, loupe_r.h),
        &TextStyle::new(10.5).weight(Weight::Semibold).color(lcol).center().tabular(),
    );
    if loupe_resp.hovered {
        hovered_tip = Some((
            loupe_r.center().x,
            notchneik_core::t!("Pixel loupe (scroll = zoom)", "Kính lúp (cuộn chuột đổi zoom)"),
        ));
    }
    if loupe_resp.clicked {
        cmd = Some(TbCmd::ToggleLoupe);
    }

    let mut rx = tb_rect.right() - 8.0;
    let draw_action = |ui: &mut Ui, id: &str, rx: &mut f32, w: f32, icon: Icon, label: &str, kind: u8| -> bool {
        *rx -= w;
        let r = Rect::new(*rx, y_actions, w, 26.0);
        *rx -= 5.0;
        let resp = ui.interact(wid(id), r, CursorKind::Hand);
        let fg = if kind == 2 {
            Color::hex(0x051018)
        } else if kind == 0 && resp.hovered {
            palette::RED
        } else {
            palette::TEXT
        };
        if kind == 2 {
            ui.c.fill_rrect_gradient(
                r,
                7.0,
                if resp.hovered {
                    palette::AURORA_CYAN
                } else {
                    palette::AURORA_CYAN.with_alpha(0.92)
                },
                if resp.hovered { palette::BLUE } else { palette::AURORA_SKY },
                true,
            );
        } else if kind == 0 && resp.hovered {
            ui.c.fill_rrect(r, 7.0, palette::RED.with_alpha(0.18));
            ui.c.stroke_rrect(r, 7.0, palette::RED.with_alpha(0.55), 1.0);
        } else {
            ui.c.fill_rrect(r, 7.0, Color::white(if resp.hovered { 0.14 } else { 0.07 }));
            ui.c.stroke_rrect(r, 7.0, Color::white(if resp.hovered { 0.24 } else { 0.10 }), 1.0);
        }
        ui.c.icon(icon, Rect::from_center(Point::new(r.x + 13.0, r.center().y), 13.0, 13.0), fg);
        ui.c.text(
            label,
            Rect::new(r.x + 22.0, r.y, r.w - 28.0, r.h),
            &TextStyle::new(11.0).weight(Weight::Semibold).color(fg).center(),
        );
        resp.clicked
    };

    if draw_action(ui, "cap.copy", &mut rx, 88.0, Icon::Copy, notchneik_core::t!("Copy", "Sao chép"), 2) {
        cmd = Some(TbCmd::Copy);
    }
    if draw_action(ui, "cap.save", &mut rx, 74.0, Icon::Save, notchneik_core::t!("Save", "Lưu"), 1) {
        cmd = Some(TbCmd::Save);
    }
    if show_shelf_btn && draw_action(ui, "cap.shelf", &mut rx, 76.0, Icon::Tray, notchneik_core::t!("Shelf", "Kệ tệp"), 1) {
        cmd = Some(TbCmd::AddToShelf);
    }
    if draw_action(ui, "cap.cancel", &mut rx, 62.0, Icon::Close, notchneik_core::t!("Cancel", "Hủy"), 0) {
        cmd = Some(TbCmd::Cancel);
    }

    // Tooltip nổi phía trên dock khi di chuột qua công cụ.
    if let Some((tip_cx, tip_text)) = hovered_tip {
        let tst = TextStyle::new(11.0).weight(Weight::Medium).center();
        let tw = (ui.c.measure(tip_text, &tst, 260.0).0 + 18.0).max(60.0);
        let ty = if tb_rect.y >= 34.0 {
            tb_rect.y - 30.0
        } else {
            tb_rect.bottom() + 8.0
        };
        let tr = Rect::new((tip_cx - tw * 0.5).clamp(6.0, (vp_w - tw - 6.0).max(6.0)), ty, tw, 24.0);
        ui.c.fill_rrect(tr, 7.0, Color::rgba(0.05, 0.06, 0.09, 0.96));
        ui.c.stroke_rrect(tr, 7.0, Color::white(0.20), 1.0);
        ui.c.text(tip_text, tr, &tst);
    }

    // --- 3. Popup OCR nổi (luôn nằm ngoài vùng chọn và tránh đè thanh công cụ) ---
    if ocr_popup_open {
        use crate::services::ocr::{OcrLangChoice, OcrLangPack};
        let downloading = ocr_download.as_ref().filter(|d| !d.done && d.error.is_none());
        let missing_pack: Option<OcrLangPack> = match ocr_choice {
            OcrLangChoice::Pack(p) if !ocr::is_pack_installed(p) => Some(p),
            OcrLangChoice::Auto if !ocr::has_any_pack() => Some(OcrLangPack::ViLatin),
            _ => None,
        };
        let compact = downloading.is_some() || missing_pack.is_some();
        let popup_h = if compact { OCR_POPUP_COMPACT_H } else { OCR_POPUP_H };

        let sel = state
            .selection_log(vp_w, vp_h)
            .unwrap_or(notchneik_core::capture::raster::CropRect {
                x: 0.0,
                y: 0.0,
                w: vp_w,
                h: vp_h,
            });
        let (px, py) = compute_editor_ocr_popup_pos(
            sel,
            (ocr_rect.x, ocr_rect.y, ocr_rect.w, ocr_rect.h),
            (tb_rect.x, tb_rect.y, tb_rect.w, tb_rect.h),
            OCR_POPUP_W,
            popup_h,
            vp_w,
            vp_h,
        );
        let pr = Rect::new(px, py, OCR_POPUP_W, popup_h);
        ui_rects.push(pr);
        let _ = ui.interact(wid("cap.ocr.popup"), pr, CursorKind::Arrow);

        // Nền thẻ tối bo góc sắc nét kèm bóng đổ mềm.
        let accent_blue = Color::hex(0x0A84FF);
        let accent_sky = Color::hex(0x60A5FA);
        ui.c.fill_rrect(pr.offset(0.0, 6.0), 14.0, Color::black(0.46));
        ui.c.fill_rrect(pr, 14.0, Color::rgba(0.055, 0.075, 0.115, 0.97));
        ui.c.stroke_rrect(pr.inset(0.5, 0.5), 13.5, Color::white(0.14), 1.0);

        // Hàng tiêu đề: icon ScanText xanh + "Văn bản từ ảnh" + badge dòng/ms + nút đóng ×.
        ui.c.icon(
            Icon::ScanText,
            Rect::from_center(Point::new(pr.x + 22.0, pr.y + 23.0), 15.0, 15.0),
            accent_blue,
        );
        ui.c.text(
            notchneik_core::t!("Text from image", "Văn bản từ ảnh"),
            Rect::new(pr.x + 36.0, pr.y + 13.0, 160.0, 20.0),
            &TextStyle::new(13.5).weight(Weight::Bold).color(palette::TEXT),
        );
        let close_r = Rect::new(pr.right() - 34.0, pr.y + 11.0, 24.0, 24.0);
        let close_resp = ui.interact(wid("cap.ocr.close"), close_r, CursorKind::Hand);
        if close_resp.hovered {
            ui.c.fill_circle(close_r.center(), 11.5, Color::white(0.10));
        }
        ui.c.icon(Icon::Close, Rect::from_center(close_r.center(), 11.5, 11.5), palette::TEXT_DIM);
        if close_resp.clicked {
            cmd = Some(TbCmd::CloseOcr);
        }

        if !compact {
            if let Some(res) = ocr_result {
                let line_count = res.lines.len();
                let badge_txt = notchneik_core::tf!("{line_count} lines · {} ms", "{line_count} dòng · {} ms", res.elapsed_ms);
                let badge_st = TextStyle::new(10.5).weight(Weight::Semibold).color(accent_sky).tabular().center();
                let bw = (ui.c.measure(&badge_txt, &badge_st, 160.0).0 + 18.0).clamp(76.0, 140.0);
                let br = Rect::new(close_r.x - bw - 8.0, pr.y + 13.0, bw, 20.0);
                ui.c.fill_rrect(br, 10.0, accent_blue.with_alpha(0.16));
                ui.c.stroke_rrect(br.inset(0.5, 0.5), 9.5, accent_blue.with_alpha(0.32), 1.0);
                ui.c.text(&badge_txt, br, &badge_st);
            }
        }

        // Hàng chọn ngôn ngữ OCR dạng viên thuốc (chấm tròn nhỏ với gói chưa tải).
        let pills_y = pr.y + 44.0;
        let pills_h = 24.0;
        let pill_gap = 5.0;
        let lang_items: [(OcrLangChoice, &str, &str, bool); 6] = [
            (
                OcrLangChoice::Auto,
                notchneik_core::t!("Auto", "Tự động"),
                notchneik_core::t!("Auto-detect from installed packs", "Tự động nhận diện từ các gói đã tải"),
                ocr::has_any_pack(),
            ),
            (
                OcrLangChoice::Pack(OcrLangPack::ViLatin),
                notchneik_core::t!("Vi·En", "Việt·Anh"),
                notchneik_core::t!("Vietnamese · English · Latin", "Tiếng Việt · Anh · Latin"),
                ocr::is_pack_installed(OcrLangPack::ViLatin),
            ),
            (
                OcrLangChoice::Pack(OcrLangPack::CjkJa),
                notchneik_core::t!("ZH·JA", "Trung·Nhật"),
                notchneik_core::t!("Chinese · Japanese · English", "Tiếng Trung · Nhật · Anh"),
                ocr::is_pack_installed(OcrLangPack::CjkJa),
            ),
            (
                OcrLangChoice::Pack(OcrLangPack::Korean),
                notchneik_core::t!("KO", "Hàn"),
                notchneik_core::t!("Korean", "Tiếng Hàn"),
                ocr::is_pack_installed(OcrLangPack::Korean),
            ),
            (
                OcrLangChoice::Pack(OcrLangPack::Cyrillic),
                notchneik_core::t!("RU", "Nga"),
                notchneik_core::t!("Russian · Cyrillic", "Tiếng Nga · Cyrillic"),
                ocr::is_pack_installed(OcrLangPack::Cyrillic),
            ),
            (
                OcrLangChoice::Pack(OcrLangPack::Thai),
                notchneik_core::t!("TH", "Thái"),
                notchneik_core::t!("Thai", "Tiếng Thái"),
                ocr::is_pack_installed(OcrLangPack::Thai),
            ),
        ];

        let mut hovered_tip: Option<(Rect, &str)> = None;
        let mut lx = pr.x + 14.0;
        for (idx, (choice, short_lbl, full_tip, installed)) in lang_items.iter().enumerate() {
            let active = ocr_choice == *choice;
            let show_dot = !matches!(choice, OcrLangChoice::Auto) && !installed;
            let lbl_st = TextStyle::new(10.5)
                .weight(if active { Weight::Semibold } else { Weight::Medium })
                .color(if active { accent_sky } else { palette::TEXT_DIM });
            let tw = ui.c.measure(short_lbl, &lbl_st, 120.0).0;
            let pw = (tw + 16.0 + if show_dot { 9.0 } else { 0.0 }).ceil();
            let lr = Rect::new(lx, pills_y, pw, pills_h);
            lx += pw + pill_gap;

            let resp = ui.interact(wid_n("cap.ocr.lang", idx as u64), lr, CursorKind::Hand);
            if resp.hovered {
                hovered_tip = Some((lr, *full_tip));
            }
            let bg = if active {
                accent_blue.with_alpha(0.20)
            } else if resp.hovered {
                Color::white(0.08)
            } else {
                Color::white(0.03)
            };
            let border = if active {
                accent_blue.with_alpha(0.85)
            } else if resp.hovered {
                Color::white(0.24)
            } else {
                Color::white(0.14)
            };
            ui.c.fill_rrect(lr, pills_h / 2.0, bg);
            ui.c.stroke_rrect(lr.inset(0.5, 0.5), (pills_h - 1.0) / 2.0, border, 1.0);
            let txt_r = Rect::new(lr.x + 8.0, lr.y, tw + 2.0, lr.h);
            ui.c.text(short_lbl, txt_r, &lbl_st);
            if show_dot {
                ui.c.fill_circle(
                    Point::new(lr.right() - 8.5, lr.center().y),
                    2.2,
                    if active { accent_sky } else { palette::TEXT_DIM.with_alpha(0.75) },
                );
            }
            if resp.clicked && !active {
                cmd = Some(TbCmd::SelectOcrLang(*choice));
            }
        }

        let content_top = pills_y + pills_h + 10.0;
        if let Some(dl) = downloading {
            let body = Rect::new(pr.x + 14.0, content_top, pr.w - 28.0, pr.bottom() - content_top - 14.0);
            let frac = if dl.total_bytes > 0 {
                (dl.downloaded_bytes as f64 / dl.total_bytes as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let txt = notchneik_core::tf!(
                "Downloading {}… {} / {}",
                "Đang tải {}… {} / {}",
                dl.pack.label(),
                format_bytes(dl.downloaded_bytes),
                format_bytes(dl.total_bytes)
            );
            ui.c.text(
                &txt,
                Rect::new(body.x, body.y + 8.0, body.w, 22.0),
                &TextStyle::new(12.0).color(palette::TEXT),
            );
            let bar = Rect::new(body.x, body.y + 40.0, body.w, 7.0);
            ui.c.fill_rrect(bar, 3.5, Color::white(0.12));
            ui.c.fill_rrect_gradient(
                Rect::new(bar.x, bar.y, (bar.w * frac).max(6.0), bar.h),
                3.5,
                accent_blue,
                accent_sky,
                true,
            );
        } else if let Some(pack) = missing_pack {
            let mb = ((pack.approx_size_bytes() as f64 / (1024.0 * 1024.0)).round() as u64).max(1);
            let pack_name = match pack {
                OcrLangPack::ViLatin => notchneik_core::t!("Vietnamese · English · Latin", "Tiếng Việt · Anh · Latin"),
                OcrLangPack::CjkJa => notchneik_core::t!("Chinese · Japanese", "Tiếng Trung · Nhật"),
                OcrLangPack::Korean => notchneik_core::t!("Korean", "Tiếng Hàn"),
                OcrLangPack::Cyrillic => notchneik_core::t!("Russian · Cyrillic", "Tiếng Nga · Cyrillic"),
                OcrLangPack::Thai => notchneik_core::t!("Thai", "Tiếng Thái"),
            };
            let msg = notchneik_core::tf!(
                "Download OCR pack {pack_name} (~{mb} MB · SHA-256 · 100% local)",
                "Cần tải gói OCR {pack_name} (~{mb} MB · SHA-256 · chạy 100% cục bộ)"
            );
            ui.c.text(
                &msg,
                Rect::new(pr.x + 14.0, content_top + 2.0, pr.w - 28.0, 42.0),
                &TextStyle::new(12.0).color(palette::TEXT).wrap().line_spacing(1.38).top(),
            );

            let btn_y = pr.bottom() - 44.0;
            let btn_h = 30.0;
            let dl_lbl = notchneik_core::tf!("Download (~{mb} MB)", "Tải ngay (~{mb} MB)");
            let dl_st = TextStyle::new(12.0).weight(Weight::Semibold).color(palette::TEXT);
            let dl_w = (ui.c.measure(&dl_lbl, &dl_st, 220.0).0 + 38.0).clamp(132.0, 196.0);
            let dl_r = Rect::new(pr.x + 14.0, btn_y, dl_w, btn_h);
            let dl_resp = ui.interact(wid("cap.ocr.dl"), dl_r, CursorKind::Hand);
            ui.c.fill_rrect(dl_r, 8.0, if dl_resp.hovered { Color::hex(0x2563EB) } else { accent_blue });
            ui.c.icon(
                Icon::Save,
                Rect::from_center(Point::new(dl_r.x + 16.0, dl_r.center().y), 13.0, 13.0),
                palette::TEXT,
            );
            ui.c.text(&dl_lbl, Rect::new(dl_r.x + 28.0, dl_r.y, dl_r.w - 34.0, dl_r.h), &dl_st);
            if dl_resp.clicked {
                cmd = Some(TbCmd::DownloadOcrPack(pack));
            }

            let cancel_r = Rect::new(dl_r.right() + 8.0, btn_y, 72.0, btn_h);
            let cancel_resp = ui.interact(wid("cap.ocr.dl.cancel"), cancel_r, CursorKind::Hand);
            ui.c.fill_rrect(
                cancel_r,
                8.0,
                if cancel_resp.hovered {
                    Color::white(0.10)
                } else {
                    Color::white(0.04)
                },
            );
            ui.c.stroke_rrect(cancel_r.inset(0.5, 0.5), 7.5, Color::white(0.18), 1.0);
            ui.c.icon(
                Icon::Close,
                Rect::from_center(Point::new(cancel_r.x + 16.0, cancel_r.center().y), 11.0, 11.0),
                palette::TEXT_DIM,
            );
            ui.c.text(
                notchneik_core::t!("Cancel", "Huỷ"),
                Rect::new(cancel_r.x + 26.0, cancel_r.y, cancel_r.w - 30.0, cancel_r.h),
                &TextStyle::new(12.0).weight(Weight::Medium).color(palette::TEXT),
            );
            if cancel_resp.clicked {
                cmd = Some(TbCmd::CancelOcrDownloadPrompt);
            }
        } else {
            let body = Rect::new(pr.x + 14.0, content_top, pr.w - 28.0, pr.bottom() - content_top - 52.0);
            if state.ocr_busy {
                ui.c.fill_rrect(body, 10.0, Color::rgba(0.03, 0.045, 0.08, 0.85));
                ui.c.stroke_rrect(body.inset(0.5, 0.5), 9.5, Color::white(0.10), 1.0);
                ui.c.text(
                    notchneik_core::t!("Recognizing text…", "Đang nhận diện văn bản…"),
                    body,
                    &TextStyle::new(12.0).color(palette::TEXT_DIM).center(),
                );
            } else if let Some(err) = ocr_error {
                ui.c.fill_rrect(body, 10.0, Color::rgba(0.03, 0.045, 0.08, 0.85));
                ui.c.stroke_rrect(body.inset(0.5, 0.5), 9.5, palette::RED.with_alpha(0.35), 1.0);
                ui.c.text(err, body.inset(10.0, 8.0), &TextStyle::new(11.5).color(palette::RED).wrap().top());
            } else if ocr_result.is_some() {
                let editor_box = body;
                let text_inner = editor_box.inset(10.0, 8.0);
                ocr_text_box = Some(editor_box);
                ocr_text_inner = Some(text_inner);
                let _ = ui.interact(wid("cap.ocr.text"), editor_box, CursorKind::Text);

                ui.c.fill_rrect(editor_box, 10.0, Color::rgba(0.03, 0.045, 0.08, 0.85));
                if ocr_editing {
                    ui.c.stroke_rrect(editor_box.inset(0.5, 0.5), 9.5, accent_blue.with_alpha(0.85), 1.0);
                } else {
                    ui.c.stroke_rrect(editor_box.inset(0.5, 0.5), 9.5, Color::white(0.11), 1.0);
                }

                let txt = ocr_editor.text();
                let text_st = ocr_text_style();
                let text_h = if txt.is_empty() {
                    text_inner.h
                } else {
                    ui.c.measure(&txt, &text_st, text_inner.w).1
                };
                let caret_local = ui.c.caret_rect(&txt, &text_st, text_inner.w, ocr_editor.caret());
                let total_h = text_h.max(caret_local.bottom() + 4.0);
                let max_scroll = (total_h - text_inner.h).max(0.0);
                if *ocr_scroll_to_caret {
                    if caret_local.y < *ocr_scroll {
                        *ocr_scroll = caret_local.y;
                    } else if caret_local.bottom() > *ocr_scroll + text_inner.h {
                        *ocr_scroll = caret_local.bottom() - text_inner.h;
                    }
                    *ocr_scroll_to_caret = false;
                }
                *ocr_scroll = ocr_scroll.clamp(0.0, max_scroll);

                ui.c.clip(text_inner);
                if let Some((a, b)) = ocr_editor.selection() {
                    for sr in ui.c.selection_rects(&txt, &text_st, text_inner.w, a, b) {
                        ui.c.fill_rect(sr.offset(text_inner.x, text_inner.y - *ocr_scroll), accent_blue.with_alpha(0.32));
                    }
                }
                if txt.is_empty() && !ocr_editing {
                    ui.c.text(
                        notchneik_core::t!("No text detected · Click to type", "Không tìm thấy chữ · Nhấp để nhập"),
                        text_inner,
                        &TextStyle::new(12.0).color(palette::TEXT_DIM).center(),
                    );
                } else if !txt.is_empty() {
                    ui.c.text(
                        &txt,
                        Rect::new(text_inner.x, text_inner.y - *ocr_scroll, text_inner.w, total_h + 12.0),
                        &text_st,
                    );
                }
                if ocr_editing {
                    ui.c.fill_rect(caret_local.offset(text_inner.x, text_inner.y - *ocr_scroll), accent_sky);
                }
                ui.c.unclip();

                // Hàng nút hành động dưới cùng: trái "Chép hết" (viền tối), phải "Chép & Đóng" (xanh nổi bật).
                if !txt.trim().is_empty() {
                    let btn_y = pr.bottom() - 42.0;
                    let btn_h = 30.0;
                    let cp_r = Rect::new(pr.x + 14.0, btn_y, 102.0, btn_h);
                    let cp_resp = ui.interact(wid("cap.ocr.copy"), cp_r, CursorKind::Hand);
                    let cp_bg = if ocr_copied_flash {
                        palette::GREEN.with_alpha(0.20)
                    } else if cp_resp.hovered {
                        Color::white(0.10)
                    } else {
                        Color::white(0.04)
                    };
                    let cp_border = if ocr_copied_flash {
                        palette::GREEN.with_alpha(0.70)
                    } else {
                        Color::white(0.18)
                    };
                    ui.c.fill_rrect(cp_r, 8.0, cp_bg);
                    ui.c.stroke_rrect(cp_r.inset(0.5, 0.5), 7.5, cp_border, 1.0);
                    ui.c.icon(
                        if ocr_copied_flash { Icon::Check } else { Icon::Copy },
                        Rect::from_center(Point::new(cp_r.x + 16.0, cp_r.center().y), 12.5, 12.5),
                        if ocr_copied_flash { palette::GREEN } else { palette::TEXT },
                    );
                    let cp_lbl = if ocr_copied_flash {
                        notchneik_core::t!("Copied", "Đã chép")
                    } else {
                        notchneik_core::t!("Copy all", "Chép hết")
                    };
                    ui.c.text(
                        cp_lbl,
                        Rect::new(cp_r.x + 28.0, cp_r.y, cp_r.w - 34.0, cp_r.h),
                        &TextStyle::new(12.0)
                            .weight(Weight::Semibold)
                            .color(if ocr_copied_flash { palette::GREEN } else { palette::TEXT }),
                    );
                    if cp_resp.clicked {
                        cmd = Some(TbCmd::CopyOcrText(txt.clone()));
                    }

                    let done_lbl = notchneik_core::t!("Copy & Close", "Chép & Đóng");
                    let done_st = TextStyle::new(12.0).weight(Weight::Semibold).color(palette::TEXT);
                    let done_w = (ui.c.measure(done_lbl, &done_st, 160.0).0 + 36.0).clamp(112.0, 148.0);
                    let done_r = Rect::new(pr.right() - 14.0 - done_w, btn_y, done_w, btn_h);
                    let done_resp = ui.interact(wid("cap.ocr.copyclose"), done_r, CursorKind::Hand);
                    ui.c.fill_rrect(done_r, 8.0, if done_resp.hovered { Color::hex(0x2563EB) } else { accent_blue });
                    ui.c.icon(
                        Icon::Check,
                        Rect::from_center(Point::new(done_r.x + 16.0, done_r.center().y), 12.5, 12.5),
                        palette::TEXT,
                    );
                    ui.c.text(done_lbl, Rect::new(done_r.x + 28.0, done_r.y, done_r.w - 34.0, done_r.h), &done_st);
                    if done_resp.clicked {
                        cmd = Some(TbCmd::CopyOcrAndClose(txt));
                    }
                }
            }
        }

        // Tooltip nổi phía dưới viên chọn ngôn ngữ khi di chuột vào (vẽ sau cùng để nổi lên trên).
        if let Some((anchor, tip)) = hovered_tip {
            let tip_st = TextStyle::new(11.5).weight(Weight::Medium).color(palette::TEXT).center();
            let tw = (ui.c.measure(tip, &tip_st, 280.0).0 + 20.0).clamp(80.0, 260.0);
            let tx = (anchor.center().x - tw * 0.5).clamp(pr.x + 8.0, pr.right() - tw - 8.0);
            let tr = Rect::new(tx, anchor.bottom() + 6.0, tw, 26.0);
            ui.c.fill_rrect(tr.offset(0.0, 3.0), 7.0, Color::black(0.42));
            ui.c.fill_rrect(tr, 7.0, Color::rgba(0.07, 0.09, 0.14, 0.98));
            ui.c.stroke_rrect(tr.inset(0.5, 0.5), 6.5, Color::white(0.18), 1.0);
            ui.c.text(tip, tr, &tip_st);
        }
    }

    TbOutput {
        cmd,
        ui_rects,
        tb_rect,
        ocr_text_box,
        ocr_text_inner,
    }
}
