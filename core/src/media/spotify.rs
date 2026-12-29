//! Phân tích siêu dữ liệu Spotify công khai (`/embed/*`, Web API v1, danh mục dự phòng)
//! và bộ chấm điểm cầu nối âm thanh (Audio Bridge) sang YouTube Music / Zing MP3 / SoundCloud.
//! Không lưu cứng bất kỳ API key hay bí mật nào trong mã nguồn.

use crate::media::musichub::{CollectionKind, HubCollection, HubTrack, TrackSource};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Thông tin tài khoản Spotify đã đăng nhập.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpAccountInfo {
    pub name: String,
    pub handle: String,
    pub avatar_url: String,
}

/// Loại tài nguyên Spotify có thể trích xuất từ đường dẫn hoặc URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotifyEntityKind {
    Track,
    Playlist,
    Album,
    Artist,
}

impl SpotifyEntityKind {
    pub fn as_path(self) -> &'static str {
        match self {
            SpotifyEntityKind::Track => "track",
            SpotifyEntityKind::Playlist => "playlist",
            SpotifyEntityKind::Album => "album",
            SpotifyEntityKind::Artist => "artist",
        }
    }
}

/// Tham chiếu tài nguyên Spotify đã trích xuất từ URL hoặc `spotify:...` URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyRef {
    pub kind: SpotifyEntityKind,
    pub id: String,
}

impl SpotifyRef {
    pub fn embed_url(&self) -> String {
        format!("https://open.spotify.com/embed/{}/{}", self.kind.as_path(), self.id)
    }

    pub fn web_url(&self) -> String {
        format!("https://open.spotify.com/{}/{}", self.kind.as_path(), self.id)
    }
}

/// Kết quả phân tích trang `/embed/{kind}/{id}` của Spotify.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpotifyEmbedResult {
    pub title: String,
    pub subtitle: String,
    pub thumbnail_url: String,
    pub tracks: Vec<HubTrack>,
    pub access_token: Option<String>,
    pub access_token_expires_ms: u64,
}

/// Trích xuất tham chiếu Spotify từ URL `open.spotify.com` hoặc URI `spotify:<kind>:<id>`.
/// Hỗ trợ cả tiền tố ngôn ngữ (ví dụ `/intl-vi/playlist/...`) và `/embed/...`.
pub fn extract_spotify_ref(raw: &str) -> Option<SpotifyRef> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Dạng URI: spotify:playlist:37i9dQZF1DXcBWIGoYBM5M
    if let Some(rest) = trimmed.strip_prefix("spotify:") {
        let mut parts = rest.split(':');
        let kind = parse_entity_kind(parts.next()?)?;
        let id = parts.next()?.split(['?', '#', '/']).next()?.trim();
        if is_valid_spotify_id(id) {
            return Some(SpotifyRef { kind, id: id.to_string() });
        }
        return None;
    }

    // Dạng URL: https://open.spotify.com/(intl-xx/)?(embed/)?(track|playlist|album|artist)/<id>
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let path = without_scheme
        .strip_prefix("open.spotify.com/")
        .or_else(|| without_scheme.strip_prefix("play.spotify.com/"))?;
    let clean_path = path.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = clean_path.split('/').filter(|s| !s.is_empty()).collect();

    for i in 0..segments.len() {
        if let Some(kind) = parse_entity_kind(segments[i]) {
            if let Some(id) = segments.get(i + 1) {
                if is_valid_spotify_id(id) {
                    return Some(SpotifyRef {
                        kind,
                        id: (*id).to_string(),
                    });
                }
            }
        }
    }
    None
}

fn parse_entity_kind(seg: &str) -> Option<SpotifyEntityKind> {
    match seg.to_ascii_lowercase().as_str() {
        "track" => Some(SpotifyEntityKind::Track),
        "playlist" => Some(SpotifyEntityKind::Playlist),
        "album" => Some(SpotifyEntityKind::Album),
        "artist" => Some(SpotifyEntityKind::Artist),
        _ => None,
    }
}

fn is_valid_spotify_id(id: &str) -> bool {
    let len = id.len();
    (10..=32).contains(&len) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Phân tích HTML từ `https://open.spotify.com/embed/{kind}/{id}` bằng khối `<script id="__NEXT_DATA__">`.
pub fn parse_spotify_embed_html(html: &str, ref_info: &SpotifyRef) -> Option<SpotifyEmbedResult> {
    let marker = "id=\"__NEXT_DATA__\"";
    let pos = html.find(marker)?;
    let after_marker = &html[pos..];
    let json_start = after_marker.find('>')? + 1;
    let rest = &after_marker[json_start..];
    let json_end = rest.find("</script>")?;
    let json_str = rest[..json_end].trim();

    let root: Value = serde_json::from_str(json_str).ok()?;
    let state = root.pointer("/props/pageProps/state")?;

    let access_token = state
        .pointer("/settings/session/accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let access_token_expires_ms = state
        .pointer("/settings/session/accessTokenExpirationTimestampMs")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let entity = state.pointer("/data/entity")?;
    let title = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(Value::as_str)
        .map(clean_sp_text)
        .unwrap_or_default();
    let subtitle = entity
        .get("subtitle")
        .and_then(Value::as_str)
        .map(clean_sp_text)
        .unwrap_or_default();
    let entity_cover = extract_entity_cover(entity);

    let mut tracks = Vec::new();
    if let Some(list) = entity.get("trackList").and_then(Value::as_array) {
        let album_name = if ref_info.kind == SpotifyEntityKind::Album {
            title.clone()
        } else {
            String::new()
        };
        for item in list {
            let track_id = item
                .get("uri")
                .and_then(Value::as_str)
                .and_then(|u| u.rsplit(':').next())
                .unwrap_or("")
                .trim();
            let trk_title = item
                .get("title")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .map(clean_sp_text)
                .unwrap_or_default();
            if track_id.is_empty() || trk_title.is_empty() {
                continue;
            }
            let artist = item
                .get("subtitle")
                .and_then(Value::as_str)
                .map(clean_sp_text)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if ref_info.kind == SpotifyEntityKind::Artist {
                        title.clone()
                    } else {
                        String::new()
                    }
                });
            let duration_ms = item.get("duration").and_then(Value::as_u64).unwrap_or(0);
            let duration_s = ((duration_ms + 500) / 1000) as u32;
            tracks.push(HubTrack {
                id: format!("sp:{track_id}"),
                source: TrackSource::Spotify,
                video_id: track_id.to_string(),
                file_path: format!("https://open.spotify.com/track/{track_id}"),
                title: trk_title,
                artist,
                album: album_name.clone(),
                duration_s,
                thumbnail_url: entity_cover.clone(),
                has_local_art: false,
            });
        }
    } else if ref_info.kind == SpotifyEntityKind::Track && !title.is_empty() {
        let track_id = entity
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| entity.get("uri").and_then(Value::as_str).and_then(|u| u.rsplit(':').next()))
            .unwrap_or(&ref_info.id);
        let artist = extract_artists_field(entity).unwrap_or_else(|| subtitle.clone());
        let duration_ms = entity.get("duration").and_then(Value::as_u64).unwrap_or(0);
        let duration_s = ((duration_ms + 500) / 1000) as u32;
        tracks.push(HubTrack {
            id: format!("sp:{track_id}"),
            source: TrackSource::Spotify,
            video_id: track_id.to_string(),
            file_path: format!("https://open.spotify.com/track/{track_id}"),
            title: title.clone(),
            artist,
            album: String::new(),
            duration_s,
            thumbnail_url: entity_cover.clone(),
            has_local_art: false,
        });
    }

    Some(SpotifyEmbedResult {
        title,
        subtitle,
        thumbnail_url: entity_cover,
        tracks,
        access_token,
        access_token_expires_ms,
    })
}

fn extract_entity_cover(entity: &Value) -> String {
    if let Some(arr) = entity.pointer("/visualIdentity/image").and_then(Value::as_array) {
        if let Some(best) = arr
            .iter()
            .filter_map(|v| {
                let url = v.get("url").and_then(Value::as_str)?;
                let w = v.get("maxWidth").and_then(Value::as_u64).unwrap_or(0);
                Some((w, url))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, u)| u.to_string())
        {
            return best;
        }
    }
    if let Some(arr) = entity.pointer("/coverArt/sources").and_then(Value::as_array) {
        if let Some(best) = arr
            .iter()
            .filter_map(|v| {
                let url = v.get("url").and_then(Value::as_str)?;
                let w = v.get("width").and_then(Value::as_u64).unwrap_or(0);
                Some((w, url))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, u)| u.to_string())
        {
            return best;
        }
    }
    String::new()
}

fn extract_artists_field(entity: &Value) -> Option<String> {
    let arr = entity.get("artists")?.as_array()?;
    let names: Vec<String> = arr
        .iter()
        .filter_map(|a| a.get("name").and_then(Value::as_str))
        .map(clean_sp_text)
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        None
    } else {
        Some(names.join(", "))
    }
}

fn clean_sp_text(raw: &str) -> String {
    raw.replace('\u{00a0}', " ").trim().to_string()
}

/// Phân tích kết quả `GET https://api.spotify.com/v1/me`.
pub fn parse_spotify_me(body: &str) -> Option<SpAccountInfo> {
    let root: Value = serde_json::from_str(body).ok()?;
    let id = root.get("id").and_then(Value::as_str).unwrap_or("").trim();
    let name = root
        .get("display_name")
        .and_then(Value::as_str)
        .map(clean_sp_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.to_string());
    if name.is_empty() {
        return None;
    }
    let handle = if id.is_empty() || id.eq_ignore_ascii_case(&name) {
        "Spotify".to_string()
    } else {
        format!("@{id}")
    };
    let avatar_url = root
        .get("images")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|v| v.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some(SpAccountInfo { name, handle, avatar_url })
}

/// Phân tích danh sách playlist cá nhân từ `GET https://api.spotify.com/v1/me/playlists`.
pub fn parse_spotify_user_playlists(body: &str) -> Vec<HubCollection> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(title) = item
            .get("name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let total = item.pointer("/tracks/total").and_then(Value::as_u64).unwrap_or(0);
        let owner = item
            .pointer("/owner/display_name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .unwrap_or_default();
        let subtitle = if !owner.is_empty() && total > 0 {
            format!("{owner} · {total}")
        } else if total > 0 {
            format!("{total}")
        } else {
            owner
        };
        let thumb = item
            .get("images")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|v| v.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        out.push(HubCollection {
            browse_id: format!("sp:pl:{id}"),
            source: TrackSource::Spotify,
            kind: CollectionKind::Playlist,
            title,
            subtitle,
            thumbnail_url: thumb,
        });
    }
    out
}

/// Phân tích danh sách bài hát từ `GET /v1/playlists/{id}/tracks` hoặc `GET /v1/me/tracks`.
pub fn parse_spotify_api_tracks(body: &str) -> Vec<HubTrack> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for wrapper in items {
        let item = wrapper.get("track").unwrap_or(wrapper);
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(title) = item
            .get("name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let artist = extract_artists_field(item).unwrap_or_default();
        let album = item
            .pointer("/album/name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .unwrap_or_default();
        let duration_ms = item.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let duration_s = ((duration_ms + 500) / 1000) as u32;
        let thumb = item
            .pointer("/album/images")
            .and_then(Value::as_array)
            .and_then(|imgs| {
                imgs.iter()
                    .filter_map(|i| {
                        let url = i.get("url").and_then(Value::as_str)?;
                        let w = i.get("width").and_then(Value::as_u64).unwrap_or(0);
                        Some((w, url))
                    })
                    .max_by_key(|(w, _)| *w)
                    .map(|(_, u)| u.to_string())
            })
            .unwrap_or_default();

        out.push(HubTrack {
            id: format!("sp:{id}"),
            source: TrackSource::Spotify,
            video_id: id.to_string(),
            file_path: format!("https://open.spotify.com/track/{id}"),
            title,
            artist,
            album,
            duration_s,
            thumbnail_url: thumb,
            has_local_art: false,
        });
    }
    out
}

/// Phân tích kết quả tìm kiếm `https://api.spotify.com/v1/search?type=track`.
pub fn parse_spotify_v1_search(body: &str) -> Vec<HubTrack> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.pointer("/tracks/items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(title) = item
            .get("name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let artist = extract_artists_field(item).unwrap_or_default();
        let album = item
            .pointer("/album/name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .unwrap_or_default();
        let duration_ms = item.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let duration_s = ((duration_ms + 500) / 1000) as u32;
        let thumb = item
            .pointer("/album/images")
            .and_then(Value::as_array)
            .and_then(|imgs| {
                imgs.iter()
                    .filter_map(|i| {
                        let url = i.get("url").and_then(Value::as_str)?;
                        let w = i.get("width").and_then(Value::as_u64).unwrap_or(0);
                        Some((w, url))
                    })
                    .max_by_key(|(w, _)| *w)
                    .map(|(_, u)| u.to_string())
            })
            .unwrap_or_default();

        out.push(HubTrack {
            id: format!("sp:{id}"),
            source: TrackSource::Spotify,
            video_id: id.to_string(),
            file_path: format!("https://open.spotify.com/track/{id}"),
            title,
            artist,
            album,
            duration_s,
            thumbnail_url: thumb,
            has_local_art: false,
        });
    }
    out
}

/// Phân tích kết quả tìm kiếm Album / Nghệ sĩ / Playlist từ `api.spotify.com/v1/search`.
pub fn parse_spotify_v1_collections(body: &str, kind: CollectionKind) -> Vec<HubCollection> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let pointer = match kind {
        CollectionKind::Album => "/albums/items",
        CollectionKind::Artist => "/artists/items",
        CollectionKind::Playlist => "/playlists/items",
    };
    let Some(items) = root.pointer(pointer).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(title) = item
            .get("name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let thumb = item
            .get("images")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|v| v.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let (browse_id, subtitle) = match kind {
            CollectionKind::Album => (
                format!("sp:alb:{id}"),
                extract_artists_field(item).unwrap_or_else(|| "Spotify".to_string()),
            ),
            CollectionKind::Artist => (format!("sp:art:{id}"), "Spotify".to_string()),
            CollectionKind::Playlist => {
                let owner = item
                    .pointer("/owner/display_name")
                    .and_then(Value::as_str)
                    .map(clean_sp_text)
                    .unwrap_or_else(|| "Spotify".to_string());
                (format!("sp:pl:{id}"), owner)
            }
        };
        out.push(HubCollection {
            browse_id,
            source: TrackSource::Spotify,
            kind,
            title,
            subtitle,
            thumbnail_url: thumb,
        });
    }
    out
}

/// Phân tích danh sách bài hát trong album từ `GET /v1/albums/{id}/tracks` của Spotify.
pub fn parse_spotify_album_tracks(body: &str, album_name: &str, album_cover: &str) -> Vec<HubTrack> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(title) = item
            .get("name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let artist = extract_artists_field(item).unwrap_or_default();
        let duration_ms = item.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let duration_s = ((duration_ms + 500) / 1000) as u32;
        out.push(HubTrack {
            id: format!("sp:{id}"),
            source: TrackSource::Spotify,
            video_id: id.to_string(),
            file_path: format!("https://open.spotify.com/track/{id}"),
            title,
            artist,
            album: album_name.to_string(),
            duration_s,
            thumbnail_url: album_cover.to_string(),
            has_local_art: false,
        });
    }
    out
}

/// Phân tích bài hát nổi bật của nghệ sĩ từ `GET /v1/artists/{id}/top-tracks` của Spotify.
pub fn parse_spotify_artist_top_tracks(body: &str) -> Vec<HubTrack> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("tracks").and_then(Value::as_array) else {
        return Vec::new();
    };
    let wrapped = serde_json::json!({ "items": items });
    parse_spotify_api_tracks(&wrapped.to_string())
}

/// Phân tích danh mục Album / Nghệ sĩ / Playlist từ Deezer Public API (dự phòng khi chưa đăng nhập Spotify).
pub fn parse_deezer_collections(body: &str, kind: CollectionKind) -> Vec<HubCollection> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id_num) = item.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let (browse_id, title, subtitle, thumb) = match kind {
            CollectionKind::Album => {
                let t = item.get("title").and_then(Value::as_str).map(clean_sp_text).unwrap_or_default();
                let a = item
                    .pointer("/artist/name")
                    .and_then(Value::as_str)
                    .map(clean_sp_text)
                    .unwrap_or_default();
                let img = item
                    .get("cover_big")
                    .or_else(|| item.get("cover_medium"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (format!("dz:alb:{id_num}"), t, a, img)
            }
            CollectionKind::Artist => {
                let t = item.get("name").and_then(Value::as_str).map(clean_sp_text).unwrap_or_default();
                let img = item
                    .get("picture_big")
                    .or_else(|| item.get("picture_medium"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (format!("dz:art:{id_num}"), t, "Spotify".to_string(), img)
            }
            CollectionKind::Playlist => {
                let t = item.get("title").and_then(Value::as_str).map(clean_sp_text).unwrap_or_default();
                let u = item
                    .pointer("/user/name")
                    .and_then(Value::as_str)
                    .map(clean_sp_text)
                    .unwrap_or_default();
                let nb = item.get("nb_tracks").and_then(Value::as_u64).unwrap_or(0);
                let sub = if !u.is_empty() && nb > 0 { format!("{u} · {nb}") } else { u };
                let img = item
                    .get("picture_big")
                    .or_else(|| item.get("picture_medium"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (format!("dz:pl:{id_num}"), t, sub, img)
            }
        };
        if title.is_empty() {
            continue;
        }
        out.push(HubCollection {
            browse_id,
            source: TrackSource::Spotify,
            kind,
            title,
            subtitle,
            thumbnail_url: thumb,
        });
    }
    out
}

/// Phân tích bài hát từ `/album/{id}/tracks`, `/artist/{id}/top`, `/playlist/{id}/tracks` của Deezer
/// (gán `TrackSource::Spotify` để đi qua cầu nối phát full bài).
pub fn parse_deezer_collection_tracks(body: &str, fallback_album: &str, fallback_cover: &str) -> Vec<HubTrack> {
    let mut tracks = parse_deezer_catalog_as_spotify_bridge(body);
    for t in &mut tracks {
        if t.album.is_empty() && !fallback_album.is_empty() {
            t.album = fallback_album.to_string();
        }
        if t.thumbnail_url.is_empty() && !fallback_cover.is_empty() {
            t.thumbnail_url = fallback_cover.to_string();
        }
    }
    tracks
}

/// Phân tích danh mục phòng thu dự phòng (Deezer Public Search API) khi token ẩn danh
/// của Spotify bị giới hạn 429 trên endpoint `/v1/search`.
/// Các bài hát vẫn đi qua cầu nối âm thanh (`TrackSource::Spotify`) để phát full bài.
pub fn parse_deezer_catalog_as_spotify_bridge(body: &str) -> Vec<HubTrack> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = root.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(id_num) = item.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(title) = item
            .get("title")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let artist = item
            .pointer("/artist/name")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .unwrap_or_default();
        let album = item
            .pointer("/album/title")
            .and_then(Value::as_str)
            .map(clean_sp_text)
            .unwrap_or_default();
        let duration_s = item.get("duration").and_then(Value::as_u64).unwrap_or(0) as u32;
        let thumb = item
            .pointer("/album/cover_big")
            .or_else(|| item.pointer("/album/cover_xl"))
            .or_else(|| item.pointer("/album/cover_medium"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let cid = format!("cat:{id_num}");
        out.push(HubTrack {
            id: format!("sp:{cid}"),
            source: TrackSource::Spotify,
            video_id: cid,
            file_path: String::new(),
            title,
            artist,
            album,
            duration_s,
            thumbnail_url: thumb,
            has_local_art: false,
        });
    }
    out
}

/// Chọn ứng viên khớp tốt nhất trên YouTube Music / Zing MP3 / SoundCloud cho một bản nhạc Spotify.
/// Ưu tiên trùng tên bài, trùng nghệ sĩ, khớp thời lượng (±3s) và tránh nhầm bản remix/cover/live.
pub fn pick_best_bridge_match(target: &HubTrack, candidates: &[HubTrack]) -> Option<HubTrack> {
    if candidates.is_empty() {
        return None;
    }

    let tgt_title = normalize_match_str(&target.title);
    let tgt_artist = normalize_match_str(&target.artist);
    let tgt_title_tokens = split_tokens(&tgt_title);
    let tgt_artist_tokens = split_tokens(&tgt_artist);

    let unwanted_tags = [
        "remix",
        "cover",
        "live",
        "karaoke",
        "instrumental",
        "slowed",
        "sped up",
        "nightcore",
        "8d",
        "mashup",
        "acoustic",
        "lofi",
    ];

    let mut best: Option<(i32, &HubTrack)> = None;

    for cand in candidates {
        if !cand.is_valid() {
            continue;
        }
        let c_title = normalize_match_str(&cand.title);
        let c_artist = normalize_match_str(&cand.artist);
        let c_title_tokens = split_tokens(&c_title);

        let mut score: i32 = 0;

        // 1. Khớp tên bài hát
        if !tgt_title.is_empty() {
            if c_title == tgt_title {
                score += 60;
            } else if c_title.contains(&tgt_title) || tgt_title.contains(&c_title) {
                score += 40;
            } else {
                let overlap = token_overlap_ratio(&tgt_title_tokens, &c_title_tokens);
                score += (overlap * 45.0).round() as i32;
            }
        }

        // 2. Khớp tên nghệ sĩ
        if !tgt_artist.is_empty() {
            let combined = format!("{c_artist} {c_title}");
            let combined_tokens = split_tokens(&combined);
            if c_artist == tgt_artist {
                score += 35;
            } else if !c_artist.is_empty() && (c_artist.contains(&tgt_artist) || tgt_artist.contains(&c_artist)) {
                score += 26;
            } else {
                let overlap = token_overlap_ratio(&tgt_artist_tokens, &combined_tokens);
                score += (overlap * 28.0).round() as i32;
            }
        }

        // 3. Khớp thời lượng (yếu tố cực mạnh để tránh bản MV có intro dài hoặc đoạn 30s)
        if target.duration_s > 0 && cand.duration_s > 0 {
            let diff = target.duration_s.abs_diff(cand.duration_s);
            if diff <= 3 {
                score += 42;
            } else if diff <= 7 {
                score += 26;
            } else if diff <= 15 {
                score += 10;
            } else if diff > 45 {
                score -= 35;
            } else if diff > 25 {
                score -= 15;
            }
        }

        // 4. Tránh bản remix/cover/live/karaoke trừ khi bài gốc Spotify vốn có từ đó
        for tag in unwanted_tags {
            let target_wants = tgt_title.contains(tag);
            let cand_has = c_title.contains(tag);
            if cand_has && !target_wants {
                score -= 32;
            }
        }

        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, cand));
        }
    }

    best.map(|(_, c)| c.clone())
}

fn normalize_match_str(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut last_space = true;
    for ch in lower.chars() {
        let mapped = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ' | 'ặ' | 'ẳ' | 'ẵ' => {
                'a'
            }
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ' | 'ợ' | 'ở' | 'ỡ' => {
                'o'
            }
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
            'đ' => 'd',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if mapped == ' ' {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(mapped);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn split_tokens(s: &str) -> Vec<&str> {
    s.split_whitespace()
        .filter(|w| !matches!(*w, "feat" | "ft" | "official" | "audio" | "video" | "mv" | "lyrics" | "lyric"))
        .collect()
}

fn token_overlap_ratio(a: &[&str], b: &[&str]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let matched = a.iter().filter(|tok| b.contains(tok)).count();
    matched as f32 / a.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_spotify_urls_and_uris() {
        assert_eq!(
            extract_spotify_ref("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc123"),
            Some(SpotifyRef {
                kind: SpotifyEntityKind::Playlist,
                id: "37i9dQZF1DXcBWIGoYBM5M".into()
            })
        );
        assert_eq!(
            extract_spotify_ref("https://open.spotify.com/intl-vi/album/4yP0hdKOZPNshxUOjY0cZj"),
            Some(SpotifyRef {
                kind: SpotifyEntityKind::Album,
                id: "4yP0hdKOZPNshxUOjY0cZj".into()
            })
        );
        assert_eq!(
            extract_spotify_ref("spotify:track:3h5T5JypYU7huFiVYhv1dr"),
            Some(SpotifyRef {
                kind: SpotifyEntityKind::Track,
                id: "3h5T5JypYU7huFiVYhv1dr".into()
            })
        );
        assert_eq!(
            extract_spotify_ref("https://open.spotify.com/artist/5dfZ5uSmzR7VQK0udbAVpf"),
            Some(SpotifyRef {
                kind: SpotifyEntityKind::Artist,
                id: "5dfZ5uSmzR7VQK0udbAVpf".into()
            })
        );
        assert_eq!(extract_spotify_ref("https://music.youtube.com/playlist?list=PL123"), None);
    }

    #[test]
    fn parses_spotify_embed_playlist_html() {
        let html = r#"<html><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"settings":{"session":{"accessToken":"tok_123","accessTokenExpirationTimestampMs":999999}},"data":{"entity":{"type":"playlist","name":"Top Hits","visualIdentity":{"image":[{"url":"https://img/big.jpg","maxWidth":640}]},"trackList":[{"uri":"spotify:track:3h5T5JypYU7huFiVYhv1dr","title":"Test Song","subtitle":"Artist A,\u00a0Artist B","duration":204600}]}}}}}}</script></body></html>"#;
        let r = SpotifyRef {
            kind: SpotifyEntityKind::Playlist,
            id: "37i9dQZF1DXcBWIGoYBM5M".into(),
        };
        let parsed = parse_spotify_embed_html(html, &r).expect("embed parse");
        assert_eq!(parsed.title, "Top Hits");
        assert_eq!(parsed.access_token.as_deref(), Some("tok_123"));
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.tracks[0].id, "sp:3h5T5JypYU7huFiVYhv1dr");
        assert_eq!(parsed.tracks[0].artist, "Artist A, Artist B");
        assert_eq!(parsed.tracks[0].duration_s, 205);
        assert_eq!(parsed.tracks[0].source, TrackSource::Spotify);
    }

    #[test]
    fn bridge_matcher_prefers_original_studio_over_remix() {
        let target = HubTrack {
            id: "sp:abc".into(),
            source: TrackSource::Spotify,
            video_id: "abc".into(),
            title: "Đừng Làm Trái Tim Anh Đau".into(),
            artist: "Sơn Tùng M-TP".into(),
            duration_s: 279,
            ..Default::default()
        };
        let remix = HubTrack {
            id: "yt:rem1".into(),
            source: TrackSource::YtMusic,
            video_id: "rem1".into(),
            title: "Đừng Làm Trái Tim Anh Đau (Remix)".into(),
            artist: "Sơn Tùng M-TP".into(),
            duration_s: 279,
            ..Default::default()
        };
        let orig = HubTrack {
            id: "yt:orig1".into(),
            source: TrackSource::YtMusic,
            video_id: "orig1".into(),
            title: "Đừng Làm Trái Tim Anh Đau".into(),
            artist: "Sơn Tùng M-TP".into(),
            duration_s: 280,
            ..Default::default()
        };
        let picked = pick_best_bridge_match(&target, &[remix, orig]).expect("picked");
        assert_eq!(picked.video_id, "orig1");
    }

    #[test]
    fn parses_spotify_me_playlists_and_tracks() {
        let me = r#"{"id":"mahpneik","display_name":"Mahpneik","images":[{"url":"https://img/u.jpg"}]}"#;
        let acct = parse_spotify_me(me).expect("me");
        assert_eq!(acct.name, "Mahpneik");
        assert_eq!(acct.avatar_url, "https://img/u.jpg");

        let pls = r#"{"items":[{"id":"pl123","name":"Chill Private","owner":{"display_name":"Mahpneik"},"tracks":{"total":18},"images":[{"url":"https://img/p.jpg"}]}]}"#;
        let parsed_pls = parse_spotify_user_playlists(pls);
        assert_eq!(parsed_pls.len(), 1);
        assert_eq!(parsed_pls[0].browse_id, "sp:pl:pl123");
        assert_eq!(parsed_pls[0].title, "Chill Private");

        let trks = r#"{"items":[{"track":{"id":"trk1","name":"Song One","artists":[{"name":"Singer"}],"album":{"name":"Alb","images":[{"url":"https://img/t.jpg","width":640}]},"duration_ms":180400}}]}"#;
        let parsed_trks = parse_spotify_api_tracks(trks);
        assert_eq!(parsed_trks.len(), 1);
        assert_eq!(parsed_trks[0].id, "sp:trk1");
        assert_eq!(parsed_trks[0].duration_s, 180);
        assert_eq!(parsed_trks[0].thumbnail_url, "https://img/t.jpg");
    }
}
