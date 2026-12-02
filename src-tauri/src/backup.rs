use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::{Database, NewSnapshot};
use crate::error::{AppError, AppResult};
use crate::models::{
    ChangeBackupsDirResult, CreateSnapshotResult, GameChangeStatus, RestoreSnapshotResult,
    SavePathRecord, SnapshotRecord, StorageInfo,
};

const ARCHIVE_MANIFEST_NAME: &str = "_savevault_manifest.json";
const ARCHIVE_FORMAT_VERSION: u32 = 1;
const MAX_BACKUP_DEPTH: usize = 16;
const HASH_BUFFER_SIZE: usize = 65_536;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotArchiveManifest {
    version: u32,
    game_id: i64,
    game_name: String,
    created_at: i64,
    content_hash: String,
    entries: Vec<SnapshotPathEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotPathEntry {
    index: usize,
    original_path: String,
    path_type: String,
    category: String,
    files: Vec<SnapshotFileMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotFileMeta {
    relative_path: String,
    archive_path: String,
    size_bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone)]
struct SavePathSpec {
    db_path_id: Option<i64>,
    original_path: String,
    path_type: String,
    category: String,
}

struct CollectedFile {
    source_path: PathBuf,
    relative_path: String,
    archive_path: String,
    size_bytes: u64,
    sha256: String,
}

struct CollectedPathGroup {
    index: usize,
    spec: SavePathSpec,
    files: Vec<CollectedFile>,
    total_size: u64,
    max_modified: Option<i64>,
    exists_on_disk: bool,
}

struct CollectedGameState {
    content_hash: String,
    total_file_count: u64,
    total_raw_size: u64,
    groups: Vec<CollectedPathGroup>,
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(path: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub struct BackupEngine;

impl BackupEngine {
    pub fn check_game_changes(db: &Database, game_id: i64) -> AppResult<GameChangeStatus> {
        let game = db.get_game(game_id)?;
        let specs = specs_from_records(&game.paths);
        let state = collect_game_state(&specs)?;
        let stat_updates = extract_db_stat_updates(&state.groups);
        if !stat_updates.is_empty() {
            let _ = db.refresh_game_disk_stats(game_id, &stat_updates);
        }

        let latest = db.get_latest_snapshot(game_id)?;
        let (has_snapshots, latest_hash, has_changes) = match latest {
            Some(snap) => {
                let archive_exists = Path::new(&snap.archive_path).exists();
                let changed = !archive_exists || snap.content_hash != state.content_hash;
                (true, Some(snap.content_hash), changed)
            }
            None => (false, None, state.total_file_count > 0),
        };

        Ok(GameChangeStatus {
            has_changes,
            has_snapshots,
            current_hash: state.content_hash,
            latest_hash,
            current_size_bytes: state.total_raw_size,
            current_file_count: state.total_file_count,
        })
    }

    pub fn create_snapshot(
        db: &Database,
        backups_dir: &Path,
        game_id: i64,
        tag: &str,
        note: &str,
        force: bool,
    ) -> AppResult<CreateSnapshotResult> {
        let game = db.get_game(game_id)?;
        if game.paths.is_empty() {
            return Err(AppError::Validation(
                "У игры не указаны пути сохранений".to_string(),
            ));
        }

        let specs = specs_from_records(&game.paths);
        let state = collect_game_state(&specs)?;
        let stat_updates = extract_db_stat_updates(&state.groups);
        if !stat_updates.is_empty() {
            let _ = db.refresh_game_disk_stats(game_id, &stat_updates);
        }

        if state.total_file_count == 0 {
            return Err(AppError::Validation(
                "В отслеживаемых папках игры не найдено файлов для резервного копирования"
                    .to_string(),
            ));
        }

        if !force {
            if let Some(latest) = db.get_latest_snapshot(game_id)? {
                if latest.content_hash == state.content_hash
                    && Path::new(&latest.archive_path).exists()
                {
                    return Ok(CreateSnapshotResult {
                        created: false,
                        skipped_unchanged: true,
                        snapshot: latest,
                        message:
                            "Изменений с последнего снапшота не обнаружено — дубликат архива не создан."
                                .to_string(),
                    });
                }
            }
        }

        let snapshot = write_state_snapshot(
            db,
            backups_dir,
            game.id,
            &game.name,
            &state,
            tag,
            note,
        )?;

        Ok(CreateSnapshotResult {
            created: true,
            skipped_unchanged: false,
            message: format!("Снапшот создан ({} файлов).", snapshot.file_count),
            snapshot,
        })
    }

    pub fn restore_snapshot(
        db: &Database,
        backups_dir: &Path,
        game_id: i64,
        snapshot_id: i64,
    ) -> AppResult<RestoreSnapshotResult> {
        let game = db.get_game(game_id)?;
        let target = db.get_snapshot(snapshot_id)?;
        if target.game_id != game_id {
            return Err(AppError::Validation(
                "Выбранный снапшот не принадлежит этой игре".to_string(),
            ));
        }

        let target_archive_path = PathBuf::from(&target.archive_path);
        if !target_archive_path.is_file() {
            return Err(AppError::NotFound(format!(
                "Файл архива снапшота не найден: {}",
                target.archive_path
            )));
        }

        let manifest = read_and_validate_manifest(&target_archive_path)?;
        if manifest.entries.is_empty() {
            return Err(AppError::Validation(
                "Архив снапшота не содержит файлов для восстановления".to_string(),
            ));
        }

        let staging_dir_path = backups_dir.join(".staging").join(format!(
            "restore_{}_{}",
            game_id,
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let staging_guard = TempDirGuard::new(staging_dir_path)?;
        let verified_count =
            extract_and_verify_to_staging(&target_archive_path, &manifest, &staging_guard.path)?;

        let pre_restore_specs = build_pre_restore_specs(&game.paths, &manifest.entries);
        let current_state = collect_game_state(&pre_restore_specs)?;
        let pre_restore_snapshot = if current_state.total_file_count > 0 {
            let pre_note = format!(
                "Автобэкап перед откатом к версии от {}",
                format_local_timestamp(target.created_at)
            );
            let backup_snap = write_state_snapshot(
                db,
                backups_dir,
                game.id,
                &game.name,
                &current_state,
                "pre-restore",
                &pre_note,
            )?;
            if !Path::new(&backup_snap.archive_path).is_file() {
                return Err(AppError::Other(
                    "Не удалось подтвердить наличие резервной копии перед откатом".to_string(),
                ));
            }
            Some(backup_snap)
        } else {
            None
        };

        apply_staged_restore(&manifest, &staging_guard.path)?;

        let post_specs = specs_from_records(&game.paths);
        if let Ok(post_state) = collect_game_state(&post_specs) {
            let updates = extract_db_stat_updates(&post_state.groups);
            if !updates.is_empty() {
                let _ = db.refresh_game_disk_stats(game_id, &updates);
            }
        }

        let message = if pre_restore_snapshot.is_some() {
            format!(
                "Восстановлено файлов: {verified_count}. Текущее состояние предварительно сохранено в автобэкап."
            )
        } else {
            format!("Восстановлено файлов: {verified_count}.")
        };

        Ok(RestoreSnapshotResult {
            restored_snapshot: target,
            pre_restore_snapshot,
            restored_file_count: verified_count,
            message,
        })
    }

    pub fn delete_snapshot(db: &Database, backups_dir: &Path, snapshot_id: i64) -> AppResult<()> {
        Self::delete_snapshot_with_roots(db, &[backups_dir], snapshot_id)
    }

    pub fn delete_snapshot_with_roots(
        db: &Database,
        allowed_roots: &[&Path],
        snapshot_id: i64,
    ) -> AppResult<()> {
        let deleted = db.delete_snapshot(snapshot_id)?;
        let archive_path = PathBuf::from(&deleted.archive_path);
        let is_safe_archive = archive_path.is_file()
            && archive_path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("zip"))
                .unwrap_or(false)
            && (allowed_roots
                .iter()
                .any(|root| is_inside_dir(&archive_path, root))
                || archive_path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().starts_with("game_"))
                    .unwrap_or(false));
        if is_safe_archive {
            fs::remove_file(&archive_path)?;
        }
        Ok(())
    }

    pub fn prune_auto_snapshots(
        db: &Database,
        backups_dir: &Path,
        game_id: i64,
        keep_limit: u32,
    ) -> AppResult<usize> {
        if keep_limit == 0 {
            return Ok(0);
        }
        let excess = db.list_excess_auto_snapshots(game_id, keep_limit)?;
        let mut removed = 0usize;
        for snap in excess {
            if Self::delete_snapshot(db, backups_dir, snap.id).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn get_storage_info(db: &Database, default_backups_dir: &Path) -> AppResult<StorageInfo> {
        let settings = db.get_settings()?;
        let effective_dir = db.resolve_backups_dir(default_backups_dir);
        let snapshots = db.list_all_snapshots()?;
        let total_snapshots_count = snapshots.len() as u64;

        let mut total_bytes = 0u64;
        let mut counted_files: HashSet<String> = HashSet::new();
        for snap in &snapshots {
            let p = Path::new(&snap.archive_path);
            if p.is_file() && counted_files.insert(normalize_compare_path(p)) {
                if let Ok(meta) = fs::metadata(p) {
                    total_bytes = total_bytes.saturating_add(meta.len());
                }
            }
        }

        let is_custom_dir = settings
            .custom_backups_dir
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
            && normalize_compare_path(&effective_dir)
                != normalize_compare_path(default_backups_dir);

        Ok(StorageInfo {
            backups_dir: effective_dir.to_string_lossy().to_string(),
            default_backups_dir: default_backups_dir.to_string_lossy().to_string(),
            is_custom_dir,
            total_backups_bytes: total_bytes,
            total_snapshots_count,
        })
    }

    pub fn change_backups_dir(
        db: &Database,
        default_backups_dir: &Path,
        new_dir_opt: Option<&str>,
        move_existing: bool,
    ) -> AppResult<ChangeBackupsDirResult> {
        let cleaned_opt = new_dir_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let target_dir = cleaned_opt
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| default_backups_dir.to_path_buf());

        let tracked_paths = db.get_tracked_paths()?;
        let target_norm = normalize_compare_path(&target_dir);
        for tracked in &tracked_paths {
            let tracked_norm = normalize_compare_path(Path::new(tracked));
            if target_norm == tracked_norm
                || is_norm_descendant(&target_norm, &tracked_norm)
                || is_norm_descendant(&tracked_norm, &target_norm)
            {
                return Err(AppError::Validation(
                    "Выбранная папка пересекается с отслеживаемой папкой сохранений игры — выберите другой каталог."
                        .to_string(),
                ));
            }
        }

        fs::create_dir_all(&target_dir)?;
        verify_dir_writable(&target_dir)?;

        let mut moved_count = 0usize;
        if move_existing {
            let snapshots = db.list_all_snapshots()?;
            let mut old_game_dirs: HashSet<PathBuf> = HashSet::new();

            for snap in snapshots {
                let old_path = PathBuf::from(&snap.archive_path);
                if !old_path.is_file() {
                    continue;
                }
                let dest_game_dir = target_dir.join(format!("game_{}", snap.game_id));
                fs::create_dir_all(&dest_game_dir)?;

                let file_name = old_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("snapshot_{}.zip", snap.id));

                let mut dest_path = dest_game_dir.join(&file_name);
                if normalize_compare_path(&old_path) == normalize_compare_path(&dest_path) {
                    continue;
                }

                let mut suffix = 1u32;
                while dest_path.exists() {
                    let stem = old_path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| format!("snapshot_{}", snap.id));
                    dest_path = dest_game_dir.join(format!("{stem}_{suffix}.zip"));
                    suffix += 1;
                }

                let expected_len = fs::metadata(&old_path)?.len();
                let copied_len = fs::copy(&old_path, &dest_path)?;
                if copied_len != expected_len {
                    let _ = fs::remove_file(&dest_path);
                    return Err(AppError::Other(format!(
                        "Ошибка проверки размера при переносе архива {}",
                        file_name
                    )));
                }

                let dest_str = dest_path.to_string_lossy().to_string();
                if let Err(err) = db.update_snapshot_archive_path(snap.id, &dest_str) {
                    let _ = fs::remove_file(&dest_path);
                    return Err(err);
                }

                if let Some(parent) = old_path.parent() {
                    old_game_dirs.insert(parent.to_path_buf());
                }
                let _ = fs::remove_file(&old_path);
                moved_count += 1;
            }

            for old_dir in old_game_dirs {
                if let Ok(mut iter) = fs::read_dir(&old_dir) {
                    if iter.next().is_none() {
                        let _ = fs::remove_dir(&old_dir);
                    }
                }
            }
        }

        let store_custom = cleaned_opt.as_deref().filter(|p| {
            normalize_compare_path(Path::new(p)) != normalize_compare_path(default_backups_dir)
        });
        db.set_custom_backups_dir(store_custom)?;

        let storage = Self::get_storage_info(db, default_backups_dir)?;
        let message = if move_existing && moved_count > 0 {
            format!("Папка бэкапов обновлена. Перенесено архивов: {moved_count}.")
        } else {
            "Папка для новых бэкапов обновлена.".to_string()
        };

        Ok(ChangeBackupsDirResult {
            storage,
            moved_count,
            message,
        })
    }

    pub fn read_file_bytes_from_snapshot(
        db: &Database,
        game_id: i64,
        snapshot_id: i64,
        target_file_path: &Path,
        max_bytes: u64,
    ) -> AppResult<Option<Vec<u8>>> {
        let snapshot = db.get_snapshot(snapshot_id)?;
        if snapshot.game_id != game_id {
            return Err(AppError::Validation(
                "Выбранный снапшот не принадлежит этой игре".to_string(),
            ));
        }

        let archive_path = PathBuf::from(&snapshot.archive_path);
        if !archive_path.is_file() {
            return Err(AppError::NotFound(format!(
                "Файл архива снапшота не найден: {}",
                snapshot.archive_path
            )));
        }

        let manifest = read_and_validate_manifest(&archive_path)?;
        let target_key = normalize_compare_path(target_file_path);

        let mut matched_archive_entry: Option<(String, u64)> = None;
        'outer: for entry in &manifest.entries {
            let root = Path::new(&entry.original_path);
            for file_meta in &entry.files {
                let candidate = if entry.path_type == "file" {
                    root.to_path_buf()
                } else {
                    let Ok(safe_rel) = validate_safe_relative_path(&file_meta.relative_path) else {
                        continue;
                    };
                    root.join(safe_rel)
                };

                if normalize_compare_path(&candidate) == target_key {
                    matched_archive_entry =
                        Some((file_meta.archive_path.clone(), file_meta.size_bytes));
                    break 'outer;
                }
            }
        }

        let Some((entry_name, declared_size)) = matched_archive_entry else {
            return Ok(None);
        };

        if declared_size > max_bytes {
            return Err(AppError::Validation(
                "Версия файла в снапшоте превышает лимит размера для сравнения".to_string(),
            ));
        }

        let file = File::open(&archive_path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut zip_entry = archive.by_name(&entry_name)?;
        if zip_entry.size() > max_bytes {
            return Err(AppError::Validation(
                "Версия файла в снапшоте превышает лимит размера для сравнения".to_string(),
            ));
        }

        let mut bytes = Vec::with_capacity(zip_entry.size() as usize);
        zip_entry.read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }
}

fn normalize_compare_path(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy().replace('/', "\\");
    let stripped = raw.trim().strip_prefix("\\\\?\\").unwrap_or(raw.trim());
    stripped.trim_end_matches('\\').to_lowercase()
}

fn is_norm_descendant(child: &str, parent: &str) -> bool {
    child.len() > parent.len()
        && child.starts_with(parent)
        && child.as_bytes().get(parent.len()) == Some(&b'\\')
}

fn verify_dir_writable(dir: &Path) -> AppResult<()> {
    let probe = dir.join(format!(
        ".savevault_write_probe_{}",
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mut f = File::create(&probe)?;
    f.write_all(b"ok")?;
    drop(f);
    let _ = fs::remove_file(&probe);
    Ok(())
}

fn write_state_snapshot(
    db: &Database,
    backups_dir: &Path,
    game_id: i64,
    game_name: &str,
    state: &CollectedGameState,
    tag: &str,
    note: &str,
) -> AppResult<SnapshotRecord> {
    let now = Utc::now();
    let created_at = now.timestamp();
    let timestamp_millis = now.timestamp_millis();
    let short_hash: String = state.content_hash.chars().take(8).collect();

    let game_dir = backups_dir.join(format!("game_{game_id}"));
    fs::create_dir_all(&game_dir)?;

    let mut archive_path = game_dir.join(format!("{timestamp_millis}_{short_hash}.zip"));
    let mut suffix = 1u32;
    while archive_path.exists() {
        archive_path = game_dir.join(format!("{timestamp_millis}_{short_hash}_{suffix}.zip"));
        suffix += 1;
    }

    let temp_path = game_dir.join(format!(
        "{}.tmp",
        archive_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{timestamp_millis}.zip"))
    ));

    let manifest = SnapshotArchiveManifest {
        version: ARCHIVE_FORMAT_VERSION,
        game_id,
        game_name: game_name.to_string(),
        created_at,
        content_hash: state.content_hash.clone(),
        entries: state
            .groups
            .iter()
            .filter(|g| !g.files.is_empty())
            .map(|g| SnapshotPathEntry {
                index: g.index,
                original_path: g.spec.original_path.clone(),
                path_type: g.spec.path_type.clone(),
                category: g.spec.category.clone(),
                files: g
                    .files
                    .iter()
                    .map(|f| SnapshotFileMeta {
                        relative_path: f.relative_path.clone(),
                        archive_path: f.archive_path.clone(),
                        size_bytes: f.size_bytes,
                        sha256: f.sha256.clone(),
                    })
                    .collect(),
            })
            .collect(),
    };

    let write_result = write_zip_archive(&temp_path, &manifest, &state.groups);
    if let Err(err) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&temp_path, &archive_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(AppError::Io(err));
    }

    let archive_size = fs::metadata(&archive_path)?.len();
    let clean_tag = sanitize_tag(tag);
    let clean_note = note.trim().to_string();

    let new_snapshot = NewSnapshot {
        game_id,
        archive_path: archive_path.to_string_lossy().to_string(),
        content_hash: state.content_hash.clone(),
        size_bytes: archive_size,
        file_count: state.total_file_count,
        tag: clean_tag,
        note: clean_note,
        created_at,
    };

    match db.insert_snapshot(&new_snapshot) {
        Ok(record) => Ok(record),
        Err(err) => {
            let _ = fs::remove_file(&archive_path);
            Err(err)
        }
    }
}

fn write_zip_archive(
    dest_path: &Path,
    manifest: &SnapshotArchiveManifest,
    groups: &[CollectedPathGroup],
) -> AppResult<()> {
    let file = File::create(dest_path)?;
    let mut writer = ZipWriter::new(file);

    let manifest_bytes = serde_json::to_vec_pretty(manifest)?;
    let manifest_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file(ARCHIVE_MANIFEST_NAME, manifest_opts)?;
    writer.write_all(&manifest_bytes)?;

    for group in groups {
        for item in &group.files {
            let opts = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(item.size_bytes > u32::MAX as u64);
            writer.start_file(&item.archive_path, opts)?;
            let mut src = File::open(&item.source_path)?;
            io::copy(&mut src, &mut writer)?;
        }
    }

    let mut inner = writer.finish()?;
    inner.flush()?;
    Ok(())
}

fn read_and_validate_manifest(archive_path: &Path) -> AppResult<SnapshotArchiveManifest> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;

    let manifest: SnapshotArchiveManifest = {
        let manifest_entry = archive.by_name(ARCHIVE_MANIFEST_NAME).map_err(|_| {
            AppError::Validation(
                "Архив поврежден или не содержит метаданных SaveVault".to_string(),
            )
        })?;
        serde_json::from_reader(manifest_entry)?
    };

    if manifest.version != ARCHIVE_FORMAT_VERSION {
        return Err(AppError::Validation(format!(
            "Неподдерживаемая версия формата архива: {}",
            manifest.version
        )));
    }

    let archive_names: HashSet<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();

    for entry in &manifest.entries {
        if entry.original_path.trim().is_empty() {
            return Err(AppError::Validation(
                "Пустой целевой путь в манифесте архива".to_string(),
            ));
        }
        for file_meta in &entry.files {
            validate_safe_relative_path(&file_meta.relative_path)?;
            if !archive_names.contains(&file_meta.archive_path) {
                return Err(AppError::Validation(format!(
                    "В архиве отсутствует файл: {}",
                    file_meta.archive_path
                )));
            }
        }
    }

    Ok(manifest)
}

fn extract_and_verify_to_staging(
    archive_path: &Path,
    manifest: &SnapshotArchiveManifest,
    staging_root: &Path,
) -> AppResult<u64> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut extracted_count = 0u64;

    for entry in &manifest.entries {
        let group_stage = staging_root.join(format!("p{}", entry.index));
        fs::create_dir_all(&group_stage)?;

        for file_meta in &entry.files {
            let safe_rel = validate_safe_relative_path(&file_meta.relative_path)?;
            let staged_file_path = group_stage.join(&safe_rel);
            if let Some(parent) = staged_file_path.parent() {
                fs::create_dir_all(parent)?;
            }

            let mut zip_entry = archive.by_name(&file_meta.archive_path)?;
            let mut out = File::create(&staged_file_path)?;
            let mut hasher = Sha256::new();
            let mut buf = [0u8; HASH_BUFFER_SIZE];

            loop {
                let read_n = zip_entry.read(&mut buf)?;
                if read_n == 0 {
                    break;
                }
                hasher.update(&buf[..read_n]);
                out.write_all(&buf[..read_n])?;
            }
            out.flush()?;

            let actual_hash = bytes_to_hex(&hasher.finalize());
            if actual_hash != file_meta.sha256 {
                return Err(AppError::Validation(format!(
                    "Контрольная сумма файла {} в архиве не совпадает — восстановление отменено",
                    file_meta.relative_path
                )));
            }
            extracted_count += 1;
        }
    }

    Ok(extracted_count)
}

fn apply_staged_restore(manifest: &SnapshotArchiveManifest, staging_root: &Path) -> AppResult<()> {
    for entry in &manifest.entries {
        let group_stage = staging_root.join(format!("p{}", entry.index));
        let target_root = PathBuf::from(&entry.original_path);

        if entry.path_type == "file" {
            if let Some(first_file) = entry.files.first() {
                let safe_rel = validate_safe_relative_path(&first_file.relative_path)?;
                let staged_src = group_stage.join(&safe_rel);
                if let Some(parent) = target_root.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&staged_src, &target_root)?;
            }
            continue;
        }

        fs::create_dir_all(&target_root)?;

        let expected_rel_lower: HashSet<String> = entry
            .files
            .iter()
            .map(|f| f.relative_path.to_lowercase())
            .collect();

        let mut existing_files = Vec::new();
        for walk_entry in WalkDir::new(&target_root)
            .max_depth(MAX_BACKUP_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !walk_entry.file_type().is_file() {
                continue;
            }
            if let Ok(rel) = walk_entry.path().strip_prefix(&target_root) {
                let norm = path_to_forward_slashes(rel);
                if !expected_rel_lower.contains(&norm.to_lowercase()) {
                    existing_files.push(walk_entry.path().to_path_buf());
                }
            }
        }

        for extra_file in existing_files {
            fs::remove_file(extra_file)?;
        }

        for file_meta in &entry.files {
            let safe_rel = validate_safe_relative_path(&file_meta.relative_path)?;
            let staged_src = group_stage.join(&safe_rel);
            let dest_file = target_root.join(&safe_rel);
            if let Some(parent) = dest_file.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&staged_src, &dest_file)?;
        }

        remove_empty_subdirs(&target_root);
    }

    Ok(())
}

fn remove_empty_subdirs(root: &Path) {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .min_depth(1)
        .max_depth(MAX_BACKUP_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.path().to_path_buf())
        .collect();

    dirs.sort_by(|a, b| b.components().count().cmp(&a.components().count()));

    for dir in dirs {
        if let Ok(mut iter) = fs::read_dir(&dir) {
            if iter.next().is_none() {
                let _ = fs::remove_dir(&dir);
            }
        }
    }
}

fn specs_from_records(records: &[SavePathRecord]) -> Vec<SavePathSpec> {
    let mut specs: Vec<SavePathSpec> = records
        .iter()
        .map(|r| SavePathSpec {
            db_path_id: Some(r.id),
            original_path: r.path.clone(),
            path_type: r.path_type.clone(),
            category: r.category.clone(),
        })
        .collect();
    specs.sort_by(|a, b| {
        a.original_path
            .to_lowercase()
            .cmp(&b.original_path.to_lowercase())
    });
    specs
}

fn build_pre_restore_specs(
    records: &[SavePathRecord],
    manifest_entries: &[SnapshotPathEntry],
) -> Vec<SavePathSpec> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut specs: Vec<SavePathSpec> = Vec::new();

    for r in records {
        let key = r.path.trim().to_lowercase();
        if seen.insert(key) {
            specs.push(SavePathSpec {
                db_path_id: Some(r.id),
                original_path: r.path.clone(),
                path_type: r.path_type.clone(),
                category: r.category.clone(),
            });
        }
    }

    for entry in manifest_entries {
        let key = entry.original_path.trim().to_lowercase();
        if seen.insert(key) {
            specs.push(SavePathSpec {
                db_path_id: None,
                original_path: entry.original_path.clone(),
                path_type: entry.path_type.clone(),
                category: entry.category.clone(),
            });
        }
    }

    specs.sort_by(|a, b| {
        a.original_path
            .to_lowercase()
            .cmp(&b.original_path.to_lowercase())
    });
    specs
}

fn collect_game_state(specs: &[SavePathSpec]) -> AppResult<CollectedGameState> {
    let mut groups = Vec::with_capacity(specs.len());
    let mut total_file_count = 0u64;
    let mut total_raw_size = 0u64;
    let mut composite_hasher = Sha256::new();

    for (index, spec) in specs.iter().enumerate() {
        let root = Path::new(&spec.original_path);
        let mut files = Vec::new();
        let mut group_size = 0u64;
        let mut max_modified: Option<i64> = None;
        let exists_on_disk = root.exists();

        if exists_on_disk {
            if root.is_file() {
                let file_name = root
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "file".to_string());
                let (sha256, size_bytes) = sha256_file(root)?;
                let modified = file_modified_secs(root);
                max_modified = max_opt_i64(max_modified, modified);
                group_size = group_size.saturating_add(size_bytes);
                files.push(CollectedFile {
                    source_path: root.to_path_buf(),
                    relative_path: file_name.clone(),
                    archive_path: format!("files/p{index}/{file_name}"),
                    size_bytes,
                    sha256,
                });
            } else if root.is_dir() {
                let mut discovered: Vec<(PathBuf, String)> = Vec::new();
                for entry in WalkDir::new(root)
                    .max_depth(MAX_BACKUP_DEPTH)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(Result::ok)
                {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let Ok(rel) = entry.path().strip_prefix(root) else {
                        continue;
                    };
                    let rel_str = path_to_forward_slashes(rel);
                    if rel_str.is_empty() {
                        continue;
                    }
                    discovered.push((entry.path().to_path_buf(), rel_str));
                }

                discovered.sort_by(|a, b| {
                    a.1.to_lowercase()
                        .cmp(&b.1.to_lowercase())
                        .then_with(|| a.1.cmp(&b.1))
                });

                for (source_path, relative_path) in discovered {
                    let (sha256, size_bytes) = sha256_file(&source_path)?;
                    let modified = file_modified_secs(&source_path);
                    max_modified = max_opt_i64(max_modified, modified);
                    group_size = group_size.saturating_add(size_bytes);
                    files.push(CollectedFile {
                        source_path,
                        archive_path: format!("files/p{index}/{relative_path}"),
                        relative_path,
                        size_bytes,
                        sha256,
                    });
                }
            }
        }

        let norm_orig = spec.original_path.to_lowercase();
        for f in &files {
            composite_hasher.update(index.to_le_bytes());
            composite_hasher.update(b"\0");
            composite_hasher.update(norm_orig.as_bytes());
            composite_hasher.update(b"\0");
            composite_hasher.update(f.relative_path.as_bytes());
            composite_hasher.update(b"\0");
            composite_hasher.update(f.size_bytes.to_le_bytes());
            composite_hasher.update(b"\0");
            composite_hasher.update(f.sha256.as_bytes());
            composite_hasher.update(b"\n");
        }

        total_file_count = total_file_count.saturating_add(files.len() as u64);
        total_raw_size = total_raw_size.saturating_add(group_size);

        groups.push(CollectedPathGroup {
            index,
            spec: spec.clone(),
            files,
            total_size: group_size,
            max_modified,
            exists_on_disk,
        });
    }

    let content_hash = bytes_to_hex(&composite_hasher.finalize());

    Ok(CollectedGameState {
        content_hash,
        total_file_count,
        total_raw_size,
        groups,
    })
}

fn extract_db_stat_updates(groups: &[CollectedPathGroup]) -> Vec<(i64, u64, Option<i64>, bool)> {
    groups
        .iter()
        .filter_map(|g| {
            g.spec
                .db_path_id
                .map(|id| (id, g.total_size, g.max_modified, g.exists_on_disk))
        })
        .collect()
}

fn sha256_file(path: &Path) -> AppResult<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; HASH_BUFFER_SIZE];
    let mut total = 0u64;

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }

    Ok((bytes_to_hex(&hasher.finalize()), total))
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn path_to_forward_slashes(path: &Path) -> String {
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(os) => Some(os.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    parts.join("/")
}

fn validate_safe_relative_path(relative: &str) -> AppResult<PathBuf> {
    let trimmed = relative.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Пустой относительный путь в архиве".to_string(),
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.contains(':') {
        return Err(AppError::Validation(format!(
            "Небезопасный путь в архиве: {trimmed}"
        )));
    }

    let mut clean = PathBuf::new();
    for segment in trimmed.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(AppError::Validation(format!(
                "Запрещенный переход по каталогам в архиве: {trimmed}"
            )));
        }
        clean.push(segment);
    }

    if clean.as_os_str().is_empty() {
        return Err(AppError::Validation(format!(
            "Некорректный путь в архиве: {trimmed}"
        )));
    }
    Ok(clean)
}

fn file_modified_secs(path: &Path) -> Option<i64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

fn max_opt_i64(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

fn sanitize_tag(tag: &str) -> String {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        "manual".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn format_local_timestamp(unix_secs: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix_secs, 0)
        .map(|dt| dt.with_timezone(&Local).format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_else(|| unix_secs.to_string())
}

fn is_inside_dir(candidate: &Path, root: &Path) -> bool {
    let Ok(canon_cand) = fs::canonicalize(candidate) else {
        return false;
    };
    let Ok(canon_root) = fs::canonicalize(root) else {
        return false;
    };
    canon_cand.starts_with(canon_root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ImportGameRequest, ImportPathRequest};

    fn make_temp_root(prefix: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "savevault_{prefix}_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ))
    }

    #[test]
    fn rejects_unsafe_relative_paths() {
        assert!(validate_safe_relative_path("../secret.sav").is_err());
        assert!(validate_safe_relative_path("a/../../b").is_err());
        assert!(validate_safe_relative_path("/etc/passwd").is_err());
        assert!(validate_safe_relative_path("C:\\Windows\\win.ini").is_err());
        assert!(validate_safe_relative_path("").is_err());
        assert!(validate_safe_relative_path("slot1/save.dat").is_ok());
    }

    #[test]
    fn creates_snapshot_and_skips_unchanged() {
        let root = make_temp_root("snap_dedup");
        let save_dir = root.join("saves");
        let backups_dir = root.join("backups");
        let db_path = root.join("test.db");

        assert!(fs::create_dir_all(&save_dir).is_ok());
        assert!(fs::create_dir_all(&backups_dir).is_ok());
        assert!(fs::write(save_dir.join("slot1.sav"), b"hero-level-1").is_ok());

        let db_res = Database::open(&db_path);
        assert!(db_res.is_ok());
        if let Ok(db) = db_res {
            let games = db.import_games(&[ImportGameRequest {
                name: "Dedup Game".to_string(),
                steam_appid: None,
                source: "manual".to_string(),
                total_size_bytes: 12,
                last_modified: None,
                paths: vec![ImportPathRequest {
                    path: save_dir.to_string_lossy().to_string(),
                    path_type: "directory".to_string(),
                    category: "save".to_string(),
                    size_bytes: 12,
                    last_modified: None,
                }],
            }]);
            assert!(games.is_ok());
            if let Ok(list) = games {
                let game_id = list[0].id;

                let first = BackupEngine::create_snapshot(
                    &db,
                    &backups_dir,
                    game_id,
                    "manual",
                    "Начало",
                    false,
                );
                assert!(first.is_ok());
                if let Ok(res1) = first {
                    assert!(res1.created);
                    assert!(!res1.skipped_unchanged);
                    assert!(Path::new(&res1.snapshot.archive_path).is_file());
                }

                let second = BackupEngine::create_snapshot(
                    &db,
                    &backups_dir,
                    game_id,
                    "manual",
                    "Повтор без изменений",
                    false,
                );
                assert!(second.is_ok());
                if let Ok(res2) = second {
                    assert!(!res2.created);
                    assert!(res2.skipped_unchanged);
                }

                assert!(fs::write(save_dir.join("slot1.sav"), b"hero-level-2").is_ok());
                let third = BackupEngine::create_snapshot(
                    &db,
                    &backups_dir,
                    game_id,
                    "milestone",
                    "После босса",
                    false,
                );
                assert!(third.is_ok());
                if let Ok(res3) = third {
                    assert!(res3.created);
                    assert!(!res3.skipped_unchanged);
                    assert_eq!(res3.snapshot.tag, "milestone");
                }

                let all = db.list_snapshots(game_id);
                assert_eq!(all.map(|v| v.len()).ok(), Some(2));
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn restores_snapshot_with_mandatory_pre_restore_backup() {
        let root = make_temp_root("snap_restore");
        let save_dir = root.join("saves");
        let nested = save_dir.join("sub");
        let backups_dir = root.join("backups");
        let db_path = root.join("test.db");

        assert!(fs::create_dir_all(&nested).is_ok());
        assert!(fs::create_dir_all(&backups_dir).is_ok());
        assert!(fs::write(save_dir.join("slot1.sav"), b"version-1").is_ok());
        assert!(fs::write(nested.join("profile.cfg"), b"v1-cfg").is_ok());

        let db_res = Database::open(&db_path);
        assert!(db_res.is_ok());
        if let Ok(db) = db_res {
            let imported = db.import_games(&[ImportGameRequest {
                name: "Restore Game".to_string(),
                steam_appid: None,
                source: "manual".to_string(),
                total_size_bytes: 15,
                last_modified: None,
                paths: vec![ImportPathRequest {
                    path: save_dir.to_string_lossy().to_string(),
                    path_type: "directory".to_string(),
                    category: "save".to_string(),
                    size_bytes: 15,
                    last_modified: None,
                }],
            }]);
            assert!(imported.is_ok());
            if let Ok(list) = imported {
                let game_id = list[0].id;

                let v1 = BackupEngine::create_snapshot(
                    &db,
                    &backups_dir,
                    game_id,
                    "manual",
                    "v1",
                    false,
                );
                assert!(v1.is_ok());
                if let Ok(v1_res) = v1 {
                    let v1_id = v1_res.snapshot.id;

                    assert!(fs::write(save_dir.join("slot1.sav"), b"version-2").is_ok());
                    assert!(fs::write(save_dir.join("extra_v2.sav"), b"extra").is_ok());

                    let restored =
                        BackupEngine::restore_snapshot(&db, &backups_dir, game_id, v1_id);
                    assert!(restored.is_ok());
                    if let Ok(restore_res) = restored {
                        assert!(restore_res.pre_restore_snapshot.is_some());
                        assert_eq!(restore_res.restored_file_count, 2);
                        assert_eq!(
                            fs::read(save_dir.join("slot1.sav")).ok().as_deref(),
                            Some(b"version-1".as_slice())
                        );
                        assert_eq!(
                            fs::read(nested.join("profile.cfg")).ok().as_deref(),
                            Some(b"v1-cfg".as_slice())
                        );
                        assert!(!save_dir.join("extra_v2.sav").exists());

                        if let Some(pre_snap) = restore_res.pre_restore_snapshot {
                            assert_eq!(pre_snap.tag, "pre-restore");
                            let rollback = BackupEngine::restore_snapshot(
                                &db,
                                &backups_dir,
                                game_id,
                                pre_snap.id,
                            );
                            assert!(rollback.is_ok());
                            assert_eq!(
                                fs::read(save_dir.join("slot1.sav")).ok().as_deref(),
                                Some(b"version-2".as_slice())
                            );
                            assert!(save_dir.join("extra_v2.sav").exists());
                        }
                    }
                }
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prunes_only_excess_auto_snapshots_preserving_manual() {
        let root = make_temp_root("snap_prune");
        let save_dir = root.join("saves");
        let backups_dir = root.join("backups");
        let db_path = root.join("test.db");

        assert!(fs::create_dir_all(&save_dir).is_ok());
        assert!(fs::create_dir_all(&backups_dir).is_ok());
        assert!(fs::write(save_dir.join("slot.sav"), b"v0").is_ok());

        let db_res = Database::open(&db_path);
        assert!(db_res.is_ok());
        if let Ok(db) = db_res {
            let imported = db.import_games(&[ImportGameRequest {
                name: "Prune Game".to_string(),
                steam_appid: None,
                source: "manual".to_string(),
                total_size_bytes: 2,
                last_modified: None,
                paths: vec![ImportPathRequest {
                    path: save_dir.to_string_lossy().to_string(),
                    path_type: "directory".to_string(),
                    category: "save".to_string(),
                    size_bytes: 2,
                    last_modified: None,
                }],
            }]);
            assert!(imported.is_ok());
            if let Ok(games) = imported {
                let game_id = games[0].id;
                assert!(
                    BackupEngine::create_snapshot(&db, &backups_dir, game_id, "manual", "keep", true)
                        .is_ok()
                );

                for idx in 1..=4 {
                    let payload = format!("auto-v{idx}");
                    assert!(fs::write(save_dir.join("slot.sav"), payload.as_bytes()).is_ok());
                    assert!(BackupEngine::create_snapshot(
                        &db,
                        &backups_dir,
                        game_id,
                        "auto",
                        &payload,
                        true
                    )
                    .is_ok());
                }

                let pruned = BackupEngine::prune_auto_snapshots(&db, &backups_dir, game_id, 2);
                assert_eq!(pruned.ok(), Some(2));

                let remaining = db.list_snapshots(game_id);
                assert!(remaining.is_ok());
                if let Ok(snaps) = remaining {
                    assert_eq!(snaps.len(), 3);
                    let manual_count = snaps.iter().filter(|s| s.tag == "manual").count();
                    let auto_count = snaps.iter().filter(|s| s.tag == "auto").count();
                    assert_eq!(manual_count, 1);
                    assert_eq!(auto_count, 2);

                    if let Some(auto_snap) = snaps.iter().find(|s| s.tag == "auto") {
                        assert!(db.set_snapshot_pinned(auto_snap.id, true).is_ok());
                        assert!(BackupEngine::delete_snapshot(&db, &backups_dir, auto_snap.id).is_err());

                        let pruned_after_pin =
                            BackupEngine::prune_auto_snapshots(&db, &backups_dir, game_id, 1);
                        assert_eq!(pruned_after_pin.ok(), Some(0));

                        assert!(db.set_snapshot_pinned(auto_snap.id, false).is_ok());
                        assert!(BackupEngine::delete_snapshot(&db, &backups_dir, auto_snap.id).is_ok());
                    }
                }
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_backup_archives_to_custom_folder_and_updates_db() {
        let root = make_temp_root("snap_migrate");
        let save_dir = root.join("saves");
        let default_backups = root.join("default_backups");
        let custom_backups = root.join("custom_backups");
        let db_path = root.join("test.db");

        assert!(fs::create_dir_all(&save_dir).is_ok());
        assert!(fs::create_dir_all(&default_backups).is_ok());
        assert!(fs::write(save_dir.join("data.sav"), b"hello-world").is_ok());

        let db_res = Database::open(&db_path);
        assert!(db_res.is_ok());
        if let Ok(db) = db_res {
            let imported = db.import_games(&[ImportGameRequest {
                name: "Migrate Game".to_string(),
                steam_appid: None,
                source: "manual".to_string(),
                total_size_bytes: 11,
                last_modified: None,
                paths: vec![ImportPathRequest {
                    path: save_dir.to_string_lossy().to_string(),
                    path_type: "directory".to_string(),
                    category: "save".to_string(),
                    size_bytes: 11,
                    last_modified: None,
                }],
            }]);
            assert!(imported.is_ok());
            if let Ok(games) = imported {
                let game_id = games[0].id;
                let created = BackupEngine::create_snapshot(
                    &db,
                    &default_backups,
                    game_id,
                    "manual",
                    "initial",
                    false,
                );
                assert!(created.is_ok());

                let overlap_err = BackupEngine::change_backups_dir(
                    &db,
                    &default_backups,
                    Some(&save_dir.to_string_lossy()),
                    true,
                );
                assert!(overlap_err.is_err());

                let migrated = BackupEngine::change_backups_dir(
                    &db,
                    &default_backups,
                    Some(&custom_backups.to_string_lossy()),
                    true,
                );
                assert!(migrated.is_ok());
                if let Ok(res) = migrated {
                    assert_eq!(res.moved_count, 1);
                    assert!(res.storage.is_custom_dir);
                }

                let snaps = db.list_snapshots(game_id);
                assert!(snaps.is_ok());
                if let Ok(list) = snaps {
                    assert_eq!(list.len(), 1);
                    let moved_path = PathBuf::from(&list[0].archive_path);
                    assert!(moved_path.is_file());
                    assert!(is_inside_dir(&moved_path, &custom_backups));
                }
            }
        }

        let _ = fs::remove_dir_all(&root);
    }
}
