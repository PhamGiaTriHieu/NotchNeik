//! Dịch vụ nền theo dõi hạn mức & mức sử dụng AI Agent:
//! - Antigravity: gọi `agy -p "/usage" --output-format json` (ẩn cửa sổ) lấy đúng View Usage.
//! - Claude Code: quét các tệp `.jsonl` gần đây trong `%USERPROFILE%\.claude\projects\`.
//! - DeepSeek API: gọi `GET https://api.deepseek.com/user/balance` nếu có khóa API.

use crate::events::{AppEvent, EventSink};
use crate::services::http::{self, Client};
use notchneik_core::agent_usage::{
    self, AgentUsageSnapshot, AntigravityUsage, ClaudeCodeUsage, DeepSeekUsage,
};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

const REFRESH_EVERY: Duration = Duration::from_secs(3 * 60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const USER_AGENT: &str = concat!("NotchNeik/", env!("CARGO_PKG_VERSION"), " (Windows; AgentUsage)");
const DEEPSEEK_BALANCE_URL: &str = "https://api.deepseek.com/user/balance";
const CLAUDE_MAX_AGE_SECS: u64 = 7 * 24 * 3600;
const CLAUDE_MAX_FILES: usize = 64;

enum Msg {
    SetDeepSeekKey(String),
    Refresh,
    Shutdown,
}

pub struct AgentUsageService {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl AgentUsageService {
    pub fn start(sink: EventSink, initial_deepseek_key: String) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("notchneik-agent-usage".into())
            .spawn(move || worker_main(sink, rx, initial_deepseek_key))?;
        Ok(Self { tx, thread: Some(thread) })
    }

    pub fn set_deepseek_key(&self, key: &str) {
        let _ = self.tx.send(Msg::SetDeepSeekKey(key.trim().to_string()));
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(Msg::Refresh);
    }
}

impl Drop for AgentUsageService {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker_main(sink: EventSink, rx: mpsc::Receiver<Msg>, mut deepseek_key: String) {
    crate::services::background_thread();
    let _com = http::MtaGuard::new();
    let mut fetch_now = true;

    loop {
        if fetch_now {
            let now_unix = crate::clock::unix_now();
            let antigravity = fetch_antigravity_usage(now_unix);
            let claude = scan_claude_code_usage(now_unix);
            let key = resolve_deepseek_key(&deepseek_key);
            let deepseek = key.as_deref().map(|k| fetch_deepseek_balance(k, now_unix));

            sink.send(AppEvent::AgentUsage(AgentUsageSnapshot {
                antigravity,
                claude,
                deepseek,
                updated_unix: now_unix,
            }));
            fetch_now = false;
        }

        match rx.recv_timeout(REFRESH_EVERY) {
            Ok(Msg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Msg::Refresh) => {
                fetch_now = true;
            }
            Ok(Msg::SetDeepSeekKey(new_key)) => {
                if new_key != deepseek_key {
                    deepseek_key = new_key;
                    fetch_now = true;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                fetch_now = true;
            }
        }
    }
}

fn resolve_agy_bin() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("agy").join("bin").join("agy.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    Some(PathBuf::from("agy"))
}

fn fetch_antigravity_usage(now_unix: i64) -> Option<AntigravityUsage> {
    let bin = resolve_agy_bin()?;

    // Thử `agy -p "/usage" --output-format json` (tương thích rộng từ v1.5.x trở lên).
    let out = Command::new(&bin)
        .args(["-p", "/usage", "--output-format", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let output = match out {
        Ok(o) => o,
        Err(e) => {
            crate::pwarn!("agent_usage: agy CLI failed ({e})");
            return Some(AntigravityUsage {
                buckets: Vec::new(),
                updated_unix: now_unix,
                error: Some("agy CLI not found".into()),
            });
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    if let Some(parsed) = agent_usage::parse_agy_usage_json(&stdout, now_unix) {
        return Some(parsed);
    }

    // Dự phòng với bản CLI >= 1.5.22 hỗ trợ subcommand `agy usage --json`.
    if let Ok(alt) = Command::new(&bin)
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        let alt_out = String::from_utf8_lossy(&alt.stdout);
        if let Some(parsed) = agent_usage::parse_agy_usage_json(&alt_out, now_unix) {
            return Some(parsed);
        }
    }

    crate::pwarn!("agent_usage: invalid agy usage JSON payload");
    Some(AntigravityUsage {
        buckets: Vec::new(),
        updated_unix: now_unix,
        error: Some("agy usage unavailable".into()),
    })
}

fn scan_claude_code_usage(now_unix: i64) -> Option<ClaudeCodeUsage> {
    let home = std::env::var_os("USERPROFILE")?;
    let root = PathBuf::from(home).join(".claude").join("projects");
    if !root.is_dir() {
        return None;
    }

    let cutoff = SystemTime::now().checked_sub(Duration::from_secs(CLAUDE_MAX_AGE_SECS));
    let mut files = Vec::new();
    collect_jsonl(&root, cutoff, &mut files, CLAUDE_MAX_FILES);
    if files.is_empty() {
        return None;
    }

    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    let mut cache_read_tokens = 0u64;
    let mut sessions = 0u32;

    for path in files {
        let Ok(file) = File::open(&path) else { continue };
        let reader = BufReader::new(file);
        let mut had_usage = false;
        for line in reader.lines().map_while(Result::ok) {
            if let Some((i, o, c)) = agent_usage::parse_claude_jsonl_line(&line) {
                input_tokens = input_tokens.saturating_add(i);
                output_tokens = output_tokens.saturating_add(o);
                cache_read_tokens = cache_read_tokens.saturating_add(c);
                had_usage = true;
            }
        }
        if had_usage {
            sessions = sessions.saturating_add(1);
        }
    }

    Some(ClaudeCodeUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        sessions,
        updated_unix: now_unix,
    })
}

fn collect_jsonl(dir: &Path, cutoff: Option<SystemTime>, out: &mut Vec<PathBuf>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if out.len() >= limit {
            break;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl(&path, cutoff, out, limit);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            let recent = match (cutoff, entry.metadata().and_then(|m| m.modified())) {
                (Some(c), Ok(mtime)) => mtime >= c,
                _ => true,
            };
            if recent {
                out.push(path);
            }
        }
    }
}

fn resolve_deepseek_key(settings_key: &str) -> Option<String> {
    let trimmed = settings_key.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_string());
    }
    std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn fetch_deepseek_balance(api_key: &str, now_unix: i64) -> DeepSeekUsage {
    let Ok(client) = Client::new(USER_AGENT) else {
        return DeepSeekUsage {
            updated_unix: now_unix,
            error: Some("HTTP client error".into()),
            ..Default::default()
        };
    };
    let auth = format!("Bearer {api_key}");
    match client.get_with_headers(DEEPSEEK_BALANCE_URL, &[("Authorization", &auth)], HTTP_TIMEOUT) {
        Ok(resp) if resp.status == 200 => agent_usage::parse_deepseek_balance_json(&resp.body, now_unix)
            .unwrap_or_else(|| DeepSeekUsage {
                updated_unix: now_unix,
                error: Some("Invalid JSON".into()),
                ..Default::default()
            }),
        Ok(resp) => DeepSeekUsage {
            updated_unix: now_unix,
            error: Some(format!("HTTP {}", resp.status)),
            ..Default::default()
        },
        Err(e) => DeepSeekUsage {
            updated_unix: now_unix,
            error: Some(e.to_string()),
            ..Default::default()
        },
    }
}
