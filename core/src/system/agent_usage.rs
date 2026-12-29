//! Mô hình dữ liệu và bộ phân tích thuần (không gọi OS) cho widget theo dõi
//! hạn mức và mức sử dụng AI Agent (Antigravity, Claude Code, DeepSeek).

use serde_json::Value;

/// Nhà cung cấp hiển thị trên thẻ Agent Usage trong Dashboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentProvider {
    #[default]
    Antigravity,
    Claude,
    DeepSeek,
}

impl AgentProvider {
    pub const ALL: [AgentProvider; 3] = [
        AgentProvider::Antigravity,
        AgentProvider::Claude,
        AgentProvider::DeepSeek,
    ];

    /// Chuyển sang nhà cung cấp tiếp theo theo vòng tròn.
    pub fn next(self) -> Self {
        match self {
            Self::Antigravity => Self::Claude,
            Self::Claude => Self::DeepSeek,
            Self::DeepSeek => Self::Antigravity,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::Claude => "Claude Code",
            Self::DeepSeek => "DeepSeek",
        }
    }
}

/// Một mức hạn mức (quota bucket) của Antigravity (5 giờ hoặc theo tuần).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuotaBucket {
    pub id: String,
    pub label: String,
    pub group: String,
    /// Phần trăm còn lại, trong khoảng `0.0..=100.0`.
    pub remaining_pct: f32,
    /// Mốc thời gian làm mới (Unix timestamp UTC, giây).
    pub reset_unix: Option<i64>,
    pub disabled: bool,
}

/// Dữ liệu View Usage của Antigravity đọc từ `agy` CLI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AntigravityUsage {
    pub buckets: Vec<QuotaBucket>,
    pub updated_unix: i64,
    pub error: Option<String>,
}

/// Dữ liệu token cục bộ đọc từ nhật ký phiên Claude Code (`~/.claude/projects`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaudeCodeUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub sessions: u32,
    pub updated_unix: i64,
}

impl ClaudeCodeUsage {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
    }
}

/// Số dư tài khoản từ DeepSeek API (`GET /user/balance`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeepSeekUsage {
    pub available: bool,
    pub currency: String,
    pub total_balance: f64,
    pub granted_balance: f64,
    pub topped_up_balance: f64,
    pub updated_unix: i64,
    pub error: Option<String>,
}

/// Ảnh chụp tổng hợp từ luồng dịch vụ nền gửi về giao diện.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentUsageSnapshot {
    pub antigravity: Option<AntigravityUsage>,
    pub claude: Option<ClaudeCodeUsage>,
    pub deepseek: Option<DeepSeekUsage>,
    pub updated_unix: i64,
}

/// Phân tích chuỗi JSON xuất từ `agy -p "/usage" --output-format json` hoặc `agy usage --json`.
pub fn parse_agy_usage_json(raw: &str, now_unix: i64) -> Option<AntigravityUsage> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Một số phiên bản CLI có thể in dòng cảnh báo trước khối JSON: tìm dấu `{` đầu tiên.
    let json_slice = trimmed.find('{').map(|i| &trimmed[i..])?;
    let v: Value = serde_json::from_str(json_slice).ok()?;

    let groups = v
        .pointer("/command/data/groups")
        .or_else(|| v.pointer("/data/groups"))
        .or_else(|| v.get("groups"))?
        .as_array()?;

    let mut buckets = Vec::new();
    for g in groups {
        let group_name = g.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let Some(arr) = g.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        for b in arr {
            let id = b.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let window = b.get("window").and_then(Value::as_str).unwrap_or("");
            let frac = b.get("remaining_fraction").and_then(Value::as_f64).unwrap_or(0.0);
            let disabled = b.get("disabled").and_then(Value::as_bool).unwrap_or(false);
            let reset_unix = b
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(parse_rfc3339_utc);

            let label = short_bucket_label(&id, &group_name, window);
            buckets.push(QuotaBucket {
                id,
                label,
                group: group_name.clone(),
                remaining_pct: (frac * 100.0).clamp(0.0, 100.0) as f32,
                reset_unix,
                disabled,
            });
        }
    }

    if buckets.is_empty() {
        return None;
    }

    Some(AntigravityUsage {
        buckets,
        updated_unix: now_unix,
        error: None,
    })
}

fn short_bucket_label(id: &str, group: &str, window: &str) -> String {
    let id_l = id.to_ascii_lowercase();
    let grp_l = group.to_ascii_lowercase();
    let prefix = if id_l.contains("gemini") || grp_l.contains("gemini") {
        "GEM"
    } else if id_l.contains("3p") || grp_l.contains("claude") || grp_l.contains("gpt") {
        "3P"
    } else {
        "AI"
    };
    let win = match window {
        "5h" => "5H",
        "weekly" => "WK",
        other if !other.is_empty() => other,
        _ => "LIM",
    };
    format!("{prefix} {win}")
}

/// Phân tích phản hồi JSON của `GET https://api.deepseek.com/user/balance`.
pub fn parse_deepseek_balance_json(raw: &str, now_unix: i64) -> Option<DeepSeekUsage> {
    let v: Value = serde_json::from_str(raw.trim()).ok()?;
    let available = v.get("is_available").and_then(Value::as_bool).unwrap_or(false);
    let infos = v.get("balance_infos").and_then(Value::as_array)?;
    let first = infos
        .iter()
        .find(|item| item.get("currency").and_then(Value::as_str) == Some("USD"))
        .or_else(|| infos.first())?;

    let currency = first.get("currency").and_then(Value::as_str).unwrap_or("USD").to_string();
    let parse_num = |key: &str| -> f64 {
        first
            .get(key)
            .and_then(|val| val.as_f64().or_else(|| val.as_str()?.parse::<f64>().ok()))
            .unwrap_or(0.0)
    };

    Some(DeepSeekUsage {
        available,
        currency,
        total_balance: parse_num("total_balance"),
        granted_balance: parse_num("granted_balance"),
        topped_up_balance: parse_num("topped_up_balance"),
        updated_unix: now_unix,
        error: None,
    })
}

/// Phân tích một dòng JSONL trong `~/.claude/projects/**/*.jsonl` để trích xuất
/// `(input_tokens, output_tokens, cache_read_input_tokens)`.
pub fn parse_claude_jsonl_line(line: &str) -> Option<(u64, u64, u64)> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let usage = v.pointer("/message/usage").or_else(|| v.get("usage"))?;
    let input = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let output = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
    let cache = usage.get("cache_read_input_tokens").and_then(Value::as_u64).unwrap_or(0);
    if input == 0 && output == 0 && cache == 0 {
        return None;
    }
    Some((input, output, cache))
}

/// Định dạng số lượng token gọn gàng (`850`, `42.5k`, `1.2M`).
pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Định dạng thời gian còn lại tới mốc làm mới (`4h44m`, `12m`, `now`).
pub fn fmt_reset_countdown(reset_unix: Option<i64>, now_unix: i64) -> String {
    let Some(target) = reset_unix else {
        return String::new();
    };
    let rem = target - now_unix;
    if rem <= 0 {
        return "now".to_string();
    }
    let total_mins = (rem + 59) / 60;
    let days = total_mins / (60 * 24);
    let hours = (total_mins % (60 * 24)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        format!("{days}d{hours}h")
    } else if hours > 0 {
        format!("{hours}h{mins:02}m")
    } else {
        format!("{mins}m")
    }
}

/// Phân tích mốc thời gian RFC 3339 UTC dạng `YYYY-MM-DDTHH:MM:SSZ` (có hoặc không có phần thập phân).
pub fn parse_rfc3339_utc(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b't') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    if !b.ends_with(b"Z") && !b.ends_with(b"z") {
        return None;
    }
    let year: i64 = std::str::from_utf8(&b[0..4]).ok()?.parse().ok()?;
    let month: i64 = std::str::from_utf8(&b[5..7]).ok()?.parse().ok()?;
    let day: i64 = std::str::from_utf8(&b[8..10]).ok()?.parse().ok()?;
    let hour: i64 = std::str::from_utf8(&b[11..13]).ok()?.parse().ok()?;
    let min: i64 = std::str::from_utf8(&b[14..16]).ok()?.parse().ok()?;
    let sec: i64 = std::str::from_utf8(&b[17..19]).ok()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// Thuật toán Howard Hinnant chuyển ngày lịch Gregorius sang số ngày tính từ 1970-01-01.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agy_cli_usage_payload() {
        let raw = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.9786,"reset_time":"2026-12-29T09:03:04Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.9145,"reset_time":"2026-12-29T06:37:56Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":0,"reset_time":"2026-12-29T09:02:21Z"},{"id":"3p-5h","window":"5h","disabled":true,"remaining_fraction":1}]}]}}}"#;
        let u = parse_agy_usage_json(raw, 1_798_500_000).expect("must parse");
        assert_eq!(u.buckets.len(), 4);
        assert_eq!(u.buckets[0].label, "GEM WK");
        assert!((u.buckets[0].remaining_pct - 97.86).abs() < 0.05);
        assert!(u.buckets[0].reset_unix.is_some());
        assert_eq!(u.buckets[1].label, "GEM 5H");
        assert_eq!(u.buckets[2].label, "3P WK");
        assert_eq!(u.buckets[2].remaining_pct, 0.0);
        assert!(u.buckets[3].disabled);
    }

    #[test]
    fn parses_deepseek_balance() {
        let raw = r#"{"is_available":true,"balance_infos":[{"currency":"USD","total_balance":"4.52","granted_balance":"0.50","topped_up_balance":"4.02"}]}"#;
        let d = parse_deepseek_balance_json(raw, 100).expect("must parse");
        assert!(d.available);
        assert_eq!(d.currency, "USD");
        assert!((d.total_balance - 4.52).abs() < 1e-6);
        assert!((d.topped_up_balance - 4.02).abs() < 1e-6);
    }

    #[test]
    fn parses_claude_jsonl_usage() {
        let line = r#"{"type":"assistant","message":{"usage":{"input_tokens":1200,"output_tokens":450,"cache_read_input_tokens":8000}}}"#;
        assert_eq!(parse_claude_jsonl_line(line), Some((1200, 450, 8000)));
    }

    #[test]
    fn formats_tokens_and_countdown() {
        assert_eq!(fmt_tokens(850), "850");
        assert_eq!(fmt_tokens(428_500), "428.5k");
        assert_eq!(fmt_tokens(2_300_000), "2.3M");
        let ts = parse_rfc3339_utc("1970-01-01T00:00:00Z");
        assert_eq!(ts, Some(0));
        assert_eq!(fmt_reset_countdown(Some(3600 * 4 + 44 * 60), 0), "4h44m");
    }
}
