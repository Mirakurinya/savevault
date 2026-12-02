use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};
use url::Url;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::models::{UpdateCheckResult, UpdateDownloadProgress};

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Mirakurinya/savevault/releases/latest";

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    assets: Vec<GithubAsset>,
}

enum ResolvedCheck {
    UpdateAvailable(Box<Update>),
    UpToDate,
    NoPublishedRelease(String),
    NeedsToken(String),
}

pub async fn check_for_updates(app: &AppHandle, db: &Database) -> AppResult<UpdateCheckResult> {
    let current_version = app.package_info().version.to_string();
    let token = db
        .get_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();

    match resolve_update(app, token.trim()).await? {
        ResolvedCheck::UpdateAvailable(update) => {
            let pub_date = update.date.map(|d| d.to_string());
            let version = update.version.clone();
            Ok(UpdateCheckResult {
                available: true,
                current_version,
                latest_version: Some(version.clone()),
                release_notes: update.body.clone(),
                pub_date,
                needs_token_hint: false,
                message: format!("Доступна новая версия SaveVault v{version}"),
            })
        }
        ResolvedCheck::UpToDate => Ok(UpdateCheckResult {
            available: false,
            current_version: current_version.clone(),
            latest_version: Some(current_version.clone()),
            release_notes: None,
            pub_date: None,
            needs_token_hint: false,
            message: format!("У вас установлена актуальная версия v{current_version}."),
        }),
        ResolvedCheck::NoPublishedRelease(msg) => Ok(UpdateCheckResult {
            available: false,
            current_version,
            latest_version: None,
            release_notes: None,
            pub_date: None,
            needs_token_hint: false,
            message: msg,
        }),
        ResolvedCheck::NeedsToken(msg) => Ok(UpdateCheckResult {
            available: false,
            current_version,
            latest_version: None,
            release_notes: None,
            pub_date: None,
            needs_token_hint: true,
            message: msg,
        }),
    }
}

pub async fn download_and_install_update(app: &AppHandle, db: &Database) -> AppResult<()> {
    let token = db
        .get_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();

    let ResolvedCheck::UpdateAvailable(update) = resolve_update(app, token.trim()).await? else {
        return Err(AppError::NotFound(
            "Новых обновлений для установки не найдено".to_string(),
        ));
    };

    let _ = app.emit(
        "update-download-progress",
        UpdateDownloadProgress {
            stage: "downloading".to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0,
        },
    );

    let downloaded_acc = Arc::new(AtomicU64::new(0));
    let app_for_chunk = app.clone();
    let app_for_done = app.clone();
    let acc_clone = Arc::clone(&downloaded_acc);

    update
        .download_and_install(
            move |chunk_length, content_length| {
                let total_downloaded =
                    acc_clone.fetch_add(chunk_length as u64, Ordering::Relaxed) + chunk_length as u64;
                let percent = content_length
                    .filter(|&len| len > 0)
                    .map(|len| ((total_downloaded.saturating_mul(100)) / len).min(100) as u8)
                    .unwrap_or(0);
                let _ = app_for_chunk.emit(
                    "update-download-progress",
                    UpdateDownloadProgress {
                        stage: "downloading".to_string(),
                        downloaded_bytes: total_downloaded,
                        total_bytes: content_length,
                        percent,
                    },
                );
            },
            move || {
                let _ = app_for_done.emit(
                    "update-download-progress",
                    UpdateDownloadProgress {
                        stage: "installing".to_string(),
                        downloaded_bytes: downloaded_acc.load(Ordering::Relaxed),
                        total_bytes: None,
                        percent: 100,
                    },
                );
            },
        )
        .await
        .map_err(|err| AppError::Other(format!("Ошибка установки обновления: {err}")))?;

    app.restart();
}

async fn resolve_update(app: &AppHandle, token: &str) -> AppResult<ResolvedCheck> {
    if token.is_empty() {
        let updater = app
            .updater_builder()
            .build()
            .map_err(|err| AppError::Other(format!("Ошибка инициализации updater: {err}")))?;

        return match updater.check().await {
            Ok(Some(update)) => Ok(ResolvedCheck::UpdateAvailable(Box::new(update))),
            Ok(None) => Ok(ResolvedCheck::UpToDate),
            Err(err) => {
                let text = err.to_string();
                if text.contains("404") || text.contains("Not Found") {
                    Ok(ResolvedCheck::NeedsToken(
                        "Релиз не найден по публичной ссылке. Если репозиторий приватный, укажите GitHub Token (Contents: Read-only) в настройках, либо опубликуйте черновик релиза."
                            .to_string(),
                    ))
                } else {
                    Err(AppError::Other(format!(
                        "Не удалось проверить обновления: {err}"
                    )))
                }
            }
        };
    }

    let client = reqwest::Client::builder()
        .user_agent("SaveVault-Updater")
        .timeout(Duration::from_secs(30))
        .build()?;

    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(AppError::Validation(
            "GitHub Token отклонен. Проверьте срок действия токена и право Contents: Read-only."
                .to_string(),
        ));
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(ResolvedCheck::NoPublishedRelease(
            "Опубликованных релизов пока нет (черновики Draft не видны автообновлению — нажмите Publish release на GitHub)."
                .to_string(),
        ));
    }
    if !status.is_success() {
        return Err(AppError::Other(format!(
            "GitHub API вернул статус {status} при проверке обновлений"
        )));
    }

    let raw_bytes = resp.bytes().await?;
    let release: GithubRelease = serde_json::from_slice(&raw_bytes)?;
    let Some(latest_json_asset) = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("latest.json"))
    else {
        return Ok(ResolvedCheck::NoPublishedRelease(
            "В последнем релизе нет файла latest.json (релиз собран без подписи обновлений)."
                .to_string(),
        ));
    };

    let endpoint = Url::parse(&latest_json_asset.url)
        .map_err(|err| AppError::Other(format!("Некорректный URL ассета latest.json: {err}")))?;

    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|err| AppError::Other(format!("Ошибка настройки endpoint обновления: {err}")))?
        .header("Authorization", format!("Bearer {token}"))
        .map_err(|err| AppError::Other(format!("Ошибка заголовка авторизации: {err}")))?
        .header("Accept", "application/octet-stream")
        .map_err(|err| AppError::Other(format!("Ошибка заголовка Accept: {err}")))?
        .header("User-Agent", "SaveVault-Updater")
        .map_err(|err| AppError::Other(format!("Ошибка заголовка User-Agent: {err}")))?
        .build()
        .map_err(|err| AppError::Other(format!("Ошибка сборки updater: {err}")))?;

    let maybe_update = updater
        .check()
        .await
        .map_err(|err| AppError::Other(format!("Ошибка проверки манифеста обновления: {err}")))?;

    let Some(mut update) = maybe_update else {
        return Ok(ResolvedCheck::UpToDate);
    };

    let target_file_name = update
        .download_url
        .path_segments()
        .and_then(|mut segs| segs.next_back())
        .unwrap_or_default()
        .to_string();

    if let Some(installer_asset) = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&target_file_name))
    {
        if let Ok(api_asset_url) = Url::parse(&installer_asset.url) {
            update.download_url = api_asset_url;
        }
    }

    Ok(ResolvedCheck::UpdateAvailable(Box::new(update)))
}
