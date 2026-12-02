use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamResult {
    pub path: String,
    pub audio_url: Option<String>,
    pub user_agent: Option<String>,
    pub subtitles: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrack {
    pub language: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetStreamUrlInput {
    video_id: String,
    resolution: Option<String>,
    subtitle_lang: Option<String>,
    player_type: Option<String>,
}

fn resolve_ytdlp() -> Option<PathBuf> {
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

fn run_ytdlp(args: &[&str]) -> Result<String, String> {
    let ytdlp = resolve_ytdlp().ok_or_else(|| "找不到 yt-dlp.exe，請執行 scripts/bootstrap-deps.ps1".to_string())?;

    let mut cmd = Command::new(&ytdlp);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output()
        .map_err(|e| format!("無法啟動 yt-dlp: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "yt-dlp 執行失敗".to_string()
        } else {
            stderr.lines().last().unwrap_or("yt-dlp 失敗").to_string()
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug)]
struct StreamInfo {
    best_combined: Option<(u64, String)>,
    best_dash_video: Option<(u64, String)>,
    best_dash_audio: Option<(u64, String)>,
    manifest_url: Option<String>,
    subtitles: Vec<SubtitleTrack>,
    user_agent: Option<String>,
}

fn try_stream_url_full(video_id: &str, _subtitle_mode: &str) -> Result<StreamInfo, String> {
    let json = run_ytdlp(&["-j", video_id])?;
    let info: serde_json::Value = serde_json::from_str(&json)
        .map_err(|e| format!("解析 yt-dlp JSON 失敗: {}", e))?;

    let formats = info.get("formats").and_then(|v| v.as_array()).ok_or("no formats array")?;

    // 字幕軌跡 - 使用我們現有的雙語字幕系統
    // 不直接用 yt-dlp 的字幕，而是回傳空字幕列表，前端會自己準備雙語字幕
    let subtitles: Vec<SubtitleTrack> = Vec::new();

    // 收集所有軌跡
    let mut best_combined: Option<(u64, String)> = None;
    let mut best_dash_video: Option<(u64, String)> = None;
    let mut best_dash_audio: Option<(u64, String)> = None;
    let mut manifest_url: Option<String> = None;

    for f in formats.iter() {
        let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("");
        let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("");
        let url = f.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let m_url = f.get("manifest_url").and_then(|v| v.as_str()).unwrap_or("");
        let height = f.get("height").and_then(|v| v.as_u64()).unwrap_or(0);

        if url.is_empty() && m_url.is_empty() { continue; }

        if !m_url.is_empty() && manifest_url.is_none() {
            manifest_url = Some(m_url.to_string());
        }

        // Combined（有聲有影）
        if !url.is_empty() && !acodec.is_empty() && acodec != "none" {
            if let Some((cur_h, _)) = best_combined {
                if height > cur_h {
                    best_combined = Some((height, url.to_string()));
                }
            } else {
                best_combined = Some((height, url.to_string()));
            }
        }

        // DASH-video（純視訊）
        if !url.is_empty() && (acodec.is_empty() || acodec == "none") {
            if let Some((cur_h, _)) = best_dash_video {
                if height > cur_h {
                    best_dash_video = Some((height, url.to_string()));
                }
            } else {
                best_dash_video = Some((height, url.to_string()));
            }
        }

        // DASH-audio（純音頻）
        if !url.is_empty() && (vcodec.is_empty() || vcodec == "none") && !acodec.is_empty() && acodec != "none" {
            let abr = f.get("abr").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some((cur_ab, _)) = best_dash_audio {
                if abr > cur_ab {
                    best_dash_audio = Some((abr, url.to_string()));
                }
            } else {
                best_dash_audio = Some((abr, url.to_string()));
            }
        }
    }

    // 提取 User-Agent
    let mut user_agent: Option<String> = None;
    for f in formats.iter() {
        if let Some(headers) = f.get("http_headers").and_then(|v| v.as_object()) {
            if let Some(ua) = headers.get("User-Agent").and_then(|v| v.as_str()) {
                user_agent = Some(ua.to_string());
                break;
            }
        }
    }

    Ok(StreamInfo {
        best_combined,
        best_dash_video,
        best_dash_audio,
        manifest_url,
        subtitles,
        user_agent,
    })
}

#[tauri::command]
pub async fn get_stream_url(args: GetStreamUrlInput) -> Result<StreamResult, String> {
    let _max_h = match args.resolution.as_deref() {
        None | Some("auto") => 1080u64,
        Some(h) => h.parse::<u64>().unwrap_or(1080),
    };

    let is_external = args.player_type.as_deref() == Some("external");

    // 獲取串流資訊
    let _subtitle_mode = args.subtitle_lang.as_deref().unwrap_or("auto");
    let stream_info = match try_stream_url_full(&args.video_id, _subtitle_mode) {
        Ok(info) => info,
        Err(e) => {
            eprintln!("[get_stream_url] Stream failed: {}, falling back to YouTube URL", e);
            // 失敗時直接回傳 YouTube 觀看頁面，讓 mpv 內建 ytdl_hook 處理
            let watch_url = format!("https://www.youtube.com/watch?v={}", args.video_id);
            return Ok(StreamResult {
                path: watch_url,
                audio_url: None,
                user_agent: None,
                subtitles: Vec::new(),
            });
        }
    };

    // 根據播放器類型選擇最佳軌跡
    if is_external {
        // 外部播放器：優先 DASH video+audio
        if let Some((v_h, v_url)) = &stream_info.best_dash_video {
            if let Some((_a_h, a_url)) = &stream_info.best_dash_audio {
                eprintln!("[get_stream_url] External: SELECTED DASH video={}p + audio", v_h);
                return Ok(StreamResult {
                    path: v_url.clone(),
                    audio_url: Some(a_url.clone()),
                    subtitles: stream_info.subtitles.clone(),
                    user_agent: stream_info.user_agent.clone(),
                });
            }
        }
        // 次選 Combined
        if let Some((h, url)) = &stream_info.best_combined {
            eprintln!("[get_stream_url] External: SELECTED COMBINED h={}p", h);
            return Ok(StreamResult {
                path: url.clone(),
                audio_url: None,
                subtitles: stream_info.subtitles.clone(),
                user_agent: stream_info.user_agent.clone(),
            });
        }
        // 最後 fallback
        let watch_url = format!("https://www.youtube.com/watch?v={}", args.video_id);
        eprintln!("[get_stream_url] External: No suitable stream, giving watch URL");
        return Ok(StreamResult {
            path: watch_url,
            audio_url: None,
            subtitles: stream_info.subtitles.clone(),
            user_agent: stream_info.user_agent.clone(),
        });
    } else {
        // 內部播放器：直接回傳 DASH video + audio URL。
        // 不要再 fallback 到 YouTube watch URL 讓 libmpv ytdl_hook 解析 —
        // ytdl_hook 在 Windows Tauri WebView2 環境下經常失敗（403/黑屏），
        // NoadYT-Desktop 的做法是直接把解析好的 URL 交給 mpv。
        if let Some((v_h, v_url)) = &stream_info.best_dash_video {
            if let Some((_a_h, a_url)) = &stream_info.best_dash_audio {
                eprintln!("[get_stream_url] Internal: SELECTED DASH video={}p + audio", v_h);
                return Ok(StreamResult {
                    path: v_url.clone(),
                    audio_url: Some(a_url.clone()),
                    subtitles: stream_info.subtitles.clone(),
                    user_agent: stream_info.user_agent.clone(),
                });
            }
        }
        // 找不到 DASH 時，fallback 到 combined（較低解析度但至少能播）
        if let Some((h, url)) = &stream_info.best_combined {
            eprintln!("[get_stream_url] Internal: Fallback COMBINED h={}p", h);
            return Ok(StreamResult {
                path: url.clone(),
                audio_url: None,
                subtitles: stream_info.subtitles.clone(),
                user_agent: stream_info.user_agent.clone(),
            });
        }
        // 最後 resort：watch URL（仍可能失敗）
        let watch_url = format!("https://www.youtube.com/watch?v={}", args.video_id);
        eprintln!("[get_stream_url] Internal: NO STREAM FOUND, giving watch URL");
        return Ok(StreamResult {
            path: watch_url,
            audio_url: None,
            user_agent: stream_info.user_agent.clone(),
            subtitles: stream_info.subtitles.clone(),
        });
    }
}