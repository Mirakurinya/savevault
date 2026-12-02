mod autostart;
mod backup;
mod config_editor;
mod db;
mod error;
mod manifest;
mod models;
mod scanner;
mod updater;
mod watcher;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use crate::backup::BackupEngine;
use crate::config_editor::ConfigEditor;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::manifest::ManifestCache;
use crate::models::{
    AddCustomGameRequest, AppSettings, ChangeBackupsDirResult, ConfigFileContent, ConfigFileInfo,
    ConfigValidationResult, CreateSnapshotResult, DiscoveredGame, GameChangeStatus, GameWithPaths,
    ImportGameRequest, ManifestStatus, RestoreSnapshotResult, SaveConfigResult, ScanResult,
    SnapshotConfigFile, SnapshotRecord, StorageInfo, UpdateCheckResult, WatcherStatus,
};
use crate::watcher::SaveWatcher;

pub struct AppState {
    pub db: Arc<Database>,
    pub manifest_cache: Arc<ManifestCache>,
    pub default_backups_dir: PathBuf,
    pub watcher: Arc<SaveWatcher>,
}

impl AppState {
    fn current_backups_dir(&self) -> PathBuf {
        self.db.resolve_backups_dir(&self.default_backups_dir)
    }
}

#[tauri::command]
async fn scan_pc(
    app: AppHandle,
    state: State<'_, AppState>,
    refresh_manifest: bool,
) -> AppResult<ScanResult> {
    let _ = app.emit(
        "scan-progress",
        crate::models::ScanProgress {
            stage: "manifest".to_string(),
            message: if refresh_manifest {
                "Загрузка актуального манифеста Ludusavi...".to_string()
            } else {
                "Загрузка манифеста Ludusavi...".to_string()
            },
            percent: 8,
            discovered_count: 0,
        },
    );

    let loaded = state.manifest_cache.load(refresh_manifest).await?;
    let tracked_paths = state.db.get_tracked_paths()?;
    let app_clone = app.clone();

    let result = tokio::task::spawn_blocking(move || {
        scanner::run_full_scan(
            &loaded.manifest,
            loaded.status,
            &tracked_paths,
            move |progress| {
                let _ = app_clone.emit("scan-progress", progress);
            },
        )
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?;

    Ok(result)
}

#[tauri::command]
async fn inspect_custom_path(
    state: State<'_, AppState>,
    path: String,
    custom_name: Option<String>,
) -> AppResult<DiscoveredGame> {
    let tracked_paths = state.db.get_tracked_paths()?;
    tokio::task::spawn_blocking(move || {
        scanner::inspect_custom_path(&path, custom_name.as_deref(), &tracked_paths)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn import_games(
    state: State<'_, AppState>,
    games: Vec<ImportGameRequest>,
) -> AppResult<Vec<GameWithPaths>> {
    let updated = state.db.import_games(&games)?;
    let _ = state.watcher.sync_watches();
    Ok(updated)
}

#[tauri::command]
async fn add_custom_game(
    state: State<'_, AppState>,
    request: AddCustomGameRequest,
) -> AppResult<GameWithPaths> {
    let db = Arc::clone(&state.db);
    let watcher = Arc::clone(&state.watcher);

    tokio::task::spawn_blocking(move || {
        let mut measured_paths = Vec::with_capacity(request.paths.len());
        for item in &request.paths {
            let measured = scanner::measure_custom_path_request(&item.path, &item.category)?;
            measured_paths.push(measured);
        }
        let game = db.add_custom_game(&request.name, request.auto_backup, &measured_paths)?;
        let _ = watcher.sync_watches();
        Ok(game)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn add_game_path(
    state: State<'_, AppState>,
    game_id: i64,
    path: String,
    category: String,
) -> AppResult<GameWithPaths> {
    let db = Arc::clone(&state.db);
    let watcher = Arc::clone(&state.watcher);

    tokio::task::spawn_blocking(move || {
        let measured = scanner::measure_custom_path_request(&path, &category)?;
        let game = db.add_save_path(game_id, &measured)?;
        let _ = watcher.sync_watches();
        Ok(game)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn remove_game_path(
    state: State<'_, AppState>,
    game_id: i64,
    path_id: i64,
) -> AppResult<GameWithPaths> {
    let game = state.db.remove_save_path(game_id, path_id)?;
    let _ = state.watcher.sync_watches();
    Ok(game)
}

#[tauri::command]
fn get_tracked_games(state: State<'_, AppState>) -> AppResult<Vec<GameWithPaths>> {
    state.db.list_games()
}

#[tauri::command]
fn delete_tracked_game(state: State<'_, AppState>, game_id: i64) -> AppResult<()> {
    state.db.delete_game(game_id)?;
    let _ = state.watcher.sync_watches();
    Ok(())
}

#[tauri::command]
fn toggle_auto_backup(
    state: State<'_, AppState>,
    game_id: i64,
    enabled: bool,
) -> AppResult<WatcherStatus> {
    state.db.set_auto_backup(game_id, enabled)?;
    state.watcher.sync_watches()
}

#[tauri::command]
fn set_game_backup_policy(
    state: State<'_, AppState>,
    game_id: i64,
    max_auto_snapshots_override: Option<u32>,
    auto_cooldown_minutes_override: Option<u32>,
) -> AppResult<GameWithPaths> {
    state.db.set_game_backup_policy(
        game_id,
        max_auto_snapshots_override,
        auto_cooldown_minutes_override,
    )
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    let mut settings = state.db.get_settings()?;
    settings.launch_on_startup = autostart::is_autostart_enabled();
    Ok(settings)
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> AppResult<AppSettings> {
    autostart::set_autostart(settings.launch_on_startup, settings.start_minimized)?;
    state.db.save_settings(&settings)
}

#[tauri::command]
async fn change_backups_dir(
    state: State<'_, AppState>,
    new_dir: Option<String>,
    move_existing: bool,
) -> AppResult<ChangeBackupsDirResult> {
    let db = Arc::clone(&state.db);
    let default_dir = state.default_backups_dir.clone();
    tokio::task::spawn_blocking(move || {
        BackupEngine::change_backups_dir(&db, &default_dir, new_dir.as_deref(), move_existing)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn prune_all_auto_snapshots(state: State<'_, AppState>) -> AppResult<usize> {
    let db = Arc::clone(&state.db);
    let backups_dir = state.current_backups_dir();
    tokio::task::spawn_blocking(move || {
        let settings = db.get_settings()?;
        let games = db.list_games()?;
        let mut total_removed = 0usize;
        for game in games {
            let limit = game
                .max_auto_snapshots_override
                .unwrap_or(settings.max_auto_snapshots);
            if limit > 0 {
                total_removed +=
                    BackupEngine::prune_auto_snapshots(&db, &backups_dir, game.id, limit)?;
            }
        }
        Ok(total_removed)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn get_storage_info(state: State<'_, AppState>) -> AppResult<StorageInfo> {
    let db = Arc::clone(&state.db);
    let default_dir = state.default_backups_dir.clone();
    tokio::task::spawn_blocking(move || BackupEngine::get_storage_info(&db, &default_dir))
        .await
        .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<UpdateCheckResult> {
    updater::check_for_updates(&app, &state.db).await
}

#[tauri::command]
async fn install_update(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    updater::download_and_install_update(&app, &state.db).await
}

#[tauri::command]
fn get_watcher_status(state: State<'_, AppState>) -> AppResult<WatcherStatus> {
    state.watcher.status()
}

#[tauri::command]
fn sync_watcher(state: State<'_, AppState>) -> AppResult<WatcherStatus> {
    state.watcher.sync_watches()
}

#[tauri::command]
fn get_manifest_status(state: State<'_, AppState>) -> AppResult<ManifestStatus> {
    Ok(state.manifest_cache.status())
}

#[tauri::command]
fn list_snapshots(state: State<'_, AppState>, game_id: i64) -> AppResult<Vec<SnapshotRecord>> {
    state.db.list_snapshots(game_id)
}

#[tauri::command]
async fn check_game_changes(
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<GameChangeStatus> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || BackupEngine::check_game_changes(&db, game_id))
        .await
        .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn create_snapshot(
    state: State<'_, AppState>,
    game_id: i64,
    tag: String,
    note: String,
) -> AppResult<CreateSnapshotResult> {
    let db = Arc::clone(&state.db);
    let backups_dir = state.current_backups_dir();
    tokio::task::spawn_blocking(move || {
        BackupEngine::create_snapshot(&db, &backups_dir, game_id, &tag, &note, false)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn restore_snapshot(
    state: State<'_, AppState>,
    game_id: i64,
    snapshot_id: i64,
) -> AppResult<RestoreSnapshotResult> {
    let db = Arc::clone(&state.db);
    let backups_dir = state.current_backups_dir();
    let watcher = Arc::clone(&state.watcher);
    tokio::task::spawn_blocking(move || {
        watcher.suppress_game(game_id, Duration::from_secs(120));
        let res = BackupEngine::restore_snapshot(&db, &backups_dir, game_id, snapshot_id);
        watcher.release_suppression(game_id);
        res
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn delete_snapshot(state: State<'_, AppState>, snapshot_id: i64) -> AppResult<()> {
    let db = Arc::clone(&state.db);
    let current_dir = state.current_backups_dir();
    let default_dir = state.default_backups_dir.clone();
    tokio::task::spawn_blocking(move || {
        BackupEngine::delete_snapshot_with_roots(
            &db,
            &[current_dir.as_path(), default_dir.as_path()],
            snapshot_id,
        )
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn update_snapshot_metadata(
    state: State<'_, AppState>,
    snapshot_id: i64,
    tag: String,
    note: String,
) -> AppResult<SnapshotRecord> {
    state.db.update_snapshot_metadata(snapshot_id, &tag, &note)
}

#[tauri::command]
fn toggle_snapshot_pinned(
    state: State<'_, AppState>,
    snapshot_id: i64,
    pinned: bool,
) -> AppResult<SnapshotRecord> {
    state.db.set_snapshot_pinned(snapshot_id, pinned)
}

#[tauri::command]
async fn list_game_configs(
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<Vec<ConfigFileInfo>> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ConfigEditor::list_game_configs(&db, game_id))
        .await
        .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn read_config_file(
    state: State<'_, AppState>,
    game_id: i64,
    file_path: String,
) -> AppResult<ConfigFileContent> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ConfigEditor::read_config_file(&db, game_id, &file_path))
        .await
        .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
async fn read_config_from_snapshot(
    state: State<'_, AppState>,
    game_id: i64,
    snapshot_id: i64,
    file_path: String,
) -> AppResult<SnapshotConfigFile> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        ConfigEditor::read_config_from_snapshot(&db, game_id, snapshot_id, &file_path)
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn validate_config_content(format: String, content: String) -> ConfigValidationResult {
    ConfigEditor::validate_content(&format, &content)
}

#[tauri::command]
async fn save_config_file(
    state: State<'_, AppState>,
    game_id: i64,
    file_path: String,
    content: String,
) -> AppResult<SaveConfigResult> {
    let db = Arc::clone(&state.db);
    let backups_dir = state.current_backups_dir();
    let watcher = Arc::clone(&state.watcher);
    tokio::task::spawn_blocking(move || {
        watcher.suppress_game(game_id, Duration::from_secs(60));
        let res = ConfigEditor::save_config_file(&db, &backups_dir, game_id, &file_path, &content);
        watcher.release_suppression(game_id);
        res
    })
    .await
    .map_err(|err| AppError::Other(err.to_string()))?
}

#[tauri::command]
fn open_path_in_explorer(path: String) -> AppResult<()> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(AppError::NotFound(format!("Путь не найден: {path}")));
    }
    if target.is_file() {
        Command::new("explorer.exe")
            .arg(format!("/select,{path}"))
            .spawn()?;
    } else {
        Command::new("explorer.exe").arg(&path).spawn()?;
    }
    Ok(())
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn hide_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

fn setup_system_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Открыть SaveVault", true, None::<&str>)?;
    let hide_item = MenuItem::with_id(app, "hide", "Свернуть в трей", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &hide_item, &separator, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("savevault-tray")
        .menu(&menu)
        .tooltip("SaveVault")
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| match event.id.as_ref() {
            "show" => show_main_window(app_handle),
            "hide" => hide_main_window(app_handle),
            "quit" => app_handle.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _ = builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data_dir)?;

            let db_path = app_data_dir.join("savevault.db");
            let cache_dir = app_data_dir.join("cache");
            let default_backups_dir = app_data_dir.join("backups");
            std::fs::create_dir_all(&cache_dir)?;
            std::fs::create_dir_all(&default_backups_dir)?;

            let db = Arc::new(Database::open(&db_path)?);
            let manifest_cache = Arc::new(ManifestCache::new(cache_dir));
            let watcher = SaveWatcher::start(
                app.handle().clone(),
                Arc::clone(&db),
                default_backups_dir.clone(),
            )?;

            app.manage(AppState {
                db,
                manifest_cache,
                default_backups_dir,
                watcher,
            });

            setup_system_tray(app)?;

            let launched_minimized = std::env::args().any(|arg| arg == "--minimized");
            if launched_minimized {
                hide_main_window(app.handle());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                let minimize_to_tray = state
                    .db
                    .get_settings()
                    .map(|s| s.minimize_to_tray)
                    .unwrap_or(true);
                if minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            scan_pc,
            inspect_custom_path,
            import_games,
            add_custom_game,
            add_game_path,
            remove_game_path,
            get_tracked_games,
            delete_tracked_game,
            toggle_auto_backup,
            set_game_backup_policy,
            get_settings,
            save_settings,
            change_backups_dir,
            prune_all_auto_snapshots,
            get_storage_info,
            get_app_version,
            check_for_updates,
            install_update,
            get_watcher_status,
            sync_watcher,
            get_manifest_status,
            list_snapshots,
            check_game_changes,
            create_snapshot,
            restore_snapshot,
            delete_snapshot,
            update_snapshot_metadata,
            toggle_snapshot_pinned,
            list_game_configs,
            read_config_file,
            read_config_from_snapshot,
            validate_config_content,
            save_config_file,
            open_path_in_explorer,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("Ошибка запуска SaveVault: {err}");
    }
}
