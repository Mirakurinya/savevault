use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use glob::MatchOptions;
use walkdir::WalkDir;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use crate::error::{AppError, AppResult};
use crate::manifest::{ManifestFileEntry, ParsedManifest};
use crate::models::{
    DiscoveredGame, DiscoveredPath, ImportPathRequest, ManifestStatus, ScanProgress, ScanResult,
    ScanStats,
};

const MAX_WALK_DEPTH: usize = 10;
const MAX_FILES_PER_PATH: usize = 50_000;
const MAX_GLOB_MATCHES: usize = 64;

const IGNORED_STEAM_APPIDS: &[u64] = &[
    0, 7, 480, 760, 228980, 241100, 250820, 1070560, 1391110, 1493710, 1628350, 1826330, 1887720,
    2180100, 2348590, 2805730,
];

const HEURISTIC_BLACKLIST: &[&str] = &[
    "microsoft",
    "google",
    "nvidia",
    "nvidia corporation",
    "temp",
    "tmp",
    "intel",
    "amd",
    "ati",
    "adobe",
    "mozilla",
    "opera",
    "opera software",
    "brave",
    "bravesoftware",
    "vivaldi",
    "yandex",
    "apple",
    "apple computer",
    "oracle",
    "java",
    "sun",
    "dotnet",
    "nuget",
    "packages",
    "cache",
    "caches",
    "crashdumps",
    "d3dscache",
    "glcache",
    "nvidiacache",
    "dxgl",
    "windows",
    "system32",
    "drivers",
    "steam",
    "valve",
    "epic",
    "epicgameslauncher",
    "discord",
    "spotify",
    "telegram",
    "telegram desktop",
    "vscode",
    "code",
    "jetbrains",
    "github",
    "git",
    "python",
    "node",
    "npm",
    "pnpm",
    "yarn",
    "docker",
    "virtualbox",
    "vmware",
    "obs-studio",
    "razer",
    "logitech",
    "corsair",
    "steelseries",
    "asus",
    "msi",
    "gigabyte",
    "realtek",
    "dolby",
    "nahimic",
    "overwolf",
    "curseforge",
    "twitch",
    "dropbox",
    "onedrive",
    "icloud",
    "zoom",
    "slack",
    "teams",
    "skype",
    "whatsapp",
    "viber",
    "7-zip",
    "winrar",
    "vlc",
    "qbittorrent",
    "utorrent",
    "blender",
    "blender foundation",
    "unity",
    "unityhub",
    "unrealengine",
    "godot",
    "autodesk",
    "citrix",
    "openvpn",
    "wireguard",
    "nordvpn",
    "proton",
    "cloudflare",
    "antigravity",
    "gemini",
    "lmstudio",
    "ollama",
    "cursor",
    "claude",
    "anthropic",
    "openai",
    "edge",
    "chromium",
    "firefox",
    "chrome",
    "internet explorer",
    "windowsapps",
    "packagedcom",
    "default",
    "public",
    "all users",
    "desktop.ini",
    "logs",
    "log",
    "shadercache",
    "gpucache",
    "code cache",
    "ebwebview",
    "webview2",
    "low",
    "cryptneturlcache",
    "telemetry",
    "diagnostics",
    "updates",
    "updater",
    "installer",
    "installers",
    "setup",
    "redist",
    "directx",
    "vulkan",
    "opengl",
    "khronos",
    "mesa",
];

const JUNK_ONLY_EXTENSIONS: &[&str] = &["log", "tmp", "lock", "dmp", "pid", "etag"];

const EMULATOR_META_FILES: &[&str] = &[
    "remotecache.vdf",
    "desktop.ini",
    "thumbs.db",
    "achievements.ini",
    "achievements.json",
    "stats.ini",
    "steam_emu.ini",
    "local_save.txt",
    "account_name.txt",
    "user_steam_id.txt",
    "language.txt",
    "listen_port.txt",
    "force_language.txt",
    "items.json",
    "leaderboards.txt",
];

const EMULATOR_SAVE_SUBDIRS: &[&str] = &["remote", "local", "Saves", "SaveGames", "storage"];

const EMULATOR_SKIP_DIRS: &[&str] = &[
    "settings",
    "steam_settings",
    "config",
    "logs",
    "cache",
    "temp",
    "tmp",
];

const STEAM64_BASE: u64 = 76_561_197_960_265_728;

#[derive(Debug, Clone)]
pub struct WindowsEnv {
    pub user_profile: PathBuf,
    pub app_data: PathBuf,
    pub local_app_data: PathBuf,
    pub local_app_data_low: PathBuf,
    pub documents: PathBuf,
    pub secondary_documents: Option<PathBuf>,
    pub saved_games: PathBuf,
    pub public: PathBuf,
    pub public_documents: PathBuf,
    pub program_data: PathBuf,
    pub win_dir: PathBuf,
    pub os_user_name: String,
    pub generic_roots: HashSet<String>,
}

impl WindowsEnv {
    pub fn detect() -> Self {
        let user_profile = env::var("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\Users\\Default"));

        let app_data = read_shell_folder("AppData")
            .or_else(|| env::var("APPDATA").ok().map(PathBuf::from))
            .unwrap_or_else(|| user_profile.join("AppData").join("Roaming"));

        let local_app_data = read_shell_folder("Local AppData")
            .or_else(|| env::var("LOCALAPPDATA").ok().map(PathBuf::from))
            .unwrap_or_else(|| user_profile.join("AppData").join("Local"));

        let local_app_data_low = user_profile.join("AppData").join("LocalLow");

        let documents = read_shell_folder("Personal")
            .unwrap_or_else(|| user_profile.join("Documents"));

        let default_documents = user_profile.join("Documents");
        let secondary_documents = if !paths_equal_ci(&documents, &default_documents)
            && default_documents.exists()
        {
            Some(default_documents)
        } else {
            None
        };

        let saved_games = read_shell_folder("{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}")
            .unwrap_or_else(|| user_profile.join("Saved Games"));

        let public = env::var("PUBLIC")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\Users\\Public"));

        let public_documents = read_common_shell_folder("Common Documents")
            .unwrap_or_else(|| public.join("Documents"));

        let program_data = env::var("PROGRAMDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\ProgramData"));

        let win_dir = env::var("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("C:\\Windows"));

        let os_user_name = env::var("USERNAME").unwrap_or_default();

        let mut generic_roots = HashSet::new();
        for base in [
            user_profile.clone(),
            user_profile.join("AppData"),
            app_data.clone(),
            local_app_data.clone(),
            local_app_data_low.clone(),
            documents.clone(),
            documents.join("My Games"),
            saved_games.clone(),
            public.clone(),
            public.join("Documents"),
            public_documents.clone(),
            public_documents.join("Steam"),
            app_data.join("Steam"),
            program_data.clone(),
            program_data.join("Steam"),
            win_dir.clone(),
        ] {
            generic_roots.insert(normalize_key(&base));
        }

        if let Some(ref sec_docs) = secondary_documents {
            generic_roots.insert(normalize_key(sec_docs));
            generic_roots.insert(normalize_key(&sec_docs.join("My Games")));
        }

        for drive in ["c:", "d:", "e:", "f:", "g:", "h:"] {
            generic_roots.insert(drive.to_string());
            generic_roots.insert(format!("{drive}\\"));
            generic_roots.insert(format!("{drive}\\program files"));
            generic_roots.insert(format!("{drive}\\program files (x86)"));
            generic_roots.insert(format!("{drive}\\users"));
        }

        Self {
            user_profile,
            app_data,
            local_app_data,
            local_app_data_low,
            documents,
            secondary_documents,
            saved_games,
            public,
            public_documents,
            program_data,
            win_dir,
            os_user_name,
            generic_roots,
        }
    }

    pub fn is_generic_root(&self, path: &Path) -> bool {
        let key = normalize_key(path);
        if key.len() <= 3 {
            return true;
        }
        self.generic_roots.contains(&key)
    }

    pub fn add_generic_root(&mut self, path: &Path) {
        self.generic_roots.insert(normalize_key(path));
    }
}

#[derive(Debug, Clone)]
struct SteamInstalledApp {
    appid: u64,
    name: String,
    install_dir: String,
    install_path: PathBuf,
}

#[derive(Debug, Clone)]
struct SteamUserdataEntry {
    appid: u64,
    path: PathBuf,
}

#[derive(Debug, Default)]
struct SteamDiscovery {
    steam_root: Option<PathBuf>,
    library_roots: Vec<PathBuf>,
    installed_apps: HashMap<u64, SteamInstalledApp>,
    install_dir_paths: HashMap<String, Vec<PathBuf>>,
    userdata_entries: Vec<SteamUserdataEntry>,
    userdata_profile_dirs: Vec<PathBuf>,
}

impl SteamDiscovery {
    fn detect() -> Self {
        let mut discovery = Self::default();
        let Some(steam_root) = find_steam_install_path() else {
            return discovery;
        };

        discovery.steam_root = Some(steam_root.clone());
        discovery.library_roots = parse_steam_library_folders(&steam_root);

        for lib in &discovery.library_roots {
            let steamapps = lib.join("steamapps");
            if let Ok(entries) = fs::read_dir(&steamapps) {
                for entry in entries.flatten() {
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    let lower = file_name.to_lowercase();
                    if lower.starts_with("appmanifest_") && lower.ends_with(".acf") {
                        if let Some(app) = parse_acf_manifest(&entry.path(), &steamapps) {
                            let dir_key = app.install_dir.to_lowercase();
                            if app.install_path.exists() {
                                discovery
                                    .install_dir_paths
                                    .entry(dir_key)
                                    .or_default()
                                    .push(app.install_path.clone());
                            }
                            discovery.installed_apps.insert(app.appid, app);
                        }
                    }
                }
            }

            let common_dir = steamapps.join("common");
            if let Ok(entries) = fs::read_dir(&common_dir) {
                for entry in entries.flatten() {
                    if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        let name_key = entry.file_name().to_string_lossy().to_lowercase();
                        let path = entry.path();
                        let vec = discovery.install_dir_paths.entry(name_key).or_default();
                        if !vec.iter().any(|existing| paths_equal_ci(existing, &path)) {
                            vec.push(path);
                        }
                    }
                }
            }
        }

        let userdata_root = steam_root.join("userdata");
        if let Ok(users) = fs::read_dir(&userdata_root) {
            for user_entry in users.flatten() {
                if !user_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let user_name = user_entry.file_name().to_string_lossy().to_string();
                let Ok(account_id) = user_name.parse::<u64>() else {
                    continue;
                };
                if account_id == 0 {
                    continue;
                }
                let user_dir = user_entry.path();
                discovery.userdata_profile_dirs.push(user_dir.clone());

                if let Ok(app_dirs) = fs::read_dir(&user_dir) {
                    for app_entry in app_dirs.flatten() {
                        if !app_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            continue;
                        }
                        let app_str = app_entry.file_name().to_string_lossy().to_string();
                        let Ok(appid) = app_str.parse::<u64>() else {
                            continue;
                        };
                        if IGNORED_STEAM_APPIDS.contains(&appid) {
                            continue;
                        }
                        let app_path = app_entry.path();
                        let remote_dir = app_path.join("remote");
                        let chosen = if remote_dir.is_dir() && dir_has_meaningful_files(&remote_dir)
                        {
                            remote_dir
                        } else if dir_has_non_vdf_files(&app_path) {
                            app_path
                        } else {
                            continue;
                        };

                        discovery.userdata_entries.push(SteamUserdataEntry {
                            appid,
                            path: chosen,
                        });
                    }
                }
            }
        }

        discovery
    }
}

struct CandidatePath {
    path: PathBuf,
    category: String,
}

struct GameAccumulator {
    name: String,
    steam_appid: Option<u64>,
    source: String,
    paths: Vec<CandidatePath>,
}

pub fn run_full_scan<F>(
    manifest: &ParsedManifest,
    manifest_status: ManifestStatus,
    tracked_paths: &HashSet<String>,
    on_progress: F,
) -> ScanResult
where
    F: Fn(ScanProgress),
{
    let started = Instant::now();

    on_progress(ScanProgress {
        stage: "environment".to_string(),
        message: "Определение директорий Windows и библиотек Steam...".to_string(),
        percent: 25,
        discovered_count: 0,
    });

    let mut env = WindowsEnv::detect();
    let steam = SteamDiscovery::detect();

    if let Some(ref root) = steam.steam_root {
        env.add_generic_root(root);
        env.add_generic_root(&root.join("userdata"));
    }
    for lib in &steam.library_roots {
        env.add_generic_root(lib);
        env.add_generic_root(&lib.join("steamapps"));
        env.add_generic_root(&lib.join("steamapps").join("common"));
    }
    for profile in &steam.userdata_profile_dirs {
        env.add_generic_root(profile);
    }

    let mut games_by_key: HashMap<String, GameAccumulator> = HashMap::new();
    let mut appid_to_game_key: HashMap<u64, String> = HashMap::new();

    on_progress(ScanProgress {
        stage: "manifest".to_string(),
        message: format!(
            "Поиск сохранений по базе Ludusavi ({} игр)...",
            manifest.games.len()
        ),
        percent: 42,
        discovered_count: 0,
    });

    scan_ludusavi_manifest(
        manifest,
        &env,
        &steam,
        &mut games_by_key,
        &mut appid_to_game_key,
        &on_progress,
    );

    on_progress(ScanProgress {
        stage: "steam".to_string(),
        message: "Сопоставление Steam userdata и appmanifest_*.acf...".to_string(),
        percent: 72,
        discovered_count: games_by_key.len(),
    });

    scan_steam_userdata(
        manifest,
        &steam,
        &mut games_by_key,
        &mut appid_to_game_key,
    );

    on_progress(ScanProgress {
        stage: "emulator".to_string(),
        message: "Поиск сохранений Steam-эмуляторов (RUNE, CODEX, Goldberg, OnlineFix)...".to_string(),
        percent: 79,
        discovered_count: games_by_key.len(),
    });

    scan_steam_emulators(
        manifest,
        &mut env,
        &steam,
        &mut games_by_key,
        &mut appid_to_game_key,
    );

    on_progress(ScanProgress {
        stage: "heuristic".to_string(),
        message: "Эвристический поиск в My Games, Saved Games и AppData/LocalLow...".to_string(),
        percent: 86,
        discovered_count: games_by_key.len(),
    });

    scan_heuristics(&env, &mut games_by_key);

    on_progress(ScanProgress {
        stage: "aggregate".to_string(),
        message: "Подсчет размеров, дат изменений и сортировка...".to_string(),
        percent: 93,
        discovered_count: games_by_key.len(),
    });

    let mut discovered_games: Vec<DiscoveredGame> = Vec::new();
    let mut manifest_matches = 0usize;
    let mut steam_matches = 0usize;
    let mut emulator_matches = 0usize;
    let mut heuristic_matches = 0usize;
    let mut total_size_all = 0u64;

    for (key, acc) in games_by_key {
        let collapsed = collapse_paths(acc.paths);
        let mut measured_paths = Vec::new();
        let mut game_total_size = 0u64;
        let mut game_total_files = 0u64;
        let mut game_last_modified = 0i64;

        for cp in collapsed {
            let Some((size_bytes, file_count, last_modified)) = measure_path(&cp.path) else {
                continue;
            };
            if file_count == 0 {
                continue;
            }
            let path_type = if cp.path.is_dir() {
                "directory".to_string()
            } else {
                "file".to_string()
            };
            game_total_size = game_total_size.saturating_add(size_bytes);
            game_total_files = game_total_files.saturating_add(file_count);
            if last_modified > game_last_modified {
                game_last_modified = last_modified;
            }
            measured_paths.push(DiscoveredPath {
                path: normalize_display_path(&cp.path),
                path_type,
                category: cp.category,
                size_bytes,
                file_count,
                last_modified,
            });
        }

        if measured_paths.is_empty() {
            continue;
        }

        measured_paths.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));

        let already_tracked = measured_paths
            .iter()
            .any(|p| tracked_paths.contains(&p.path.to_lowercase()));

        match acc.source.as_str() {
            "manifest" => manifest_matches += 1,
            "steam" => steam_matches += 1,
            "emulator" => emulator_matches += 1,
            "heuristic" => heuristic_matches += 1,
            _ => {}
        }
        total_size_all = total_size_all.saturating_add(game_total_size);

        discovered_games.push(DiscoveredGame {
            id: key,
            name: acc.name,
            steam_appid: acc.steam_appid,
            source: acc.source,
            paths: measured_paths,
            total_size_bytes: game_total_size,
            total_file_count: game_total_files,
            last_modified: game_last_modified,
            already_tracked,
        });
    }

    discovered_games.sort_by(|a, b| {
        b.last_modified
            .cmp(&a.last_modified)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let duration_ms = started.elapsed().as_millis() as u64;
    let total_games = discovered_games.len();

    on_progress(ScanProgress {
        stage: "done".to_string(),
        message: format!("Сканирование завершено: найдено {total_games} игр"),
        percent: 100,
        discovered_count: total_games,
    });

    ScanResult {
        games: discovered_games,
        stats: ScanStats {
            total_games,
            manifest_matches,
            steam_matches,
            emulator_matches,
            heuristic_matches,
            total_size_bytes: total_size_all,
            duration_ms,
            steam_detected: steam.steam_root.is_some(),
            steam_libraries_count: steam.library_roots.len(),
        },
        manifest_status,
    }
}

pub fn inspect_custom_path(
    raw_path: &str,
    custom_name: Option<&str>,
    tracked_paths: &HashSet<String>,
) -> AppResult<DiscoveredGame> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("Укажите путь к папке или файлу".to_string()));
    }

    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(AppError::NotFound(format!("Путь не существует: {trimmed}")));
    }

    let display_path = normalize_display_path(&path);
    let (size_bytes, file_count, last_modified) = measure_path(&path).unwrap_or((0, 0, 0));
    let path_type = if path.is_dir() {
        "directory".to_string()
    } else {
        "file".to_string()
    };

    let inferred_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Пользовательская игра".to_string());

    let name = custom_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or(inferred_name);

    let already_tracked = tracked_paths.contains(&display_path.to_lowercase());

    Ok(DiscoveredGame {
        id: format!("manual:{}", display_path.to_lowercase()),
        name,
        steam_appid: None,
        source: "manual".to_string(),
        paths: vec![DiscoveredPath {
            path: display_path,
            path_type,
            category: "save".to_string(),
            size_bytes,
            file_count,
            last_modified,
        }],
        total_size_bytes: size_bytes,
        total_file_count: file_count,
        last_modified,
        already_tracked,
    })
}

pub fn measure_custom_path_request(raw_path: &str, category: &str) -> AppResult<ImportPathRequest> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Укажите путь к папке или файлу".to_string(),
        ));
    }

    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(AppError::NotFound(format!("Путь не существует: {trimmed}")));
    }

    let display_path = normalize_display_path(&path);
    let (size_bytes, _, last_modified) = measure_path(&path).unwrap_or((0, 0, 0));
    let path_type = if path.is_dir() {
        "directory".to_string()
    } else {
        "file".to_string()
    };

    let normalized_category = match category.trim().to_lowercase().as_str() {
        "config" => "config".to_string(),
        "mixed" => "mixed".to_string(),
        _ => "save".to_string(),
    };

    Ok(ImportPathRequest {
        path: display_path,
        path_type,
        category: normalized_category,
        size_bytes,
        last_modified: if last_modified > 0 {
            Some(last_modified)
        } else {
            None
        },
    })
}

fn scan_ludusavi_manifest<F>(
    manifest: &ParsedManifest,
    env: &WindowsEnv,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
    on_progress: &F,
) where
    F: Fn(ScanProgress),
{
    let total = manifest.games.len().max(1);
    let report_step = (total / 12).max(1000);
    let mut prefix_cache: HashMap<String, bool> = HashMap::with_capacity(4096);

    for (idx, (game_name, game)) in manifest.games.iter().enumerate() {
        if idx > 0 && idx % report_step == 0 {
            let pct = 42 + ((idx * 32) / total) as u8;
            on_progress(ScanProgress {
                stage: "manifest".to_string(),
                message: format!("Проверка базы Ludusavi: {idx} / {total}..."),
                percent: pct.min(74),
                discovered_count: games_by_key.len(),
            });
        }

        let Some(files) = &game.files else {
            continue;
        };

        let steam_id = game.steam_id();
        let install_paths = resolve_game_install_paths(steam_id, game.install_dir.as_ref(), steam);

        for (raw_pattern, opt_entry) in files {
            if let Some(entry) = opt_entry {
                if !entry.applies_to_windows() {
                    continue;
                }
            }
            let category = opt_entry
                .as_ref()
                .map(ManifestFileEntry::category)
                .unwrap_or_else(|| "save".to_string());

            let expanded_patterns = expand_manifest_pattern(raw_pattern, env, steam, &install_paths);
            for pattern in expanded_patterns {
                let matched = resolve_pattern_on_disk(&pattern, env, &mut prefix_cache);
                if matched.is_empty() {
                    continue;
                }

                let key = format!("game:{}", game_name.to_lowercase());
                if let Some(appid) = steam_id {
                    appid_to_game_key.entry(appid).or_insert_with(|| key.clone());
                }

                let acc = games_by_key.entry(key).or_insert_with(|| GameAccumulator {
                    name: game_name.clone(),
                    steam_appid: steam_id,
                    source: "manifest".to_string(),
                    paths: Vec::new(),
                });
                if acc.steam_appid.is_none() {
                    acc.steam_appid = steam_id;
                }

                for p in matched {
                    acc.paths.push(CandidatePath {
                        path: p,
                        category: category.clone(),
                    });
                }
            }
        }
    }
}

fn scan_steam_userdata(
    manifest: &ParsedManifest,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
) {
    for entry in &steam.userdata_entries {
        if let Some(existing_key) = appid_to_game_key.get(&entry.appid).cloned() {
            if let Some(acc) = games_by_key.get_mut(&existing_key) {
                acc.paths.push(CandidatePath {
                    path: entry.path.clone(),
                    category: "save".to_string(),
                });
            }
            continue;
        }

        let resolved_name = steam
            .installed_apps
            .get(&entry.appid)
            .map(|app| app.name.clone())
            .or_else(|| manifest.steam_id_to_name.get(&entry.appid).cloned())
            .unwrap_or_else(|| format!("Steam App {}", entry.appid));

        let key = format!("game:{}", resolved_name.to_lowercase());
        appid_to_game_key
            .entry(entry.appid)
            .or_insert_with(|| key.clone());

        let acc = games_by_key.entry(key).or_insert_with(|| GameAccumulator {
            name: resolved_name,
            steam_appid: Some(entry.appid),
            source: "steam".to_string(),
            paths: Vec::new(),
        });
        if acc.steam_appid.is_none() {
            acc.steam_appid = Some(entry.appid);
        }
        acc.paths.push(CandidatePath {
            path: entry.path.clone(),
            category: "save".to_string(),
        });
    }
}

fn scan_steam_emulators(
    manifest: &ParsedManifest,
    env: &mut WindowsEnv,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
) {
    let mut container_roots: Vec<PathBuf> = vec![
        env.public_documents.join("Steam"),
        env.public_documents.join("uPlay"),
        env.app_data.join("Steam"),
        env.app_data.join("uplay"),
        env.program_data.join("Steam"),
        env.documents.join("Steam"),
    ];

    let fallback_public_docs = env.public.join("Documents");
    if !paths_equal_ci(&fallback_public_docs, &env.public_documents) {
        container_roots.push(fallback_public_docs.join("Steam"));
        container_roots.push(fallback_public_docs.join("uPlay"));
    }

    if let Some(ref sec_docs) = env.secondary_documents {
        container_roots.push(sec_docs.join("Steam"));
    }

    let mut direct_roots: Vec<(String, PathBuf)> = vec![
        ("OnlineFix".to_string(), env.public_documents.join("OnlineFix")),
        ("EMPRESS".to_string(), env.public_documents.join("EMPRESS")),
        ("RUNE".to_string(), env.public_documents.join("RUNE")),
        ("CODEX".to_string(), env.public_documents.join("CODEX")),
        ("Goldberg".to_string(), env.app_data.join("Goldberg SteamEmu Saves")),
        ("GSE".to_string(), env.app_data.join("GSE Saves")),
        ("EMPRESS".to_string(), env.app_data.join("EMPRESS")),
        ("SmartSteamEmu".to_string(), env.app_data.join("SmartSteamEmu")),
        ("OnlineFix".to_string(), env.app_data.join("OnlineFix")),
        ("FLT".to_string(), env.app_data.join("FLT")),
        ("SKIDROW".to_string(), env.app_data.join("SKIDROW")),
        ("RLD!".to_string(), env.app_data.join("RLD!")),
        ("TENOKE".to_string(), env.app_data.join("TENOKE")),
        ("Chronos".to_string(), env.app_data.join("Chronos")),
        ("SKIDROW".to_string(), env.documents.join("SKIDROW")),
        ("FLT".to_string(), env.documents.join("FLT")),
        ("CPY".to_string(), env.documents.join("CPY_SAVES")),
        ("OnlineFix".to_string(), env.documents.join("OnlineFix")),
    ];

    if !paths_equal_ci(&fallback_public_docs, &env.public_documents) {
        direct_roots.push(("OnlineFix".to_string(), fallback_public_docs.join("OnlineFix")));
        direct_roots.push(("EMPRESS".to_string(), fallback_public_docs.join("EMPRESS")));
        direct_roots.push(("RUNE".to_string(), fallback_public_docs.join("RUNE")));
        direct_roots.push(("CODEX".to_string(), fallback_public_docs.join("CODEX")));
    }

    if let Some(ref sec_docs) = env.secondary_documents {
        direct_roots.push(("SKIDROW".to_string(), sec_docs.join("SKIDROW")));
        direct_roots.push(("FLT".to_string(), sec_docs.join("FLT")));
        direct_roots.push(("CPY".to_string(), sec_docs.join("CPY_SAVES")));
        direct_roots.push(("OnlineFix".to_string(), sec_docs.join("OnlineFix")));
    }

    let mut seen_roots: HashSet<String> = HashSet::new();

    for container in container_roots {
        if !container.is_dir() {
            continue;
        }
        env.add_generic_root(&container);
        let Ok(entries) = fs::read_dir(&container) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let emu_name = entry.file_name().to_string_lossy().to_string();
            let lower = emu_name.to_lowercase();
            if EMULATOR_SKIP_DIRS.contains(&lower.as_str()) {
                continue;
            }
            let emu_path = entry.path();
            if let Ok(appid) = emu_name.parse::<u64>() {
                if !IGNORED_STEAM_APPIDS.contains(&appid) && appid < STEAM64_BASE {
                    register_emulator_appid_dir(
                        appid,
                        &emu_path,
                        "Steam",
                        manifest,
                        steam,
                        games_by_key,
                        appid_to_game_key,
                    );
                    continue;
                }
            }
            let key = normalize_key(&emu_path);
            if seen_roots.insert(key) {
                env.add_generic_root(&emu_path);
                scan_emulator_root(
                    &emu_path,
                    &emu_name,
                    manifest,
                    steam,
                    games_by_key,
                    appid_to_game_key,
                );
            }
        }
    }

    for (label, root) in direct_roots {
        if !root.is_dir() {
            continue;
        }
        let key = normalize_key(&root);
        if seen_roots.insert(key) {
            env.add_generic_root(&root);
            scan_emulator_root(
                &root,
                &label,
                manifest,
                steam,
                games_by_key,
                appid_to_game_key,
            );
        }
    }
}

fn scan_emulator_root(
    root: &Path,
    emu_label: &str,
    manifest: &ParsedManifest,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        let lower = folder_name.to_lowercase();
        if EMULATOR_SKIP_DIRS.contains(&lower.as_str()) {
            continue;
        }
        let entry_path = entry.path();

        if let Ok(num) = folder_name.parse::<u64>() {
            if num >= STEAM64_BASE {
                scan_emulator_nested_appids(
                    &entry_path,
                    emu_label,
                    manifest,
                    steam,
                    games_by_key,
                    appid_to_game_key,
                );
                continue;
            }
            if IGNORED_STEAM_APPIDS.contains(&num) {
                continue;
            }
            register_emulator_appid_dir(
                num,
                &entry_path,
                emu_label,
                manifest,
                steam,
                games_by_key,
                appid_to_game_key,
            );
            continue;
        }

        if has_numeric_appid_children(&entry_path) {
            scan_emulator_nested_appids(
                &entry_path,
                emu_label,
                manifest,
                steam,
                games_by_key,
                appid_to_game_key,
            );
            continue;
        }

        if is_blacklisted_folder_name(&folder_name) {
            continue;
        }

        let save_paths = collect_emulator_app_save_paths(&entry_path);
        if save_paths.is_empty() {
            continue;
        }

        let key = format!("game:{}", folder_name.to_lowercase());
        let acc = games_by_key.entry(key).or_insert_with(|| GameAccumulator {
            name: folder_name,
            steam_appid: None,
            source: "emulator".to_string(),
            paths: Vec::new(),
        });
        for p in save_paths {
            acc.paths.push(CandidatePath {
                path: p,
                category: "save".to_string(),
            });
        }
    }
}

fn scan_emulator_nested_appids(
    parent_dir: &Path,
    emu_label: &str,
    manifest: &ParsedManifest,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
) {
    let Ok(children) = fs::read_dir(parent_dir) else {
        return;
    };
    for child in children.flatten() {
        if !child.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let child_name = child.file_name().to_string_lossy().to_string();
        let Ok(appid) = child_name.parse::<u64>() else {
            continue;
        };
        if IGNORED_STEAM_APPIDS.contains(&appid) || appid >= STEAM64_BASE {
            continue;
        }
        register_emulator_appid_dir(
            appid,
            &child.path(),
            emu_label,
            manifest,
            steam,
            games_by_key,
            appid_to_game_key,
        );
    }
}

fn has_numeric_appid_children(dir: &Path) -> bool {
    let Ok(children) = fs::read_dir(dir) else {
        return false;
    };
    for child in children.flatten() {
        if !child.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = child.file_name().to_string_lossy().to_string();
        if let Ok(n) = name.parse::<u64>() {
            if n > 0 && n < STEAM64_BASE {
                return true;
            }
        }
    }
    false
}

fn register_emulator_appid_dir(
    appid: u64,
    app_dir: &Path,
    emu_label: &str,
    manifest: &ParsedManifest,
    steam: &SteamDiscovery,
    games_by_key: &mut HashMap<String, GameAccumulator>,
    appid_to_game_key: &mut HashMap<u64, String>,
) {
    let save_paths = collect_emulator_app_save_paths(app_dir);
    if save_paths.is_empty() {
        return;
    }

    if let Some(existing_key) = appid_to_game_key.get(&appid).cloned() {
        if let Some(acc) = games_by_key.get_mut(&existing_key) {
            for p in save_paths {
                acc.paths.push(CandidatePath {
                    path: p,
                    category: "save".to_string(),
                });
            }
        }
        return;
    }

    let resolved_name = steam
        .installed_apps
        .get(&appid)
        .map(|app| app.name.clone())
        .or_else(|| manifest.steam_id_to_name.get(&appid).cloned())
        .unwrap_or_else(|| format!("Steam App {appid} ({emu_label})"));

    let key = format!("game:{}", resolved_name.to_lowercase());
    appid_to_game_key
        .entry(appid)
        .or_insert_with(|| key.clone());

    let acc = games_by_key.entry(key).or_insert_with(|| GameAccumulator {
        name: resolved_name,
        steam_appid: Some(appid),
        source: "emulator".to_string(),
        paths: Vec::new(),
    });
    if acc.steam_appid.is_none() {
        acc.steam_appid = Some(appid);
    }
    for p in save_paths {
        acc.paths.push(CandidatePath {
            path: p,
            category: "save".to_string(),
        });
    }
}

fn collect_emulator_app_save_paths(app_dir: &Path) -> Vec<PathBuf> {
    let mut preferred = Vec::new();
    if let Ok(entries) = fs::read_dir(app_dir) {
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let is_known_subdir = EMULATOR_SAVE_SUBDIRS
                .iter()
                .any(|sub| sub.eq_ignore_ascii_case(&name));
            if is_known_subdir {
                let path = entry.path();
                if dir_has_non_emulator_meta_files(&path) {
                    preferred.push(path);
                }
            }
        }
    }

    if !preferred.is_empty() {
        return preferred;
    }

    if dir_has_non_emulator_meta_files(app_dir) {
        return vec![app_dir.to_path_buf()];
    }

    Vec::new()
}

fn dir_has_non_emulator_meta_files(path: &Path) -> bool {
    let mut inspected = 0usize;
    for entry in WalkDir::new(path)
        .max_depth(8)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(rel) = entry.path().strip_prefix(path) {
            let in_skipped_subdir = rel.components().any(|c| {
                let part = c.as_os_str().to_string_lossy().to_lowercase();
                EMULATOR_SKIP_DIRS.contains(&part.as_str())
            });
            if in_skipped_subdir {
                continue;
            }
        }
        inspected += 1;
        let file_name = entry.file_name().to_string_lossy().to_lowercase();
        if EMULATOR_META_FILES.contains(&file_name.as_str()) {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !JUNK_ONLY_EXTENSIONS.contains(&ext.as_str()) {
            return true;
        }
        if inspected >= 256 {
            break;
        }
    }
    false
}

fn scan_heuristics(env: &WindowsEnv, games_by_key: &mut HashMap<String, GameAccumulator>) {
    let covered: Vec<String> = games_by_key
        .values()
        .flat_map(|g| g.paths.iter().map(|p| normalize_key(&p.path)))
        .collect();

    let mut my_games_roots = vec![env.documents.join("My Games")];
    if let Some(ref sec_docs) = env.secondary_documents {
        my_games_roots.push(sec_docs.join("My Games"));
    }

    for root in my_games_roots {
        scan_heuristic_flat_root(&root, env, &covered, games_by_key);
    }

    scan_heuristic_nested_root(&env.saved_games, env, &covered, games_by_key, false);
    scan_heuristic_nested_root(&env.local_app_data_low, env, &covered, games_by_key, true);
}

fn scan_heuristic_flat_root(
    root: &Path,
    env: &WindowsEnv,
    covered: &[String],
    games_by_key: &mut HashMap<String, GameAccumulator>,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        if is_blacklisted_folder_name(&folder_name) {
            continue;
        }
        let path = entry.path();
        if env.is_generic_root(&path) || is_path_covered(&path, covered) {
            continue;
        }
        if !dir_has_meaningful_files(&path) {
            continue;
        }

        let key = format!("game:{}", folder_name.to_lowercase());
        if games_by_key.contains_key(&key) {
            if let Some(acc) = games_by_key.get_mut(&key) {
                acc.paths.push(CandidatePath {
                    path,
                    category: "save".to_string(),
                });
            }
            continue;
        }

        games_by_key.insert(
            key,
            GameAccumulator {
                name: folder_name,
                steam_appid: None,
                source: "heuristic".to_string(),
                paths: vec![CandidatePath {
                    path,
                    category: "save".to_string(),
                }],
            },
        );
    }
}

fn scan_heuristic_nested_root(
    root: &Path,
    env: &WindowsEnv,
    covered: &[String],
    games_by_key: &mut HashMap<String, GameAccumulator>,
    prefer_studio_layout: bool,
) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let top_name = entry.file_name().to_string_lossy().to_string();
        if is_blacklisted_folder_name(&top_name) {
            continue;
        }
        let top_path = entry.path();
        if env.is_generic_root(&top_path) {
            continue;
        }

        let mut direct_files = false;
        let mut child_dirs: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(children) = fs::read_dir(&top_path) {
            for child in children.flatten() {
                if let Ok(ft) = child.file_type() {
                    if ft.is_file() {
                        let name = child.file_name().to_string_lossy().to_lowercase();
                        if name != "desktop.ini" {
                            direct_files = true;
                        }
                    } else if ft.is_dir() {
                        let cname = child.file_name().to_string_lossy().to_string();
                        if !is_blacklisted_folder_name(&cname) {
                            child_dirs.push((cname, child.path()));
                        }
                    }
                }
            }
        }

        let treat_as_studio = !direct_files && !child_dirs.is_empty() && (prefer_studio_layout || child_dirs.len() <= 8);

        if treat_as_studio {
            for (child_name, child_path) in child_dirs {
                if env.is_generic_root(&child_path) || is_path_covered(&child_path, covered) {
                    continue;
                }
                if !dir_has_meaningful_files(&child_path) {
                    continue;
                }
                let display_name = if is_generic_subfolder_name(&child_name) {
                    format!("{top_name} ({child_name})")
                } else {
                    child_name
                };
                let key = format!("game:{}", display_name.to_lowercase());
                if games_by_key.contains_key(&key) {
                    if let Some(acc) = games_by_key.get_mut(&key) {
                        acc.paths.push(CandidatePath {
                            path: child_path,
                            category: "save".to_string(),
                        });
                    }
                    continue;
                }
                games_by_key.insert(
                    key,
                    GameAccumulator {
                        name: display_name,
                        steam_appid: None,
                        source: "heuristic".to_string(),
                        paths: vec![CandidatePath {
                            path: child_path,
                            category: "save".to_string(),
                        }],
                    },
                );
            }
        } else {
            if is_path_covered(&top_path, covered) || !dir_has_meaningful_files(&top_path) {
                continue;
            }
            let key = format!("game:{}", top_name.to_lowercase());
            if games_by_key.contains_key(&key) {
                if let Some(acc) = games_by_key.get_mut(&key) {
                    acc.paths.push(CandidatePath {
                        path: top_path,
                        category: "save".to_string(),
                    });
                }
                continue;
            }
            games_by_key.insert(
                key,
                GameAccumulator {
                    name: top_name,
                    steam_appid: None,
                    source: "heuristic".to_string(),
                    paths: vec![CandidatePath {
                        path: top_path,
                        category: "save".to_string(),
                    }],
                },
            );
        }
    }
}

fn resolve_game_install_paths(
    steam_id: Option<u64>,
    install_dirs: Option<&HashMap<String, serde_yaml::Value>>,
    steam: &SteamDiscovery,
) -> Vec<PathBuf> {
    let mut results = Vec::new();
    if let Some(appid) = steam_id {
        if let Some(app) = steam.installed_apps.get(&appid) {
            if app.install_path.exists() {
                results.push(app.install_path.clone());
            }
        }
    }
    if let Some(dirs) = install_dirs {
        for dir_name in dirs.keys() {
            if let Some(found) = steam.install_dir_paths.get(&dir_name.to_lowercase()) {
                for p in found {
                    if !results.iter().any(|existing| paths_equal_ci(existing, p)) {
                        results.push(p.clone());
                    }
                }
            }
        }
    }
    results
}

fn expand_manifest_pattern(
    raw: &str,
    env: &WindowsEnv,
    steam: &SteamDiscovery,
    install_paths: &[PathBuf],
) -> Vec<String> {
    if raw.contains("<xdg")
        || raw.contains("<linux")
        || raw.contains("<mac")
        || raw.contains("<registry")
    {
        return Vec::new();
    }

    let mut candidates = vec![raw.to_string()];

    if raw.contains("<winDocuments>") {
        let primary = env.documents.to_string_lossy().to_string();
        let mut next = Vec::new();
        for c in candidates {
            next.push(c.replace("<winDocuments>", &primary));
            if let Some(ref sec) = env.secondary_documents {
                next.push(c.replace("<winDocuments>", &sec.to_string_lossy()));
            }
        }
        candidates = next;
    }

    if raw.contains("<base>") {
        if install_paths.is_empty() {
            return Vec::new();
        }
        let mut next = Vec::new();
        for c in candidates {
            for install in install_paths {
                let mut replaced = c.replace("<base>", &install.to_string_lossy());
                if let Some(game_dir) = install.file_name() {
                    replaced = replaced.replace("<game>", &game_dir.to_string_lossy());
                }
                next.push(replaced);
            }
        }
        candidates = next;
    }

    if raw.contains("<root>") {
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(ref sr) = steam.steam_root {
            roots.push(sr.clone());
        }
        for lib in &steam.library_roots {
            if !roots.iter().any(|r| paths_equal_ci(r, lib)) {
                roots.push(lib.clone());
            }
        }
        if roots.is_empty() {
            return Vec::new();
        }
        let mut next = Vec::new();
        for c in candidates {
            for root in &roots {
                next.push(c.replace("<root>", &root.to_string_lossy()));
            }
        }
        candidates = next;
    }

    let replacements = [
        ("<winAppData>", env.app_data.to_string_lossy().to_string()),
        (
            "<winLocalAppData>",
            env.local_app_data.to_string_lossy().to_string(),
        ),
        (
            "<winLocalAppDataLow>",
            env.local_app_data_low.to_string_lossy().to_string(),
        ),
        (
            "<winSavedGames>",
            env.saved_games.to_string_lossy().to_string(),
        ),
        (
            "<winUserProfile>",
            env.user_profile.to_string_lossy().to_string(),
        ),
        ("<home>", env.user_profile.to_string_lossy().to_string()),
        ("<winPublic>", env.public.to_string_lossy().to_string()),
        (
            "<winProgramData>",
            env.program_data.to_string_lossy().to_string(),
        ),
        ("<winDir>", env.win_dir.to_string_lossy().to_string()),
        ("<osUserName>", env.os_user_name.clone()),
        ("<storeUserId>", "*".to_string()),
    ];

    let mut finalized = Vec::new();
    for mut c in candidates {
        for (placeholder, value) in &replacements {
            if c.contains(placeholder) {
                c = c.replace(placeholder, value);
            }
        }
        if c.contains('<') && c.contains('>') {
            continue;
        }
        let normalized = normalize_slashes(&c);
        if !normalized.is_empty() {
            finalized.push(normalized);
        }
    }

    finalized
}

fn resolve_pattern_on_disk(
    pattern: &str,
    env: &WindowsEnv,
    prefix_cache: &mut HashMap<String, bool>,
) -> Vec<PathBuf> {
    if let Some(stripped) = pattern
        .strip_suffix("\\**")
        .or_else(|| pattern.strip_suffix("\\*"))
    {
        if !stripped.contains('*') && !stripped.contains('?') {
            let dir = PathBuf::from(stripped);
            if !env.is_generic_root(&dir) {
                let key = normalize_key(&dir);
                let exists = *prefix_cache.entry(key).or_insert_with(|| dir.is_dir());
                if exists {
                    return vec![dir];
                }
                return Vec::new();
            }
        }
    }

    let has_wildcard = pattern.contains('*') || pattern.contains('?');
    if !has_wildcard {
        let path = PathBuf::from(pattern);
        if let Some(parent) = path.parent() {
            let parent_key = normalize_key(parent);
            let parent_exists = *prefix_cache
                .entry(parent_key)
                .or_insert_with(|| parent.exists());
            if !parent_exists {
                return Vec::new();
            }
        }
        if !path.exists() {
            return Vec::new();
        }
        if path.is_dir() && env.is_generic_root(&path) {
            return Vec::new();
        }
        return vec![path];
    }

    let static_prefix = extract_static_prefix(pattern);
    if static_prefix.is_empty() {
        return Vec::new();
    }

    let prefix_key = static_prefix.to_lowercase();
    let prefix_exists = *prefix_cache
        .entry(prefix_key)
        .or_insert_with(|| Path::new(&static_prefix).exists());
    if !prefix_exists {
        return Vec::new();
    }

    let glob_pattern = prepare_glob_pattern(pattern);
    let options = MatchOptions {
        case_sensitive: false,
        require_literal_separator: false,
        require_literal_leading_dot: false,
    };

    let Ok(matches) = glob::glob_with(&glob_pattern, options) else {
        return Vec::new();
    };

    let mut directories: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    for item in matches.take(MAX_GLOB_MATCHES).flatten() {
        if item.is_dir() {
            if !env.is_generic_root(&item) {
                let key = normalize_key(&item);
                if seen_dirs.insert(key) {
                    directories.push(item);
                }
            }
        } else if item.is_file() {
            if let Some(parent) = item.parent() {
                if !env.is_generic_root(parent) && is_file_glob_leaf(pattern) {
                    let key = normalize_key(parent);
                    if seen_dirs.insert(key) {
                        directories.push(parent.to_path_buf());
                    }
                } else {
                    files.push(item);
                }
            }
        }
    }

    if !directories.is_empty() {
        let mut combined = directories;
        for f in files {
            let covered = combined
                .iter()
                .any(|d| is_descendant_ci(&f, d));
            if !covered {
                combined.push(f);
            }
        }
        return combined;
    }

    files
}

fn is_file_glob_leaf(pattern: &str) -> bool {
    let Some(last) = pattern.rsplit('\\').next() else {
        return false;
    };
    last.contains('*') || last.contains('?')
}

fn extract_static_prefix(pattern: &str) -> String {
    let wildcard_idx = pattern
        .find(['*', '?'])
        .unwrap_or(pattern.len());
    let before = &pattern[..wildcard_idx];
    if let Some(last_sep) = before.rfind('\\') {
        let prefix = &before[..last_sep];
        if prefix.ends_with(':') {
            format!("{prefix}\\")
        } else {
            prefix.to_string()
        }
    } else {
        String::new()
    }
}

fn prepare_glob_pattern(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let wildcard_idx = pattern.find(['*', '?']).unwrap_or(pattern.len());
    for (idx, ch) in pattern.char_indices() {
        if ch == '\\' {
            out.push('/');
        } else if idx < wildcard_idx && (ch == '[' || ch == ']') {
            out.push('[');
            out.push(ch);
            out.push(']');
        } else {
            out.push(ch);
        }
    }
    out
}

fn collapse_paths(paths: Vec<CandidatePath>) -> Vec<CandidatePath> {
    let mut by_key: HashMap<String, CandidatePath> = HashMap::new();
    for cp in paths {
        let key = normalize_key(&cp.path);
        by_key
            .entry(key)
            .and_modify(|existing| {
                if existing.category != cp.category {
                    existing.category = "mixed".to_string();
                }
            })
            .or_insert(cp);
    }

    let mut list: Vec<CandidatePath> = by_key.into_values().collect();
    list.sort_by_key(|cp| cp.path.to_string_lossy().len());

    let mut kept: Vec<CandidatePath> = Vec::new();
    for cp in list {
        let redundant = kept
            .iter()
            .any(|parent| parent.path.is_dir() && is_descendant_ci(&cp.path, &parent.path));
        if !redundant {
            kept.push(cp);
        }
    }
    kept
}

fn measure_path(path: &Path) -> Option<(u64, u64, i64)> {
    let meta = fs::metadata(path).ok()?;
    if meta.is_file() {
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        return Some((meta.len(), 1, modified));
    }

    if !meta.is_dir() {
        return None;
    }

    let mut total_size = 0u64;
    let mut file_count = 0u64;
    let mut max_modified = 0i64;

    for entry in WalkDir::new(path)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if file_count >= MAX_FILES_PER_PATH as u64 {
            break;
        }
        if let Ok(m) = entry.metadata() {
            total_size = total_size.saturating_add(m.len());
            file_count += 1;
            if let Ok(modified) = m.modified() {
                if let Ok(dur) = modified.duration_since(UNIX_EPOCH) {
                    let secs = dur.as_secs() as i64;
                    if secs > max_modified {
                        max_modified = secs;
                    }
                }
            }
        }
    }

    Some((total_size, file_count, max_modified))
}

fn dir_has_meaningful_files(path: &Path) -> bool {
    let mut inspected = 0usize;
    for entry in WalkDir::new(path)
        .max_depth(8)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        inspected += 1;
        let file_name = entry.file_name().to_string_lossy().to_lowercase();
        if file_name == "desktop.ini" || file_name == "thumbs.db" {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !JUNK_ONLY_EXTENSIONS.contains(&ext.as_str()) {
            return true;
        }
        if inspected >= 128 {
            break;
        }
    }
    false
}

fn dir_has_non_vdf_files(path: &Path) -> bool {
    for entry in WalkDir::new(path)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name != "remotecache.vdf" && name != "desktop.ini" {
            return true;
        }
    }
    false
}

fn find_steam_install_path() -> Option<PathBuf> {
    let reg_candidates = [
        (HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "InstallPath",
        ),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath"),
    ];

    for (hive, subkey, value_name) in reg_candidates {
        if let Ok(key) = RegKey::predef(hive).open_subkey(subkey) {
            if let Ok(raw) = key.get_value::<String, _>(value_name) {
                let normalized = PathBuf::from(normalize_slashes(&raw));
                if normalized.exists() {
                    return Some(normalized);
                }
            }
        }
    }

    let default_paths = [
        "C:\\Program Files (x86)\\Steam",
        "C:\\Program Files\\Steam",
        "D:\\Steam",
        "E:\\Steam",
        "F:\\Steam",
        "D:\\Program Files (x86)\\Steam",
    ];

    for candidate in default_paths {
        let path = PathBuf::from(candidate);
        if path.join("steamapps").exists() || path.join("userdata").exists() {
            return Some(path);
        }
    }

    None
}

fn parse_steam_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![steam_root.to_path_buf()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    let Ok(content) = fs::read_to_string(vdf_path) else {
        return roots;
    };

    for line in content.lines() {
        if let Some((key, value)) = parse_vdf_kv_line(line) {
            let is_path_key = key.eq_ignore_ascii_case("path")
                || (key.chars().all(|c| c.is_ascii_digit()) && value.contains(':'));
            if is_path_key {
                let unescaped = value.replace("\\\\", "\\");
                let candidate = PathBuf::from(normalize_slashes(&unescaped));
                if candidate.exists() && !roots.iter().any(|r| paths_equal_ci(r, &candidate)) {
                    roots.push(candidate);
                }
            }
        }
    }

    roots
}

fn parse_acf_manifest(acf_path: &Path, steamapps_dir: &Path) -> Option<SteamInstalledApp> {
    let content = fs::read_to_string(acf_path).ok()?;
    let mut appid: Option<u64> = None;
    let mut name: Option<String> = None;
    let mut install_dir: Option<String> = None;

    for line in content.lines() {
        if let Some((key, value)) = parse_vdf_kv_line(line) {
            match key.to_lowercase().as_str() {
                "appid" if appid.is_none() => {
                    appid = value.parse::<u64>().ok();
                }
                "name" if name.is_none() => {
                    name = Some(value);
                }
                "installdir" if install_dir.is_none() => {
                    install_dir = Some(value);
                }
                _ => {}
            }
        }
    }

    let appid = appid?;
    let name = name.filter(|n| !n.trim().is_empty())?;
    let install_dir = install_dir.unwrap_or_default();
    let install_path = steamapps_dir.join("common").join(&install_dir);

    Some(SteamInstalledApp {
        appid,
        name,
        install_dir,
        install_path,
    })
}

fn parse_vdf_kv_line(line: &str) -> Option<(String, String)> {
    let mut tokens = Vec::with_capacity(2);
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut token = String::new();
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    if let Some(escaped) = chars.next() {
                        token.push('\\');
                        token.push(escaped);
                    }
                } else if inner == '"' {
                    break;
                } else {
                    token.push(inner);
                }
            }
            tokens.push(token);
            if tokens.len() == 2 {
                break;
            }
        }
    }
    if tokens.len() == 2 {
        let mut iter = tokens.into_iter();
        let k = iter.next()?;
        let v = iter.next()?;
        Some((k, v))
    } else {
        None
    }
}

fn read_shell_folder(value_name: &str) -> Option<PathBuf> {
    let subkeys = [
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders",
    ];
    for subkey in subkeys {
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(subkey) {
            if let Ok(raw) = key.get_value::<String, _>(value_name) {
                let expanded = expand_env_vars(&raw);
                let normalized = normalize_slashes(&expanded);
                if !normalized.is_empty() {
                    return Some(PathBuf::from(normalized));
                }
            }
        }
    }
    None
}

fn read_common_shell_folder(value_name: &str) -> Option<PathBuf> {
    let subkeys = [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders",
    ];
    for subkey in subkeys {
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(subkey) {
            if let Ok(raw) = key.get_value::<String, _>(value_name) {
                let expanded = expand_env_vars(&raw);
                let normalized = normalize_slashes(&expanded);
                if !normalized.is_empty() {
                    return Some(PathBuf::from(normalized));
                }
            }
        }
    }
    None
}

fn expand_env_vars(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if let Ok(val) = env::var(var_name) {
                result.push_str(&val);
            } else {
                result.push('%');
                result.push_str(var_name);
                result.push('%');
            }
            rest = &after_start[end + 1..];
        } else {
            result.push('%');
            rest = after_start;
        }
    }
    result.push_str(rest);
    result
}

fn is_blacklisted_folder_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() || lower.starts_with('.') || lower.starts_with('$') {
        return true;
    }
    if HEURISTIC_BLACKLIST.contains(&lower.as_str()) {
        return true;
    }
    lower.contains("crashdump")
        || lower.contains("shadercache")
        || lower.contains("gpucache")
        || lower.ends_with("cache")
        || lower.starts_with("microsoft.")
}

fn is_generic_subfolder_name(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "save" | "saves" | "savedata" | "savegames" | "profile" | "profiles" | "config" | "default" | "game"
    )
}

fn is_path_covered(candidate: &Path, covered: &[String]) -> bool {
    let cand_key = normalize_key(candidate);
    covered.iter().any(|existing| {
        cand_key == *existing
            || is_key_descendant(&cand_key, existing)
            || is_key_descendant(existing, &cand_key)
    })
}

fn is_key_descendant(child: &str, parent: &str) -> bool {
    child.len() > parent.len()
        && child.starts_with(parent)
        && child.as_bytes().get(parent.len()) == Some(&b'\\')
}

fn is_descendant_ci(child: &Path, parent: &Path) -> bool {
    let c = normalize_key(child);
    let p = normalize_key(parent);
    is_key_descendant(&c, &p)
}

fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    normalize_key(a) == normalize_key(b)
}

fn normalize_slashes(raw: &str) -> String {
    let replaced = raw.trim().replace('/', "\\");
    let mut result = String::with_capacity(replaced.len());
    let mut prev_sep = false;
    for (idx, ch) in replaced.chars().enumerate() {
        if ch == '\\' {
            if !prev_sep || idx == 1 {
                result.push(ch);
            }
            prev_sep = true;
        } else {
            result.push(ch);
            prev_sep = false;
        }
    }
    while result.len() > 3 && result.ends_with('\\') {
        result.pop();
    }
    result
}

fn normalize_display_path(path: &Path) -> String {
    normalize_slashes(&path.to_string_lossy())
}

fn normalize_key(path: &Path) -> String {
    normalize_display_path(path).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vdf_lines_correctly() {
        let line = "\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"";
        let parsed = parse_vdf_kv_line(line);
        assert_eq!(
            parsed,
            Some(("path".to_string(), "D:\\\\SteamLibrary".to_string()))
        );
    }

    #[test]
    fn blacklist_filters_system_folders() {
        assert!(is_blacklisted_folder_name("Microsoft"));
        assert!(is_blacklisted_folder_name("NVIDIA Corporation"));
        assert!(is_blacklisted_folder_name("Temp"));
        assert!(is_blacklisted_folder_name("Google"));
        assert!(!is_blacklisted_folder_name("EldenRing"));
        assert!(!is_blacklisted_folder_name("Team Cherry"));
    }

    #[test]
    fn extracts_static_prefix_before_wildcard() {
        assert_eq!(
            extract_static_prefix("C:\\Users\\Test\\AppData\\Roaming\\EldenRing\\*\\*.sl2"),
            "C:\\Users\\Test\\AppData\\Roaming\\EldenRing"
        );
    }

    #[test]
    fn discovers_rune_emulator_saves_by_appid() {
        let root = std::env::temp_dir().join(format!(
            "savevault_rune_test_{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let save_dir = root.join("1669000").join("remote").join("Save");
        assert!(fs::create_dir_all(&save_dir).is_ok());
        assert!(fs::write(save_dir.join("campaign.asg"), b"save-data").is_ok());
        assert!(fs::write(root.join("1669000").join("achievements.ini"), b"[ach]").is_ok());

        let sample_manifest = r#"
Age of Wonders 4:
  steam:
    id: 1669000
"#;
        let parsed = ParsedManifest::parse_from_bytes(sample_manifest.as_bytes()).ok();
        assert!(parsed.is_some());
        if let Some(manifest) = parsed {
            let steam = SteamDiscovery::default();
            let mut games_by_key = HashMap::new();
            let mut appid_to_game_key = HashMap::new();
            scan_emulator_root(
                &root,
                "RUNE",
                &manifest,
                &steam,
                &mut games_by_key,
                &mut appid_to_game_key,
            );

            let key = "game:age of wonders 4";
            assert!(games_by_key.contains_key(key));
            if let Some(acc) = games_by_key.get(key) {
                assert_eq!(acc.name, "Age of Wonders 4");
                assert_eq!(acc.steam_appid, Some(1669000));
                assert_eq!(acc.source, "emulator");
                assert_eq!(acc.paths.len(), 1);
                assert!(acc.paths[0].path.ends_with("remote"));
            }
        }
        let _ = fs::remove_dir_all(&root);
    }
}
