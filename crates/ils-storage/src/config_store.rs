//! Atomic JSON configuration persistence.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use ils_domain::SchoolConfig;

use crate::error::StorageError;

#[must_use]
pub fn load_config(path: &Path) -> SchoolConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<SchoolConfig>(&text).ok())
        .map_or_else(SchoolConfig::default, SchoolConfig::normalized)
}

pub fn save_config_atomic(path: &Path, config: &SchoolConfig) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(config)?;
    write_atomic(path, &bytes, false)
}

pub(crate) fn write_atomic(
    path: &Path,
    bytes: &[u8],
    private_unix: bool,
) -> Result<(), StorageError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    #[cfg(unix)]
    if private_unix {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = private_unix;

    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("ils-file"),
        std::process::id()
    );
    let tmp_path: PathBuf = parent.join(tmp_name);

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private_unix {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file: File = options.open(&tmp_path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);

    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        // On Windows, `rename` may fail when replacing an existing destination file.
        #[cfg(target_os = "windows")]
        {
            let _ = rename_err;
            if path.exists() {
                fs::remove_file(path)?;
            }
            if let Err(retry_err) = fs::rename(&tmp_path, path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(retry_err.into());
            }
            Ok(())
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = fs::remove_file(&tmp_path);
            Err(rename_err.into())
        }
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
