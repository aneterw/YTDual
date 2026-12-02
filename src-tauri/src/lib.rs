use system_fonts::get_system_fonts;
use tauri::Manager;

mod config_store;
mod environment;
mod player_controller;
mod stream_resolution;
mod subtitle_engine;
mod system_fonts;
mod system_probe;
mod youtube_search;

use config_store::{
    add_search_history, clear_search_history, clear_subtitle_cache_command, get_config,
    get_history, get_mpv_options, get_mpv_subtitle_options, get_subtitle_cache_dir,
    remove_search_history, update_config, write_log_cmd,
};
use stream_resolution::get_stream_url;
use system_probe::get_system_info;
use environment::check_environment;
use subtitle_engine::{is_same_language, prepare_subtitle, subtitle_path_for};
use player_controller::{launch_external_player, play_external_via_python, resolve_stream_url_cmd, resolve_stream_urls_cmd};
use youtube_search::search_youtube;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_libmpv::init())
        .plugin(tauri_plugin_opener::init())
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
            {
                let window = webview.window().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    let _ = window.show();
                });
            }
        })
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .expect("main window not found")
                .clone();
            // 安全網：前端 5 秒內沒載入就強制顯示（避免視窗永遠隱藏）
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if !window.is_visible().unwrap_or(true) {
                    let _ = window.show();
                }
            });
            Ok(())
        });

    builder
        .invoke_handler(tauri::generate_handler![
            get_config,
            update_config,
            get_history,
            add_search_history,
            remove_search_history,
            clear_search_history,
            clear_subtitle_cache_command,
            get_subtitle_cache_dir,
            get_mpv_subtitle_options,
            get_mpv_options,
            get_system_info,
            search_youtube,
            check_environment,
            prepare_subtitle,
            is_same_language,
            subtitle_path_for,
            launch_external_player,
            play_external_via_python,
            resolve_stream_url_cmd,
            resolve_stream_urls_cmd,
            get_stream_url,
            write_log_cmd,
            get_system_fonts
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
