#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod dialogs;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            // Окно уже открыто: второй запуск просто выводит его вперёд.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .manage(commands::Foreign::default())
        .setup(|_| {
            if let Err(why) = commands::ensure_running() {
                eprintln!("{why}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::view,
            commands::save,
            commands::status,
            commands::example,
            commands::autostart,
            commands::choose_folder,
            commands::add_sound,
            commands::foreign_sound,
            commands::store_sound,
            commands::remove_sound,
            commands::play_sound,
            commands::show_notice,
            commands::open_place,
            commands::set_autostart,
            commands::turn_on,
        ])
        .run(tauri::generate_context!())
        .expect("окно не собралось");
}
