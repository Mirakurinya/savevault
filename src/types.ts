export interface SavePathRecord {
  id: number;
  gameId: number;
  path: string;
  pathType: string;
  category: string;
  existsOnDisk: boolean;
  sizeBytes: number;
  lastModified: number | null;
}

export interface GameWithPaths {
  id: number;
  name: string;
  steamAppid: number | null;
  source: string;
  autoBackup: boolean;
  maxAutoSnapshotsOverride: number | null;
  autoCooldownMinutesOverride: number | null;
  totalSizeBytes: number;
  lastModified: number | null;
  createdAt: number;
  updatedAt: number;
  snapshotCount: number;
  paths: SavePathRecord[];
}

export interface DiscoveredPath {
  path: string;
  pathType: string;
  category: string;
  sizeBytes: number;
  fileCount: number;
  lastModified: number;
}

export interface DiscoveredGame {
  id: string;
  name: string;
  steamAppid: number | null;
  source: string;
  paths: DiscoveredPath[];
  totalSizeBytes: number;
  totalFileCount: number;
  lastModified: number;
  alreadyTracked: boolean;
}

export interface ManifestStatus {
  cached: boolean;
  source: string;
  updatedAt: number | null;
  gameCount: number;
  warning: string | null;
}

export interface ScanStats {
  totalGames: number;
  manifestMatches: number;
  steamMatches: number;
  emulatorMatches: number;
  heuristicMatches: number;
  totalSizeBytes: number;
  durationMs: number;
  steamDetected: boolean;
  steamLibrariesCount: number;
}

export interface ScanResult {
  games: DiscoveredGame[];
  stats: ScanStats;
  manifestStatus: ManifestStatus;
}

export interface ScanProgress {
  stage: string;
  message: string;
  percent: number;
  discoveredCount: number;
}

export interface ImportPathRequest {
  path: string;
  pathType: string;
  category: string;
  sizeBytes: number;
  lastModified: number | null;
}

export interface ImportGameRequest {
  name: string;
  steamAppid: number | null;
  source: string;
  paths: ImportPathRequest[];
  totalSizeBytes: number;
  lastModified: number | null;
}

export interface SnapshotRecord {
  id: number;
  gameId: number;
  archivePath: string;
  contentHash: string;
  sizeBytes: number;
  fileCount: number;
  tag: string;
  note: string;
  pinned: boolean;
  createdAt: number;
}

export interface CreateSnapshotResult {
  created: boolean;
  skippedUnchanged: boolean;
  snapshot: SnapshotRecord;
  message: string;
}

export interface RestoreSnapshotResult {
  restoredSnapshot: SnapshotRecord;
  preRestoreSnapshot: SnapshotRecord | null;
  restoredFileCount: number;
  message: string;
}

export interface GameChangeStatus {
  hasChanges: boolean;
  hasSnapshots: boolean;
  currentHash: string;
  latestHash: string | null;
  currentSizeBytes: number;
  currentFileCount: number;
}

export interface WatcherStatus {
  active: boolean;
  watchedGamesCount: number;
  watchedPathsCount: number;
  debounceSeconds: number;
  lastError: string | null;
}

export interface AutoBackupEvent {
  gameId: number;
  gameName: string;
  snapshot: SnapshotRecord;
}

export interface ConfigFileInfo {
  path: string;
  fileName: string;
  relativeDisplay: string;
  format: string;
  sizeBytes: number;
  lastModified: number | null;
}

export interface ConfigFileContent {
  path: string;
  fileName: string;
  format: string;
  content: string;
  sizeBytes: number;
  lastModified: number | null;
}

export interface SnapshotConfigFile {
  snapshotId: number;
  found: boolean;
  content: string | null;
  sizeBytes: number | null;
}

export interface ConfigValidationResult {
  valid: boolean;
  format: string;
  errorMessage: string | null;
  line: number | null;
  column: number | null;
}

export interface SaveConfigResult {
  saved: boolean;
  backupSnapshot: SnapshotRecord | null;
  sizeBytes: number;
  lastModified: number | null;
  message: string;
}

export interface CustomPathInput {
  path: string;
  category: string;
}

export interface AddCustomGameRequest {
  name: string;
  paths: CustomPathInput[];
  autoBackup: boolean;
}

export interface AppSettings {
  maxAutoSnapshots: number;
  autoBackupCooldownMinutes: number;
  minimizeToTray: boolean;
  launchOnStartup: boolean;
  startMinimized: boolean;
  customBackupsDir: string | null;
  githubUpdateToken: string;
}

export interface StorageInfo {
  backupsDir: string;
  defaultBackupsDir: string;
  isCustomDir: boolean;
  totalBackupsBytes: number;
  totalSnapshotsCount: number;
}

export interface ChangeBackupsDirResult {
  storage: StorageInfo;
  movedCount: number;
  message: string;
}

export interface UpdateCheckResult {
  available: boolean;
  currentVersion: string;
  latestVersion: string | null;
  releaseNotes: string | null;
  pubDate: string | null;
  needsTokenHint: boolean;
  message: string;
}

export interface UpdateDownloadProgress {
  stage: string;
  downloadedBytes: number;
  totalBytes: number | null;
  percent: number;
}
