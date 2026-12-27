//! Thời tiết gọn nhẹ từ Open-Meteo (không cần API key) kèm tự định vị IP
//! (`ipwho.is`) hoặc tìm kiếm theo tên thành phố.

use crate::urlenc::with_query;
use serde::Deserialize;
use serde_json::Value;

pub const IP_GEO_URLS: [&str; 4] = [
    "https://get.geojs.io/v1/ip/geo.json",
    "https://ipwho.is/",
    "https://ipinfo.io/json",
    "https://ipapi.co/json/",
];
pub const IP_GEO_URL: &str = IP_GEO_URLS[0];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HourlyForecast {
    /// Nhãn giờ dạng `"HH:00"` (theo múi giờ địa phương của vị trí).
    pub hour_label: String,
    pub temp_c: f32,
    pub code: u16,
    pub precip_prob: Option<u8>,
    pub is_day: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DailyForecast {
    /// Ngày dạng `"YYYY-MM-DD"`.
    pub date: String,
    pub code: u16,
    pub high_c: f32,
    pub low_c: f32,
    pub precip_prob: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeatherInfo {
    pub city: String,
    pub temp_c: f32,
    pub code: u16,
    pub high_c: Option<f32>,
    pub low_c: Option<f32>,
    pub feels_like_c: Option<f32>,
    pub humidity_pct: Option<u8>,
    pub wind_kmh: Option<f32>,
    pub pressure_hpa: Option<f32>,
    pub uv_index_max: Option<f32>,
    pub is_day: bool,
    /// Giờ bình minh hôm nay dạng `"HH:MM"`.
    pub sunrise: Option<String>,
    /// Giờ hoàng hôn hôm nay dạng `"HH:MM"`.
    pub sunset: Option<String>,
    /// Dự báo theo giờ (tối đa 8 giờ kế tiếp tính từ giờ hiện tại).
    pub hourly: Vec<HourlyForecast>,
    /// Dự báo theo ngày (tối đa 7 ngày).
    pub daily: Vec<DailyForecast>,
    pub fetched_at: i64,
}

/// Nhãn mức chỉ số UV theo chuẩn WHO.
pub fn uv_level_label(uv: f32) -> &'static str {
    if uv < 3.0 {
        crate::t!("Low", "Thấp")
    } else if uv < 6.0 {
        crate::t!("Moderate", "Trung bình")
    } else if uv < 8.0 {
        crate::t!("High", "Cao")
    } else if uv < 11.0 {
        crate::t!("Very high", "Rất cao")
    } else {
        crate::t!("Extreme", "Cực cao")
    }
}

/// Nhãn tình trạng thời tiết ngắn theo mã WMO.
pub fn condition_label(code: u16) -> &'static str {
    match code {
        0 => crate::t!("Clear", "Trời quang"),
        1..=3 => crate::t!("Partly cloudy", "Ít mây"),
        45 | 48 => crate::t!("Fog", "Sương mù"),
        51..=67 | 80..=82 => crate::t!("Rain", "Có mưa"),
        71..=77 | 85..=86 => crate::t!("Snow", "Có tuyết"),
        95..=99 => crate::t!("Storm", "Giông bão"),
        _ => crate::t!("Cloudy", "Nhiều mây"),
    }
}

pub fn geocode_url(city: &str) -> String {
    with_query(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", city.trim()), ("count", "1"), ("language", "en"), ("format", "json")],
    )
}

pub fn forecast_url(lat: f64, lon: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m,surface_pressure&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=7"
    )
}

fn json_f64(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return n.is_finite().then_some(n);
    }
    let s = v.as_str()?.trim();
    let n = s.parse::<f64>().ok()?;
    n.is_finite().then_some(n)
}

fn json_text(v: &Value, keys: &[&str]) -> Option<String> {
    for &k in keys {
        if let Some(s) = v.get(k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// Phân tích JSON định vị IP từ nhiều nhà cung cấp (`get.geojs.io`, `ipwho.is`,
/// `ipinfo.io`, `ipapi.co`). Hỗ trợ cả tọa độ kiểu số lẫn chuỗi.
pub fn parse_ip_geo(json: &str) -> Option<(f64, f64, String)> {
    let v: Value = serde_json::from_str(json).ok()?;
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    if v.get("error").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let pair = |a: &str, b: &str| {
        let lat = json_f64(v.get(a)?)?;
        let lon = json_f64(v.get(b)?)?;
        Some((lat, lon))
    };
    let (lat, lon) = pair("latitude", "longitude").or_else(|| pair("lat", "lon")).or_else(|| {
        let loc = v.get("loc").and_then(Value::as_str)?;
        let (a, b) = loc.split_once(',')?;
        let lat = a.trim().parse::<f64>().ok()?;
        let lon = b.trim().parse::<f64>().ok()?;
        (lat.is_finite() && lon.is_finite()).then_some((lat, lon))
    })?;
    let city = json_text(&v, &["city", "region", "region_name", "country_name", "country"]).unwrap_or_default();
    Some((lat, lon, city))
}

#[derive(Deserialize)]
struct GeocodeResp {
    #[serde(default)]
    results: Vec<GeocodeItem>,
}

#[derive(Deserialize)]
struct GeocodeItem {
    name: String,
    latitude: f64,
    longitude: f64,
}

pub fn parse_geocode(json: &str) -> Option<(f64, f64, String)> {
    let r: GeocodeResp = serde_json::from_str(json).ok()?;
    let first = r.results.into_iter().next()?;
    if !first.latitude.is_finite() || !first.longitude.is_finite() {
        return None;
    }
    Some((first.latitude, first.longitude, first.name))
}

#[derive(Deserialize)]
struct ForecastResp {
    current: Option<CurrentWeather>,
    #[serde(default)]
    hourly: Option<HourlyWeather>,
    #[serde(default)]
    daily: Option<DailyWeather>,
}

#[derive(Deserialize)]
struct CurrentWeather {
    #[serde(default)]
    time: String,
    temperature_2m: f32,
    #[serde(default)]
    weather_code: u16,
    #[serde(default)]
    apparent_temperature: Option<f32>,
    #[serde(default)]
    relative_humidity_2m: Option<f32>,
    #[serde(default)]
    wind_speed_10m: Option<f32>,
    #[serde(default)]
    surface_pressure: Option<f32>,
    #[serde(default)]
    is_day: Option<u8>,
}

#[derive(Deserialize)]
struct HourlyWeather {
    #[serde(default)]
    time: Vec<String>,
    #[serde(default)]
    temperature_2m: Vec<f32>,
    #[serde(default)]
    weather_code: Vec<u16>,
    #[serde(default)]
    precipitation_probability: Vec<Option<f32>>,
    #[serde(default)]
    is_day: Vec<u8>,
}

#[derive(Deserialize)]
struct DailyWeather {
    #[serde(default)]
    time: Vec<String>,
    #[serde(default)]
    weather_code: Vec<u16>,
    #[serde(default)]
    temperature_2m_max: Vec<f32>,
    #[serde(default)]
    temperature_2m_min: Vec<f32>,
    #[serde(default)]
    precipitation_probability_max: Vec<Option<f32>>,
    #[serde(default)]
    uv_index_max: Vec<Option<f32>>,
    #[serde(default)]
    sunrise: Vec<String>,
    #[serde(default)]
    sunset: Vec<String>,
}

fn extract_hhmm(iso: &str) -> Option<String> {
    let (_, time) = iso.split_once('T')?;
    let hhmm = time.get(..5)?;
    if hhmm.len() == 5 && hhmm.as_bytes()[2] == b':' {
        Some(hhmm.to_string())
    } else {
        None
    }
}

pub fn parse_forecast(json: &str, city: String, now: i64) -> Option<WeatherInfo> {
    let r: ForecastResp = serde_json::from_str(json).ok()?;
    let cur = r.current?;
    if !cur.temperature_2m.is_finite() {
        return None;
    }
    let high_c = r.daily.as_ref().and_then(|d| d.temperature_2m_max.first().copied());
    let low_c = r.daily.as_ref().and_then(|d| d.temperature_2m_min.first().copied());
    let uv_index_max = r
        .daily
        .as_ref()
        .and_then(|d| d.uv_index_max.first().copied().flatten())
        .filter(|v| v.is_finite());
    let sunrise = r.daily.as_ref().and_then(|d| d.sunrise.first()).and_then(|s| extract_hhmm(s));
    let sunset = r.daily.as_ref().and_then(|d| d.sunset.first()).and_then(|s| extract_hhmm(s));

    // Dự báo theo giờ: chọn từ giờ hiện tại trở đi (tối đa 8 giờ kế tiếp).
    let mut hourly = Vec::new();
    if let Some(h) = &r.hourly {
        let cur_prefix = cur.time.get(..13).unwrap_or("");
        let start = if !cur_prefix.is_empty() {
            h.time
                .iter()
                .position(|t| t.get(..13).unwrap_or("") >= cur_prefix)
                .unwrap_or(0)
        } else {
            0
        };
        let n = h.time.len().min(h.temperature_2m.len());
        for i in start..n {
            if hourly.len() >= 8 {
                break;
            }
            let temp_c = h.temperature_2m[i];
            if !temp_c.is_finite() {
                continue;
            }
            let hour_label = extract_hhmm(&h.time[i]).unwrap_or_else(|| h.time[i].clone());
            let code = h.weather_code.get(i).copied().unwrap_or(0);
            let precip_prob = h
                .precipitation_probability
                .get(i)
                .copied()
                .flatten()
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 100.0).round() as u8);
            let is_day = h.is_day.get(i).copied().map(|v| v != 0).unwrap_or(true);
            hourly.push(HourlyForecast {
                hour_label,
                temp_c,
                code,
                precip_prob,
                is_day,
            });
        }
    }

    // Dự báo theo ngày (tối đa 7 ngày).
    let mut daily = Vec::new();
    if let Some(d) = &r.daily {
        let n = d
            .time
            .len()
            .min(d.temperature_2m_max.len())
            .min(d.temperature_2m_min.len())
            .min(7);
        for i in 0..n {
            let hi = d.temperature_2m_max[i];
            let lo = d.temperature_2m_min[i];
            if !hi.is_finite() || !lo.is_finite() {
                continue;
            }
            let code = d.weather_code.get(i).copied().unwrap_or(0);
            let precip_prob = d
                .precipitation_probability_max
                .get(i)
                .copied()
                .flatten()
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 100.0).round() as u8);
            daily.push(DailyForecast {
                date: d.time[i].clone(),
                code,
                high_c: hi,
                low_c: lo,
                precip_prob,
            });
        }
    }

    Some(WeatherInfo {
        city,
        temp_c: cur.temperature_2m,
        code: cur.weather_code,
        high_c,
        low_c,
        feels_like_c: cur.apparent_temperature.filter(|v| v.is_finite()),
        humidity_pct: cur
            .relative_humidity_2m
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 100.0).round() as u8),
        wind_kmh: cur.wind_speed_10m.filter(|v| v.is_finite()),
        pressure_hpa: cur.surface_pressure.filter(|v| v.is_finite()),
        uv_index_max,
        is_day: cur.is_day.map(|v| v != 0).unwrap_or(true),
        sunrise,
        sunset,
        hourly,
        daily,
        fetched_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ip_geo_geocode_and_forecast() {
        let ip = r#"{"success":true,"latitude":21.0285,"longitude":105.8542,"city":"Hanoi"}"#;
        assert_eq!(parse_ip_geo(ip), Some((21.0285, 105.8542, "Hanoi".into())));
        assert_eq!(parse_ip_geo(r#"{"success":false}"#), None);
        assert_eq!(parse_ip_geo(r#"{"error":true,"reason":"RateLimited"}"#), None);

        // get.geojs.io: string latitude/longitude
        let geojs = r#"{"latitude":"10.8231","longitude":"106.6297","city":"Ho Chi Minh City"}"#;
        assert_eq!(parse_ip_geo(geojs), Some((10.8231, 106.6297, "Ho Chi Minh City".into())));

        // ipinfo.io: "loc":"lat,lon"
        let ipinfo = r#"{"city":"Da Nang","region":"Da Nang","loc":"16.0544,108.2022"}"#;
        assert_eq!(parse_ip_geo(ipinfo), Some((16.0544, 108.2022, "Da Nang".into())));

        // ipapi.co: fallback to country_name when city missing
        let ipapi = r#"{"latitude":21.03,"longitude":105.85,"country_name":"Vietnam"}"#;
        assert_eq!(parse_ip_geo(ipapi), Some((21.03, 105.85, "Vietnam".into())));

        let geo = r#"{"results":[{"name":"Ho Chi Minh City","latitude":10.8231,"longitude":106.6297}]}"#;
        assert_eq!(parse_geocode(geo), Some((10.8231, 106.6297, "Ho Chi Minh City".into())));

        let fc =
            r#"{"current":{"temperature_2m":29.4,"weather_code":2},"daily":{"temperature_2m_max":[33.0],"temperature_2m_min":[24.5]}}"#;
        let w = parse_forecast(fc, "Hanoi".into(), 123).unwrap();
        assert_eq!(w.city, "Hanoi");
        assert!((w.temp_c - 29.4).abs() < 1e-4);
        assert_eq!(w.code, 2);
        assert_eq!(w.high_c, Some(33.0));
        assert_eq!(w.low_c, Some(24.5));
        assert_eq!(w.fetched_at, 123);
    }

    #[test]
    fn maps_wmo_condition_labels() {
        let _en = crate::i18n::scoped(crate::i18n::Lang::En);
        assert_eq!(condition_label(0), "Clear");
        assert_eq!(condition_label(2), "Partly cloudy");
        assert_eq!(condition_label(61), "Rain");
        assert_eq!(condition_label(95), "Storm");
        assert_eq!(uv_level_label(1.5), "Low");
        assert_eq!(uv_level_label(4.0), "Moderate");
        assert_eq!(uv_level_label(6.5), "High");
        assert_eq!(uv_level_label(9.0), "Very high");
        assert_eq!(uv_level_label(11.5), "Extreme");
    }

    #[test]
    fn parses_detailed_hourly_and_daily_forecast() {
        let fc = r#"{
            "current": {
                "time": "2026-12-27T14:15",
                "temperature_2m": 25.0,
                "apparent_temperature": 26.2,
                "relative_humidity_2m": 68,
                "wind_speed_10m": 12.4,
                "surface_pressure": 1014.5,
                "is_day": 1,
                "weather_code": 2
            },
            "hourly": {
                "time": ["2026-12-27T13:00", "2026-12-27T14:00", "2026-12-27T15:00"],
                "temperature_2m": [24.0, 25.0, 26.0],
                "weather_code": [1, 2, 61],
                "precipitation_probability": [5, 10, 45],
                "is_day": [1, 1, 1]
            },
            "daily": {
                "time": ["2026-12-27", "2026-12-28"],
                "weather_code": [2, 61],
                "temperature_2m_max": [27.0, 24.0],
                "temperature_2m_min": [18.5, 17.0],
                "precipitation_probability_max": [20, 75],
                "uv_index_max": [6.5, 4.0],
                "sunrise": ["2026-12-27T06:28", "2026-12-28T06:29"],
                "sunset": ["2026-12-27T17:24", "2026-12-28T17:25"]
            }
        }"#;
        let w = parse_forecast(fc, "Hanoi".into(), 999).unwrap();
        assert_eq!(w.feels_like_c, Some(26.2));
        assert_eq!(w.humidity_pct, Some(68));
        assert_eq!(w.wind_kmh, Some(12.4));
        assert_eq!(w.pressure_hpa, Some(1014.5));
        assert_eq!(w.uv_index_max, Some(6.5));
        assert!(w.is_day);
        assert_eq!(w.sunrise.as_deref(), Some("06:28"));
        assert_eq!(w.sunset.as_deref(), Some("17:24"));
        assert_eq!(w.hourly.len(), 2);
        assert_eq!(w.hourly[0].hour_label, "14:00");
        assert_eq!(w.hourly[1].precip_prob, Some(45));
        assert_eq!(w.daily.len(), 2);
        assert_eq!(w.daily[0].date, "2026-12-27");
        assert_eq!(w.daily[1].precip_prob, Some(75));
    }
}
