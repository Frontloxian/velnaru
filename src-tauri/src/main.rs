#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod direct;
mod downloads;
mod parallel;
mod sources;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            app.manage(downloads::Downloads::new(
                app.path().app_local_data_dir()?,
                Some(app.handle().clone()),
            )?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            downloads::download_snapshot,
            downloads::save_download_preferences,
            downloads::add_download,
            downloads::add_source_files,
            sources::browse_source,
            downloads::change_download,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Velnaru");
}
