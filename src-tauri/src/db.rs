use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::models::{
    AppSettings, GameWithPaths, ImportGameRequest, ImportPathRequest, SavePathRecord,
    SnapshotRecord,
};

pub struct NewSnapshot {
    pub game_id: i64,
    pub archive_path: String,
    pub content_hash: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub tag: String,
    pub note: String,
    pub created_at: i64,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(db_path: &Path) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS games (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                steam_appid INTEGER,
                source TEXT NOT NULL DEFAULT 'manual',
                auto_backup INTEGER NOT NULL DEFAULT 1,
                total_size_bytes INTEGER NOT NULL DEFAULT 0,
                last_modified INTEGER,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS save_paths (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                game_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                path_type TEXT NOT NULL DEFAULT 'directory',
                category TEXT NOT NULL DEFAULT 'save',
                exists_on_disk INTEGER NOT NULL DEFAULT 1,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                last_modified INTEGER,
                FOREIGN KEY (game_id) REFERENCES games(id) ON DELETE CASCADE,
                UNIQUE(game_id, path)
            );

            CREATE TABLE IF NOT EXISTS snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                game_id INTEGER NOT NULL,
                archive_path TEXT NOT NULL,
                content_hash TEXT NOT NULL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                file_count INTEGER NOT NULL DEFAULT 0,
                tag TEXT NOT NULL DEFAULT 'manual',
                note TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                FOREIGN KEY (game_id) REFERENCES games(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_games_name ON games(name);
            CREATE INDEX IF NOT EXISTS idx_save_paths_game_id ON save_paths(game_id);
            CREATE INDEX IF NOT EXISTS idx_snapshots_game_id ON snapshots(game_id);
            CREATE INDEX IF NOT EXISTS idx_snapshots_created_at ON snapshots(created_at DESC);",
        )?;

        Self::ensure_column_exists(&conn, "games", "max_auto_snapshots_override", "INTEGER")?;
        Self::ensure_column_exists(&conn, "games", "auto_cooldown_minutes_override", "INTEGER")?;
        Self::ensure_column_exists(&conn, "snapshots", "pinned", "INTEGER NOT NULL DEFAULT 0")?;

        Ok(())
    }

    fn ensure_column_exists(
        conn: &Connection,
        table: &str,
        column: &str,
        column_type: &str,
    ) -> AppResult<()> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if !existing.iter().any(|col| col.eq_ignore_ascii_case(column)) {
            conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {column_type}"),
                [],
            )?;
        }
        Ok(())
    }

    pub fn list_games(&self) -> AppResult<Vec<GameWithPaths>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare(
            "SELECT g.id, g.name, g.steam_appid, g.source, g.auto_backup,
                    g.total_size_bytes, g.last_modified, g.created_at, g.updated_at,
                    (SELECT COUNT(*) FROM snapshots s WHERE s.game_id = g.id) AS snapshot_count,
                    g.max_auto_snapshots_override, g.auto_cooldown_minutes_override
             FROM games g
             ORDER BY COALESCE(g.last_modified, 0) DESC, g.name COLLATE NOCASE ASC",
        )?;

        let mut games: Vec<GameWithPaths> = stmt
            .query_map([], |row| {
                let steam_appid: Option<i64> = row.get(2)?;
                let auto_backup: i64 = row.get(4)?;
                let total_size_bytes: i64 = row.get(5)?;
                let snapshot_count: i64 = row.get(9)?;
                let max_auto_override: Option<i64> = row.get(10)?;
                let cooldown_override: Option<i64> = row.get(11)?;
                Ok(GameWithPaths {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    steam_appid: steam_appid.and_then(|v| u64::try_from(v).ok()),
                    source: row.get(3)?,
                    auto_backup: auto_backup != 0,
                    max_auto_snapshots_override: max_auto_override
                        .and_then(|v| u32::try_from(v).ok()),
                    auto_cooldown_minutes_override: cooldown_override
                        .and_then(|v| u32::try_from(v).ok()),
                    total_size_bytes: u64::try_from(total_size_bytes).unwrap_or(0),
                    last_modified: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                    snapshot_count: u64::try_from(snapshot_count).unwrap_or(0),
                    paths: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut path_stmt = conn.prepare(
            "SELECT id, game_id, path, path_type, category, exists_on_disk, size_bytes, last_modified
             FROM save_paths
             ORDER BY id ASC",
        )?;

        let paths = path_stmt
            .query_map([], |row| {
                let exists_flag: i64 = row.get(5)?;
                let size_bytes: i64 = row.get(6)?;
                Ok(SavePathRecord {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    path: row.get(2)?,
                    path_type: row.get(3)?,
                    category: row.get(4)?,
                    exists_on_disk: exists_flag != 0,
                    size_bytes: u64::try_from(size_bytes).unwrap_or(0),
                    last_modified: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut paths_by_game: HashMap<i64, Vec<SavePathRecord>> = HashMap::new();
        for mut record in paths {
            record.exists_on_disk = Path::new(&record.path).exists();
            paths_by_game.entry(record.game_id).or_default().push(record);
        }

        for game in &mut games {
            if let Some(game_paths) = paths_by_game.remove(&game.id) {
                game.paths = game_paths;
            }
        }

        Ok(games)
    }

    pub fn import_games(&self, requests: &[ImportGameRequest]) -> AppResult<Vec<GameWithPaths>> {
        if requests.is_empty() {
            return self.list_games();
        }

        {
            let mut conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let now = Utc::now().timestamp();
            let tx = conn.transaction()?;

            for req in requests {
                let trimmed_name = req.name.trim();
                if trimmed_name.is_empty() || req.paths.is_empty() {
                    continue;
                }

                let existing_id = Self::find_existing_game_id(
                    &tx,
                    trimmed_name,
                    req.steam_appid,
                    &req.paths,
                )?;

                let game_id = if let Some(id) = existing_id {
                    tx.execute(
                        "UPDATE games
                         SET steam_appid = COALESCE(steam_appid, ?1),
                             total_size_bytes = ?2,
                             last_modified = MAX(COALESCE(last_modified, 0), COALESCE(?3, 0)),
                             updated_at = ?4
                         WHERE id = ?5",
                        params![
                            req.steam_appid.and_then(|v| i64::try_from(v).ok()),
                            i64::try_from(req.total_size_bytes).unwrap_or(i64::MAX),
                            req.last_modified,
                            now,
                            id
                        ],
                    )?;
                    id
                } else {
                    tx.execute(
                        "INSERT INTO games (name, steam_appid, source, auto_backup, total_size_bytes, last_modified, created_at, updated_at)
                         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7)",
                        params![
                            trimmed_name,
                            req.steam_appid.and_then(|v| i64::try_from(v).ok()),
                            &req.source,
                            i64::try_from(req.total_size_bytes).unwrap_or(i64::MAX),
                            req.last_modified,
                            now,
                            now
                        ],
                    )?;
                    tx.last_insert_rowid()
                };

                for p in &req.paths {
                    let normalized = p.path.trim();
                    if normalized.is_empty() {
                        continue;
                    }
                    let exists_flag = if Path::new(normalized).exists() { 1 } else { 0 };
                    tx.execute(
                        "INSERT INTO save_paths (game_id, path, path_type, category, exists_on_disk, size_bytes, last_modified)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(game_id, path) DO UPDATE SET
                             path_type = excluded.path_type,
                             category = excluded.category,
                             exists_on_disk = excluded.exists_on_disk,
                             size_bytes = excluded.size_bytes,
                             last_modified = excluded.last_modified",
                        params![
                            game_id,
                            normalized,
                            &p.path_type,
                            &p.category,
                            exists_flag,
                            i64::try_from(p.size_bytes).unwrap_or(i64::MAX),
                            p.last_modified
                        ],
                    )?;
                }

                tx.execute(
                    "UPDATE games
                     SET total_size_bytes = COALESCE((SELECT SUM(size_bytes) FROM save_paths WHERE game_id = ?1), 0),
                         last_modified = (SELECT MAX(last_modified) FROM save_paths WHERE game_id = ?1),
                         updated_at = ?2
                     WHERE id = ?1",
                    params![game_id, now],
                )?;
            }

            tx.commit()?;
        }

        self.list_games()
    }

    fn find_existing_game_id(
        conn: &Connection,
        name: &str,
        steam_appid: Option<u64>,
        paths: &[crate::models::ImportPathRequest],
    ) -> AppResult<Option<i64>> {
        if let Some(appid) = steam_appid.and_then(|v| i64::try_from(v).ok()) {
            let found: Option<i64> = conn
                .query_row(
                    "SELECT id FROM games WHERE steam_appid = ?1 LIMIT 1",
                    params![appid],
                    |row| row.get(0),
                )
                .optional()?;
            if found.is_some() {
                return Ok(found);
            }
        }

        let by_name: Option<i64> = conn
            .query_row(
                "SELECT id FROM games WHERE LOWER(name) = LOWER(?1) LIMIT 1",
                params![name],
                |row| row.get(0),
            )
            .optional()?;
        if by_name.is_some() {
            return Ok(by_name);
        }

        for p in paths {
            let by_path: Option<i64> = conn
                .query_row(
                    "SELECT game_id FROM save_paths WHERE LOWER(path) = LOWER(?1) LIMIT 1",
                    params![p.path.trim()],
                    |row| row.get(0),
                )
                .optional()?;
            if by_path.is_some() {
                return Ok(by_path);
            }
        }

        Ok(None)
    }

    pub fn delete_game(&self, game_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let affected = conn.execute("DELETE FROM games WHERE id = ?1", params![game_id])?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("Игра с ID {game_id} не найдена")));
        }
        Ok(())
    }

    pub fn set_auto_backup(&self, game_id: i64, enabled: bool) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let now = Utc::now().timestamp();
        let affected = conn.execute(
            "UPDATE games SET auto_backup = ?1, updated_at = ?2 WHERE id = ?3",
            params![if enabled { 1 } else { 0 }, now, game_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("Игра с ID {game_id} не найдена")));
        }
        Ok(())
    }

    pub fn get_tracked_paths(&self) -> AppResult<HashSet<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare("SELECT path FROM save_paths")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for row in rows {
            set.insert(row?.to_lowercase());
        }
        Ok(set)
    }

    pub fn get_game(&self, game_id: i64) -> AppResult<GameWithPaths> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut game: GameWithPaths = conn
            .query_row(
                "SELECT g.id, g.name, g.steam_appid, g.source, g.auto_backup,
                        g.total_size_bytes, g.last_modified, g.created_at, g.updated_at,
                        (SELECT COUNT(*) FROM snapshots s WHERE s.game_id = g.id) AS snapshot_count,
                        g.max_auto_snapshots_override, g.auto_cooldown_minutes_override
                 FROM games g
                 WHERE g.id = ?1",
                params![game_id],
                |row| {
                    let steam_appid: Option<i64> = row.get(2)?;
                    let auto_backup: i64 = row.get(4)?;
                    let total_size_bytes: i64 = row.get(5)?;
                    let snapshot_count: i64 = row.get(9)?;
                    let max_auto_override: Option<i64> = row.get(10)?;
                    let cooldown_override: Option<i64> = row.get(11)?;
                    Ok(GameWithPaths {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        steam_appid: steam_appid.and_then(|v| u64::try_from(v).ok()),
                        source: row.get(3)?,
                        auto_backup: auto_backup != 0,
                        max_auto_snapshots_override: max_auto_override
                            .and_then(|v| u32::try_from(v).ok()),
                        auto_cooldown_minutes_override: cooldown_override
                            .and_then(|v| u32::try_from(v).ok()),
                        total_size_bytes: u64::try_from(total_size_bytes).unwrap_or(0),
                        last_modified: row.get(6)?,
                        created_at: row.get(7)?,
                        updated_at: row.get(8)?,
                        snapshot_count: u64::try_from(snapshot_count).unwrap_or(0),
                        paths: Vec::new(),
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("Игра с ID {game_id} не найдена")))?;

        let mut path_stmt = conn.prepare(
            "SELECT id, game_id, path, path_type, category, exists_on_disk, size_bytes, last_modified
             FROM save_paths
             WHERE game_id = ?1
             ORDER BY id ASC",
        )?;

        let paths = path_stmt
            .query_map(params![game_id], |row| {
                let exists_flag: i64 = row.get(5)?;
                let size_bytes: i64 = row.get(6)?;
                Ok(SavePathRecord {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    path: row.get(2)?,
                    path_type: row.get(3)?,
                    category: row.get(4)?,
                    exists_on_disk: exists_flag != 0,
                    size_bytes: u64::try_from(size_bytes).unwrap_or(0),
                    last_modified: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        game.paths = paths
            .into_iter()
            .map(|mut rec| {
                rec.exists_on_disk = Path::new(&rec.path).exists();
                rec
            })
            .collect();

        Ok(game)
    }

    pub fn list_snapshots(&self, game_id: i64) -> AppResult<Vec<SnapshotRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare(
            "SELECT id, game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned
             FROM snapshots
             WHERE game_id = ?1
             ORDER BY pinned DESC, created_at DESC, id DESC",
        )?;

        let snapshots = stmt
            .query_map(params![game_id], Self::map_snapshot_row)?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(snapshots)
    }

    pub fn get_snapshot(&self, snapshot_id: i64) -> AppResult<SnapshotRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        conn.query_row(
            "SELECT id, game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned
             FROM snapshots
             WHERE id = ?1",
            params![snapshot_id],
            Self::map_snapshot_row,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("Снапшот с ID {snapshot_id} не найден")))
    }

    pub fn get_latest_snapshot(&self, game_id: i64) -> AppResult<Option<SnapshotRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let latest = conn
            .query_row(
                "SELECT id, game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned
                 FROM snapshots
                 WHERE game_id = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                params![game_id],
                Self::map_snapshot_row,
            )
            .optional()?;

        Ok(latest)
    }

    pub fn insert_snapshot(&self, new_snapshot: &NewSnapshot) -> AppResult<SnapshotRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        conn.execute(
            "INSERT INTO snapshots (game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
            params![
                new_snapshot.game_id,
                &new_snapshot.archive_path,
                &new_snapshot.content_hash,
                i64::try_from(new_snapshot.size_bytes).unwrap_or(i64::MAX),
                i64::try_from(new_snapshot.file_count).unwrap_or(i64::MAX),
                &new_snapshot.tag,
                &new_snapshot.note,
                new_snapshot.created_at
            ],
        )?;

        let id = conn.last_insert_rowid();
        Ok(SnapshotRecord {
            id,
            game_id: new_snapshot.game_id,
            archive_path: new_snapshot.archive_path.clone(),
            content_hash: new_snapshot.content_hash.clone(),
            size_bytes: new_snapshot.size_bytes,
            file_count: new_snapshot.file_count,
            tag: new_snapshot.tag.clone(),
            note: new_snapshot.note.clone(),
            pinned: false,
            created_at: new_snapshot.created_at,
        })
    }

    pub fn update_snapshot_metadata(
        &self,
        snapshot_id: i64,
        tag: &str,
        note: &str,
    ) -> AppResult<SnapshotRecord> {
        let clean_tag = normalize_tag(tag);
        let clean_note = note.trim().to_string();
        {
            let conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let affected = conn.execute(
                "UPDATE snapshots SET tag = ?1, note = ?2 WHERE id = ?3",
                params![&clean_tag, &clean_note, snapshot_id],
            )?;
            if affected == 0 {
                return Err(AppError::NotFound(format!(
                    "Снапшот с ID {snapshot_id} не найден"
                )));
            }
        }
        self.get_snapshot(snapshot_id)
    }

    pub fn set_snapshot_pinned(&self, snapshot_id: i64, pinned: bool) -> AppResult<SnapshotRecord> {
        {
            let conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let affected = conn.execute(
                "UPDATE snapshots SET pinned = ?1 WHERE id = ?2",
                params![if pinned { 1 } else { 0 }, snapshot_id],
            )?;
            if affected == 0 {
                return Err(AppError::NotFound(format!(
                    "Снапшот с ID {snapshot_id} не найден"
                )));
            }
        }
        self.get_snapshot(snapshot_id)
    }

    pub fn delete_snapshot(&self, snapshot_id: i64) -> AppResult<SnapshotRecord> {
        let record = self.get_snapshot(snapshot_id)?;
        if record.pinned {
            return Err(AppError::Validation(
                "Закрепленный снапшот защищен от удаления. Сначала снимите закрепление."
                    .to_string(),
            ));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        conn.execute("DELETE FROM snapshots WHERE id = ?1", params![snapshot_id])?;
        Ok(record)
    }

    pub fn refresh_game_disk_stats(
        &self,
        game_id: i64,
        path_stats: &[(i64, u64, Option<i64>, bool)],
    ) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let now = Utc::now().timestamp();
        let tx = conn.transaction()?;

        for &(path_id, size_bytes, last_modified, exists_on_disk) in path_stats {
            tx.execute(
                "UPDATE save_paths
                 SET size_bytes = ?1, last_modified = ?2, exists_on_disk = ?3
                 WHERE id = ?4",
                params![
                    i64::try_from(size_bytes).unwrap_or(i64::MAX),
                    last_modified,
                    if exists_on_disk { 1 } else { 0 },
                    path_id
                ],
            )?;
        }

        tx.execute(
            "UPDATE games
             SET total_size_bytes = COALESCE((SELECT SUM(size_bytes) FROM save_paths WHERE game_id = ?1), 0),
                 last_modified = (SELECT MAX(last_modified) FROM save_paths WHERE game_id = ?1),
                 updated_at = ?2
             WHERE id = ?1",
            params![game_id, now],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn add_custom_game(
        &self,
        name: &str,
        auto_backup: bool,
        paths: &[ImportPathRequest],
    ) -> AppResult<GameWithPaths> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(AppError::Validation("Введите название игры".to_string()));
        }
        if paths.is_empty() {
            return Err(AppError::Validation(
                "Добавьте хотя бы один путь к сохранениям или конфигам".to_string(),
            ));
        }

        let game_id = {
            let mut conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let now = Utc::now().timestamp();
            let tx = conn.transaction()?;

            tx.execute(
                "INSERT INTO games (name, steam_appid, source, auto_backup, total_size_bytes, last_modified, created_at, updated_at)
                 VALUES (?1, NULL, 'manual', ?2, 0, NULL, ?3, ?4)",
                params![trimmed_name, if auto_backup { 1 } else { 0 }, now, now],
            )?;
            let id = tx.last_insert_rowid();

            for p in paths {
                let normalized = p.path.trim();
                if normalized.is_empty() {
                    continue;
                }
                let exists_flag = if Path::new(normalized).exists() { 1 } else { 0 };
                tx.execute(
                    "INSERT INTO save_paths (game_id, path, path_type, category, exists_on_disk, size_bytes, last_modified)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(game_id, path) DO UPDATE SET
                         path_type = excluded.path_type,
                         category = excluded.category,
                         exists_on_disk = excluded.exists_on_disk,
                         size_bytes = excluded.size_bytes,
                         last_modified = excluded.last_modified",
                    params![
                        id,
                        normalized,
                        &p.path_type,
                        &p.category,
                        exists_flag,
                        i64::try_from(p.size_bytes).unwrap_or(i64::MAX),
                        p.last_modified
                    ],
                )?;
            }

            tx.execute(
                "UPDATE games
                 SET total_size_bytes = COALESCE((SELECT SUM(size_bytes) FROM save_paths WHERE game_id = ?1), 0),
                     last_modified = (SELECT MAX(last_modified) FROM save_paths WHERE game_id = ?1),
                     updated_at = ?2
                 WHERE id = ?1",
                params![id, now],
            )?;

            tx.commit()?;
            id
        };

        self.get_game(game_id)
    }

    pub fn add_save_path(
        &self,
        game_id: i64,
        path_req: &ImportPathRequest,
    ) -> AppResult<GameWithPaths> {
        let normalized = path_req.path.trim();
        if normalized.is_empty() {
            return Err(AppError::Validation("Укажите путь".to_string()));
        }

        let _ = self.get_game(game_id)?;
        {
            let mut conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let now = Utc::now().timestamp();
            let exists_flag = if Path::new(normalized).exists() { 1 } else { 0 };
            let tx = conn.transaction()?;

            tx.execute(
                "INSERT INTO save_paths (game_id, path, path_type, category, exists_on_disk, size_bytes, last_modified)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(game_id, path) DO UPDATE SET
                     path_type = excluded.path_type,
                     category = excluded.category,
                     exists_on_disk = excluded.exists_on_disk,
                     size_bytes = excluded.size_bytes,
                     last_modified = excluded.last_modified",
                params![
                    game_id,
                    normalized,
                    &path_req.path_type,
                    &path_req.category,
                    exists_flag,
                    i64::try_from(path_req.size_bytes).unwrap_or(i64::MAX),
                    path_req.last_modified
                ],
            )?;

            tx.execute(
                "UPDATE games
                 SET total_size_bytes = COALESCE((SELECT SUM(size_bytes) FROM save_paths WHERE game_id = ?1), 0),
                     last_modified = (SELECT MAX(last_modified) FROM save_paths WHERE game_id = ?1),
                     updated_at = ?2
                 WHERE id = ?1",
                params![game_id, now],
            )?;

            tx.commit()?;
        }

        self.get_game(game_id)
    }

    pub fn remove_save_path(&self, game_id: i64, path_id: i64) -> AppResult<GameWithPaths> {
        let game = self.get_game(game_id)?;
        if game.paths.len() <= 1 {
            return Err(AppError::Validation(
                "Нельзя удалить единственный путь игры — удалите игру целиком или добавьте другой путь"
                    .to_string(),
            ));
        }

        {
            let mut conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let now = Utc::now().timestamp();
            let tx = conn.transaction()?;
            let affected = tx.execute(
                "DELETE FROM save_paths WHERE id = ?1 AND game_id = ?2",
                params![path_id, game_id],
            )?;
            if affected == 0 {
                return Err(AppError::NotFound(format!(
                    "Путь с ID {path_id} не найден в этой игре"
                )));
            }

            tx.execute(
                "UPDATE games
                 SET total_size_bytes = COALESCE((SELECT SUM(size_bytes) FROM save_paths WHERE game_id = ?1), 0),
                     last_modified = (SELECT MAX(last_modified) FROM save_paths WHERE game_id = ?1),
                     updated_at = ?2
                 WHERE id = ?1",
                params![game_id, now],
            )?;

            tx.commit()?;
        }

        self.get_game(game_id)
    }

    pub fn list_auto_backup_games(&self) -> AppResult<Vec<GameWithPaths>> {
        let games = self.list_games()?;
        Ok(games.into_iter().filter(|g| g.auto_backup).collect())
    }

    pub fn get_settings(&self) -> AppResult<AppSettings> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare("SELECT key, value FROM app_settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        let mut settings = AppSettings::default();
        for pair in rows {
            let (key, val) = pair?;
            match key.as_str() {
                "max_auto_snapshots" => {
                    if let Ok(v) = val.parse::<u32>() {
                        settings.max_auto_snapshots = v;
                    }
                }
                "auto_backup_cooldown_minutes" => {
                    if let Ok(v) = val.parse::<u32>() {
                        settings.auto_backup_cooldown_minutes = v;
                    }
                }
                "minimize_to_tray" => {
                    settings.minimize_to_tray = val == "1" || val.eq_ignore_ascii_case("true");
                }
                "launch_on_startup" => {
                    settings.launch_on_startup = val == "1" || val.eq_ignore_ascii_case("true");
                }
                "start_minimized" => {
                    settings.start_minimized = val == "1" || val.eq_ignore_ascii_case("true");
                }
                "custom_backups_dir" => {
                    let trimmed = val.trim();
                    settings.custom_backups_dir = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    };
                }
                "github_update_token" => {
                    settings.github_update_token = val.trim().to_string();
                }
                _ => {}
            }
        }

        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> AppResult<AppSettings> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let tx = conn.transaction()?;
        let pairs = [
            ("max_auto_snapshots", settings.max_auto_snapshots.to_string()),
            (
                "auto_backup_cooldown_minutes",
                settings.auto_backup_cooldown_minutes.to_string(),
            ),
            (
                "minimize_to_tray",
                if settings.minimize_to_tray { "1" } else { "0" }.to_string(),
            ),
            (
                "launch_on_startup",
                if settings.launch_on_startup { "1" } else { "0" }.to_string(),
            ),
            (
                "start_minimized",
                if settings.start_minimized { "1" } else { "0" }.to_string(),
            ),
            (
                "custom_backups_dir",
                settings
                    .custom_backups_dir
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            ),
            (
                "github_update_token",
                settings.github_update_token.trim().to_string(),
            ),
        ];

        for (k, v) in pairs {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }

        tx.commit()?;
        Ok(settings.clone())
    }

    pub fn set_custom_backups_dir(&self, dir: Option<&str>) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let val = dir.unwrap_or("").trim();
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES ('custom_backups_dir', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![val],
        )?;
        Ok(())
    }

    pub fn resolve_backups_dir(&self, default_dir: &Path) -> std::path::PathBuf {
        self.get_settings()
            .ok()
            .and_then(|s| s.custom_backups_dir)
            .map(|p| std::path::PathBuf::from(p.trim()))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| default_dir.to_path_buf())
    }

    pub fn list_all_snapshots(&self) -> AppResult<Vec<SnapshotRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare(
            "SELECT id, game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned
             FROM snapshots
             ORDER BY id ASC",
        )?;

        let rows = stmt
            .query_map([], Self::map_snapshot_row)?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(rows)
    }

    pub fn update_snapshot_archive_path(
        &self,
        snapshot_id: i64,
        new_archive_path: &str,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        conn.execute(
            "UPDATE snapshots SET archive_path = ?1 WHERE id = ?2",
            params![new_archive_path, snapshot_id],
        )?;
        Ok(())
    }

    pub fn set_game_backup_policy(
        &self,
        game_id: i64,
        max_auto_snapshots_override: Option<u32>,
        auto_cooldown_minutes_override: Option<u32>,
    ) -> AppResult<GameWithPaths> {
        {
            let conn = self
                .conn
                .lock()
                .map_err(|err| AppError::Lock(err.to_string()))?;

            let now = Utc::now().timestamp();
            let affected = conn.execute(
                "UPDATE games
                 SET max_auto_snapshots_override = ?1,
                     auto_cooldown_minutes_override = ?2,
                     updated_at = ?3
                 WHERE id = ?4",
                params![
                    max_auto_snapshots_override.map(i64::from),
                    auto_cooldown_minutes_override.map(i64::from),
                    now,
                    game_id
                ],
            )?;
            if affected == 0 {
                return Err(AppError::NotFound(format!("Игра с ID {game_id} не найдена")));
            }
        }
        self.get_game(game_id)
    }

    pub fn get_latest_auto_snapshot_time(&self, game_id: i64) -> AppResult<Option<i64>> {
        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let latest: Option<i64> = conn
            .query_row(
                "SELECT created_at
                 FROM snapshots
                 WHERE game_id = ?1 AND tag = 'auto'
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()?;

        Ok(latest)
    }

    pub fn list_excess_auto_snapshots(
        &self,
        game_id: i64,
        keep_limit: u32,
    ) -> AppResult<Vec<SnapshotRecord>> {
        if keep_limit == 0 {
            return Ok(Vec::new());
        }

        let conn = self
            .conn
            .lock()
            .map_err(|err| AppError::Lock(err.to_string()))?;

        let mut stmt = conn.prepare(
            "SELECT id, game_id, archive_path, content_hash, size_bytes, file_count, tag, note, created_at, pinned
             FROM snapshots
             WHERE game_id = ?1 AND tag = 'auto' AND pinned = 0
             ORDER BY created_at DESC, id DESC
             LIMIT -1 OFFSET ?2",
        )?;

        let excess = stmt
            .query_map(params![game_id, i64::from(keep_limit)], Self::map_snapshot_row)?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(excess)
    }

    fn map_snapshot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SnapshotRecord> {
        let size_bytes: i64 = row.get(4)?;
        let file_count: i64 = row.get(5)?;
        let pinned_flag: i64 = row.get(9)?;
        Ok(SnapshotRecord {
            id: row.get(0)?,
            game_id: row.get(1)?,
            archive_path: row.get(2)?,
            content_hash: row.get(3)?,
            size_bytes: u64::try_from(size_bytes).unwrap_or(0),
            file_count: u64::try_from(file_count).unwrap_or(0),
            tag: row.get(6)?,
            note: row.get(7)?,
            pinned: pinned_flag != 0,
            created_at: row.get(8)?,
        })
    }
}

fn normalize_tag(tag: &str) -> String {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        "manual".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ImportPathRequest;

    #[test]
    fn creates_schema_and_imports_games() {
        let temp_db = std::env::temp_dir().join(format!(
            "savevault_test_{}.db",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let opened = Database::open(&temp_db);
        assert!(opened.is_ok());
        if let Ok(db) = opened {
            let req = vec![ImportGameRequest {
                name: "Test Game".to_string(),
                steam_appid: Some(12345),
                source: "manifest".to_string(),
                total_size_bytes: 2048,
                last_modified: Some(1_700_000_000),
                paths: vec![ImportPathRequest {
                    path: "C:\\Saves\\TestGame".to_string(),
                    path_type: "directory".to_string(),
                    category: "save".to_string(),
                    size_bytes: 2048,
                    last_modified: Some(1_700_000_000),
                }],
            }];
            let imported = db.import_games(&req);
            assert!(imported.is_ok());
            if let Ok(list) = imported {
                assert_eq!(list.len(), 1);
                assert_eq!(list[0].name, "Test Game");
                assert_eq!(list[0].paths.len(), 1);
                assert!(list[0].auto_backup);

                let toggled = db.set_auto_backup(list[0].id, false);
                assert!(toggled.is_ok());
                let deleted = db.delete_game(list[0].id);
                assert!(deleted.is_ok());
            }
            let after = db.list_games();
            assert!(after.map(|g| g.is_empty()).unwrap_or(false));
        }
        let _ = std::fs::remove_file(&temp_db);
    }
}
