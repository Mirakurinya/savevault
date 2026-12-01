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
