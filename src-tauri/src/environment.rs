use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use crate::config_store::{load_config, PerformanceMode};
use crate::system_probe::detect;
use crate::youtube_search::resolve_ytdlp;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct CheckItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentReport {
    pub packages: Vec<CheckItem>,
    pub package_count: String,
    pub ytdlp: CheckItem,
    pub libmpv: CheckItem,
    pub external_players: Vec<CheckItem>,
    pub cpu: String,
    pub recommended: PerformanceMode,
}

fn run_quiet(program: &str, args: &[&str]) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(out) => out.status.success(),
        Err(_) => false,
    }
}

fn check_package(name: &str) -> CheckItem {
    let code = format!("import {}", name);
    let ok = run_quiet("python", &["-c", &code]);
    CheckItem {
        name: name.to_string(),
        ok,
        detail: if ok { "已安裝".to_string() } else { "未安裝".to_string() },
    }
}

fn check_libmpv() -> CheckItem {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        exe_dir.join("lib").join("libmpv-2.dll"),
        exe_dir.join("libmpv-2.dll"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("lib").join("libmpv-2.dll"),
    ];
    let dir = candidates.iter().find(|p| p.exists()).map(|p| p.to_path_buf());
    let ok = dir.is_some();
    CheckItem {
        name: "libmpv-2.dll / libmpv-wrapper.dll".to_string(),
        ok,
        detail: match dir {
            Some(p) => p.to_string_lossy().into_owned(),
            None => "找不到，請執行 scripts/bootstrap-deps.ps1".to_string(),
        },
    }
}

fn check_players(paths: &HashMap<String, PathBuf>) -> Vec<CheckItem> {
    let defaults: [(&str, &str); 3] = [
        ("PotPlayer", r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe"),
        ("MPV", r"C:\Program Files\mpv\mpv.exe"),
        ("VLC", r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
    ];
    let exes = ["PotPlayerMini64.exe", "mpv.exe", "vlc.exe"];
    defaults
        .iter()
        .enumerate()
        .map(|(i, (name, default))| {
            let configured = paths.get(*name).cloned().unwrap_or_else(|| PathBuf::from(default));
            let ok = configured.exists() || run_quiet("where", &[exes[i]]);
            CheckItem {
                name: name.to_string(),
                ok,
                detail: if ok {
                    configured.to_string_lossy().into_owned()
                } else {
                    "未安裝，可手動設定路徑".to_string()
                },
            }
        })
        .collect()
}

#[tauri::command]
pub fn check_environment() -> EnvironmentReport {
    let config = load_config();
    let packages = vec![
        check_package("yt_dlp"),
        check_package("requests"),
        check_package("youtube_transcript_api"),
    ];
    let installed = packages.iter().filter(|p| p.ok).count();
    let package_count = format!("{}/{}", installed, packages.len());

    let ytdlp = match resolve_ytdlp() {
        Some(path) => CheckItem {
            name: "yt-dlp.exe".to_string(),
            ok: true,
            detail: path.to_string_lossy().into_owned(),
        },
        None => CheckItem {
            name: "yt-dlp.exe".to_string(),
            ok: false,
            detail: "找不到，請執行 scripts/bootstrap-deps.ps1".to_string(),
        },
    };

    let info = detect();
    EnvironmentReport {
        packages,
        package_count,
        ytdlp,
        libmpv: check_libmpv(),
        external_players: check_players(&config.external_player_paths),
        cpu: format!("{} ({} cores)", info.cpu_name, info.cpu_cores),
        recommended: info.recommended,
    }
}
