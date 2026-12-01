use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::models::ManifestStatus;

pub const LUDUSAVI_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

const CACHE_TTL_SECONDS: i64 = 24 * 60 * 60;
const MANIFEST_FILENAME: &str = "ludusavi-manifest.yaml";
const META_FILENAME: &str = "manifest-meta.json";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ManifestConstraint {
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub store: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ManifestFileEntry {
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub when: Option<Vec<Option<ManifestConstraint>>>,
}

impl ManifestFileEntry {
    pub fn applies_to_windows(&self) -> bool {
        let Some(rules) = &self.when else {
            return true;
        };
        if rules.is_empty() {
            return true;
        }
        rules.iter().flatten().any(|rule| match &rule.os {
            None => true,
            Some(os) => os.eq_ignore_ascii_case("windows"),
        })
    }

    pub fn category(&self) -> String {
        let Some(tags) = &self.tags else {
            return "save".to_string();
        };
        let has_save = tags.iter().any(|t| t.eq_ignore_ascii_case("save"));
        let has_config = tags.iter().any(|t| t.eq_ignore_ascii_case("config"));
        match (has_save, has_config) {
            (true, true) => "mixed".to_string(),
            (false, true) => "config".to_string(),
            _ => "save".to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ManifestStoreInfo {
    #[serde(default)]
    pub id: Option<serde_yaml::Value>,
}

impl ManifestStoreInfo {
    pub fn numeric_id(&self) -> Option<u64> {
        let value = self.id.as_ref()?;
        if let Some(n) = value.as_u64() {
            return Some(n);
        }
        value.as_str().and_then(|s| s.trim().parse::<u64>().ok())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ManifestGame {
    #[serde(default)]
    pub files: Option<HashMap<String, Option<ManifestFileEntry>>>,
    #[serde(default, rename = "installDir")]
    pub install_dir: Option<HashMap<String, serde_yaml::Value>>,
    #[serde(default)]
    pub steam: Option<ManifestStoreInfo>,
    #[serde(default)]
    pub gog: Option<ManifestStoreInfo>,
    #[serde(default)]
    pub alias: Option<String>,
}

impl ManifestGame {
    pub fn steam_id(&self) -> Option<u64> {
        self.steam.as_ref().and_then(ManifestStoreInfo::numeric_id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedManifest {
    pub games: HashMap<String, ManifestGame>,
    pub steam_id_to_name: HashMap<u64, String>,
}

impl ParsedManifest {
    pub fn from_raw(games: HashMap<String, ManifestGame>) -> Self {
        let mut steam_id_to_name = HashMap::new();
        for (name, game) in &games {
            if let Some(id) = game.steam_id() {
                if game.alias.is_none() {
                    steam_id_to_name.insert(id, name.clone());
                } else {
                    steam_id_to_name.entry(id).or_insert_with(|| name.clone());
                }
            }
        }
        Self {
            games,
            steam_id_to_name,
        }
    }

    pub fn parse_from_file(path: &Path) -> AppResult<Self> {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        let raw: HashMap<String, ManifestGame> = serde_yaml::from_reader(reader)?;
        Ok(Self::from_raw(raw))
    }

    pub fn parse_from_bytes(bytes: &[u8]) -> AppResult<Self> {
        let raw: HashMap<String, ManifestGame> = serde_yaml::from_slice(bytes)?;
        Ok(Self::from_raw(raw))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestMeta {
    updated_at: i64,
    game_count: usize,
}

pub struct LoadedManifest {
    pub manifest: ParsedManifest,
    pub status: ManifestStatus,
}

pub struct ManifestCache {
    cache_dir: PathBuf,
}

impl ManifestCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir }
    }

    fn manifest_path(&self) -> PathBuf {
        self.cache_dir.join(MANIFEST_FILENAME)
    }

    fn meta_path(&self) -> PathBuf {
        self.cache_dir.join(META_FILENAME)
    }

    fn read_meta(&self) -> Option<ManifestMeta> {
        let content = fs::read_to_string(self.meta_path()).ok()?;
        serde_json::from_str(&content).ok()
    }

    fn write_meta(&self, meta: &ManifestMeta) -> AppResult<()> {
        fs::create_dir_all(&self.cache_dir)?;
        let serialized = serde_json::to_string_pretty(meta)?;
        fs::write(self.meta_path(), serialized)?;
        Ok(())
    }

    pub fn status(&self) -> ManifestStatus {
        let exists = self.manifest_path().exists();
        let meta = self.read_meta();
        match (exists, meta) {
            (true, Some(m)) => ManifestStatus {
                cached: true,
                source: "cache".to_string(),
                updated_at: Some(m.updated_at),
                game_count: m.game_count,
                warning: None,
            },
            (true, None) => ManifestStatus {
                cached: true,
                source: "cache".to_string(),
                updated_at: None,
                game_count: 0,
                warning: None,
            },
            (false, _) => ManifestStatus {
                cached: false,
                source: "none".to_string(),
                updated_at: None,
                game_count: 0,
                warning: None,
            },
        }
    }

    pub async fn load(&self, force_refresh: bool) -> AppResult<LoadedManifest> {
        fs::create_dir_all(&self.cache_dir)?;
        let manifest_path = self.manifest_path();
        let now = Utc::now().timestamp();

        if !force_refresh && manifest_path.exists() {
            if let Some(meta) = self.read_meta() {
                if now - meta.updated_at < CACHE_TTL_SECONDS {
                    let path_clone = manifest_path.clone();
                    let parsed =
                        tokio::task::spawn_blocking(move || ParsedManifest::parse_from_file(&path_clone))
                            .await
                            .map_err(|err| crate::error::AppError::Other(err.to_string()))?;

                    if let Ok(manifest) = parsed {
                        let count = manifest.games.len();
                        return Ok(LoadedManifest {
                            manifest,
                            status: ManifestStatus {
                                cached: true,
                                source: "cache".to_string(),
                                updated_at: Some(meta.updated_at),
                                game_count: count,
                                warning: None,
                            },
                        });
                    }
                }
            }
        }

        match self.download_and_cache().await {
            Ok((manifest, updated_at)) => {
                let count = manifest.games.len();
                Ok(LoadedManifest {
                    manifest,
                    status: ManifestStatus {
                        cached: true,
                        source: "network".to_string(),
                        updated_at: Some(updated_at),
                        game_count: count,
                        warning: None,
                    },
                })
            }
            Err(download_err) => {
                if manifest_path.exists() {
                    let path_clone = manifest_path.clone();
                    let fallback =
                        tokio::task::spawn_blocking(move || ParsedManifest::parse_from_file(&path_clone))
                            .await
                            .map_err(|err| crate::error::AppError::Other(err.to_string()))?;

                    if let Ok(manifest) = fallback {
                        let count = manifest.games.len();
                        let updated_at = self.read_meta().map(|m| m.updated_at);
                        return Ok(LoadedManifest {
                            manifest,
                            status: ManifestStatus {
                                cached: true,
                                source: "stale_cache".to_string(),
                                updated_at,
                                game_count: count,
                                warning: Some(format!(
                                    "Не удалось обновить манифест Ludusavi ({download_err}). Использован локальный кэш."
                                )),
                            },
                        });
                    }
                }

                Ok(LoadedManifest {
                    manifest: ParsedManifest::default(),
                    status: ManifestStatus {
                        cached: false,
                        source: "unavailable".to_string(),
                        updated_at: None,
                        game_count: 0,
                        warning: Some(format!(
                            "Манифест Ludusavi недоступен ({download_err}). Сканирование выполнено только по Steam и эвристике."
                        )),
                    },
                })
            }
        }
    }

    async fn download_and_cache(&self) -> AppResult<(ParsedManifest, i64)> {
        let client = reqwest::Client::builder()
            .user_agent("SaveVault/0.1.0")
            .timeout(Duration::from_secs(45))
            .build()?;

        let response = client
            .get(LUDUSAVI_MANIFEST_URL)
            .send()
            .await?
            .error_for_status()?;

        let bytes = response.bytes().await?.to_vec();
        let bytes_for_parse = bytes.clone();
        let parsed = tokio::task::spawn_blocking(move || {
            ParsedManifest::parse_from_bytes(&bytes_for_parse)
        })
        .await
        .map_err(|err| crate::error::AppError::Other(err.to_string()))??;

        let temp_path = self.cache_dir.join(format!("{MANIFEST_FILENAME}.tmp"));
        fs::write(&temp_path, &bytes)?;
        fs::rename(&temp_path, self.manifest_path())?;

        let updated_at = Utc::now().timestamp();
        let meta = ManifestMeta {
            updated_at,
            game_count: parsed.games.len(),
        };
        let _ = self.write_meta(&meta);

        Ok((parsed, updated_at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ludusavi_entries() {
        let sample = r#"
Elden Ring:
  files:
    "<winAppData>/EldenRing/<storeUserId>":
      tags:
        - save
      when:
        - os: windows
  installDir:
    ELDEN RING: {}
  steam:
    id: 1245620
Hollow Knight:
  files:
    "<winUserProfile>/AppData/LocalLow/Team Cherry/Hollow Knight":
      tags:
        - save
        - config
    "<xdgConfig>/unity3d/Team Cherry/Hollow Knight":
      when:
        - os: linux
"#;
        let parsed = ParsedManifest::parse_from_bytes(sample.as_bytes()).ok();
        assert!(parsed.is_some());
        if let Some(manifest) = parsed {
            assert_eq!(manifest.games.len(), 2);
            assert_eq!(
                manifest.steam_id_to_name.get(&1245620).map(String::as_str),
                Some("Elden Ring")
            );
            if let Some(hk) = manifest.games.get("Hollow Knight") {
                if let Some(files) = &hk.files {
                    let linux_entry = files
                        .get("<xdgConfig>/unity3d/Team Cherry/Hollow Knight")
                        .and_then(|v| v.as_ref());
                    assert!(linux_entry.map(|e| !e.applies_to_windows()).unwrap_or(false));
                }
            }
        }
    }
}
