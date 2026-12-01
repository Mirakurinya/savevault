use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

use crate::backup::BackupEngine;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::models::{
    ConfigFileContent, ConfigFileInfo, ConfigValidationResult, GameWithPaths, SaveConfigResult,
    SnapshotConfigFile,
};

const MAX_CONFIG_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CONFIG_SCAN_DEPTH: usize = 8;
const TEXT_SNIFF_BYTES: usize = 512;

pub struct ConfigEditor;

impl ConfigEditor {
    pub fn list_game_configs(db: &Database, game_id: i64) -> AppResult<Vec<ConfigFileInfo>> {
        let game = db.get_game(game_id)?;
        let mut results: Vec<ConfigFileInfo> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        for save_path in &game.paths {
            let root = Path::new(&save_path.path);
            if !root.exists() {
                continue;
            }

            if root.is_file() {
                if let Some(info) = inspect_config_candidate(root, root, &mut seen) {
                    results.push(info);
                }
                continue;
            }

            if root.is_dir() {
                for entry in WalkDir::new(root)
                    .max_depth(MAX_CONFIG_SCAN_DEPTH)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(Result::ok)
                {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    if let Some(info) = inspect_config_candidate(entry.path(), root, &mut seen) {
                        results.push(info);
                    }
                }
            }
        }

        results.sort_by(|a, b| {
            a.file_name
                .to_lowercase()
                .cmp(&b.file_name.to_lowercase())
                .then_with(|| {
                    a.relative_display
                        .to_lowercase()
                        .cmp(&b.relative_display.to_lowercase())
                })
        });

        Ok(results)
    }

    pub fn read_config_file(
        db: &Database,
        game_id: i64,
        file_path: &str,
    ) -> AppResult<ConfigFileContent> {
        let game = db.get_game(game_id)?;
        let target = ensure_file_belongs_to_game(&game, file_path)?;

        let meta = fs::metadata(&target)?;
        if meta.len() > MAX_CONFIG_FILE_BYTES {
            return Err(AppError::Validation(
                "Файл слишком велик для безопасного редактирования (лимит 2 МБ)".to_string(),
            ));
        }

        let format = detect_config_format(&target).ok_or_else(|| {
            AppError::Validation(
                "Неподдерживаемый формат файла конфигурации (поддерживаются JSON, INI, TOML, XML)"
                    .to_string(),
            )
        })?;

        let raw_bytes = fs::read(&target)?;
        if raw_bytes.contains(&0) {
            return Err(AppError::Validation(
                "Файл выглядит как бинарный и не может быть открыт в текстовом редакторе"
                    .to_string(),
            ));
        }

        let text = String::from_utf8(raw_bytes).map_err(|_| {
            AppError::Validation(
                "Файл не в кодировке UTF-8 — редактирование заблокировано для защиты данных"
                    .to_string(),
            )
        })?;

        let content = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
        let file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| file_path.to_string());

        let last_modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);

        Ok(ConfigFileContent {
            path: target.to_string_lossy().to_string(),
            file_name,
            format,
            content,
            size_bytes: meta.len(),
            last_modified,
        })
    }

    pub fn read_config_from_snapshot(
        db: &Database,
        game_id: i64,
        snapshot_id: i64,
        file_path: &str,
    ) -> AppResult<SnapshotConfigFile> {
        let game = db.get_game(game_id)?;
        let target = ensure_file_belongs_to_game(&game, file_path)?;

        let maybe_bytes = BackupEngine::read_file_bytes_from_snapshot(
            db,
            game_id,
            snapshot_id,
            &target,
            MAX_CONFIG_FILE_BYTES,
        )?;

        let Some(raw_bytes) = maybe_bytes else {
            return Ok(SnapshotConfigFile {
                snapshot_id,
                found: false,
                content: None,
                size_bytes: None,
            });
        };

        if raw_bytes.contains(&0) {
            return Err(AppError::Validation(
                "Версия файла в снапшоте является бинарной и не может быть сравнена построчно"
                    .to_string(),
            ));
        }

        let size_bytes = raw_bytes.len() as u64;
        let text = String::from_utf8(raw_bytes).map_err(|_| {
            AppError::Validation(
                "Версия файла в снапшоте не в кодировке UTF-8".to_string(),
            )
        })?;
        let content = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();

        Ok(SnapshotConfigFile {
            snapshot_id,
            found: true,
            content: Some(content),
            size_bytes: Some(size_bytes),
        })
    }

    pub fn validate_content(format: &str, content: &str) -> ConfigValidationResult {
        let clean = content.strip_prefix('\u{feff}').unwrap_or(content);
        let normalized_format = format.trim().to_lowercase();

        match normalized_format.as_str() {
            "json" => validate_json(clean),
            "toml" => validate_toml(clean),
            "xml" => validate_xml(clean),
            "ini" => validate_ini(clean),
            "cfg" => validate_cfg(clean),
            _ => ConfigValidationResult {
                valid: false,
                format: normalized_format,
                error_message: Some(
                    "Неподдерживаемый формат. Допустимы: json, ini, toml, xml, cfg.".to_string(),
                ),
                line: None,
                column: None,
            },
        }
    }

    pub fn save_config_file(
        db: &Database,
        backups_dir: &Path,
        game_id: i64,
        file_path: &str,
        content: &str,
    ) -> AppResult<SaveConfigResult> {
        let game = db.get_game(game_id)?;
        let target = ensure_file_belongs_to_game(&game, file_path)?;

        let format = detect_config_format(&target).ok_or_else(|| {
            AppError::Validation(
                "Неподдерживаемый формат файла конфигурации (поддерживаются JSON, INI, TOML, XML)"
                    .to_string(),
            )
        })?;

        let validation = Self::validate_content(&format, content);
        if !validation.valid {
            let detail = validation
                .error_message
                .unwrap_or_else(|| "Синтаксическая ошибка".to_string());
            return Err(AppError::Validation(format!(
                "Сохранение отменено из-за ошибки синтаксиса: {detail}"
            )));
        }

        let existing_bytes = fs::read(&target)?;
        let has_bom = existing_bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
        let existing_text = String::from_utf8_lossy(&existing_bytes);
        let existing_clean = existing_text
            .strip_prefix('\u{feff}')
            .unwrap_or(&existing_text);

        if existing_clean == content {
            let meta = fs::metadata(&target)?;
            let last_modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            return Ok(SaveConfigResult {
                saved: false,
                backup_snapshot: None,
                size_bytes: meta.len(),
                last_modified,
                message: "Содержимое конфига не изменилось — запись не требовалась.".to_string(),
            });
        }

        let file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "config".to_string());

        let backup_note = format!("Автобэкап перед изменением конфига {file_name}");
        let backup_res = BackupEngine::create_snapshot(
            db,
            backups_dir,
            game_id,
            "pre-config",
            &backup_note,
            true,
        )?;

        if !Path::new(&backup_res.snapshot.archive_path).is_file() {
            return Err(AppError::Other(
                "Не удалось подтвердить создание резервной копии перед сохранением конфига"
                    .to_string(),
            ));
        }

        let mut output_bytes = Vec::with_capacity(content.len() + 3);
        if has_bom {
            output_bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        output_bytes.extend_from_slice(content.as_bytes());

        write_file_safely(&target, &output_bytes)?;

        let meta = fs::metadata(&target)?;
        let last_modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);

        Ok(SaveConfigResult {
            saved: true,
            backup_snapshot: Some(backup_res.snapshot),
            size_bytes: meta.len(),
            last_modified,
            message: format!(
                "Конфиг {file_name} сохранен. Предыдущее состояние зафиксировано в бэкапе."
            ),
        })
    }
}

fn write_file_safely(target: &Path, bytes: &[u8]) -> AppResult<()> {
    let parent = target.parent().ok_or_else(|| {
        AppError::Validation("Не удалось определить родительский каталог файла".to_string())
    })?;
    let temp_name = format!(
        ".{}.savevault.tmp",
        target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "config".to_string())
    );
    let temp_path = parent.join(temp_name);

    {
        let mut temp_file = File::create(&temp_path)?;
        temp_file.write_all(bytes)?;
        temp_file.sync_all()?;
    }

    if fs::rename(&temp_path, target).is_err() {
        let _ = fs::remove_file(&temp_path);
        let mut direct = File::create(target)?;
        direct.write_all(bytes)?;
        direct.sync_all()?;
    }

    Ok(())
}

fn inspect_config_candidate(
    file_path: &Path,
    root: &Path,
    seen: &mut HashSet<String>,
) -> Option<ConfigFileInfo> {
    let format = detect_config_format(file_path)?;
    let meta = fs::metadata(file_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_FILE_BYTES {
        return None;
    }
    if !looks_like_text_file(file_path) {
        return None;
    }

    let key = file_path.to_string_lossy().to_lowercase();
    if !seen.insert(key) {
        return None;
    }

    let file_name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let relative_display = if root.is_dir() {
        file_path
            .strip_prefix(root)
            .ok()
            .map(|rel| rel.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| file_name.clone())
    } else {
        file_name.clone()
    };

    let last_modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);

    Some(ConfigFileInfo {
        path: file_path.to_string_lossy().to_string(),
        file_name,
        relative_display,
        format,
        size_bytes: meta.len(),
        last_modified,
    })
}

fn detect_config_format(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "json" => Some("json".to_string()),
        "toml" => Some("toml".to_string()),
        "xml" | "config" | "plist" => Some("xml".to_string()),
        "ini" | "inf" => Some("ini".to_string()),
        "cfg" => Some("cfg".to_string()),
        _ => None,
    }
}

fn looks_like_text_file(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut buf = [0u8; TEXT_SNIFF_BYTES];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    !buf[..n].contains(&0)
}

fn ensure_file_belongs_to_game(game: &GameWithPaths, file_path: &str) -> AppResult<PathBuf> {
    let candidate = PathBuf::from(file_path.trim());
    if !candidate.is_file() {
        return Err(AppError::NotFound(format!(
            "Файл конфигурации не найден: {file_path}"
        )));
    }

    let canon_candidate = fs::canonicalize(&candidate)?;
    let belongs = game.paths.iter().any(|sp| {
        let Ok(canon_root) = fs::canonicalize(&sp.path) else {
            return false;
        };
        canon_candidate == canon_root || canon_candidate.starts_with(&canon_root)
    });

    if !belongs {
        return Err(AppError::Validation(
            "Доступ запрещен: файл находится вне отслеживаемых путей выбранной игры".to_string(),
        ));
    }

    Ok(candidate)
}

fn validate_json(content: &str) -> ConfigValidationResult {
    match serde_json::from_str::<serde_json::Value>(content) {
        Ok(_) => ConfigValidationResult {
            valid: true,
            format: "json".to_string(),
            error_message: None,
            line: None,
            column: None,
        },
        Err(err) => ConfigValidationResult {
            valid: false,
            format: "json".to_string(),
            error_message: Some(format!("JSON: {err}")),
            line: Some(err.line()),
            column: Some(err.column()),
        },
    }
}

fn validate_toml(content: &str) -> ConfigValidationResult {
    match toml::from_str::<toml::Value>(content) {
        Ok(_) => ConfigValidationResult {
            valid: true,
            format: "toml".to_string(),
            error_message: None,
            line: None,
            column: None,
        },
        Err(err) => {
            let (line, column) = err
                .span()
                .map(|span| byte_offset_to_line_col(content, span.start))
                .map(|(l, c)| (Some(l), Some(c)))
                .unwrap_or((None, None));
            ConfigValidationResult {
                valid: false,
                format: "toml".to_string(),
                error_message: Some(format!("TOML: {}", err.message())),
                line,
                column,
            }
        }
    }
}

fn validate_xml(content: &str) -> ConfigValidationResult {
    match roxmltree::Document::parse(content) {
        Ok(_) => ConfigValidationResult {
            valid: true,
            format: "xml".to_string(),
            error_message: None,
            line: None,
            column: None,
        },
        Err(err) => {
            let pos = err.pos();
            ConfigValidationResult {
                valid: false,
                format: "xml".to_string(),
                error_message: Some(format!("XML: {err}")),
                line: Some(pos.row as usize),
                column: Some(pos.col as usize),
            }
        }
    }
}

fn validate_ini(content: &str) -> ConfigValidationResult {
    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with("//")
        {
            continue;
        }

        if let Some(after_open) = trimmed.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                return ConfigValidationResult {
                    valid: false,
                    format: "ini".to_string(),
                    error_message: Some(format!(
                        "INI (строка {line_no}): отсутствует закрывающая скобка ']' в заголовке секции"
                    )),
                    line: Some(line_no),
                    column: Some(1),
                };
            };
            let section_name = after_open[..close_idx].trim();
            if section_name.is_empty() {
                return ConfigValidationResult {
                    valid: false,
                    format: "ini".to_string(),
                    error_message: Some(format!(
                        "INI (строка {line_no}): пустое имя секции '[]'"
                    )),
                    line: Some(line_no),
                    column: Some(2),
                };
            }
            let trailing = after_open[close_idx + 1..].trim();
            if !trailing.is_empty()
                && !trailing.starts_with(';')
                && !trailing.starts_with('#')
                && !trailing.starts_with("//")
            {
                return ConfigValidationResult {
                    valid: false,
                    format: "ini".to_string(),
                    error_message: Some(format!(
                        "INI (строка {line_no}): лишние символы после закрытия секции ']'"
                    )),
                    line: Some(line_no),
                    column: Some(close_idx + 3),
                };
            }
            continue;
        }

        let Some(eq_idx) = trimmed.find('=') else {
            return ConfigValidationResult {
                valid: false,
                format: "ini".to_string(),
                error_message: Some(format!(
                    "INI (строка {line_no}): ожидается пара 'ключ = значение' или заголовок '[секция]'"
                )),
                line: Some(line_no),
                column: Some(1),
            };
        };

        let key = trimmed[..eq_idx].trim();
        if key.is_empty() {
            return ConfigValidationResult {
                valid: false,
                format: "ini".to_string(),
                error_message: Some(format!(
                    "INI (строка {line_no}): пустое имя параметра перед '='"
                )),
                line: Some(line_no),
                column: Some(1),
            };
        }
    }

    ConfigValidationResult {
        valid: true,
        format: "ini".to_string(),
        error_message: None,
        line: None,
        column: None,
    }
}

fn validate_cfg(content: &str) -> ConfigValidationResult {
    let looks_like_ini = content.lines().any(|line| {
        let t = line.trim();
        t.starts_with('[') && t.contains(']')
    });

    if looks_like_ini {
        let mut res = validate_ini(content);
        res.format = "cfg".to_string();
        return res;
    }

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
        {
            continue;
        }

        if let Some(unclosed_col) = find_unclosed_quote_column(raw_line) {
            return ConfigValidationResult {
                valid: false,
                format: "cfg".to_string(),
                error_message: Some(format!(
                    "CFG (строка {line_no}): незакрытая двойная кавычка"
                )),
                line: Some(line_no),
                column: Some(unclosed_col),
            };
        }
    }

    ConfigValidationResult {
        valid: true,
        format: "cfg".to_string(),
        error_message: None,
        line: None,
        column: None,
    }
}

fn find_unclosed_quote_column(line: &str) -> Option<usize> {
    let mut in_quotes = false;
    let mut escaped = false;
    let mut open_col = 1usize;
    let mut chars = line.chars().enumerate().peekable();

    while let Some((idx, ch)) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if !in_quotes && ch == '/' {
            if let Some((_, '/')) = chars.peek() {
                break;
            }
        }
        if ch == '"' {
            if !in_quotes {
                in_quotes = true;
                open_col = idx + 1;
            } else {
                in_quotes = false;
            }
        }
    }

    if in_quotes {
        Some(open_col)
    } else {
        None
    }
}

fn byte_offset_to_line_col(text: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map(|s| s.chars().count() + 1)
        .unwrap_or(1);
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ImportGameRequest, ImportPathRequest};
    use chrono::Utc;

    fn make_temp_root(prefix: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "savevault_cfg_{prefix}_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ))
    }

    #[test]
    fn validates_all_supported_formats() {
        assert!(ConfigEditor::validate_content("json", r#"{"fov": 90}"#).valid);
        let bad_json = ConfigEditor::validate_content("json", "{\"fov\": }");
        assert!(!bad_json.valid);
        assert_eq!(bad_json.line, Some(1));

        assert!(
            ConfigEditor::validate_content("toml", "[graphics]\nvsync = true\nfps = 144\n").valid
        );
        let bad_toml = ConfigEditor::validate_content("toml", "[graphics]\nvsync = \n");
        assert!(!bad_toml.valid);
        assert_eq!(bad_toml.line, Some(2));

        assert!(
            ConfigEditor::validate_content("xml", "<settings><audio volume=\"80\"/></settings>")
                .valid
        );
        let bad_xml = ConfigEditor::validate_content("xml", "<settings><audio></settings>");
        assert!(!bad_xml.valid);
        assert!(bad_xml.line.is_some());

        assert!(
            ConfigEditor::validate_content(
                "ini",
                "; comment\n[/Script/Engine.Settings]\nResolutionX=2560\nBindings=(X=1,Y=2)\n"
            )
            .valid
        );
        let bad_ini = ConfigEditor::validate_content("ini", "[UnclosedSection\nKey=1\n");
        assert!(!bad_ini.valid);
        assert_eq!(bad_ini.line, Some(1));

        let bad_ini_kv = ConfigEditor::validate_content("ini", "[Main]\ninvalid_line_without_eq\n");
        assert!(!bad_ini_kv.valid);
        assert_eq!(bad_ini_kv.line, Some(2));

        assert!(
            ConfigEditor::validate_content(
                "cfg",
                "// Deadlock autoexec.cfg\ncitadel_one_on_one_match 1\nsv_cheats 0\nbind \"q\" \"+ability1\"\n"
            )
            .valid
        );
        let bad_cfg = ConfigEditor::validate_content("cfg", "bind \"q\" \"+ability1\n");
        assert!(!bad_cfg.valid);
        assert_eq!(bad_cfg.line, Some(1));
    }

    #[test]
    fn saves_valid_config_with_automatic_backup_and_rejects_invalid() {
        let root = make_temp_root("save_backup");
        let save_dir = root.join("game_saves");
        let backups_dir = root.join("backups");
        let db_path = root.join("test.db");
        let cfg_path = save_dir.join("settings.json");

        assert!(fs::create_dir_all(&save_dir).is_ok());
        assert!(fs::create_dir_all(&backups_dir).is_ok());
        assert!(fs::write(&cfg_path, r#"{"quality":"medium"}"#).is_ok());

        let db_res = Database::open(&db_path);
        assert!(db_res.is_ok());
        if let Ok(db) = db_res {
            let imported = db.import_games(&[ImportGameRequest {
                name: "Config Game".to_string(),
                steam_appid: None,
                source: "manual".to_string(),
                total_size_bytes: 20,
                last_modified: None,
                paths: vec![ImportPathRequest {
                    path: save_dir.to_string_lossy().to_string(),
                    path_type: "directory".to_string(),
                    category: "mixed".to_string(),
                    size_bytes: 20,
                    last_modified: None,
                }],
            }]);
            assert!(imported.is_ok());
            if let Ok(games) = imported {
                let game_id = games[0].id;
                let listed = ConfigEditor::list_game_configs(&db, game_id);
                assert_eq!(listed.map(|v| v.len()).ok(), Some(1));

                let cfg_str = cfg_path.to_string_lossy().to_string();
                let bad_save = ConfigEditor::save_config_file(
                    &db,
                    &backups_dir,
                    game_id,
                    &cfg_str,
                    "{invalid",
                );
                assert!(bad_save.is_err());
                assert_eq!(
                    fs::read_to_string(&cfg_path).ok().as_deref(),
                    Some(r#"{"quality":"medium"}"#)
                );

                let ok_save = ConfigEditor::save_config_file(
                    &db,
                    &backups_dir,
                    game_id,
                    &cfg_str,
                    r#"{"quality":"ultra"}"#,
                );
                assert!(ok_save.is_ok());
                if let Ok(res) = ok_save {
                    assert!(res.saved);
                    assert!(res.backup_snapshot.is_some());
                    if let Some(snap) = res.backup_snapshot {
                        assert_eq!(snap.tag, "pre-config");
                        assert!(Path::new(&snap.archive_path).is_file());

                        let from_snap = ConfigEditor::read_config_from_snapshot(
                            &db,
                            game_id,
                            snap.id,
                            &cfg_str,
                        );
                        assert!(from_snap.is_ok());
                        if let Ok(snap_cfg) = from_snap {
                            assert!(snap_cfg.found);
                            assert_eq!(
                                snap_cfg.content.as_deref(),
                                Some(r#"{"quality":"medium"}"#)
                            );
                        }
                    }
                }
                assert_eq!(
                    fs::read_to_string(&cfg_path).ok().as_deref(),
                    Some(r#"{"quality":"ultra"}"#)
                );
            }
        }

        let _ = fs::remove_dir_all(&root);
    }
}
