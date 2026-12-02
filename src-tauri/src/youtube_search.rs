use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tokio::process::Command as TokioCommand;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VideoCard {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "標題")]
    pub title: String,
    #[serde(rename = "簡介")]
    pub description: String,
    #[serde(rename = "頻道")]
    pub channel: String,
    #[serde(rename = "時長")]
    pub duration_formatted: String,
    #[serde(rename = "縮圖")]
    pub thumbnail_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub keyword: String,
    pub total_results: usize,
    pub elapsed_seconds: f64,
    pub videos: Vec<VideoCard>,
}

fn format_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{}:{:02}:{:02}", h, m, s)
}

fn as_str(value: Option<&Value>) -> String {
    value
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn pick_thumbnail(entry: &Value) -> String {
    let thumb = as_str(entry.get("thumbnail"));
    if !thumb.is_empty() {
        return thumb;
    }
    entry
        .get("thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|last| last.get("url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn resolve_ytdlp() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let candidates = [
        exe_dir.join("binaries").join("yt-dlp.exe"),
        exe_dir.join("yt-dlp.exe"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("yt-dlp.exe"),
    ];
    if let Some(path) = candidates.iter().find(|p| p.exists()) {
        return Some(path.clone());
    }
    let mut where_cmd = Command::new("where");
    where_cmd.arg("yt-dlp.exe");
    #[cfg(windows)]
    where_cmd.creation_flags(CREATE_NO_WINDOW);
    where_cmd
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|s| PathBuf::from(s.trim()))
        })
}

#[tauri::command]
pub async fn search_youtube(keyword: String, max_results: u32) -> Result<SearchResult, String> {
    let keyword = keyword.trim().to_string();
    if keyword.is_empty() {
        return Err("關鍵字不可為空".to_string());
    }
    let count = max_results.clamp(20, 120);
    let ytdlp = resolve_ytdlp().ok_or_else(|| "找不到 yt-dlp.exe，請執行 scripts/bootstrap-deps.ps1".to_string())?;

    let query = format!("ytsearch{}:{}", count, keyword);
    let started = Instant::now();

    let mut cmd = TokioCommand::new(ytdlp);
    cmd.args([
        "--dump-single-json",
        "--flat-playlist",
        "--skip-download",
        "--ignore-errors",
        &query,
    ]);
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(Duration::from_secs(90), cmd.output())
        .await
        .map_err(|_| "搜尋逾時，請稍後再試".to_string())?
        .map_err(|e| format!("無法啟動 yt-dlp: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "搜尋失敗，請檢查網路或關鍵字".to_string()
        } else {
            stderr.lines().last().unwrap_or("搜尋失敗").to_string()
        });
    }

    let info: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("解析搜尋結果失敗: {}", e))?;

    let mut videos = Vec::new();
    if let Some(entries) = info.get("entries").and_then(|v| v.as_array()) {
        for entry in entries {
            if entry.is_null() {
                continue;
            }
            let duration_sec = entry.get("duration").and_then(|v| v.as_u64());
            let duration_formatted = match duration_sec {
                Some(secs) => format_duration(secs),
                None => "直播中 / 未知".to_string(),
            };
            let channel = {
                let uploader = as_str(entry.get("uploader"));
                if uploader.is_empty() {
                    as_str(entry.get("channel"))
                } else {
                    uploader
                }
            };
            videos.push(VideoCard {
                id: as_str(entry.get("id")),
                title: as_str(entry.get("title")),
                description: as_str(entry.get("description")),
                channel,
                duration_formatted,
                thumbnail_url: pick_thumbnail(entry),
            });
        }
    }

    let elapsed = ((Instant::now() - started).as_secs_f64() * 100.0).round() / 100.0;
    Ok(SearchResult {
        keyword,
        total_results: videos.len(),
        elapsed_seconds: elapsed,
        videos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_duration_like_python() {
        assert_eq!(format_duration(7221), "2:00:21");
        assert_eq!(format_duration(300), "0:05:00");
        assert_eq!(format_duration(0), "0:00:00");
    }

    #[test]
    fn picks_thumbnail_from_last_entry() {
        let entry: Value = serde_json::from_str(
            r#"{"thumbnails":[{"url":"low"},{"url":"high"}]}"#,
        )
        .unwrap();
        assert_eq!(pick_thumbnail(&entry), "high");
    }

    #[test]
    fn picks_channel_fallback() {
        let entry: Value = serde_json::from_str(r#"{"channel":"Only Channel"}"#).unwrap();
        assert_eq!(as_str(entry.get("uploader")), "");
        assert_eq!(as_str(entry.get("channel")), "Only Channel");
    }
}
