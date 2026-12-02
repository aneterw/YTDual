use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use tokio::process::Command as TokioCommand;

use crate::config_store::{load_config, subtitle_cache_file};
use crate::subtitle_engine::{resolve_python, resolve_script};
use crate::youtube_search::resolve_ytdlp;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct PlayResult {
    pub player: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    pub video: Option<VideoInfo>,
    pub audio: Option<AudioInfo>,
    pub duration: Option<f64>,
    pub bitrate: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoInfo {
    pub codec: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub fps: Option<f64>,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInfo {
    pub codec: Option<String>,
    pub channels: Option<i64>,
    pub samplerate: Option<i64>,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub language: Option<String>,
}

fn quiet(cmd: &mut Command) {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
}

fn resolve_player(name: &str, configured: &HashMap<String, PathBuf>, exe: &str, default: &str) -> Option<PathBuf> {
    if let Some(path) = configured.get(name) {
        if path.exists() {
            return Some(path.clone());
        }
    }
    if PathBuf::from(default).exists() {
        return Some(PathBuf::from(default));
    }
    let mut cmd = Command::new("where");
    cmd.arg(exe);
    quiet(&mut cmd);
    cmd.output().ok().and_then(|out| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .map(|s| PathBuf::from(s.trim()))
    })
}

fn resolve_stream_url(url: &str) -> Option<(String, Option<String>)> {
    let ytdlp = resolve_ytdlp()?;
    let ytdlp_ref = &ytdlp;

    // Try to get both video and audio URLs separately
    let mut cmd = Command::new(ytdlp_ref);
    cmd.args(["-f", "bv*+ba/b", "-g", url]);
    quiet(&mut cmd);
    let output = cmd.output().ok()?;

    if output.status.success() {
        let urls: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if urls.len() >= 2 {
            return Some((urls[0].clone(), Some(urls[1].clone())));
        } else if urls.len() == 1 {
            return Some((urls[0].clone(), None));
        }
    }

    // Fallback: single URL (may not have audio)
    let mut cmd2 = Command::new(ytdlp_ref);
    cmd2.args(["-f", "b", "-g", url]);
    quiet(&mut cmd2);
    let output2 = cmd2.output().ok()?;
    if !output2.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output2.stdout)
        .lines()
        .next()
        .map(|s| (s.trim().to_string(), None))
        .filter(|(s, _)| !s.is_empty())
}

#[tauri::command]
pub fn resolve_stream_url_cmd(url: String) -> Result<String, String> {
    resolve_stream_url(&url)
        .map(|(video_url, _audio_url)| video_url)
        .ok_or_else(|| "無法解析串流網址，請確認 yt-dlp 可用".to_string())
}

#[tauri::command]
pub fn resolve_stream_urls_cmd(url: String) -> Result<serde_json::Value, String> {
    resolve_stream_url(&url)
        .map(|(video_url, audio_url)| {
            serde_json::json!({
                "video": video_url,
                "audio": audio_url
            })
        })
        .ok_or_else(|| "無法解析串流網址，請確認 yt-dlp 可用".to_string())
}

#[tauri::command]
pub async fn play_external_via_python(
    video_id: String,
    url: String,
    player: String,
    source_lang: String,
    target_lang: String,
) -> Result<PlayResult, String> {
    let script = resolve_script()
        .ok_or_else(|| "找不到 YTPlayer_Dual.py".to_string())?;
    let python = resolve_python().unwrap_or_else(|| PathBuf::from("python"));
    let target = if target_lang == "auto_detect" { String::new() } else { target_lang };
    let source = if source_lang == "auto_detect" { String::new() } else { source_lang };
    let srt = subtitle_cache_file(
        &video_id,
        if target.is_empty() { None } else { Some(&target) },
    )?;

    let mut cmd = TokioCommand::new(&python);
    cmd.arg(&script)
        .arg("--url").arg(&url)
        .arg("--target-language").arg(&target)
        .arg("--source-language").arg(&source)
        .arg("--srt-output").arg(&srt)
        .arg("--player").arg(&player)
        .arg("--launch");
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Some(dir) = resolve_ytdlp().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![dir];
        paths.extend(std::env::split_paths(&old));
        if let Ok(new_path) = std::env::join_paths(paths) {
            cmd.env("PATH", new_path);
        }
    }

    let output = tokio::time::timeout(std::time::Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "播放準備逾時".to_string())?
        .map_err(|e| format!("無法啟動 Python: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if let Ok(mut dir) = crate::config_store::app_data_dir() {
        use std::io::Write;
        if std::fs::create_dir_all(&dir).is_ok() {
            dir.push("last_play.log");
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir)
            {
                let _ = writeln!(
                    file,
                    "--- play {:?} | script={:?} | python={:?} | srt={:?} exists={} | stdout={} | stderr={}",
                    player, script, python, srt, srt.exists(), stdout.trim(), stderr.trim()
                );
            }
        }
    }
    let line = stdout
        .lines()
        .rev()
        .find(|l| l.starts_with("YTDUAL_RESULT "))
        .ok_or_else(|| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            format!("播放準備失敗: {}", stderr.lines().last().unwrap_or("未知錯誤"))
        })?;
    let payload: serde_json::Value =
        serde_json::from_str(line.trim_start_matches("YTDUAL_RESULT "))
            .map_err(|e| format!("解析結果失敗: {}", e))?;
    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);

    Ok(PlayResult {
        player,
        command: format!("YTPlayer_Dual.py (ok={})", ok),
    })
}

#[tauri::command]
pub fn launch_external_player(
    url: String,
    srt: Option<String>,
    player_mode: String,
) -> Result<PlayResult, String> {
    let config = load_config();
    let paths = config.external_player_paths.clone();
    let mpv_options = config.mpv_subtitle_options();

    let (exe, args): (PathBuf, Vec<String>) = match player_mode.as_str() {
        "external_pot_player" => {
            let exe = resolve_player(
                "PotPlayer", &paths, "PotPlayerMini64.exe",
                r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
            ).ok_or_else(|| "找不到 PotPlayer，請在設定頁指定路徑".to_string())?;
            let mut args = vec![url.clone()];
            if let Some(srt) = &srt {
                args.push(format!("/sub={}", srt));
            }
            (exe, args)
        }
        "external_mpv" => {
            let exe = resolve_player(
                "MPV", &paths, "mpv.exe", r"C:\Program Files\mpv\mpv.exe",
            ).ok_or_else(|| "找不到 MPV，請在設定頁指定路徑".to_string())?;
            let mut args = vec![url.clone()];
            if let Some(srt) = &srt {
                args.push(format!("--sub-file={}", srt));
            }
            for (key, value) in mpv_options {
                args.push(format!("--{}={}", key, value));
            }
            (exe, args)
        }
        "external_vlc" => {
            let exe = resolve_player(
                "VLC", &paths, "vlc.exe", r"C:\Program Files\VideoLAN\VLC\vlc.exe",
            ).ok_or_else(|| "找不到 VLC，請在設定頁指定路徑".to_string())?;
            let (stream, _) = resolve_stream_url(&url).unwrap_or_else(|| (url.clone(), None));
            let mut args = vec![stream];
            if let Some(srt) = &srt {
                args.push(format!("--sub-file={}", srt));
            }
            (exe, args)
        }
        other => return Err(format!("不支援的外部播放器: {}", other)),
    };

    let mut cmd = Command::new(&exe);
    cmd.args(&args);
    if let Some(ytdlp) = resolve_ytdlp() {
        if let Some(dir) = ytdlp.parent() {
            let old = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![dir.to_path_buf()];
            paths.extend(std::env::split_paths(&old));
            if let Ok(new_path) = std::env::join_paths(paths) {
                cmd.env("PATH", new_path);
            }
        }
    }
    cmd.spawn().map_err(|e| format!("無法啟動播放器 {}: {}", exe.display(), e))?;

    Ok(PlayResult {
        player: player_mode,
        command: format!("{} {}", exe.display(), args.join(" ")),
    })
}
