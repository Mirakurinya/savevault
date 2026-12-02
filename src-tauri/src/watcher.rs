use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};

use crate::backup::BackupEngine;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::models::{AutoBackupEvent, WatcherStatus};

pub const DEBOUNCE_SECONDS: u64 = 5;
const TICK_INTERVAL_MS: u64 = 500;
const SUPPRESSION_TAIL_SECONDS: u64 = 2;
const MAX_RETRY_ATTEMPTS: u8 = 2;

#[derive(Debug, Clone)]
struct WatchRule {
    game_id: i64,
    game_name: String,
    match_key_lower: String,
    is_exact_file: bool,
}

#[derive(Debug, Clone)]
struct PendingBackup {
    deadline: Instant,
    retries: u8,
}

struct WatcherShared {
    rules: Vec<WatchRule>,
    pending: HashMap<i64, PendingBackup>,
    suppressed_until: HashMap<i64, Instant>,
    status: WatcherStatus,
}

pub struct SaveWatcher {
    db: Arc<Database>,
    shared: Arc<Mutex<WatcherShared>>,
    notify_watcher: Mutex<Option<RecommendedWatcher>>,
    watched_targets: Mutex<HashMap<String, PathBuf>>,
    _shutdown_tx: Mutex<Option<mpsc::Sender<()>>>,
}

impl SaveWatcher {
    pub fn start(
        app: AppHandle,
        db: Arc<Database>,
        default_backups_dir: PathBuf,
    ) -> AppResult<Arc<Self>> {
        let shared = Arc::new(Mutex::new(WatcherShared {
            rules: Vec::new(),
            pending: HashMap::new(),
            suppressed_until: HashMap::new(),
            status: WatcherStatus {
                active: false,
                watched_games_count: 0,
                watched_paths_count: 0,
                debounce_seconds: DEBOUNCE_SECONDS,
                last_error: None,
            },
        }));

        let shared_for_cb = Arc::clone(&shared);
        let watcher_result = RecommendedWatcher::new(
            move |event_res: notify::Result<Event>| {
                if let Ok(event) = event_res {
                    handle_fs_event(&shared_for_cb, &event);
                }
            },
            Config::default(),
        );

        let notify_watcher = match watcher_result {
            Ok(w) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.status.active = true;
                }
                Some(w)
            }
            Err(err) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.status.active = false;
                    guard.status.last_error =
                        Some(format!("Не удалось запустить мониторинг файлов: {err}"));
                }
                None
            }
        };

        let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();

        let db_for_worker = Arc::clone(&db);
        let shared_for_worker = Arc::clone(&shared);
        thread::spawn(move || {
            run_debounce_worker(
                app,
                db_for_worker,
                default_backups_dir,
                shared_for_worker,
                shutdown_rx,
            );
        });

        let instance = Arc::new(Self {
            db,
            shared,
            notify_watcher: Mutex::new(notify_watcher),
            watched_targets: Mutex::new(HashMap::new()),
            _shutdown_tx: Mutex::new(Some(shutdown_tx)),
        });

        let _ = instance.sync_watches();
        Ok(instance)
    }

    pub fn sync_watches(&self) -> AppResult<WatcherStatus> {
        let auto_games = self.db.list_auto_backup_games()?;

        let mut new_rules: Vec<WatchRule> = Vec::new();
        let mut desired_targets: HashMap<String, (PathBuf, bool)> = HashMap::new();
        let mut watched_game_ids: HashSet<i64> = HashSet::new();

        for game in &auto_games {
            for sp in &game.paths {
                let path = PathBuf::from(&sp.path);
                if !path.exists() {
                    continue;
                }

                let (watch_target, recursive, is_exact_file) = if path.is_file() {
                    let Some(parent) = path.parent() else {
                        continue;
                    };
                    (parent.to_path_buf(), false, true)
                } else if path.is_dir() {
                    (path.clone(), true, false)
                } else {
                    continue;
                };

                let target_key = normalize_path_key(&watch_target);
                desired_targets
                    .entry(target_key)
                    .and_modify(|(_, existing_rec)| {
                        if recursive {
                            *existing_rec = true;
                        }
                    })
                    .or_insert((watch_target.clone(), recursive));

                watched_game_ids.insert(game.id);
                new_rules.push(WatchRule {
                    game_id: game.id,
                    game_name: game.name.clone(),
                    match_key_lower: normalize_path_key(&path),
                    is_exact_file,
                });
            }
        }

        let mut last_error: Option<String> = None;
        let mut watcher_active = false;

        {
            let mut watcher_guard = self
                .notify_watcher
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;
            let mut current_targets = self
                .watched_targets
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            if let Some(watcher) = watcher_guard.as_mut() {
                watcher_active = true;

                let to_remove: Vec<(String, PathBuf)> = current_targets
                    .iter()
                    .filter(|(k, _)| !desired_targets.contains_key(*k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();

                for (key, path) in to_remove {
                    let _ = watcher.unwatch(&path);
                    current_targets.remove(&key);
                }

                for (key, (path, recursive)) in &desired_targets {
                    if current_targets.contains_key(key) {
                        continue;
                    }
                    let mode = if *recursive {
                        RecursiveMode::Recursive
                    } else {
                        RecursiveMode::NonRecursive
                    };
                    match watcher.watch(path, mode) {
                        Ok(()) => {
                            current_targets.insert(key.clone(), path.clone());
                        }
                        Err(err) => {
                            last_error = Some(format!(
                                "Не удалось отслеживать {}: {err}",
                                path.to_string_lossy()
                            ));
                        }
                    }
                }
            }
        }

        let watched_paths_count = new_rules.len();
        let watched_games_count = watched_game_ids.len();

        let status = {
            let mut guard = self
                .shared
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;
            guard.rules = new_rules;
            guard
                .pending
                .retain(|game_id, _| watched_game_ids.contains(game_id));
            guard.status = WatcherStatus {
                active: watcher_active,
                watched_games_count,
                watched_paths_count,
                debounce_seconds: DEBOUNCE_SECONDS,
                last_error: last_error.or_else(|| {
                    if watcher_active {
                        None
                    } else {
                        guard.status.last_error.clone()
                    }
                }),
            };
            guard.status.clone()
        };

        Ok(status)
    }

    pub fn status(&self) -> AppResult<WatcherStatus> {
        let guard = self
            .shared
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;
        Ok(guard.status.clone())
    }

    pub fn suppress_game(&self, game_id: i64, duration: Duration) {
        if let Ok(mut guard) = self.shared.lock() {
            guard
                .suppressed_until
                .insert(game_id, Instant::now() + duration);
            guard.pending.remove(&game_id);
        }
    }

    pub fn release_suppression(&self, game_id: i64) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.suppressed_until.insert(
                game_id,
                Instant::now() + Duration::from_secs(SUPPRESSION_TAIL_SECONDS),
            );
            guard.pending.remove(&game_id);
        }
    }
}

fn handle_fs_event(shared: &Arc<Mutex<WatcherShared>>, event: &Event) {
    if !is_relevant_event_kind(&event.kind) {
        return;
    }

    let now = Instant::now();
    let Ok(mut guard) = shared.lock() else {
        return;
    };

    let mut matched_games: HashSet<i64> = HashSet::new();

    for path in &event.paths {
        if is_ignored_temp_file(path) {
            continue;
        }
        for rule in &guard.rules {
            if matches_watch_rule(rule, path) {
                matched_games.insert(rule.game_id);
            }
        }
    }

    let deadline = now + Duration::from_secs(DEBOUNCE_SECONDS);
    for game_id in matched_games {
        if let Some(&until) = guard.suppressed_until.get(&game_id) {
            if now < until {
                continue;
            }
        }
        guard
            .pending
            .entry(game_id)
            .and_modify(|existing| {
                if deadline > existing.deadline {
                    existing.deadline = deadline;
                }
                existing.retries = 0;
            })
            .or_insert(PendingBackup {
                deadline,
                retries: 0,
            });
    }
}

fn run_debounce_worker(
    app: AppHandle,
    db: Arc<Database>,
    default_backups_dir: PathBuf,
    shared: Arc<Mutex<WatcherShared>>,
    shutdown_rx: mpsc::Receiver<()>,
) {
    loop {
        match shutdown_rx.recv_timeout(Duration::from_millis(TICK_INTERVAL_MS)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        let now = Instant::now();
        let due_jobs: Vec<(i64, String, u8)> = {
            let Ok(mut guard) = shared.lock() else {
                continue;
            };
            guard.suppressed_until.retain(|_, until| *until > now);

            let ready_ids: Vec<i64> = guard
                .pending
                .iter()
                .filter(|(game_id, job)| {
                    job.deadline <= now
                        && guard
                            .suppressed_until
                            .get(game_id)
                            .map(|until| now >= *until)
                            .unwrap_or(true)
                })
                .map(|(&game_id, _)| game_id)
                .collect();

            let mut jobs = Vec::with_capacity(ready_ids.len());
            for game_id in ready_ids {
                if let Some(job) = guard.pending.remove(&game_id) {
                    let game_name = guard
                        .rules
                        .iter()
                        .find(|r| r.game_id == game_id)
                        .map(|r| r.game_name.clone())
                        .unwrap_or_default();
                    jobs.push((game_id, game_name, job.retries));
                }
            }
            jobs
        };

        for (game_id, fallback_name, retries) in due_jobs {
            let Ok(game) = db.get_game(game_id) else {
                continue;
            };
            if !game.auto_backup {
                continue;
            }

            let settings = db.get_settings().unwrap_or_default();
            let cooldown_minutes = game
                .auto_cooldown_minutes_override
                .unwrap_or(settings.auto_backup_cooldown_minutes);
            let max_auto_snapshots = game
                .max_auto_snapshots_override
                .unwrap_or(settings.max_auto_snapshots);

            if cooldown_minutes > 0 {
                let cooldown_secs = i64::from(cooldown_minutes) * 60;
                if let Ok(Some(last_auto_ts)) = db.get_latest_auto_snapshot_time(game_id) {
                    let elapsed = Utc::now().timestamp() - last_auto_ts;
                    if elapsed >= 0 && elapsed < cooldown_secs {
                        let remaining = u64::try_from(cooldown_secs - elapsed).unwrap_or(1).max(1);
                        if let Ok(mut guard) = shared.lock() {
                            guard.pending.insert(
                                game_id,
                                PendingBackup {
                                    deadline: Instant::now() + Duration::from_secs(remaining),
                                    retries,
                                },
                            );
                        }
                        continue;
                    }
                }
            }

            let game_name = if game.name.is_empty() {
                fallback_name
            } else {
                game.name
            };

            let backups_dir = db.resolve_backups_dir(&default_backups_dir);
            match BackupEngine::create_snapshot(
                &db,
                &backups_dir,
                game_id,
                "auto",
                "Автобэкап при изменении файлов",
                false,
            ) {
                Ok(result) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.status.last_error = None;
                    }
                    if result.created {
                        let _ = BackupEngine::prune_auto_snapshots(
                            &db,
                            &backups_dir,
                            game_id,
                            max_auto_snapshots,
                        );
                        let _ = app.emit(
                            "auto-backup-created",
                            AutoBackupEvent {
                                game_id,
                                game_name,
                                snapshot: result.snapshot,
                            },
                        );
                    }
                }
                Err(AppError::Io(_)) if retries < MAX_RETRY_ATTEMPTS => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.pending.entry(game_id).or_insert(PendingBackup {
                            deadline: Instant::now() + Duration::from_secs(DEBOUNCE_SECONDS),
                            retries: retries + 1,
                        });
                    }
                }
                Err(err) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.status.last_error = Some(format!(
                            "Ошибка автобэкапа ({game_name}): {err}"
                        ));
                    }
                }
            }
        }
    }
}

fn is_relevant_event_kind(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any
    )
}

fn is_ignored_temp_file(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    name.ends_with(".savevault.tmp")
}

fn matches_watch_rule(rule: &WatchRule, event_path: &Path) -> bool {
    let event_key = normalize_path_key(event_path);
    if rule.is_exact_file {
        return event_key == rule.match_key_lower;
    }
    if event_key == rule.match_key_lower {
        return true;
    }
    event_key.len() > rule.match_key_lower.len()
        && event_key.starts_with(&rule.match_key_lower)
        && event_key.as_bytes().get(rule.match_key_lower.len()) == Some(&b'\\')
}

fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let stripped = raw.trim().strip_prefix("\\\\?\\").unwrap_or(raw.trim());
    stripped.trim_end_matches('\\').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_directory_and_single_file_rules() {
        let dir_rule = WatchRule {
            game_id: 1,
            game_name: "Game A".to_string(),
            match_key_lower: "c:\\saves\\gamea".to_string(),
            is_exact_file: false,
        };
        assert!(matches_watch_rule(
            &dir_rule,
            Path::new("C:\\Saves\\GameA\\slot1\\save.dat")
        ));
        assert!(!matches_watch_rule(
            &dir_rule,
            Path::new("C:\\Saves\\GameA2\\save.dat")
        ));

        let file_rule = WatchRule {
            game_id: 2,
            game_name: "Game B".to_string(),
            match_key_lower: "c:\\docs\\game.ini".to_string(),
            is_exact_file: true,
        };
        assert!(matches_watch_rule(
            &file_rule,
            Path::new("C:\\Docs\\game.ini")
        ));
        assert!(!matches_watch_rule(
            &file_rule,
            Path::new("C:\\Docs\\other.ini")
        ));
    }

    #[test]
    fn ignores_savevault_temp_files() {
        assert!(is_ignored_temp_file(Path::new(
            "C:\\Saves\\.settings.json.savevault.tmp"
        )));
        assert!(!is_ignored_temp_file(Path::new("C:\\Saves\\settings.json")));
    }
}
