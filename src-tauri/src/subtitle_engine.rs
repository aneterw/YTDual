use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::process::Command as TokioCommand;

use crate::config_store::subtitle_cache_file;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleResult {
    pub ok: bool,
    pub srt: String,
    pub source: String,
    pub target: String,
}

pub fn resolve_script() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let mut candidates = vec![
        exe_dir.join("resources").join("YTPlayer_Dual.py"),
        exe_dir.join("YTPlayer_Dual.py"),
    ];
    if let Some(parent) = exe_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
    {
        candidates.push(parent.join("YTPlayer_Dual.py"));
    }
    if let Some(parent) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
    {
        candidates.push(parent.join("YTPlayer_Dual.py"));
    }
    candidates.into_iter().find(|p| p.exists())
}

pub fn resolve_python() -> Option<PathBuf> {
    let mut cmd = Command::new("where");
    cmd.arg("python.exe");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map(|s| PathBuf::from(s.trim()))
}

fn normalize_language(code: &str) -> String {
    let c = code.trim().to_lowercase().replace('_', "-");
    if matches!(c.as_str(), "zh-hant" | "zh-tw" | "zh-hk" | "zh-mo") {
        "zh-TW".to_string()
    } else if matches!(c.as_str(), "zh-hans" | "zh-cn" | "zh-sg") {
        "zh-CN".to_string()
    } else {
        c.split('-').next().unwrap_or("").to_string()
    }
}

fn same_language(source: &str, target: &str) -> bool {
    if target.trim().is_empty() {
        return true;
    }
    let s = normalize_language(source);
    let t = normalize_language(target);
    !s.is_empty() && s == t
}

#[tauri::command]
pub async fn prepare_subtitle(
    video_id: String,
    url: String,
    source_lang: String,
    target_lang: String,
) -> Result<SubtitleResult, String> {
    let script = resolve_script()
        .ok_or_else(|| "找不到 YTPlayer_Dual.py，請執行 scripts/bootstrap-deps.ps1".to_string())?;
    let python = resolve_python().unwrap_or_else(|| PathBuf::from("python"));

    let target = if target_lang == "auto_detect" { String::new() } else { target_lang.clone() };
    let source = if source_lang == "auto_detect" { String::new() } else { source_lang.clone() };
    let srt = subtitle_cache_file(&video_id, if target.is_empty() { None } else { Some(&target) })?;

    let mut cmd = TokioCommand::new(python);
    cmd.arg(script)
        .arg("--url")
        .arg(&url)
        .arg("--target-language")
        .arg(&target)
        .arg("--source-language")
        .arg(&source)
        .arg("--srt-output")
        .arg(&srt);
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(std::time::Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "字幕處理逾時".to_string())?
        .map_err(|e| format!("無法啟動 Python: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let result_line = stdout
        .lines()
        .rev()
        .find(|line| line.starts_with("YTDUAL_RESULT "))
        .ok_or_else(|| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let tail = stderr.lines().last().unwrap_or("未知錯誤");
            format!("字幕處理失敗: {}", tail)
        })?;

    let payload: serde_json::Value = serde_json::from_str(result_line.trim_start_matches("YTDUAL_RESULT "))
        .map_err(|e| format!("解析字幕結果失敗: {}", e))?;
    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let srt_path = payload
        .get("srt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok(SubtitleResult {
        ok,
        srt: srt_path,
        source: source.clone(),
        target: target.clone(),
    })
}

#[tauri::command]
pub fn is_same_language(source: String, target: String) -> bool {
    same_language(&source, &target)
}

#[tauri::command]
pub fn subtitle_path_for(video_id: String, target_lang: String) -> Result<String, String> {
    let target = if target_lang == "auto_detect" { None } else { Some(target_lang.as_str()) };
    Ok(subtitle_cache_file(&video_id, target)?.to_string_lossy().into_owned())
}

#[allow(dead_code)]
fn exists(path: &Path) -> bool {
    path.exists()
}
