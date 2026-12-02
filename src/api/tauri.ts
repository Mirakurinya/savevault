import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AddCustomGameRequest,
  AppSettings,
  AutoBackupEvent,
  ChangeBackupsDirResult,
  ConfigFileContent,
  ConfigFileInfo,
  ConfigValidationResult,
  CreateSnapshotResult,
  DiscoveredGame,
  GameChangeStatus,
  GameWithPaths,
  ImportGameRequest,
  ManifestStatus,
  RestoreSnapshotResult,
  SaveConfigResult,
  ScanProgress,
  ScanResult,
  SnapshotConfigFile,
  SnapshotRecord,
  StorageInfo,
  UpdateCheckResult,
  UpdateDownloadProgress,
  WatcherStatus,
} from "../types";

export function extractErrorMessage(err: unknown): string {
  if (typeof err === "string") {
    return err;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return "Произошла неизвестная ошибка";
}

export async function scanPc(refreshManifest: boolean): Promise<ScanResult> {
  return invoke<ScanResult>("scan_pc", { refreshManifest });
}

export async function inspectCustomPath(
  path: string,
  customName?: string
): Promise<DiscoveredGame> {
  return invoke<DiscoveredGame>("inspect_custom_path", {
    path,
    customName: customName && customName.trim().length > 0 ? customName.trim() : null,
  });
}

export async function importGames(
  games: ImportGameRequest[]
): Promise<GameWithPaths[]> {
  return invoke<GameWithPaths[]>("import_games", { games });
}

export async function addCustomGame(
  request: AddCustomGameRequest
): Promise<GameWithPaths> {
  return invoke<GameWithPaths>("add_custom_game", { request });
}

export async function addGamePath(
  gameId: number,
  path: string,
  category: string
): Promise<GameWithPaths> {
  return invoke<GameWithPaths>("add_game_path", { gameId, path, category });
}

export async function removeGamePath(
  gameId: number,
  pathId: number
): Promise<GameWithPaths> {
  return invoke<GameWithPaths>("remove_game_path", { gameId, pathId });
}

export async function getTrackedGames(): Promise<GameWithPaths[]> {
  return invoke<GameWithPaths[]>("get_tracked_games");
}

export async function deleteTrackedGame(gameId: number): Promise<void> {
  return invoke<void>("delete_tracked_game", { gameId });
}

export async function toggleAutoBackup(
  gameId: number,
  enabled: boolean
): Promise<WatcherStatus> {
  return invoke<WatcherStatus>("toggle_auto_backup", { gameId, enabled });
}

export async function setGameBackupPolicy(
  gameId: number,
  maxAutoSnapshotsOverride: number | null,
  autoCooldownMinutesOverride: number | null
): Promise<GameWithPaths> {
  return invoke<GameWithPaths>("set_game_backup_policy", {
    gameId,
    maxAutoSnapshotsOverride,
    autoCooldownMinutesOverride,
  });
}

export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("save_settings", { settings });
}

export async function pruneAllAutoSnapshots(): Promise<number> {
  return invoke<number>("prune_all_auto_snapshots");
}

export async function getStorageInfo(): Promise<StorageInfo> {
  return invoke<StorageInfo>("get_storage_info");
}

export async function changeBackupsDir(
  newDir: string | null,
  moveExisting: boolean
): Promise<ChangeBackupsDirResult> {
  return invoke<ChangeBackupsDirResult>("change_backups_dir", {
    newDir,
    moveExisting,
  });
}

export async function getAppVersion(): Promise<string> {
  return invoke<string>("get_app_version");
}

export async function checkForUpdates(): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>("check_for_updates");
}

export async function installUpdate(): Promise<void> {
  return invoke<void>("install_update");
}

export async function onUpdateDownloadProgress(
  handler: (progress: UpdateDownloadProgress) => void
): Promise<UnlistenFn> {
  return listen<UpdateDownloadProgress>("update-download-progress", (event) => {
    handler(event.payload);
  });
}

export async function getWatcherStatus(): Promise<WatcherStatus> {
  return invoke<WatcherStatus>("get_watcher_status");
}

export async function syncWatcher(): Promise<WatcherStatus> {
  return invoke<WatcherStatus>("sync_watcher");
}

export async function getManifestStatus(): Promise<ManifestStatus> {
  return invoke<ManifestStatus>("get_manifest_status");
}

export async function openPathInExplorer(path: string): Promise<void> {
  return invoke<void>("open_path_in_explorer", { path });
}

export async function listSnapshots(gameId: number): Promise<SnapshotRecord[]> {
  return invoke<SnapshotRecord[]>("list_snapshots", { gameId });
}

export async function checkGameChanges(gameId: number): Promise<GameChangeStatus> {
  return invoke<GameChangeStatus>("check_game_changes", { gameId });
}

export async function createSnapshot(
  gameId: number,
  tag: string,
  note: string
): Promise<CreateSnapshotResult> {
  return invoke<CreateSnapshotResult>("create_snapshot", { gameId, tag, note });
}

export async function restoreSnapshot(
  gameId: number,
  snapshotId: number
): Promise<RestoreSnapshotResult> {
  return invoke<RestoreSnapshotResult>("restore_snapshot", { gameId, snapshotId });
}

export async function deleteSnapshot(snapshotId: number): Promise<void> {
  return invoke<void>("delete_snapshot", { snapshotId });
}

export async function updateSnapshotMetadata(
  snapshotId: number,
  tag: string,
  note: string
): Promise<SnapshotRecord> {
  return invoke<SnapshotRecord>("update_snapshot_metadata", {
    snapshotId,
    tag,
    note,
  });
}

export async function toggleSnapshotPinned(
  snapshotId: number,
  pinned: boolean
): Promise<SnapshotRecord> {
  return invoke<SnapshotRecord>("toggle_snapshot_pinned", {
    snapshotId,
    pinned,
  });
}

export async function listGameConfigs(gameId: number): Promise<ConfigFileInfo[]> {
  return invoke<ConfigFileInfo[]>("list_game_configs", { gameId });
}

export async function readConfigFile(
  gameId: number,
  filePath: string
): Promise<ConfigFileContent> {
  return invoke<ConfigFileContent>("read_config_file", { gameId, filePath });
}

export async function readConfigFromSnapshot(
  gameId: number,
  snapshotId: number,
  filePath: string
): Promise<SnapshotConfigFile> {
  return invoke<SnapshotConfigFile>("read_config_from_snapshot", {
    gameId,
    snapshotId,
    filePath,
  });
}

export async function validateConfigContent(
  format: string,
  content: string
): Promise<ConfigValidationResult> {
  return invoke<ConfigValidationResult>("validate_config_content", {
    format,
    content,
  });
}

export async function saveConfigFile(
  gameId: number,
  filePath: string,
  content: string
): Promise<SaveConfigResult> {
  return invoke<SaveConfigResult>("save_config_file", {
    gameId,
    filePath,
    content,
  });
}

export async function onScanProgress(
  handler: (progress: ScanProgress) => void
): Promise<UnlistenFn> {
  return listen<ScanProgress>("scan-progress", (event) => {
    handler(event.payload);
  });
}

export async function onAutoBackupCreated(
  handler: (payload: AutoBackupEvent) => void
): Promise<UnlistenFn> {
  return listen<AutoBackupEvent>("auto-backup-created", (event) => {
    handler(event.payload);
  });
}

export async function pickFolderDialog(): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title: "Выберите папку с сохранениями или конфигами",
  });
  if (typeof selected === "string") {
    return selected;
  }
  return null;
}

export async function pickFileDialog(): Promise<string | null> {
  const selected = await open({
    directory: false,
    multiple: false,
    title: "Выберите файл сохранения или конфигурации",
  });
  if (typeof selected === "string") {
    return selected;
  }
  return null;
}
