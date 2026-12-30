//! Copies the uploads folder into the shared store (design §23). Safe to run
//! again: files already there and identical are left alone. Deletes nothing.
use api::media::{MediaStore, valid_key};
use std::path::Path;

#[derive(Debug, Default)]
pub struct Moved {
    pub copied: usize,
    pub already_there: usize,
    /// Files in the folder that the site didn't make.
    pub not_ours: usize,
    pub failed: Vec<String>,
}

pub async fn move_media(folder: &Path, store: &MediaStore) -> Result<Moved, String> {
    let mut moved = Moved::default();
    let mut files = tokio::fs::read_dir(folder)
        .await
        .map_err(|e| format!("can't read {}: {e}", folder.display()))?;
    while let Some(file) = files.next_entry().await.map_err(|e| e.to_string())? {
        let name = file.file_name().to_string_lossy().into_owned();
        if !valid_key(&name) {
            moved.not_ours += 1;
            continue;
        }
        match copy(&file.path(), &name, store).await {
            Ok(true) => moved.copied += 1,
            Ok(false) => moved.already_there += 1,
            Err(e) => {
                tracing::warn!(file = %name, error = %e, "not copied");
                moved.failed.push(name);
            }
        }
    }
    Ok(moved)
}

/// `true` if it had to be copied. Either way the stored copy is read back and
/// compared with the original.
async fn copy(path: &Path, key: &str, store: &MediaStore) -> Result<bool, String> {
    let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
    if store.read(key).await?.as_ref() == Some(&bytes) {
        return Ok(false);
    }
    store.save(key, &bytes).await?;
    if store.read(key).await?.as_ref() != Some(&bytes) {
        return Err("the stored copy differs from the original".into());
    }
    Ok(true)
}
