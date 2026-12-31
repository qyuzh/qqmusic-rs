//! Shared atomic JSON file persistence.

use std::fs;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

#[derive(Debug, Error)]
pub(crate) enum PersistenceError {
    #[error("failed to access persisted file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to decode or encode persisted JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("persisted file has no parent directory")]
    NoParentDirectory,
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, PersistenceError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn write_json_atomic<T: Serialize>(
    path: &Path,
    value: &T,
) -> Result<(), PersistenceError> {
    let parent = path.parent().ok_or(PersistenceError::NoParentDirectory)?;
    fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(value)?;
    let temp_path = path.with_extension("json.tmp");
    fs::write(&temp_path, bytes)?;
    replace_file(&temp_path, path)?;
    Ok(())
}

pub(crate) async fn read_json_async<T: DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, PersistenceError> {
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn write_json_atomic_async<T: Serialize>(
    path: &Path,
    value: &T,
) -> Result<(), PersistenceError> {
    let parent = path.parent().ok_or(PersistenceError::NoParentDirectory)?;
    tokio::fs::create_dir_all(parent).await?;
    let bytes = serde_json::to_vec_pretty(value)?;
    let temp_path = path.with_extension("json.tmp");
    tokio::fs::write(&temp_path, bytes).await?;
    match tokio::fs::rename(&temp_path, path).await {
        Ok(()) => Ok(()),
        Err(first_error) => {
            if tokio::fs::metadata(path).await.is_ok() {
                tokio::fs::remove_file(path).await?;
                tokio::fs::rename(&temp_path, path).await?;
                Ok(())
            } else {
                Err(first_error.into())
            }
        }
    }
}

fn replace_file(temp_path: &Path, path: &Path) -> std::io::Result<()> {
    match fs::rename(temp_path, path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            if path.exists() {
                fs::remove_file(path)?;
                fs::rename(temp_path, path)
            } else {
                Err(first_error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_and_reads_json_atomically() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state/preferences.json");
        write_json_atomic(&path, &json!({"mode": "shuffle"})).unwrap();
        let value = read_json::<serde_json::Value>(&path).unwrap().unwrap();
        assert_eq!(value["mode"], "shuffle");
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn malformed_json_is_reported_as_parse_error() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        fs::write(&path, b"{not json").unwrap();
        assert!(matches!(
            read_json::<serde_json::Value>(&path),
            Err(PersistenceError::Json(_))
        ));
    }

    #[tokio::test]
    async fn async_round_trip_reads_missing_file_as_none() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state/history.json");
        assert!(
            read_json_async::<serde_json::Value>(&path)
                .await
                .unwrap()
                .is_none()
        );
        write_json_atomic_async(&path, &json!({"recent": []}))
            .await
            .unwrap();
        let value = read_json_async::<serde_json::Value>(&path)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(value["recent"], json!([]));
    }
}
