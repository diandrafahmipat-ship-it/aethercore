pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod presentation;

use std::sync::Arc;

use tauri::{Manager, WindowEvent};
use tracing_subscriber::EnvFilter;

use crate::application::app_service::AppService;
use crate::presentation::commands;
use crate::presentation::events::TauriEventSink;
use crate::presentation::tray::setup_system_tray;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("aethercore=info,warn")),
        )
        .try_init();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let sink = Arc::new(TauriEventSink::new(app.handle().clone()));
            let service = AppService::initialize(app_data_dir, sink)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
            let service_bg = Arc::clone(&service);
            tauri::async_runtime::spawn(async move {
                service_bg.start_background_tasks();
            });
            app.manage(service);

            if let Err(e) = setup_system_tray(app.handle()) {
                tracing::warn!("System tray unavailable in current desktop session: {e}");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimize silently to System Tray on close request so 24/7 servers stay alive
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.hide().is_ok() {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_host_telemetry,
            commands::get_ram_recommendation,
            commands::detect_java_runtimes_cmd,
            commands::provision_java_runtime,
            commands::fetch_engine_versions_cmd,
            commands::list_servers,
            commands::create_server,
            commands::duplicate_server,
            commands::delete_server,
            commands::update_server_config,
            commands::start_server,
            commands::stop_server,
            commands::restart_server,
            commands::kill_server,
            commands::send_console_command,
            commands::get_console_logs,
            commands::export_console_logs,
            commands::get_server_metrics,
            commands::player_action,
            commands::get_server_roles_state,
            commands::upsert_server_role,
            commands::delete_server_role,
            commands::assign_player_role,
            commands::remove_player_role,
            commands::sync_server_roles,
            commands::install_luckperms,
            commands::get_tunnel_status,
            commands::start_tunnel,
            commands::stop_tunnel,
            commands::probe_server_nat,
            commands::check_server_ports,
            commands::suggest_free_ports,
            commands::list_installed_addons,
            commands::list_staged_operations,
            commands::discard_staged_operation,
            commands::search_remote_addons,
            commands::list_remote_addon_versions,
            commands::install_remote_addon,
            commands::install_remote_addon_version,
            commands::upload_local_addon,
            commands::toggle_addon,
            commands::remove_addon,
            commands::install_curated_tool,
            commands::start_chunky_pregen,
            commands::cancel_chunky_pregen,
            commands::list_worlds,
            commands::create_world,
            commands::switch_world,
            commands::import_world,
            commands::export_world,
            commands::reset_world_dimension,
            commands::list_backups,
            commands::create_backup,
            commands::restore_backup,
            commands::delete_backup,
            commands::get_gdrive_config,
            commands::save_gdrive_config,
            commands::connect_gdrive,
            commands::disconnect_gdrive,
            commands::sync_backup_to_gdrive,
            commands::list_gdrive_backups,
            commands::restore_from_gdrive,
            commands::list_config_files,
            commands::read_config_file,
            commands::write_config_file,
            commands::list_server_files,
            commands::create_server_directory,
            commands::read_server_text_file,
            commands::write_server_text_file,
            commands::rename_server_entry,
            commands::delete_server_entry,
            commands::upload_files_to_server_dir,
            commands::open_server_folder_in_os,
        ]);

    if let Err(e) = builder.run(tauri::generate_context!()) {
        tracing::error!("Fatal Tauri runtime error: {e}");
    }
}
