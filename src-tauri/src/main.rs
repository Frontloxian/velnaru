#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod direct;
mod downloads;
mod music;
mod parallel;
mod sets;
mod sources;
mod torrents;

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
            app.manage(music::MusicLibrary::new(app.path().app_local_data_dir()?));
            app.manage(sets::Sets::new(
                app.path().app_local_data_dir()?.join("saved-sets-v1"),
            ));
            app.manage(torrents::Torrents::new(
                app.path().app_local_data_dir()?.join("torrents-v1"),
            ));
            app.manage(downloads::Downloads::new(
                app.path().app_local_data_dir()?,
                Some(app.handle().clone()),
            )?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            music::music_library,
            music::import_music_folder,
            music::update_music_folder,
            sets::saved_sets,
            sets::edit_saved_set,
            sets::import_saved_torrent,
            torrents::inspect_torrent,
            torrents::queue_torrent,
            torrents::torrent_snapshot,
            torrents::torrent_control,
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
