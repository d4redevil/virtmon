use crate::model::VirtualMonitorInfo;
use crate::Result;
use directories::ProjectDirs;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolves the default JSON state path for VirtMon across Windows, macOS, and Linux.
///
/// Honors `VIRTMON_CONFIG_DIR` when set (useful for portable mode, CI, and isolated testing).
pub fn default_state_path(filename: &str) -> PathBuf {
    if let Ok(dir) = std::env::var("VIRTMON_CONFIG_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join(filename);
        }
    }
    if let Some(dirs) = ProjectDirs::from("io", "virtmon", "VirtMon") {
        dirs.config_dir().join(filename)
    } else {
        PathBuf::from(filename)
    }
}

/// Persists a list of virtual monitor entries as pretty-printed JSON.
pub fn save_monitors(path: &Path, monitors: &[VirtualMonitorInfo]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_string_pretty(monitors)?;
    fs::write(path, data)?;
    Ok(())
}

/// Loads persisted virtual monitor entries from JSON (returns empty list if missing).
pub fn load_monitors(path: &Path) -> Result<Vec<VirtualMonitorInfo>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let entries: Vec<VirtualMonitorInfo> = serde_json::from_str(&raw)?;
    Ok(entries)
}
