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

/// Làm gọn nội dung Markdown từ GitHub Release thành văn bản dễ đọc trên UI.
pub fn clean_release_body(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut prev_blank = true;
    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
            continue;
        }
        if trimmed.chars().all(|c| c == '-' || c == '=' || c == '_') && trimmed.len() >= 3 {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let cleaned = if let Some(rest) = trimmed.strip_prefix("### ") {
            rest.trim().to_string()
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            rest.trim().to_string()
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            rest.trim().to_string()
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            if indent >= 2 {
                format!("  ◦ {}", rest.trim())
            } else {
                format!("• {}", rest.trim())
            }
        } else {
            trimmed.to_string()
        };
        let plain = cleaned.replace("**", "").replace("__", "").replace('`', "");
        if !plain.trim().is_empty() {
            lines.push(plain);
            prev_blank = false;
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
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
            body: clean_release_body(raw_body),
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
    fn parse_releases_json_skips_drafts_and_cleans_markdown() {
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
                "body": "## Tính năng mới\r\n- **LAN Drop**: lưu vào `Downloads`\r\n  - Hỗ trợ hủy tải lên\r\n---\r\n### Sửa lỗi\r\n* Sửa phím tắt"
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
        assert_eq!(
            list[0].body,
            "Tính năng mới\n• LAN Drop: lưu vào Downloads\n  ◦ Hỗ trợ hủy tải lên\nSửa lỗi\n• Sửa phím tắt"
        );
        assert_eq!(list[1].version, "2.2.2");
        assert_eq!(list[1].name, "v2.2.2");
        assert_eq!(list[1].body, "");
    }
}
