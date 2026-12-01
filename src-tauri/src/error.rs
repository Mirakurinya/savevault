use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Ошибка базы данных: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Ошибка файловой системы: {0}")]
    Io(#[from] std::io::Error),
    #[error("Ошибка сети при загрузке манифеста: {0}")]
    Network(#[from] reqwest::Error),
    #[error("Ошибка разбора YAML-манифеста: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("Ошибка сериализации JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Ошибка шаблона пути: {0}")]
    GlobPattern(#[from] glob::PatternError),
    #[error("Ошибка ZIP-архива: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Внутренняя ошибка синхронизации: {0}")]
    Lock(String),
    #[error("Некорректные данные: {0}")]
    Validation(String),
    #[error("Путь или ресурс не найден: {0}")]
    NotFound(String),
    #[error("Ошибка Tauri: {0}")]
    Tauri(#[from] tauri::Error),
    #[error("{0}")]
    Other(String),
}

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        Self::Other(err.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
