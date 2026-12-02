use dirs::data_dir;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const APP_DIR_NAME: &str = "YTDual";
const MIN_RESULTS: u32 = 20;
const MAX_RESULTS: u32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Auto,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "480p")]
    P480,
    #[serde(rename = "360p")]
    P360,
}

impl Resolution {
    pub fn ytdl_format(self) -> Option<&'static str> {
        match self {
            Resolution::Auto => None,
            Resolution::P1080 => Some("bestvideo[height<=1080]+bestaudio/best[height<=1080]"),
            Resolution::P720 => Some("bestvideo[height<=720]+bestaudio/best[height<=720]"),
            Resolution::P480 => Some("bestvideo[height<=480]+bestaudio/best[height<=480]"),
            Resolution::P360 => Some("bestvideo[height<=360]+bestaudio/best[height<=360]"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleLang {
    AutoDetect,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "zh-CN")]
    ZhCn,
    En,
    Ja,
    Ko,
    Es,
    De,
    Fr,
}

impl SubtitleLang {
    pub fn code(self) -> Option<&'static str> {
        match self {
            SubtitleLang::AutoDetect => None,
            SubtitleLang::ZhTw => Some("zh-TW"),
            SubtitleLang::ZhCn => Some("zh-CN"),
            SubtitleLang::En => Some("en"),
            SubtitleLang::Ja => Some("ja"),
            SubtitleLang::Ko => Some("ko"),
            SubtitleLang::Es => Some("es"),
            SubtitleLang::De => Some("de"),
            SubtitleLang::Fr => Some("fr"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerMode {
    InternalLibmpv,
    ExternalPotPlayer,
    ExternalMpv,
    ExternalVlc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceMode {
    Auto,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "zh-CN")]
    ZhCn,
    En,
    Ja,
    Es,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub max_results: u32,
    pub max_resolution: Resolution,
    pub source_subtitle_lang: SubtitleLang,
    pub target_subtitle_lang: SubtitleLang,
    pub player_mode: PlayerMode,
    pub external_player_paths: HashMap<String, PathBuf>,
    pub ui_language: UiLanguage,
    pub subtitle_background_opacity: u8,
    pub performance_mode: PerformanceMode,
    pub font_family: String,
    pub environment_checked: bool,
}

impl AppConfig {
    /// mpv 使用 #AARRGGBB，alpha 為不透明度（FF=不透，00=全透）
    pub fn subtitle_back_color(&self) -> String {
        let alpha = ((self.subtitle_background_opacity as u32 * 255) / 100)
            .clamp(0, 255);
        format!("#{:02X}000000", alpha)
    }

    /// Auto 時依照偵測到的 CPU/GPU 降級；其餘為使用者覆蓋
    pub fn resolved_performance_mode(&self) -> PerformanceMode {
        match self.performance_mode {
            PerformanceMode::Auto => crate::system_probe::detect().recommended,
            other => other,
        }
    }

    /// 依效能等級產生 mpv 參數（避免無 GPU / 低階 GPU 直接使用 d3d11va + gpu-next）
    pub fn mpv_performance_options(&self) -> Vec<(String, String)> {
        fn opt(k: &str, v: &str) -> (String, String) {
            (k.to_string(), v.to_string())
        }
        let mut opts = vec![opt("cache", "yes")];
        match self.resolved_performance_mode() {
            PerformanceMode::High => {
                opts.push(opt("hwdec", "d3d11va"));
                opts.push(opt("vo", "gpu-next"));
                opts.push(opt("profile", "high-quality"));
                opts.push(opt("demuxer-max-bytes", "256M"));
                opts.push(opt("demuxer-max-back-bytes", "128M"));
            }
            PerformanceMode::Auto | PerformanceMode::Medium => {
                opts.push(opt("hwdec", "auto-safe"));
                opts.push(opt("vo", "gpu"));
                opts.push(opt("demuxer-max-bytes", "128M"));
                opts.push(opt("demuxer-max-back-bytes", "64M"));
            }
            PerformanceMode::Low => {
                opts.push(opt("hwdec", "no"));
                opts.push(opt("vo", "gpu"));
                opts.push(opt("gpu-sw", "yes"));
                opts.push(opt("profile", "fast"));
                opts.push(opt("demuxer-max-bytes", "64M"));
                opts.push(opt("demuxer-max-back-bytes", "32M"));
            }
        }
        opts
    }

    /// 字幕背景四大設定（對應 mpv.conf / libmpv initialOptions）
    pub fn mpv_subtitle_options(&self) -> Vec<(String, String)> {
        let color = self.subtitle_back_color();
        vec![
            ("sub-border-style".to_string(), "background-box".to_string()),
            ("sub-back-color".to_string(), color.clone()),
            ("sub-shadow-offset".to_string(), "0".to_string()),
            ("sub-shadow-color".to_string(), color),
        ]
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            max_results: 60,
            max_resolution: Resolution::Auto,
            source_subtitle_lang: SubtitleLang::AutoDetect,
            target_subtitle_lang: SubtitleLang::AutoDetect,
            player_mode: PlayerMode::InternalLibmpv,
            external_player_paths: HashMap::new(),
            ui_language: UiLanguage::ZhTw,
            subtitle_background_opacity: 50,
            performance_mode: PerformanceMode::Auto,
            font_family: "system".to_string(),
            environment_checked: false,
        }
    }
}

pub fn app_data_dir() -> Result<PathBuf, String> {
    let base = data_dir().ok_or_else(|| "無法取得應用程式資料目錄".to_string())?;
    Ok(base.join(APP_DIR_NAME))
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("config.json"))
}

pub fn history_path() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("history.json"))
}

pub fn subtitle_cache_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("subtitles"))
}

pub fn ensure_app_dirs() -> Result<(), String> {
    let root = app_data_dir()?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    fs::create_dir_all(subtitle_cache_dir()?).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn clamp_max_results(value: u32) -> u32 {
    value.clamp(MIN_RESULTS, MAX_RESULTS)
}

pub fn clamp_opacity(value: u8) -> u8 {
    value.min(100)
}

pub fn load_config() -> AppConfig {
    let path = match config_path() {
        Ok(p) => p,
        Err(_) => return AppConfig::default(),
    };
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return AppConfig::default(),
    };
    match serde_json::from_str::<AppConfig>(&text) {
        Ok(mut cfg) => {
            cfg.max_results = clamp_max_results(cfg.max_results);
            cfg.subtitle_background_opacity = clamp_opacity(cfg.subtitle_background_opacity);
            cfg
        }
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    ensure_app_dirs()?;
    let mut cfg = config.clone();
    cfg.max_results = clamp_max_results(cfg.max_results);
    cfg.subtitle_background_opacity = clamp_opacity(cfg.subtitle_background_opacity);
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    fs::write(config_path()?, json).map_err(|e| e.to_string())
}

pub fn load_history() -> Vec<String> {
    let path = match history_path() {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

pub fn save_history(history: &[String]) -> Result<(), String> {
    ensure_app_dirs()?;
    let json = serde_json::to_string_pretty(history).map_err(|e| e.to_string())?;
    fs::write(history_path()?, json).map_err(|e| e.to_string())
}

pub fn add_history(keyword: &str) -> Result<Vec<String>, String> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return Ok(load_history());
    }
    let mut history = load_history();
    history.retain(|k| k != keyword);
    history.insert(0, keyword.to_string());
    save_history(&history)?;
    Ok(history)
}

pub fn remove_history(keyword: &str) -> Result<Vec<String>, String> {
    let mut history = load_history();
    history.retain(|k| k != keyword);
    save_history(&history)?;
    Ok(history)
}

pub fn clear_history() -> Result<Vec<String>, String> {
    save_history(&Vec::new())?;
    Ok(Vec::new())
}

pub fn audio_cache_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("audio"))
}

fn clear_files_in(dir: &Path, extension: &str) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) == Some(extension) {
            fs::remove_file(path).map_err(|e| e.to_string())?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn clear_subtitle_cache() -> Result<usize, String> {
    ensure_app_dirs()?;
    let mut removed = clear_files_in(&subtitle_cache_dir()?, "srt")?;
    removed += clear_files_in(&audio_cache_dir()?, "m4a")?;
    Ok(removed)
}

pub fn subtitle_cache_file(video_id: &str, lang_code: Option<&str>) -> Result<PathBuf, String> {
    ensure_app_dirs()?;
    let name = match lang_code {
        Some(code) => format!("{}_{}.srt", video_id, code),
        None => format!("{}_original.srt", video_id),
    };
    Ok(subtitle_cache_dir()?.join(name))
}

#[tauri::command]
pub fn get_config() -> AppConfig {
    load_config()
}

#[tauri::command]
pub fn update_config(config: AppConfig) -> Result<(), String> {
    save_config(&config)
}

#[tauri::command]
pub fn get_history() -> Vec<String> {
    load_history()
}

#[tauri::command]
pub fn add_search_history(keyword: String) -> Result<Vec<String>, String> {
    add_history(&keyword)
}

#[tauri::command]
pub fn remove_search_history(keyword: String) -> Result<Vec<String>, String> {
    remove_history(&keyword)
}

#[tauri::command]
pub fn clear_search_history() -> Result<Vec<String>, String> {
    clear_history()
}

#[tauri::command]
pub fn clear_subtitle_cache_command() -> Result<usize, String> {
    clear_subtitle_cache()
}

#[tauri::command]
pub fn get_subtitle_cache_dir() -> Result<String, String> {
    Ok(subtitle_cache_dir()?.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn get_mpv_subtitle_options() -> Vec<(String, String)> {
    load_config().mpv_subtitle_options()
}

#[tauri::command]
pub fn get_mpv_options() -> Vec<(String, String)> {
    let config = load_config();
    let mut options = config.mpv_performance_options();
    options.extend(config.mpv_subtitle_options());
    options
}

#[allow(dead_code)]
fn is_srt_file(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()) == Some("srt")
}

pub fn log_path() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("app.log"))
}

pub fn write_log(message: &str) -> Result<(), String> {
    ensure_app_dirs()?;
    let path = log_path()?;
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let log_line = format!("[{}] {}\n", timestamp, message);
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?
        .write_all(log_line.as_bytes())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn write_log_cmd(message: String) -> Result<(), String> {
    write_log(&message)
}
