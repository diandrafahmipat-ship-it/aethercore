use std::path::PathBuf;
use std::sync::Arc;

use tauri::State;

use crate::application::app_service::AppService;
use crate::application::file_service::{FileUploadResult, ServerFileEntry};
use crate::domain::backup::{BackupRecord, BackupTrigger, CloudBackupItem, GoogleDriveConfig};
use crate::domain::error::IpcError;
use crate::domain::mods::{
    AddonSource, InstalledAddon, RemoteAddon, RemoteAddonVersion, StagedOperation,
};
use crate::domain::roles::{RoleSyncReport, ServerRole, ServerRolesState, UpsertRoleRequest};
use crate::domain::server::{CreateServerRequest, ServerEngine, ServerInstance, ServerSummary};
use crate::domain::telemetry::{
    ConsoleLogLine, HostTelemetry, JavaRuntimeInfo, ServerMetrics, TunnelStatus,
};
use crate::domain::worlds::{CreateWorldRequest, DimensionKind, WorldInfo};
use crate::infrastructure::networking::port_check::{PortCheckReport, SuggestedPorts};
use crate::presentation::dto::{AddonMutationResultDto, RamRecommendationDto};

type CmdResult<T> = Result<T, IpcError>;

#[tauri::command]
pub async fn get_host_telemetry(svc: State<'_, Arc<AppService>>) -> CmdResult<HostTelemetry> {
    Ok(svc.get_host_telemetry())
}

#[tauri::command]
pub async fn get_ram_recommendation(
    svc: State<'_, Arc<AppService>>,
) -> CmdResult<RamRecommendationDto> {
    let (recommended_mb, safe_max_mb) = svc.get_recommended_ram();
    Ok(RamRecommendationDto {
        recommended_mb,
        safe_max_mb,
    })
}

#[tauri::command]
pub async fn detect_java_runtimes_cmd(
    svc: State<'_, Arc<AppService>>,
) -> CmdResult<Vec<JavaRuntimeInfo>> {
    Ok(svc.detect_java())
}

#[tauri::command]
pub async fn provision_java_runtime(
    svc: State<'_, Arc<AppService>>,
    major_version: u32,
) -> CmdResult<JavaRuntimeInfo> {
    svc.provision_java(major_version).await.map_err(Into::into)
}

#[tauri::command]
pub async fn fetch_engine_versions_cmd(
    svc: State<'_, Arc<AppService>>,
    engine: ServerEngine,
) -> CmdResult<Vec<String>> {
    svc.fetch_versions(engine).await.map_err(Into::into)
}

#[tauri::command]
pub async fn list_servers(svc: State<'_, Arc<AppService>>) -> CmdResult<Vec<ServerSummary>> {
    svc.list_servers().await.map_err(Into::into)
}

#[tauri::command]
pub async fn create_server(
    svc: State<'_, Arc<AppService>>,
    request: CreateServerRequest,
) -> CmdResult<ServerInstance> {
    svc.create_server(request).await.map_err(Into::into)
}

#[tauri::command]
pub async fn duplicate_server(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    new_name: String,
) -> CmdResult<ServerInstance> {
    svc.duplicate_server(&server_id, &new_name)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_server(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    delete_files: bool,
) -> CmdResult<()> {
    svc.delete_server(&server_id, delete_files)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_server_config(
    svc: State<'_, Arc<AppService>>,
    server: ServerInstance,
) -> CmdResult<ServerInstance> {
    svc.update_server_config(server).await.map_err(Into::into)
}

#[tauri::command]
pub async fn start_server(svc: State<'_, Arc<AppService>>, server_id: String) -> CmdResult<()> {
    svc.inner().start_server(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn stop_server(svc: State<'_, Arc<AppService>>, server_id: String) -> CmdResult<()> {
    svc.stop_server(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn restart_server(svc: State<'_, Arc<AppService>>, server_id: String) -> CmdResult<()> {
    svc.inner()
        .restart_server(&server_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn kill_server(svc: State<'_, Arc<AppService>>, server_id: String) -> CmdResult<()> {
    svc.kill_server(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn send_console_command(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    command: String,
) -> CmdResult<()> {
    svc.send_console_command(&server_id, &command)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_console_logs(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    limit: Option<usize>,
) -> CmdResult<Vec<ConsoleLogLine>> {
    Ok(svc
        .get_console_logs(&server_id, limit.unwrap_or(1000))
        .await)
}

#[tauri::command]
pub async fn export_console_logs(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    dest_path: String,
) -> CmdResult<usize> {
    svc.export_console_logs(&server_id, &PathBuf::from(dest_path))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_server_metrics(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Option<ServerMetrics>> {
    Ok(svc.get_server_metrics(&server_id).await)
}

#[tauri::command]
pub async fn player_action(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    action: String,
    player: String,
    extra: Option<String>,
) -> CmdResult<()> {
    svc.player_action(&server_id, &action, &player, extra.as_deref())
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_server_roles_state(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<ServerRolesState> {
    svc.get_server_roles_state(&server_id).map_err(Into::into)
}

#[tauri::command]
pub async fn upsert_server_role(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    request: UpsertRoleRequest,
) -> CmdResult<ServerRole> {
    svc.upsert_server_role(&server_id, request)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_server_role(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    role_id: String,
) -> CmdResult<()> {
    svc.delete_server_role(&server_id, &role_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn assign_player_role(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    username: String,
    role_id: String,
) -> CmdResult<RoleSyncReport> {
    svc.assign_player_role(&server_id, &username, &role_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn remove_player_role(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    username: String,
) -> CmdResult<RoleSyncReport> {
    svc.remove_player_role(&server_id, &username)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn sync_server_roles(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<RoleSyncReport> {
    svc.sync_server_roles(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn install_luckperms(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .install_luckperms(&server_id)
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            "LuckPerms masuk Staging Queue — klik Apply on Safe Restart untuk mengaktifkan izin role.".into()
        } else {
            "LuckPerms berhasil dipasang! Sistem role siap digunakan saat server menyala.".into()
        },
    })
}

#[tauri::command]
pub async fn get_tunnel_status(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<TunnelStatus> {
    svc.get_tunnel_status(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn start_tunnel(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<TunnelStatus> {
    svc.start_tunnel(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn stop_tunnel(svc: State<'_, Arc<AppService>>, server_id: String) -> CmdResult<()> {
    svc.stop_tunnel(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn probe_server_nat(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<TunnelStatus> {
    svc.probe_server_nat(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn check_server_ports(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<PortCheckReport> {
    svc.check_server_ports(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn suggest_free_ports(
    svc: State<'_, Arc<AppService>>,
    preferred_java: Option<u16>,
    preferred_bedrock: Option<u16>,
) -> CmdResult<SuggestedPorts> {
    svc.suggest_free_ports(preferred_java, preferred_bedrock)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_installed_addons(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<InstalledAddon>> {
    svc.list_installed_addons(&server_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_staged_operations(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<StagedOperation>> {
    svc.list_staged_operations(&server_id).map_err(Into::into)
}

#[tauri::command]
pub async fn discard_staged_operation(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    op_id: String,
) -> CmdResult<()> {
    svc.discard_staged_operation(&server_id, &op_id)
        .map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn search_remote_addons(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    query: String,
    source: AddonSource,
    exact_version_only: Option<bool>,
    category: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> CmdResult<Vec<RemoteAddon>> {
    svc.search_remote_addons(
        &server_id,
        &query,
        source,
        exact_version_only.unwrap_or(false),
        category.as_deref(),
        offset.unwrap_or(0),
        limit.unwrap_or(20),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_remote_addon_versions(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    source: AddonSource,
    project_id: String,
    title: String,
    exact_version_only: Option<bool>,
) -> CmdResult<Vec<RemoteAddonVersion>> {
    svc.list_remote_addon_versions(
        &server_id,
        source,
        &project_id,
        &title,
        exact_version_only.unwrap_or(false),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn install_remote_addon(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    source: AddonSource,
    project_id: String,
    title: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .install_remote_addon(&server_id, source, &project_id, &title)
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            format!("{title} staged cleanly — will apply on Safe Restart.")
        } else {
            format!("{title} installed successfully.")
        },
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn install_remote_addon_version(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    source: AddonSource,
    project_id: String,
    version_id: String,
    title: String,
    download_url: String,
    filename: String,
    sha256: Option<String>,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .install_remote_addon_version(
            &server_id,
            source,
            &project_id,
            &version_id,
            &title,
            &download_url,
            &filename,
            sha256.as_deref(),
        )
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            format!("{filename} masuk Staging Queue — klik Apply on Safe Restart untuk mengaktifkan.")
        } else {
            format!("{filename} berhasil dipasang!")
        },
    })
}

#[tauri::command]
pub async fn upload_local_addon(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    local_path: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .upload_local_addon(&server_id, &PathBuf::from(local_path))
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            "Addon uploaded to staging queue — apply on Safe Restart.".into()
        } else {
            "Addon uploaded into server folder.".into()
        },
    })
}

#[tauri::command]
pub async fn toggle_addon(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    filename: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .toggle_addon(&server_id, &filename)
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            format!("Toggle for {filename} staged for Safe Restart.")
        } else {
            format!("Toggled {filename}.")
        },
    })
}

#[tauri::command]
pub async fn remove_addon(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    filename: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .remove_addon(&server_id, &filename)
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            format!("Removal of {filename} staged for Safe Restart.")
        } else {
            format!("Removed {filename}.")
        },
    })
}

#[tauri::command]
pub async fn install_curated_tool(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    tool: String,
) -> CmdResult<AddonMutationResultDto> {
    let staged = svc
        .install_curated_tool(&server_id, &tool)
        .await
        .map_err(IpcError::from)?;
    Ok(AddonMutationResultDto {
        staged,
        message: if staged {
            format!("{tool} staged — apply on Safe Restart.")
        } else {
            format!("{tool} installed cleanly.")
        },
    })
}

#[tauri::command]
pub async fn start_chunky_pregen(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    world: String,
    radius_blocks: u32,
) -> CmdResult<()> {
    svc.start_chunky_pregen(&server_id, &world, radius_blocks)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn cancel_chunky_pregen(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<()> {
    svc.cancel_chunky_pregen(&server_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_worlds(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<WorldInfo>> {
    svc.list_worlds(&server_id).map_err(Into::into)
}

#[tauri::command]
pub async fn create_world(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    request: CreateWorldRequest,
) -> CmdResult<WorldInfo> {
    svc.create_world(&server_id, request)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn switch_world(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    world_name: String,
    backup_before_switch: bool,
) -> CmdResult<ServerInstance> {
    svc.switch_world(&server_id, &world_name, backup_before_switch)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_world(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    source_path: String,
    target_name: String,
) -> CmdResult<String> {
    svc.import_world(&server_id, &PathBuf::from(source_path), &target_name)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn export_world(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    world_name: String,
    dest_zip: String,
) -> CmdResult<u64> {
    svc.export_world(&server_id, &world_name, &PathBuf::from(dest_zip))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn reset_world_dimension(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    world_name: String,
    dimension: DimensionKind,
) -> CmdResult<()> {
    svc.reset_world_dimension(&server_id, &world_name, dimension)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_backups(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<BackupRecord>> {
    svc.list_backups(&server_id).map_err(Into::into)
}

#[tauri::command]
pub async fn create_backup(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    notes: Option<String>,
) -> CmdResult<BackupRecord> {
    svc.create_backup(&server_id, BackupTrigger::Manual, notes)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn restore_backup(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    backup_id: String,
) -> CmdResult<()> {
    svc.restore_backup(&server_id, &backup_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_backup(svc: State<'_, Arc<AppService>>, backup_id: String) -> CmdResult<()> {
    svc.delete_backup(&backup_id).map_err(Into::into)
}

#[tauri::command]
pub async fn get_gdrive_config(svc: State<'_, Arc<AppService>>) -> CmdResult<GoogleDriveConfig> {
    svc.get_gdrive_config().map_err(Into::into)
}

#[tauri::command]
pub async fn save_gdrive_config(
    svc: State<'_, Arc<AppService>>,
    config: GoogleDriveConfig,
) -> CmdResult<GoogleDriveConfig> {
    svc.save_gdrive_config(config).map_err(Into::into)
}

#[tauri::command]
pub async fn connect_gdrive(
    svc: State<'_, Arc<AppService>>,
    client_id: String,
) -> CmdResult<String> {
    svc.inner()
        .connect_gdrive(client_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn disconnect_gdrive(svc: State<'_, Arc<AppService>>) -> CmdResult<GoogleDriveConfig> {
    svc.disconnect_gdrive().map_err(Into::into)
}

#[tauri::command]
pub async fn sync_backup_to_gdrive(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    backup_id: String,
) -> CmdResult<String> {
    svc.sync_backup_to_gdrive(&server_id, &backup_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_gdrive_backups(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<CloudBackupItem>> {
    svc.list_gdrive_backups(&server_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn restore_from_gdrive(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    file_id: String,
    filename: String,
) -> CmdResult<()> {
    svc.download_and_restore_from_gdrive(&server_id, &file_id, &filename)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_config_files(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
) -> CmdResult<Vec<String>> {
    svc.list_editable_config_files(&server_id)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn read_config_file(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    relative_path: String,
) -> CmdResult<String> {
    svc.read_config_file(&server_id, &relative_path)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn write_config_file(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    relative_path: String,
    content: String,
) -> CmdResult<()> {
    svc.write_config_file(&server_id, &relative_path, &content)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_server_files(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_dir: Option<String>,
) -> CmdResult<Vec<ServerFileEntry>> {
    svc.list_server_files(&server_id, rel_dir.as_deref().unwrap_or(""))
        .map_err(Into::into)
}

#[tauri::command]
pub async fn create_server_directory(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_path: String,
) -> CmdResult<()> {
    svc.create_server_directory(&server_id, &rel_path)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn read_server_text_file(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_path: String,
) -> CmdResult<String> {
    svc.read_server_text_file(&server_id, &rel_path)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn write_server_text_file(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_path: String,
    content: String,
) -> CmdResult<()> {
    svc.write_server_text_file(&server_id, &rel_path, &content)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn rename_server_entry(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    old_rel_path: String,
    new_name: String,
) -> CmdResult<String> {
    svc.rename_server_entry(&server_id, &old_rel_path, &new_name)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_server_entry(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_path: String,
) -> CmdResult<()> {
    svc.delete_server_entry(&server_id, &rel_path)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn upload_files_to_server_dir(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_dir: String,
    source_paths: Vec<String>,
) -> CmdResult<FileUploadResult> {
    let paths: Vec<PathBuf> = source_paths.into_iter().map(PathBuf::from).collect();
    svc.upload_files_to_server_dir(&server_id, &rel_dir, &paths)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn open_server_folder_in_os(
    svc: State<'_, Arc<AppService>>,
    server_id: String,
    rel_dir: Option<String>,
) -> CmdResult<()> {
    svc.open_server_folder_in_os(&server_id, rel_dir.as_deref().unwrap_or(""))
        .map_err(Into::into)
}

