//! Trang Dashboard dạng lưới 2 cột Carousel: mỗi ô xoay vòng độc lập qua
//! 6 mini-widget (Thời tiết, Telemetry, Pomodoro, Uống nước, Lịch & Âm lịch,
//! Thiết bị) bằng con lăn chuột hoặc nút mũi tên nhỏ.

use crate::commands::{Command, PomodoroCmd};
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::{wid, wid_n, CursorKind, Ui};
use notchneik_core::agent_usage::{self, AgentProvider};
use notchneik_core::datetime::{fmt_countdown, Date};
use notchneik_core::geom::{palette, Color, Point, Rect};
use notchneik_core::i18n::Text;
use notchneik_core::lunar;
use notchneik_core::pomodoro::phase_name;
use notchneik_core::telemetry::fmt_speed;
use notchneik_core::water::{fmt_liters, today_ml};
use notchneik_core::weather;

const WEATHER_TITLE: Text = Text::new("Weather", "Thời tiết");
const TELEMETRY_TITLE: Text = Text::new("System", "Hệ thống");
const POMO_TITLE: Text = Text::new("Pomodoro", "Pomodoro");
const WATER_TITLE: Text = Text::new("Water", "Nước");
const CAL_TITLE: Text = Text::new("Calendar", "Lịch");
const DEV_TITLE: Text = Text::new("Devices", "Thiết bị");
const AGENT_TITLE: Text = Text::new("Agent", "Agent");
const LOADING: Text = Text::new("Loading…", "Đang tải…");
const NO_DEVICES: Text = Text::new("No wireless devices", "Không có thiết bị");
const LUNAR_SUFFIX: Text = Text::new("Lunar", "Âm lịch");
const HOANG_DAO: Text = Text::new("Auspicious", "Ngày Hoàng Đạo");
const DETAILS_BTN: Text = Text::new("Details", "Chi tiết");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiniWidget {
    Weather,
    Telemetry,
    Pomodoro,
    Water,
    Calendar,
    Devices,
    AgentUsage,
}

impl MiniWidget {
    pub const ALL: [MiniWidget; 7] = [
        MiniWidget::Weather,
        MiniWidget::Telemetry,
        MiniWidget::Pomodoro,
        MiniWidget::Water,
        MiniWidget::Calendar,
        MiniWidget::Devices,
        MiniWidget::AgentUsage,
    ];

    fn title(self) -> &'static str {
        match self {
            MiniWidget::Weather => WEATHER_TITLE.get(),
            MiniWidget::Telemetry => TELEMETRY_TITLE.get(),
            MiniWidget::Pomodoro => POMO_TITLE.get(),
            MiniWidget::Water => WATER_TITLE.get(),
            MiniWidget::Calendar => CAL_TITLE.get(),
            MiniWidget::Devices => DEV_TITLE.get(),
            MiniWidget::AgentUsage => AGENT_TITLE.get(),
        }
    }

    fn icon(self) -> (Icon, Color) {
        match self {
            MiniWidget::Weather => (Icon::Cloud, palette::AURORA_SKY),
            MiniWidget::Telemetry => (Icon::Activity, palette::AURORA_CYAN),
            MiniWidget::Pomodoro => (Icon::Timer, Color::hex(0xFF7A59)),
            MiniWidget::Water => (Icon::Drop, palette::WATER),
            MiniWidget::Calendar => (Icon::Calendar, palette::AURORA_VIOLET),
            MiniWidget::Devices => (Icon::Battery, palette::GREEN),
            MiniWidget::AgentUsage => (Icon::Sparkle, palette::AURORA_CYAN),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DashboardUi {
    pub left: usize,
    pub right: usize,
    pub agent_provider: AgentProvider,
}

impl Default for DashboardUi {
    fn default() -> Self {
        Self {
            left: 6,
            right: 1,
            agent_provider: AgentProvider::Antigravity,
        }
    }
}

/// Xoay vòng chỉ số carousel trong `[0, len)`.
pub fn cycle_index(idx: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    ((idx as isize + delta).rem_euclid(len as isize)) as usize
}

pub fn draw(ui: &mut Ui, st: &mut AppState, body: Rect) {
    let pad_x = 16.0;
    let gap = 10.0;
    let top = body.y + 38.0;
    let h = (body.bottom() - 8.0 - top).max(76.0);
    let card_w = (body.w - pad_x * 2.0 - gap) / 2.0;
    let left_r = Rect::new(body.x + pad_x, top, card_w, h);
    let right_r = Rect::new(left_r.right() + gap, top, card_w, h);
    let len = MiniWidget::ALL.len();

    for (slot, rect) in [(0usize, left_r), (1usize, right_r)] {
        let cur = if slot == 0 {
            &mut st.ui.dashboard.left
        } else {
            &mut st.ui.dashboard.right
        };
        let idx = *cur % len;
        *cur = idx;
        let kind = MiniWidget::ALL[idx];

        ui.c.fill_rrect(rect, 14.0, palette::SURFACE);
        ui.c.stroke_rrect(rect.inset(0.5, 0.5), 13.5, Color::white(0.10), 1.0);

        // Header mini: icon + tiêu đề + nút < > xoay vòng carousel.
        let (ico, col) = kind.icon();
        ui.c.icon(ico, Rect::new(rect.x + 10.0, rect.y + 9.0, 12.0, 12.0), col);
        let title_r = Rect::new(rect.x + 26.0, rect.y + 6.0, rect.w - 72.0, 18.0);
        let header_title = if kind == MiniWidget::AgentUsage {
            st.ui.dashboard.agent_provider.label()
        } else {
            kind.title()
        };
        if kind == MiniWidget::AgentUsage {
            let resp = ui.interact(wid_n("dash.agent.provider", slot as u64), title_r, CursorKind::Hand);
            let title_col = if resp.hovered { palette::TEXT } else { palette::TEXT_DIM };
            ui.c.text(
                header_title,
                title_r,
                &TextStyle::new(11.0).weight(Weight::Semibold).color(title_col),
            );
            if resp.clicked {
                st.ui.dashboard.agent_provider = st.ui.dashboard.agent_provider.next();
            }
        } else {
            ui.c.text(
                header_title,
                title_r,
                &TextStyle::new(11.0).weight(Weight::Semibold).color(palette::TEXT_DIM),
            );
        }
        let prev_r = Rect::new(rect.right() - 40.0, rect.y + 6.0, 16.0, 16.0);
        let next_r = Rect::new(rect.right() - 22.0, rect.y + 6.0, 16.0, 16.0);
        if ui
            .icon_button(wid_n("dash.prev", slot as u64), prev_r, Icon::ChevronLeft, palette::TEXT_DIM, 11.0)
            .clicked
        {
            let cur = if slot == 0 {
                &mut st.ui.dashboard.left
            } else {
                &mut st.ui.dashboard.right
            };
            *cur = cycle_index(*cur, -1, len);
        }
        if ui
            .icon_button(wid_n("dash.next", slot as u64), next_r, Icon::ChevronRight, palette::TEXT_DIM, 11.0)
            .clicked
        {
            let cur = if slot == 0 {
                &mut st.ui.dashboard.left
            } else {
                &mut st.ui.dashboard.right
            };
            *cur = cycle_index(*cur, 1, len);
        }

        let inner = Rect::new(rect.x + 10.0, rect.y + 26.0, rect.w - 20.0, (rect.h - 32.0).max(20.0));
        match kind {
            MiniWidget::Weather => draw_weather(ui, st, inner, slot),
            MiniWidget::Telemetry => draw_telemetry(ui, st, inner),
            MiniWidget::Pomodoro => draw_pomodoro(ui, st, inner),
            MiniWidget::Water => draw_water(ui, st, inner),
            MiniWidget::Calendar => draw_calendar(ui, st, inner, slot),
            MiniWidget::Devices => draw_devices(ui, st, inner),
            MiniWidget::AgentUsage => draw_agent_usage(ui, st, inner, slot),
        }

        // Chấm chỉ báo vị trí carousel ở mép dưới thẻ.
        let dot_gap = 6.0;
        let total_w = (len - 1) as f32 * dot_gap;
        let dx0 = rect.center().x - total_w / 2.0;
        let dy = rect.bottom() - 6.0;
        for i in 0..len {
            let active = i == idx;
            ui.c.fill_circle(
                Point::new(dx0 + i as f32 * dot_gap, dy),
                if active { 2.0 } else { 1.3 },
                if active { col } else { Color::white(0.22) },
            );
        }
    }
}

fn draw_weather(ui: &mut Ui, st: &mut AppState, r: Rect, slot: usize) {
    // Đăng ký vùng nhấp của cả thẻ trước, các nút thao tác đăng ký sau để nằm trên cùng.
    let card_resp = ui.interact(wid_n("dash.wx.open", slot as u64), r, CursorKind::Hand);
    let btn_y = if st.weather.is_some() { r.y + 35.0 } else { r.bottom() - 20.0 };
    let refresh_r = Rect::new(r.right() - 18.0, btn_y, 18.0, 18.0);
    let detail_w = 54.0;
    let detail_r = Rect::new(refresh_r.x - detail_w - 4.0, btn_y, detail_w, 18.0);

    let detail_resp = ui.interact(wid_n("dash.wx.detail", slot as u64), detail_r, CursorKind::Hand);
    let detail_bg = if detail_resp.hovered {
        palette::AURORA_SKY.with_alpha(0.28)
    } else {
        palette::AURORA_SKY.with_alpha(0.16)
    };
    ui.c.fill_rrect(detail_r, 9.0, detail_bg);
    ui.c.text(
        &DETAILS_BTN,
        detail_r,
        &TextStyle::new(9.5).weight(Weight::Semibold).color(palette::AURORA_SKY).center(),
    );

    let refresh_clicked = ui
        .icon_button(
            wid_n("dash.wx.refresh", slot as u64),
            refresh_r,
            Icon::Reset,
            palette::TEXT_DIM,
            11.0,
        )
        .clicked;

    let Some(w) = st.weather.as_ref() else {
        ui.c.text(&LOADING, r, &TextStyle::new(11.5).color(palette::TEXT_DIM).center());
        if refresh_clicked {
            st.cmds.push(Command::RefreshWeather);
        } else if detail_resp.clicked || card_resp.clicked {
            st.cmds.push(Command::OpenWeather);
        }
        return;
    };
    let temp = format!("{:.0}°", w.temp_c);
    ui.c.text(
        &temp,
        Rect::new(r.x, r.y + 2.0, 68.0, 32.0),
        &TextStyle::new(26.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );
    let cond = weather::condition_label(w.code);
    ui.c.text(
        cond,
        Rect::new(r.x + 68.0, r.y + 4.0, (r.w - 68.0).max(20.0), 16.0),
        &TextStyle::new(11.0).weight(Weight::Semibold).color(palette::AURORA_SKY),
    );
    let hl = match (w.high_c, w.low_c) {
        (Some(hi), Some(lo)) => format!("H:{hi:.0}°  L:{lo:.0}°"),
        _ => String::new(),
    };
    if !hl.is_empty() {
        ui.c.text(
            &hl,
            Rect::new(r.x + 68.0, r.y + 20.0, (r.w - 68.0).max(20.0), 14.0),
            &TextStyle::new(10.0).color(palette::TEXT_DIM).tabular(),
        );
    }
    let city = if w.city.is_empty() { "—" } else { &w.city };
    ui.c.text(
        city,
        Rect::new(r.x, r.y + 37.0, (detail_r.x - r.x - 6.0).max(40.0), 14.0),
        &TextStyle::new(10.5).color(palette::TEXT_DIM),
    );
    if refresh_clicked {
        st.cmds.push(Command::RefreshWeather);
    } else if detail_resp.clicked || card_resp.clicked {
        st.cmds.push(Command::OpenWeather);
    }
}

fn draw_bar_row(ui: &mut Ui, label: &str, pct: f32, val: &str, row_r: Rect, col: Color) {
    let (x, y, w) = (row_r.x, row_r.y, row_r.w);
    ui.c.text(label, Rect::new(x, y, 30.0, 12.0), &TextStyle::new(9.5).color(palette::TEXT_DIM));
    let bar = Rect::new(x + 32.0, y + 3.5, (w - 78.0).max(30.0), 4.5);
    ui.c.fill_rrect(bar, 2.2, palette::TRACK);
    let fill_w = bar.w * (pct / 100.0).clamp(0.0, 1.0);
    if fill_w > 0.5 {
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, fill_w.max(4.0), bar.h), 2.2, col);
    }
    ui.c.text(
        val,
        Rect::new(x + w - 44.0, y, 44.0, 12.0),
        &TextStyle::new(9.5).weight(Weight::Semibold).right().tabular().color(palette::TEXT),
    );
}

fn draw_telemetry(ui: &mut Ui, st: &AppState, r: Rect) {
    let t = &st.telemetry;
    draw_bar_row(
        ui,
        "CPU",
        t.cpu_pct,
        &format!("{:.0}%", t.cpu_pct),
        Rect::new(r.x, r.y, r.w, 12.0),
        palette::AURORA_CYAN,
    );
    draw_bar_row(
        ui,
        "RAM",
        t.ram_pct,
        &format!("{:.0}%", t.ram_pct),
        Rect::new(r.x, r.y + 14.0, r.w, 12.0),
        palette::AURORA_VIOLET,
    );
    if let Some(vram) = t.gpu_vram_pct {
        draw_bar_row(
            ui,
            "GPU",
            vram,
            &format!("{vram:.0}%"),
            Rect::new(r.x, r.y + 28.0, r.w, 12.0),
            palette::ORANGE,
        );
    }
    let net_y = if t.gpu_vram_pct.is_some() { r.y + 42.0 } else { r.y + 30.0 };
    let net = format!("↓ {}   ↑ {}", fmt_speed(t.net_down_kbps), fmt_speed(t.net_up_kbps));
    ui.c.text(
        &net,
        Rect::new(r.x, net_y, r.w, 13.0),
        &TextStyle::new(9.5).color(palette::TEXT_DIM).tabular(),
    );
}

fn draw_pomodoro(ui: &mut Ui, st: &mut AppState, r: Rect) {
    let rem = st.pomodoro.remaining(st.wall);
    let frac = st.pomodoro.progress(st.wall);
    let c = Point::new(r.x + 22.0, r.y + 26.0);
    ui.c.ring(c, 18.0, 3.5, frac, palette::TRACK, Color::hex(0xFF7A59));
    ui.c.text(
        &fmt_countdown(rem),
        Rect::new(r.x + 48.0, r.y + 6.0, r.w - 82.0, 22.0),
        &TextStyle::new(18.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );
    let label = phase_name(&st.settings.pomodoro, st.pomodoro.phase);
    ui.c.text(
        label,
        Rect::new(r.x + 48.0, r.y + 28.0, r.w - 82.0, 14.0),
        &TextStyle::new(10.5).color(palette::TEXT_DIM),
    );
    let btn = Rect::new(r.right() - 28.0, r.y + 12.0, 26.0, 26.0);
    let ico = if st.pomodoro.is_running() { Icon::Pause } else { Icon::Play };
    if ui.icon_button(wid("dash.pomo.toggle"), btn, ico, palette::TEXT, 14.0).clicked {
        st.cmds.push(Command::Pomodoro(PomodoroCmd::Toggle));
    }
}

fn draw_water(ui: &mut Ui, st: &mut AppState, r: Rect) {
    let cur = today_ml(&st.store.water, &st.local);
    let goal = st.settings.water.goal_ml.max(1);
    let frac = (cur as f32 / goal as f32).clamp(0.0, 1.0);
    let main = format!("{} / {}", fmt_liters(cur), fmt_liters(goal));
    ui.c.text(
        &main,
        Rect::new(r.x, r.y + 6.0, r.w - 34.0, 22.0),
        &TextStyle::new(16.0).weight(Weight::Bold).tabular().color(palette::WATER),
    );
    let bar = Rect::new(r.x, r.y + 34.0, r.w - 36.0, 6.0);
    ui.c.fill_rrect(bar, 3.0, palette::TRACK);
    if frac > 0.0 {
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, (bar.w * frac).max(6.0), bar.h), 3.0, palette::WATER);
    }
    let add = Rect::new(r.right() - 26.0, r.y + 14.0, 24.0, 24.0);
    if ui.icon_button(wid("dash.water.add"), add, Icon::Plus, palette::WATER, 14.0).clicked {
        st.cmds.push(Command::Drink);
    }
}

fn draw_calendar(ui: &mut Ui, st: &mut AppState, r: Rect, slot: usize) {
    let today = Date {
        year: st.local.year,
        month: st.local.month,
        day: st.local.day,
    };
    let resp = ui.interact(wid_n("dash.cal.open", slot as u64), r, CursorKind::Hand);
    let solar = format!("{:02}/{:02}/{}", today.day, today.month, today.year);
    ui.c.text(
        &solar,
        Rect::new(r.x, r.y + 4.0, r.w, 22.0),
        &TextStyle::new(18.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );
    if st.settings.lunar_dashboard {
        let l = lunar::solar_to_lunar(today);
        let ltxt = if lunar::is_hoang_dao(today, l) {
            format!("{} {LUNAR_SUFFIX} · {HOANG_DAO}", lunar::format_short(l))
        } else {
            format!("{} {LUNAR_SUFFIX}", lunar::format_short(l))
        };
        ui.c.text(
            &ltxt,
            Rect::new(r.x, r.y + 27.0, r.w, 14.0),
            &TextStyle::new(11.0).color(palette::AURORA_CYAN),
        );
    }
    let (done, total) = st.store.todo.counter(today);
    let tasks = notchneik_core::tf!("{done}/{total} tasks completed", "{done}/{total} công việc đã hoàn thành");
    let tasks_y = if st.settings.lunar_dashboard { r.y + 41.0 } else { r.y + 30.0 };
    ui.c.text(
        &tasks,
        Rect::new(r.x, tasks_y, r.w, 13.0),
        &TextStyle::new(10.0).color(palette::TEXT_DIM),
    );
    if resp.clicked {
        st.cmds.push(Command::OpenPlanner(None));
    }
}

fn draw_devices(ui: &mut Ui, st: &AppState, r: Rect) {
    let mut y = r.y + 2.0;
    if let Some(pct) = st.power.percent.filter(|_| st.power.has_battery) {
        draw_bar_row(
            ui,
            "PC",
            pct as f32,
            &format!("{pct}%"),
            Rect::new(r.x, y, r.w, 12.0),
            palette::GREEN,
        );
        y += 16.0;
    }
    let list = st.devices.visible(&st.settings.devices.hidden);
    if list.is_empty() && !st.power.has_battery {
        ui.c.text(&NO_DEVICES, r, &TextStyle::new(10.5).color(palette::TEXT_DIM).center());
        return;
    }
    for d in list.into_iter().take(2) {
        if let Some(b) = d.battery {
            let short = d.name.chars().take(6).collect::<String>();
            let col = if b.percent <= st.settings.devices.low_threshold {
                palette::RED
            } else {
                palette::GREEN
            };
            draw_bar_row(
                ui,
                &short,
                b.percent as f32,
                &format!("{}%", b.percent),
                Rect::new(r.x, y, r.w, 12.0),
                col,
            );
            y += 16.0;
        }
    }
}

fn draw_agent_usage(ui: &mut Ui, st: &mut AppState, r: Rect, slot: usize) {
    let refresh_r = Rect::new(r.right() - 16.0, r.bottom() - 15.0, 16.0, 16.0);
    if ui
        .icon_button(
            wid_n("dash.agent.refresh", slot as u64),
            refresh_r,
            Icon::Reset,
            palette::TEXT_DIM,
            10.5,
        )
        .clicked
    {
        st.cmds.push(Command::RefreshAgentUsage);
    }

    match st.ui.dashboard.agent_provider {
        AgentProvider::Antigravity => draw_agent_antigravity(ui, st, r),
        AgentProvider::Claude => draw_agent_claude(ui, st, r),
        AgentProvider::DeepSeek => draw_agent_deepseek(ui, st, r),
    }
}

fn draw_agent_antigravity(ui: &mut Ui, st: &AppState, r: Rect) {
    let Some(ag) = st.agent_usage.antigravity.as_ref() else {
        ui.c.text(&LOADING, r, &TextStyle::new(11.0).color(palette::TEXT_DIM).center());
        return;
    };
    if let Some(err) = ag.error.as_deref() {
        ui.c.text(err, r, &TextStyle::new(10.0).color(palette::TEXT_DIM).center());
        return;
    }

    // Ưu tiên 3 thanh quan trọng nhất khớp View Usage: Gemini 5h, Gemini Weekly, 3P Weekly.
    let mut picked = Vec::with_capacity(3);
    for target_id in ["gemini-5h", "gemini-weekly", "3p-weekly", "3p-5h"] {
        if picked.len() >= 3 {
            break;
        }
        if let Some(b) = ag.buckets.iter().find(|b| b.id == target_id && (!b.disabled || target_id == "3p-weekly")) {
            picked.push(b);
        }
    }
    if picked.is_empty() {
        picked.extend(ag.buckets.iter().take(3));
    }

    let now_unix = crate::clock::unix_now();
    let palette_cols = [palette::AURORA_CYAN, palette::AURORA_VIOLET, palette::GREEN];
    for (i, b) in picked.iter().enumerate() {
        let base_col = palette_cols[i % palette_cols.len()];
        let col = if b.remaining_pct <= 10.0 {
            palette::RED
        } else if b.remaining_pct <= 25.0 {
            palette::ORANGE
        } else {
            base_col
        };
        let label = match b.id.as_str() {
            "gemini-5h" => "G·5H",
            "gemini-weekly" => "G·WK",
            "3p-weekly" => "3P·W",
            "3p-5h" => "3P·5",
            _ => &b.label,
        };
        draw_bar_row(
            ui,
            label,
            b.remaining_pct,
            &format!("{:.0}%", b.remaining_pct),
            Rect::new(r.x, r.y + i as f32 * 14.0, r.w, 12.0),
            col,
        );
    }

    // Dòng chân thẻ hiển thị đếm ngược thời gian làm mới (reset_time) theo thời gian thực.
    let mut resets = Vec::new();
    for b in picked.iter().take(2) {
        let cd = agent_usage::fmt_reset_countdown(b.reset_unix, now_unix);
        if !cd.is_empty() {
            let tag = if b.id.contains("5h") { "5h" } else { "Wk" };
            resets.push(format!("{tag} {cd}"));
        }
    }
    let footer = if resets.is_empty() {
        "View Usage".to_string()
    } else {
        format!("Reset: {}", resets.join(" · "))
    };
    ui.c.text(
        &footer,
        Rect::new(r.x, r.y + 42.0, (r.w - 20.0).max(40.0), 13.0),
        &TextStyle::new(9.5).color(palette::TEXT_DIM).tabular(),
    );
}

fn draw_agent_claude(ui: &mut Ui, st: &AppState, r: Rect) {
    let Some(c) = st.agent_usage.claude.as_ref() else {
        ui.c.text(
            "No ~/.claude logs",
            r,
            &TextStyle::new(10.0).color(palette::TEXT_DIM).center(),
        );
        return;
    };
    let total = agent_usage::fmt_tokens(c.total_tokens());
    ui.c.text(
        &total,
        Rect::new(r.x, r.y - 1.0, 68.0, 16.0),
        &TextStyle::new(14.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );
    ui.c.text(
        &format!("{} sessions", c.sessions),
        Rect::new(r.x + 68.0, r.y + 2.0, (r.w - 68.0).max(20.0), 13.0),
        &TextStyle::new(9.5).color(palette::TEXT_DIM).right().tabular(),
    );

    let io_sum = c.input_tokens.saturating_add(c.output_tokens).max(1) as f32;
    let in_pct = (c.input_tokens as f32 / io_sum) * 100.0;
    let out_pct = (c.output_tokens as f32 / io_sum) * 100.0;
    draw_bar_row(
        ui,
        "IN",
        in_pct,
        &agent_usage::fmt_tokens(c.input_tokens),
        Rect::new(r.x, r.y + 17.0, r.w, 12.0),
        palette::AURORA_CYAN,
    );
    draw_bar_row(
        ui,
        "OUT",
        out_pct,
        &agent_usage::fmt_tokens(c.output_tokens),
        Rect::new(r.x, r.y + 30.0, r.w, 12.0),
        palette::AURORA_VIOLET,
    );
    let cache = format!("Cache: {}", agent_usage::fmt_tokens(c.cache_read_tokens));
    ui.c.text(
        &cache,
        Rect::new(r.x, r.y + 43.0, (r.w - 20.0).max(40.0), 12.0),
        &TextStyle::new(9.0).color(palette::TEXT_DIM).tabular(),
    );
}

fn draw_agent_deepseek(ui: &mut Ui, st: &AppState, r: Rect) {
    let Some(d) = st.agent_usage.deepseek.as_ref() else {
        ui.c.text(
            "Set DEEPSEEK_API_KEY",
            r,
            &TextStyle::new(10.0).color(palette::TEXT_DIM).center(),
        );
        return;
    };
    if let Some(err) = d.error.as_deref() {
        ui.c.text(err, r, &TextStyle::new(10.0).color(palette::TEXT_DIM).center());
        return;
    }

    let bal = format!("{:.2} {}", d.total_balance, d.currency);
    ui.c.text(
        &bal,
        Rect::new(r.x, r.y - 1.0, r.w - 42.0, 16.0),
        &TextStyle::new(14.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );
    let badge_col = if d.available { palette::GREEN } else { palette::RED };
    ui.c.text(
        if d.available { "ACTIVE" } else { "EMPTY" },
        Rect::new(r.right() - 40.0, r.y + 2.0, 40.0, 12.0),
        &TextStyle::new(9.0).weight(Weight::Semibold).right().color(badge_col),
    );

    let denom = d.total_balance.max(0.01);
    let topup_pct = ((d.topped_up_balance / denom) * 100.0) as f32;
    let grant_pct = ((d.granted_balance / denom) * 100.0) as f32;
    draw_bar_row(
        ui,
        "TOP",
        topup_pct,
        &format!("{:.2}", d.topped_up_balance),
        Rect::new(r.x, r.y + 19.0, r.w, 12.0),
        palette::AURORA_CYAN,
    );
    draw_bar_row(
        ui,
        "GRT",
        grant_pct,
        &format!("{:.2}", d.granted_balance),
        Rect::new(r.x, r.y + 33.0, r.w, 12.0),
        palette::AURORA_VIOLET,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carousel_wraps_both_ways() {
        assert_eq!(MiniWidget::ALL.len(), 7);
        assert_eq!(cycle_index(0, -1, 7), 6);
        assert_eq!(cycle_index(6, 1, 7), 0);
        assert_eq!(cycle_index(2, 1, 7), 3);
        assert_eq!(cycle_index(0, 1, 0), 0);
    }
}
