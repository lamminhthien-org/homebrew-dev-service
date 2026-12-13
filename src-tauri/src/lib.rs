use std::sync::Arc;
use tauri::RunEvent;

pub mod commands;
pub mod core;
pub mod models;
pub mod platforms;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = Arc::new(AppState::new(platforms::current_backend()));
    let cleanup_temporal = Arc::clone(&app_state.temporal);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::refresh_snapshot,
            commands::install_package_manager,
            commands::perform_service_action,
            commands::install_package,
            commands::search_packages,
            commands::install_cerbos,
            commands::start_cerbos,
            commands::stop_cerbos,
            commands::start_temporal,
            commands::stop_temporal,
            commands::inspect_service,
            commands::read_service_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(move |_app_handle, event| {
        if let RunEvent::Exit = event {
            cleanup_temporal.stop();
        }
    });
}
