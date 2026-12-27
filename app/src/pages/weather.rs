//! Trang xem thời tiết chi tiết (`Mode::Weather`): notch mở rộng lên
//! 680×440 dp khi nhấn vào thẻ Thời tiết trên trang Tiện ích (Dashboard).
//! Hiển thị thời tiết hiện tại, 6 chỉ số chi tiết (độ ẩm, gió, UV, áp suất,
//! bình minh, hoàng hôn), dự báo 8 giờ kế tiếp và dự báo 7 ngày tới.

use crate::commands::Command;
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::{wid, Ui};
use notchneik_core::datetime::Date;
use notchneik_core::geom::{palette, Color, Rect};
use notchneik_core::i18n::Text;
use notchneik_core::todo::weekday_short;
use notchneik_core::weather::{self, WeatherInfo};

const TITLE_FALLBACK: Text = Text::new("Weather", "Thời tiết");
const LOADING: Text = Text::new("Loading weather data…", "Đang tải dữ liệu thời tiết…");
const REFRESH: Text = Text::new("Refresh", "Làm mới");
const FEELS_LIKE: Text = Text::new("Feels like", "Cảm giác");
const HUMIDITY: Text = Text::new("Humidity", "Độ ẩm");
const WIND: Text = Text::new("Wind", "Gió");
const UV_INDEX: Text = Text::new("UV Index", "Chỉ số UV");
const PRESSURE: Text = Text::new("Pressure", "Áp suất");
const SUNRISE: Text = Text::new("Sunrise", "Bình minh");
const SUNSET: Text = Text::new("Sunset", "Hoàng hôn");
const HOURLY_TITLE: Text = Text::new("Hourly forecast", "Dự báo theo giờ");
const DAILY_TITLE: Text = Text::new("7-day forecast", "Dự báo 7 ngày tới");
const NOW_LABEL: Text = Text::new("Now", "Bây giờ");
const TODAY_LABEL: Text = Text::new("Today", "Hôm nay");
const NO_FORECAST: Text = Text::new("Click Refresh to load forecast", "Nhấn Làm mới để tải dự báo");

const PAD: f32 = 16.0;
const CARD_R: f32 = 14.0;
const AMBER: Color = Color::hex(0xFBBF24);
const INDIGO_NIGHT: Color = Color::hex(0xA5B4FC);

/// Biểu tượng và màu đại diện theo mã thời tiết WMO và ngày/đêm.
pub fn weather_icon(code: u16, is_day: bool) -> (Icon, Color) {
    match code {
        0 => {
            if is_day {
                (Icon::Sun, AMBER)
            } else {
                (Icon::Moon, INDIGO_NIGHT)
            }
        }
        1..=3 => {
            if is_day {
                (Icon::Cloud, palette::AURORA_SKY)
            } else {
                (Icon::Moon, palette::AURORA_SKY)
            }
        }
        45 | 48 => (Icon::Cloud, palette::TEXT_DIM),
        51..=67 | 80..=82 => (Icon::CloudRain, palette::WATER),
        71..=77 | 85..=86 => (Icon::Cloud, Color::hex(0xE0F2FE)),
        95..=99 => (Icon::Bolt, palette::ORANGE),
        _ => (Icon::Cloud, palette::AURORA_SKY),
    }
}

fn uv_color(uv: f32) -> Color {
    if uv < 3.0 {
        palette::GREEN
    } else if uv < 6.0 {
        AMBER
    } else if uv < 8.0 {
        palette::ORANGE
    } else {
        palette::RED
    }
}

fn parse_iso_date(s: &str) -> Option<Date> {
    let mut parts = s.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u8>().ok()?;
    let day = parts.next()?.parse::<u8>().ok()?;
    Some(Date { year, month, day })
}

pub fn draw(ui: &mut Ui, st: &mut AppState, body: Rect) {
    // Thanh tiêu đề trên cùng: icon + tên thành phố + nút làm mới & đóng.
    let top_y = body.y + 12.0;
    let close_r = Rect::new(body.right() - PAD - 28.0, top_y, 28.0, 28.0);
    let refresh_r = Rect::new(close_r.x - 34.0, top_y, 28.0, 28.0);

    let (title_ico, title_col) = st
        .weather
        .as_ref()
        .map(|w| weather_icon(w.code, w.is_day))
        .unwrap_or((Icon::Cloud, palette::AURORA_SKY));

    ui.c.icon(title_ico, Rect::new(body.x + PAD, top_y + 5.0, 18.0, 18.0), title_col);

    let city_title = st
        .weather
        .as_ref()
        .map(|w| if w.city.is_empty() { TITLE_FALLBACK.get() } else { w.city.as_str() })
        .unwrap_or_else(|| TITLE_FALLBACK.get());
    ui.c.text(
        city_title,
        Rect::new(
            body.x + PAD + 26.0,
            top_y + 2.0,
            (refresh_r.x - body.x - PAD - 34.0).max(80.0),
            24.0,
        ),
        &TextStyle::new(16.0).weight(Weight::Bold).color(palette::TEXT),
    );

    if ui
        .icon_button(wid("wx.refresh"), refresh_r, Icon::Reset, palette::TEXT_DIM, 14.0)
        .clicked
    {
        st.cmds.push(Command::RefreshWeather);
    }
    if ui
        .icon_button(wid("wx.close"), close_r, Icon::Collapse, palette::TEXT_DIM, 14.0)
        .clicked
    {
        st.cmds.push(Command::CloseWeather);
    }

    let content = Rect::new(
        body.x + PAD,
        top_y + 36.0,
        body.w - PAD * 2.0,
        (body.bottom() - PAD - (top_y + 36.0)).max(120.0),
    );

    let Some(w) = st.weather.clone() else {
        ui.c.fill_rrect(content, CARD_R, palette::SURFACE);
        ui.c.stroke_rrect(content.inset(0.5, 0.5), CARD_R - 0.5, Color::white(0.09), 1.0);
        ui.c.text(
            &LOADING,
            Rect::new(content.x, content.center().y - 22.0, content.w, 20.0),
            &TextStyle::new(13.0).color(palette::TEXT_DIM).center(),
        );
        let btn_r = Rect::new(content.center().x - 52.0, content.center().y + 6.0, 104.0, 28.0);
        if ui
            .pill_button(wid("wx.retry"), btn_r, &REFRESH, Some(Icon::Reset), palette::BLUE, palette::TEXT)
            .clicked
        {
            st.cmds.push(Command::RefreshWeather);
        }
        return;
    };

    let gap = 10.0;
    let hero_h = 104.0;
    let hourly_h = 84.0;
    let hero_row = Rect::new(content.x, content.y, content.w, hero_h);
    let hourly_r = Rect::new(content.x, hero_row.bottom() + gap, content.w, hourly_h);
    let daily_y = hourly_r.bottom() + gap;
    let daily_r = Rect::new(content.x, daily_y, content.w, (content.bottom() - daily_y).max(60.0));

    draw_hero_and_metrics(ui, &w, hero_row);
    draw_hourly(ui, &w, hourly_r);
    draw_daily(ui, &w, daily_r);
}

fn draw_card(ui: &mut Ui, r: Rect) {
    ui.c.fill_rrect(r, CARD_R, palette::SURFACE);
    ui.c.stroke_rrect(r.inset(0.5, 0.5), CARD_R - 0.5, Color::white(0.09), 1.0);
}

fn draw_hero_and_metrics(ui: &mut Ui, w: &WeatherInfo, row: Rect) {
    let gap = 10.0;
    let hero_w = (row.w * 0.42).clamp(220.0, 280.0);
    let hero_r = Rect::new(row.x, row.y, hero_w, row.h);
    let metrics_r = Rect::new(hero_r.right() + gap, row.y, (row.w - hero_w - gap).max(160.0), row.h);

    // Thẻ chính (Hero): nhiệt độ lớn, tình trạng, H/L và cảm giác thực tế.
    draw_card(ui, hero_r);
    let (ico, col) = weather_icon(w.code, w.is_day);
    ui.c.icon(ico, Rect::new(hero_r.x + 14.0, hero_r.y + 16.0, 34.0, 34.0), col);

    let temp_str = format!("{:.0}°", w.temp_c);
    ui.c.text(
        &temp_str,
        Rect::new(hero_r.x + 56.0, hero_r.y + 8.0, 96.0, 48.0),
        &TextStyle::new(38.0).weight(Weight::Bold).tabular().color(palette::TEXT),
    );

    let cond = weather::condition_label(w.code);
    ui.c.text(
        cond,
        Rect::new(
            hero_r.x + 148.0,
            hero_r.y + 14.0,
            (hero_r.right() - hero_r.x - 158.0).max(40.0),
            18.0,
        ),
        &TextStyle::new(12.5).weight(Weight::Semibold).color(col),
    );

    if let (Some(hi), Some(lo)) = (w.high_c, w.low_c) {
        let hl = format!("H:{hi:.0}°  L:{lo:.0}°");
        ui.c.text(
            &hl,
            Rect::new(
                hero_r.x + 148.0,
                hero_r.y + 34.0,
                (hero_r.right() - hero_r.x - 158.0).max(40.0),
                16.0,
            ),
            &TextStyle::new(11.0).color(palette::TEXT_DIM).tabular(),
        );
    }

    // Dòng cảm giác như ở đáy thẻ Hero.
    let feels = w.feels_like_c.map(|f| format!("{FEELS_LIKE}: {f:.0}°C")).unwrap_or_default();
    if !feels.is_empty() {
        ui.c.text(
            &feels,
            Rect::new(hero_r.x + 16.0, hero_r.bottom() - 26.0, hero_r.w - 32.0, 16.0),
            &TextStyle::new(11.5).color(palette::TEXT_DIM).tabular(),
        );
    }

    // Lưới 3×2 cho 6 chỉ số chi tiết.
    let mgap = 8.0;
    let cw = (metrics_r.w - mgap * 2.0) / 3.0;
    let ch = (metrics_r.h - mgap) / 2.0;

    let humidity_v = w.humidity_pct.map(|v| format!("{v}%")).unwrap_or_else(|| "—".into());
    let wind_v = w.wind_kmh.map(|v| format!("{v:.0} km/h")).unwrap_or_else(|| "—".into());
    let (uv_v, uv_col) = match w.uv_index_max {
        Some(uv) => (format!("{uv:.1} · {}", weather::uv_level_label(uv)), uv_color(uv)),
        None => ("—".into(), palette::TEXT_DIM),
    };
    let press_v = w.pressure_hpa.map(|v| format!("{v:.0} hPa")).unwrap_or_else(|| "—".into());
    let sunrise_v = w.sunrise.clone().unwrap_or_else(|| "—".into());
    let sunset_v = w.sunset.clone().unwrap_or_else(|| "—".into());

    let cells = [
        (Icon::Drop, palette::WATER, HUMIDITY.get(), humidity_v, palette::TEXT),
        (Icon::Wind, palette::AURORA_CYAN, WIND.get(), wind_v, palette::TEXT),
        (Icon::Sun, uv_col, UV_INDEX.get(), uv_v, uv_col),
        (Icon::Activity, palette::AURORA_VIOLET, PRESSURE.get(), press_v, palette::TEXT),
        (Icon::Sun, AMBER, SUNRISE.get(), sunrise_v, palette::TEXT),
        (Icon::Moon, INDIGO_NIGHT, SUNSET.get(), sunset_v, palette::TEXT),
    ];

    for (i, (icon, ico_col, label, val, val_col)) in cells.into_iter().enumerate() {
        let col_i = (i % 3) as f32;
        let row_i = (i / 3) as f32;
        let cr = Rect::new(metrics_r.x + col_i * (cw + mgap), metrics_r.y + row_i * (ch + mgap), cw, ch);
        ui.c.fill_rrect(cr, 11.0, palette::SURFACE);
        ui.c.stroke_rrect(cr.inset(0.5, 0.5), 10.5, Color::white(0.08), 1.0);
        ui.c.icon(icon, Rect::new(cr.x + 9.0, cr.y + 8.0, 11.0, 11.0), ico_col);
        ui.c.text(
            label,
            Rect::new(cr.x + 24.0, cr.y + 6.0, (cr.w - 30.0).max(20.0), 14.0),
            &TextStyle::new(10.0).color(palette::TEXT_DIM),
        );
        ui.c.text(
            &val,
            Rect::new(cr.x + 10.0, cr.y + 23.0, (cr.w - 16.0).max(20.0), 18.0),
            &TextStyle::new(12.5).weight(Weight::Semibold).tabular().color(val_col),
        );
    }
}

fn draw_hourly(ui: &mut Ui, w: &WeatherInfo, r: Rect) {
    draw_card(ui, r);
    ui.c.text(
        &HOURLY_TITLE,
        Rect::new(r.x + 12.0, r.y + 7.0, r.w - 24.0, 15.0),
        &TextStyle::new(10.5).weight(Weight::Semibold).color(palette::TEXT_DIM),
    );

    if w.hourly.is_empty() {
        ui.c.text(
            &NO_FORECAST,
            Rect::new(r.x + 12.0, r.y + 32.0, r.w - 24.0, 20.0),
            &TextStyle::new(11.0).color(palette::TEXT_DIM).center(),
        );
        return;
    }

    let count = w.hourly.len().min(8);
    let inner_x = r.x + 8.0;
    let col_w = (r.w - 16.0) / count as f32;
    let base_y = r.y + 24.0;

    for (i, h) in w.hourly.iter().take(count).enumerate() {
        let cx = inner_x + i as f32 * col_w;
        let lbl = if i == 0 { NOW_LABEL.get() } else { h.hour_label.as_str() };
        ui.c.text(
            lbl,
            Rect::new(cx, base_y, col_w, 13.0),
            &TextStyle::new(10.0)
                .weight(if i == 0 { Weight::Semibold } else { Weight::Regular })
                .color(if i == 0 { palette::TEXT } else { palette::TEXT_DIM })
                .center()
                .tabular(),
        );
        let (ico, col) = weather_icon(h.code, h.is_day);
        ui.c.icon(ico, Rect::new(cx + (col_w - 14.0) / 2.0, base_y + 15.0, 14.0, 14.0), col);

        if let Some(p) = h.precip_prob.filter(|&p| p >= 10) {
            let ps = format!("{p}%");
            ui.c.text(
                &ps,
                Rect::new(cx, base_y + 30.0, col_w, 11.0),
                &TextStyle::new(9.0).color(palette::WATER).center().tabular(),
            );
        }

        let t = format!("{:.0}°", h.temp_c);
        ui.c.text(
            &t,
            Rect::new(cx, base_y + 41.0, col_w, 15.0),
            &TextStyle::new(12.0)
                .weight(Weight::Semibold)
                .color(palette::TEXT)
                .center()
                .tabular(),
        );
    }
}

fn draw_daily(ui: &mut Ui, w: &WeatherInfo, r: Rect) {
    draw_card(ui, r);
    ui.c.text(
        &DAILY_TITLE,
        Rect::new(r.x + 12.0, r.y + 7.0, r.w - 24.0, 15.0),
        &TextStyle::new(10.5).weight(Weight::Semibold).color(palette::TEXT_DIM),
    );

    if w.daily.is_empty() {
        ui.c.text(
            &NO_FORECAST,
            Rect::new(r.x + 12.0, r.center().y - 6.0, r.w - 24.0, 20.0),
            &TextStyle::new(11.0).color(palette::TEXT_DIM).center(),
        );
        return;
    }

    let count = w.daily.len().min(7);
    let global_min = w.daily.iter().take(count).map(|d| d.low_c).fold(f32::INFINITY, f32::min);
    let global_max = w.daily.iter().take(count).map(|d| d.high_c).fold(f32::NEG_INFINITY, f32::max);
    let span = (global_max - global_min).max(1.0);

    let list_top = r.y + 25.0;
    let avail_h = (r.bottom() - 8.0 - list_top).max(40.0);
    let row_h = (avail_h / count as f32).min(24.0);

    let day_w = 104.0;
    let ico_w = 56.0;
    let cond_w = 96.0;
    let temp_w = 34.0;
    let bar_x = r.x + 12.0 + day_w + ico_w + cond_w + temp_w + 6.0;
    let bar_w = (r.right() - 12.0 - temp_w - 6.0 - bar_x).max(60.0);

    for (i, d) in w.daily.iter().take(count).enumerate() {
        let ry = list_top + i as f32 * row_h;
        let day_text = if i == 0 {
            TODAY_LABEL.get().to_string()
        } else if let Some(dt) = parse_iso_date(&d.date) {
            format!("{} · {:02}/{:02}", weekday_short(dt), dt.day, dt.month)
        } else {
            d.date.clone()
        };

        ui.c.text(
            &day_text,
            Rect::new(r.x + 12.0, ry + (row_h - 15.0) / 2.0, day_w, 15.0),
            &TextStyle::new(11.5)
                .weight(if i == 0 { Weight::Semibold } else { Weight::Regular })
                .color(if i == 0 { palette::TEXT } else { palette::TEXT_DIM })
                .tabular(),
        );

        let (ico, col) = weather_icon(d.code, true);
        let ix = r.x + 12.0 + day_w;
        ui.c.icon(ico, Rect::new(ix, ry + (row_h - 13.0) / 2.0, 13.0, 13.0), col);
        if let Some(p) = d.precip_prob.filter(|&p| p >= 10) {
            let ps = format!("{p}%");
            ui.c.text(
                &ps,
                Rect::new(ix + 17.0, ry + (row_h - 13.0) / 2.0, ico_w - 17.0, 13.0),
                &TextStyle::new(10.0).color(palette::WATER).tabular(),
            );
        }

        let cond_x = ix + ico_w;
        ui.c.text(
            weather::condition_label(d.code),
            Rect::new(cond_x, ry + (row_h - 14.0) / 2.0, cond_w, 14.0),
            &TextStyle::new(10.5).color(palette::TEXT_DIM),
        );

        let lo_x = cond_x + cond_w;
        let lo_s = format!("{:.0}°", d.low_c);
        ui.c.text(
            &lo_s,
            Rect::new(lo_x, ry + (row_h - 14.0) / 2.0, temp_w, 14.0),
            &TextStyle::new(11.0).color(palette::TEXT_DIM).right().tabular(),
        );

        // Thanh khoảng nhiệt độ tỷ lệ giữa min và max của cả tuần.
        let bar_y = ry + (row_h - 5.0) / 2.0;
        let track = Rect::new(bar_x, bar_y, bar_w, 5.0);
        ui.c.fill_rrect(track, 2.5, palette::TRACK);
        let f0 = ((d.low_c - global_min) / span).clamp(0.0, 1.0);
        let f1 = ((d.high_c - global_min) / span).clamp(f0, 1.0);
        let seg_x = track.x + track.w * f0;
        let seg_w = (track.w * (f1 - f0)).max(6.0).min(track.right() - seg_x);
        let bar_col = if d.high_c >= 32.0 {
            palette::ORANGE
        } else if d.high_c >= 24.0 {
            AMBER
        } else {
            palette::AURORA_SKY
        };
        ui.c.fill_rrect(Rect::new(seg_x, track.y, seg_w, track.h), 2.5, bar_col);

        let hi_s = format!("{:.0}°", d.high_c);
        ui.c.text(
            &hi_s,
            Rect::new(track.right() + 6.0, ry + (row_h - 14.0) / 2.0, temp_w, 14.0),
            &TextStyle::new(11.0).weight(Weight::Semibold).color(palette::TEXT).right().tabular(),
        );
    }
}
