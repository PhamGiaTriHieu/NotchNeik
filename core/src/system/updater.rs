//! Logic kiểm tra và phân tích bản phát hành mới từ GitHub Releases.

use serde_json::Value;

pub const GITHUB_REPO: &str = "toolbykien/NotchNeik";
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/toolbykien/NotchNeik/releases/latest";
pub const RELEASES_API: &str = "https://api.github.com/repos/toolbykien/NotchNeik/releases?per_page=10";
pub const RELEASES_URL: &str = "https://github.com/toolbykien/NotchNeik/releases/latest";

/// Chu kỳ tự động kiểm tra bản cập nhật (mỗi ngày 1 lần).
pub const AUTO_CHECK_INTERVAL_S: i64 = 24 * 3600;

/// Thông tin một bản phát hành trên GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub html_url: String,
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
}

/// Ghi chú phát hành (changelog) của một phiên bản trên GitHub Releases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNote {
    pub version: String,
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub body: String,
    pub html_url: String,
}

/// Trạng thái tải danh sách ghi chú phát hành từ GitHub Releases.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ReleaseNotesState {
    #[default]
    Idle,
    Loading,
    Loaded(Vec<ReleaseNote>),
    Error(String),
}

/// Trạng thái hiện tại của trình cập nhật.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    ReadyToInstall {
        version: String,
    },
    Error {
        message: String,
        retry: Option<ReleaseInfo>,
    },
}

impl UpdateStatus {
    /// Trả về `true` khi đang có bản cập nhật mới chưa tải.
    pub fn has_update(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// Tỉ lệ tải xuống `0.0..=1.0` nếu đang tải và biết tổng dung lượng.
    pub fn download_fraction(&self) -> Option<f32> {
        match self {
            Self::Downloading {
                downloaded,
                total: Some(total),
                ..
            } if *total > 0 => Some((*downloaded as f64 / *total as f64).clamp(0.0, 1.0) as f32),
            _ => None,
        }
    }
}

/// Trả về `true` nếu đã tới lúc tự động kiểm tra bản cập nhật.
pub fn auto_check_due(last_check_unix: Option<i64>, now_unix: i64) -> bool {
    match last_check_unix {
        None => true,
        Some(last) => now_unix < last || now_unix - last >= AUTO_CHECK_INTERVAL_S,
    }
}

/// Định dạng dung lượng byte ngắn gọn (`B`, `KB`, `MB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{:.1} MB", bytes as f64 / MB)
    }
}

/// Phân tích chuỗi phiên bản `vX.Y.Z` hoặc `X.Y.Z` thành `(major, minor, patch)`.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let trimmed = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch_raw = parts.next()?;
    let patch_digits: String = patch_raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    let patch = patch_digits.parse::<u32>().ok()?;
    Some((major, minor, patch))
}

/// Trả về `true` nếu `latest` mới hơn `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    matches!((parse_version(current), parse_version(latest)), (Some(c), Some(l)) if l > c)
}

/// Phân tích phản hồi JSON từ GitHub Releases API và chọn tệp `.zip` phù hợp với kiến trúc `arch` (`x64` / `arm64`).
pub fn parse_release_json(body: &str, arch: &str) -> Result<ReleaseInfo, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?;
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "missing tag_name".to_string())?
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return Err(format!("invalid version: {tag}"));
    }
    let html_url = root
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(RELEASES_URL)
        .to_string();

    let suffix = format!("-{arch}.zip").to_ascii_lowercase();
    let mut asset_url = None;
    let mut asset_name = None;
    let mut asset_size = None;
    if let Some(assets) = root.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let name = asset.get("name").and_then(Value::as_str).unwrap_or("");
            let url = asset.get("browser_download_url").and_then(Value::as_str).unwrap_or("");
            if name.to_ascii_lowercase().ends_with(&suffix) && !url.is_empty() {
                asset_name = Some(name.to_string());
                asset_url = Some(url.to_string());
                asset_size = asset.get("size").and_then(Value::as_u64).filter(|&s| s > 0);
                break;
            }
        }
    }

    Ok(ReleaseInfo {
        version,
        tag,
        html_url,
        asset_url,
        asset_name,
        asset_size,
    })
}

/// Dự phòng khi GitHub API bị giới hạn tốc độ (`HTTP 403`): phân tích URL đích
/// sau khi chuyển hướng từ `/releases/latest` (dạng `.../releases/tag/vX.Y.Z`).
pub fn parse_latest_redirect_url(final_url: &str, arch: &str) -> Result<ReleaseInfo, String> {
    let (_, after) = final_url
        .split_once("/releases/tag/")
        .ok_or_else(|| "missing /releases/tag/ in redirect URL".to_string())?;
    let tag = after.split(['/', '?', '#']).next().unwrap_or("").trim();
    if tag.is_empty() {
        return Err("empty tag in redirect URL".to_string());
    }
    let version = tag.trim_start_matches(['v', 'V']);
    if parse_version(version).is_none() {
        return Err(format!("invalid version: {tag}"));
    }
    let asset_name = format!("notchneik-{version}-{arch}.zip");
    let asset_url = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}/{asset_name}");
    Ok(ReleaseInfo {
        version: version.to_string(),
        tag: tag.to_string(),
        html_url: format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag}"),
        asset_url: Some(asset_url),
        asset_name: Some(asset_name),
        asset_size: None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MdSpanKind {
    Bold,
    Italic,
    Code,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdSpan {
    /// Vị trí bắt đầu theo đơn vị UTF-16 (khớp trực tiếp `DWRITE_TEXT_RANGE`).
    pub start_utf16: u32,
    /// Độ dài theo đơn vị UTF-16.
    pub len_utf16: u32,
    pub kind: MdSpanKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdText {
    pub text: String,
    pub spans: Vec<MdSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        content: MdText,
    },
    Bullet {
        indent: u8,
        marker: Option<String>,
        content: MdText,
    },
    Quote(MdText),
    Rule,
    Paragraph(MdText),
}

fn push_str_u16(out: &mut String, u16_pos: &mut u32, s: &str) {
    out.push_str(s);
    *u16_pos += s.encode_utf16().count() as u32;
}

/// Phân tích định dạng inline Markdown (`**đậm**`, `*nghiêng*`, `` `mã` ``, `[nhãn](url)`)
/// thành chuỗi phẳng kèm các dải UTF-16 cho DirectWrite.
pub fn parse_inline(src: &str) -> MdText {
    let mut text = String::with_capacity(src.len());
    let mut spans = Vec::new();
    let mut u16_pos: u32 = 0;
    let bytes = src.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Inline code: `...`
        if bytes[i] == b'`' {
            if let Some(end_rel) = src[i + 1..].find('`') {
                let inner = &src[i + 1..i + 1 + end_rel];
                if !inner.is_empty() {
                    let start = u16_pos;
                    push_str_u16(&mut text, &mut u16_pos, inner);
                    spans.push(MdSpan {
                        start_utf16: start,
                        len_utf16: u16_pos - start,
                        kind: MdSpanKind::Code,
                    });
                }
                i += end_rel + 2;
                continue;
            }
        }
        // Bold: **...** hoặc __...__
        if i + 1 < bytes.len() && ((bytes[i] == b'*' && bytes[i + 1] == b'*') || (bytes[i] == b'_' && bytes[i + 1] == b'_')) {
            let delim = &src[i..i + 2];
            if let Some(end_rel) = src[i + 2..].find(delim) {
                let inner = &src[i + 2..i + 2 + end_rel];
                if !inner.is_empty() {
                    let start = u16_pos;
                    let sub = parse_inline(inner);
                    push_str_u16(&mut text, &mut u16_pos, &sub.text);
                    spans.push(MdSpan {
                        start_utf16: start,
                        len_utf16: u16_pos - start,
                        kind: MdSpanKind::Bold,
                    });
                    for mut sp in sub.spans {
                        sp.start_utf16 += start;
                        spans.push(sp);
                    }
                }
                i += end_rel + 4;
                continue;
            }
        }
        // Link: [label](url)
        if bytes[i] == b'[' {
            if let Some(close_br) = src[i + 1..].find("](") {
                let after = i + 1 + close_br + 2;
                if let Some(close_par) = src[after..].find(')') {
                    let label = &src[i + 1..i + 1 + close_br];
                    if !label.is_empty() {
                        let start = u16_pos;
                        push_str_u16(&mut text, &mut u16_pos, label);
                        spans.push(MdSpan {
                            start_utf16: start,
                            len_utf16: u16_pos - start,
                            kind: MdSpanKind::Link,
                        });
                    }
                    i = after + close_par + 1;
                    continue;
                }
            }
        }
        // Italic: *...* (chỉ khớp khi ký tự sau dấu mở không phải khoảng trắng)
        if bytes[i] == b'*' && src[i + 1..].chars().next().is_some_and(|c| !c.is_whitespace() && c != '*') {
            if let Some(end_rel) = src[i + 1..].find('*') {
                let inner = &src[i + 1..i + 1 + end_rel];
                if !inner.is_empty() && !inner.ends_with(char::is_whitespace) {
                    let start = u16_pos;
                    push_str_u16(&mut text, &mut u16_pos, inner);
                    spans.push(MdSpan {
                        start_utf16: start,
                        len_utf16: u16_pos - start,
                        kind: MdSpanKind::Italic,
                    });
                    i += end_rel + 2;
                    continue;
                }
            }
        }
        // Ký tự UTF-8 thông thường.
        if let Some(ch) = src[i..].chars().next() {
            text.push(ch);
            u16_pos += ch.len_utf16() as u32;
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    MdText { text, spans }
}

fn parse_ordered_marker(s: &str) -> Option<(&str, &str)> {
    let dot = s.find(". ")?;
    if dot == 0 || dot > 3 {
        return None;
    }
    let num = &s[..dot];
    if num.bytes().all(|b| b.is_ascii_digit()) {
        Some((&s[..=dot], s[dot + 2..].trim()))
    } else {
        None
    }
}

/// Phân tích nội dung Markdown của GitHub Release thành danh sách khối hiển thị.
pub fn parse_markdown(raw: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut in_code_fence = false;

    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if in_code_fence {
            let u16_len = trimmed.encode_utf16().count() as u32;
            blocks.push(MdBlock::Paragraph(MdText {
                text: trimmed.to_string(),
                spans: vec![MdSpan {
                    start_utf16: 0,
                    len_utf16: u16_len,
                    kind: MdSpanKind::Code,
                }],
            }));
            continue;
        }
        if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') {
            blocks.push(MdBlock::Rule);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#### ") {
            blocks.push(MdBlock::Heading {
                level: 4,
                content: parse_inline(rest.trim()),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(MdBlock::Heading {
                level: 3,
                content: parse_inline(rest.trim()),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(MdBlock::Heading {
                level: 2,
                content: parse_inline(rest.trim()),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(MdBlock::Heading {
                level: 1,
                content: parse_inline(rest.trim()),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(MdBlock::Quote(parse_inline(rest.trim())));
            continue;
        }
        let leading_spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
        let indent = if leading_spaces >= 4 {
            2
        } else if leading_spaces >= 2 {
            1
        } else {
            0
        };
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(MdBlock::Bullet {
                indent,
                marker: None,
                content: parse_inline(rest.trim()),
            });
            continue;
        }
        if let Some((marker, rest)) = parse_ordered_marker(trimmed) {
            blocks.push(MdBlock::Bullet {
                indent,
                marker: Some(marker.to_string()),
                content: parse_inline(rest),
            });
            continue;
        }
        blocks.push(MdBlock::Paragraph(parse_inline(trimmed)));
    }
    blocks
}

/// Phân tích mảng JSON từ GitHub Releases API (`/releases?per_page=10`) thành danh sách ghi chú phát hành.
pub fn parse_releases_json(body: &str) -> Result<Vec<ReleaseNote>, String> {
    let arr = serde_json::from_str::<Value>(body)
        .map_err(|e| format!("invalid JSON: {e}"))?
        .as_array()
        .cloned()
        .ok_or_else(|| "expected JSON array".to_string())?;
    let mut out = Vec::new();
    for item in arr {
        if item.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(tag) = item
            .get("tag_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(tag)
            .to_string();
        let published_at = item
            .get("published_at")
            .and_then(Value::as_str)
            .map(|s| s.chars().take(10).collect::<String>())
            .unwrap_or_default();
        let raw_body = item.get("body").and_then(Value::as_str).unwrap_or("");
        let html_url = item
            .get("html_url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(RELEASES_URL)
            .to_string();
        out.push(ReleaseNote {
            version,
            tag: tag.to_string(),
            name,
            published_at,
            body: raw_body.replace("\r\n", "\n").trim().to_string(),
            html_url,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_v_prefix_and_ordering() {
        assert_eq!(parse_version("1.2.1"), Some((1, 2, 1)));
        assert_eq!(parse_version("v1.3.0"), Some((1, 3, 0)));
        assert_eq!(parse_version("V2.0.1-beta.1"), Some((2, 0, 1)));
        assert_eq!(parse_version("invalid"), None);
        assert!(is_newer("1.2.1", "v1.2.2"));
        assert!(is_newer("1.2.1", "1.3.0"));
        assert!(is_newer("1.2.1", "2.0.0"));
        assert!(!is_newer("1.2.1", "v1.2.1"));
        assert!(!is_newer("1.2.1", "1.2.0"));
    }

    #[test]
    fn parse_release_json_picks_matching_arch_asset() {
        let json = r#"{
            "tag_name": "v1.3.0",
            "html_url": "https://github.com/toolbykien/NotchNeik/releases/tag/v1.3.0",
            "assets": [
                {
                    "name": "notchneik-1.3.0-arm64.zip",
                    "browser_download_url": "https://example.com/arm64.zip"
                },
                {
                    "name": "notchneik-1.3.0-x64.zip",
                    "browser_download_url": "https://example.com/x64.zip",
                    "size": 4194304
                }
            ]
        }"#;
        let x64 = parse_release_json(json, "x64").unwrap();
        assert_eq!(x64.version, "1.3.0");
        assert_eq!(x64.tag, "v1.3.0");
        assert_eq!(x64.asset_url.as_deref(), Some("https://example.com/x64.zip"));
        assert_eq!(x64.asset_name.as_deref(), Some("notchneik-1.3.0-x64.zip"));
        assert_eq!(x64.asset_size, Some(4_194_304));

        let arm = parse_release_json(json, "arm64").unwrap();
        assert_eq!(arm.asset_url.as_deref(), Some("https://example.com/arm64.zip"));
        assert_eq!(arm.asset_size, None);
    }

    #[test]
    fn parse_release_json_rejects_invalid_json() {
        assert!(parse_release_json("not json", "x64").is_err());
        assert!(parse_release_json(r#"{"tag_name":""}"#, "x64").is_err());
        assert!(parse_release_json(r#"{"tag_name":"latest"}"#, "x64").is_err());
    }

    #[test]
    fn parse_latest_redirect_url_extracts_tag_and_asset() {
        let info = parse_latest_redirect_url("https://github.com/toolbykien/NotchNeik/releases/tag/v2.0.1?ref=x#top", "x64").unwrap();
        assert_eq!(info.version, "2.0.1");
        assert_eq!(info.tag, "v2.0.1");
        assert_eq!(info.html_url, "https://github.com/toolbykien/NotchNeik/releases/tag/v2.0.1");
        assert_eq!(info.asset_name.as_deref(), Some("notchneik-2.0.1-x64.zip"));
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://github.com/toolbykien/NotchNeik/releases/download/v2.0.1/notchneik-2.0.1-x64.zip")
        );
        assert_eq!(info.asset_size, None);

        assert!(parse_latest_redirect_url("https://github.com/toolbykien/NotchNeik/releases", "x64").is_err());
        assert!(parse_latest_redirect_url("https://github.com/toolbykien/NotchNeik/releases/tag/notaver", "x64").is_err());
        assert!(parse_latest_redirect_url("https://github.com/toolbykien/NotchNeik/releases/tag/", "x64").is_err());
    }

    #[test]
    fn auto_check_interval_and_download_helpers() {
        let now = 1_800_000_000;
        assert!(auto_check_due(None, now));
        assert!(!auto_check_due(Some(now - 3600), now));
        assert!(!auto_check_due(Some(now - AUTO_CHECK_INTERVAL_S + 1), now));
        assert!(auto_check_due(Some(now - AUTO_CHECK_INTERVAL_S), now));
        assert!(auto_check_due(Some(now + 60), now));

        assert!(!UpdateStatus::Idle.has_update());
        assert!(UpdateStatus::Available(ReleaseInfo {
            version: "2.0.0".into(),
            tag: "v2.0.0".into(),
            html_url: RELEASES_URL.into(),
            asset_url: None,
            asset_name: None,
            asset_size: None,
        })
        .has_update());

        let dl = UpdateStatus::Downloading {
            version: "2.0.0".into(),
            downloaded: 50,
            total: Some(200),
        };
        assert_eq!(dl.download_fraction(), Some(0.25));
        let unknown = UpdateStatus::Downloading {
            version: "2.0.0".into(),
            downloaded: 50,
            total: None,
        };
        assert_eq!(unknown.download_fraction(), None);

        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(4 * 1024 * 1024 + 204_800), "4.2 MB");
    }

    #[test]
    fn parse_releases_json_skips_drafts_and_parses_markdown() {
        let json = r###"[
            {
                "tag_name": "v2.2.4",
                "name": "NotchNeik 2.2.4",
                "draft": true,
                "published_at": "2026-12-28T00:00:00Z",
                "body": "draft"
            },
            {
                "tag_name": "v2.2.3",
                "name": "NotchNeik 2.2.3",
                "draft": false,
                "published_at": "2026-12-27T10:00:00Z",
                "html_url": "https://github.com/toolbykien/NotchNeik/releases/tag/v2.2.3",
                "body": "## Tính năng mới\r\n- **LAN Drop**: lưu vào `Downloads`\r\n  - Hỗ trợ *hủy* tải lên\r\n---\r\n### Sửa lỗi\r\n* Xem [chi tiết](https://example.com)"
            },
            {
                "tag_name": "v2.2.2",
                "name": "",
                "published_at": "2026-12-26T10:00:00Z",
                "body": ""
            }
        ]"###;
        let list = parse_releases_json(json).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].version, "2.2.3");
        assert_eq!(list[0].published_at, "2026-12-27");
        let blocks = parse_markdown(&list[0].body);
        assert_eq!(blocks.len(), 6);
        assert!(matches!(&blocks[0], MdBlock::Heading { level: 2, content } if content.text == "Tính năng mới"));
        match &blocks[1] {
            MdBlock::Bullet { indent: 0, content, .. } => {
                assert_eq!(content.text, "LAN Drop: lưu vào Downloads");
                assert_eq!(content.spans.len(), 2);
                assert_eq!(content.spans[0].kind, MdSpanKind::Bold);
                assert_eq!(content.spans[1].kind, MdSpanKind::Code);
            }
            other => panic!("unexpected block: {other:?}"),
        }
        assert!(matches!(&blocks[2], MdBlock::Bullet { indent: 1, .. }));
        assert_eq!(blocks[3], MdBlock::Rule);
        assert!(matches!(&blocks[4], MdBlock::Heading { level: 3, content } if content.text == "Sửa lỗi"));
        match &blocks[5] {
            MdBlock::Bullet { content, .. } => {
                assert_eq!(content.text, "Xem chi tiết");
                assert_eq!(content.spans.len(), 1);
                assert_eq!(content.spans[0].kind, MdSpanKind::Link);
            }
            other => panic!("unexpected block: {other:?}"),
        }
        assert_eq!(list[1].version, "2.2.2");
        assert_eq!(list[1].name, "v2.2.2");
        assert_eq!(list[1].body, "");
    }
}
