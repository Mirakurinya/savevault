use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePathRecord {
    pub id: i64,
    pub game_id: i64,
    pub path: String,
    pub path_type: String,
    pub category: String,
    pub exists_on_disk: bool,
    pub size_bytes: u64,
    pub last_modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameWithPaths {
    pub id: i64,
    pub name: String,
    pub steam_appid: Option<u64>,
    pub source: String,
    pub auto_backup: bool,
    pub max_auto_snapshots_override: Option<u32>,
    pub auto_cooldown_minutes_override: Option<u32>,
    pub total_size_bytes: u64,
    pub last_modified: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub snapshot_count: u64,
    pub paths: Vec<SavePathRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotRecord {
    pub id: i64,
    pub game_id: i64,
    pub archive_path: String,
    pub content_hash: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub tag: String,
    pub note: String,
    pub pinned: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSnapshotResult {
    pub created: bool,
    pub skipped_unchanged: bool,
    pub snapshot: SnapshotRecord,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSnapshotResult {
    pub restored_snapshot: SnapshotRecord,
    pub pre_restore_snapshot: Option<SnapshotRecord>,
    pub restored_file_count: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameChangeStatus {
    pub has_changes: bool,
    pub has_snapshots: bool,
    pub current_hash: String,
    pub latest_hash: Option<String>,
    pub current_size_bytes: u64,
    pub current_file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherStatus {
    pub active: bool,
    pub watched_games_count: usize,
    pub watched_paths_count: usize,
    pub debounce_seconds: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoBackupEvent {
    pub game_id: i64,
    pub game_name: String,
    pub snapshot: SnapshotRecord,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFileInfo {
    pub path: String,
    pub file_name: String,
    pub relative_display: String,
    pub format: String,
    pub size_bytes: u64,
    pub last_modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFileContent {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub content: String,
    pub size_bytes: u64,
    pub last_modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotConfigFile {
    pub snapshot_id: i64,
    pub found: bool,
    pub content: Option<String>,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigValidationResult {
    pub valid: bool,
    pub format: String,
    pub error_message: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveConfigResult {
    pub saved: bool,
    pub backup_snapshot: Option<SnapshotRecord>,
    pub size_bytes: u64,
    pub last_modified: Option<i64>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomPathInput {
    pub path: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddCustomGameRequest {
    pub name: String,
    pub paths: Vec<CustomPathInput>,
    pub auto_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub max_auto_snapshots: u32,
    pub auto_backup_cooldown_minutes: u32,
    pub minimize_to_tray: bool,
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    #[serde(default)]
    pub custom_backups_dir: Option<String>,
    #[serde(default)]
    pub github_update_token: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            max_auto_snapshots: 10,
            auto_backup_cooldown_minutes: 5,
            minimize_to_tray: true,
            launch_on_startup: false,
            start_minimized: true,
            custom_backups_dir: None,
            github_update_token: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub backups_dir: String,
    pub default_backups_dir: String,
    pub is_custom_dir: bool,
    pub total_backups_bytes: u64,
    pub total_snapshots_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeBackupsDirResult {
    pub storage: StorageInfo,
    pub moved_count: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub pub_date: Option<String>,
    pub needs_token_hint: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgress {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPath {
    pub path: String,
    pub path_type: String,
    pub category: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub last_modified: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredGame {
    pub id: String,
    pub name: String,
    pub steam_appid: Option<u64>,
    pub source: String,
    pub paths: Vec<DiscoveredPath>,
    pub total_size_bytes: u64,
    pub total_file_count: u64,
    pub last_modified: i64,
    pub already_tracked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestStatus {
    pub cached: bool,
    pub source: String,
    pub updated_at: Option<i64>,
    pub game_count: usize,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub total_games: usize,
    pub manifest_matches: usize,
    pub steam_matches: usize,
    pub emulator_matches: usize,
    pub heuristic_matches: usize,
    pub total_size_bytes: u64,
    pub duration_ms: u64,
    pub steam_detected: bool,
    pub steam_libraries_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub games: Vec<DiscoveredGame>,
    pub stats: ScanStats,
    pub manifest_status: ManifestStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub stage: String,
    pub message: String,
    pub percent: u8,
    pub discovered_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPathRequest {
    pub path: String,
    pub path_type: String,
    pub category: String,
    pub size_bytes: u64,
    pub last_modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportGameRequest {
    pub name: String,
    pub steam_appid: Option<u64>,
    pub source: String,
    pub paths: Vec<ImportPathRequest>,
    pub total_size_bytes: u64,
    pub last_modified: Option<i64>,
}
