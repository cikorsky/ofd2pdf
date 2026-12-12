mod commands;
mod error;

use std::sync::atomic::Ordering;
use tauri::Manager as _;

use commands::AppState;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::doctor_status,
            commands::inspect_inputs,
            commands::start_batch_convert,
            commands::cancel_batch,
            commands::reveal_in_folder,
            commands::open_pdf_file,
            commands::open_repo_url,
        ])
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ) {
                let state = window.state::<AppState>();
                state.cancel_flag.store(true, Ordering::SeqCst);
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running ofd2pdf desktop application");
}
