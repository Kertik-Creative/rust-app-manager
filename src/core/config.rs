use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::catalog::{CatalogApp, DEFAULT_CATALOG_URL};
use crate::core::github::ReleaseInfo;

pub const GITHUB_CACHE_TTL_SECS: u64 = 15 * 60;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_catalog_url")]
    pub catalog_url: String,
    #[serde(default = "default_true")]
    pub check_updates_on_launch: bool,
    #[serde(default)]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub custom_apps: Vec<CatalogApp>,
}

fn default_catalog_url() -> String {
    DEFAULT_CATALOG_URL.to_string()
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            catalog_url: default_catalog_url(),
            check_updates_on_launch: true,
            minimize_to_tray: false,
            theme: ThemeMode::System,
            custom_apps: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ReleaseCache {
    pub entries: HashMap<String, CachedRelease>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedRelease {
    pub fetched_at_unix: u64,
    pub release: ReleaseInfo,
}

impl ReleaseCache {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create cache dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize release cache: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to write release cache: {e}"))
    }

    pub fn get_fresh(&self, key: &str, now_unix: u64, ttl_secs: u64) -> Option<&ReleaseInfo> {
        let entry = self.entries.get(key)?;
        if now_unix.saturating_sub(entry.fetched_at_unix) < ttl_secs {
            Some(&entry.release)
        } else {
            None
        }
    }

    pub fn insert(&mut self, key: String, release: ReleaseInfo, now_unix: u64) {
        self.entries.insert(
            key,
            CachedRelease {
                fetched_at_unix: now_unix,
                release,
            },
        );
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub catalog_cache_file: PathBuf,
    pub release_cache_file: PathBuf,
    pub icons_dir: PathBuf,
    pub download_dir: PathBuf,
}

impl AppPaths {
    pub fn from_roots(local_app_data: &Path, temp_dir: &Path) -> Self {
        let data_dir = local_app_data.join("RustAppManager");
        Self {
            config_file: data_dir.join("config.json"),
            catalog_cache_file: data_dir.join("catalog_cache.json"),
            release_cache_file: data_dir.join("release_cache.json"),
            icons_dir: data_dir.join("icons"),
            download_dir: temp_dir.join("rust-app-manager-downloads"),
            data_dir,
        }
    }

    pub fn resolve() -> Self {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self::from_roots(&local_app_data, &std::env::temp_dir())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let cfg = AppConfig {
            catalog_url: "https://example.com/catalog.json".into(),
            check_updates_on_launch: false,
            minimize_to_tray: true,
            theme: ThemeMode::Dark,
            custom_apps: vec![CatalogApp::from_winget("7zip.7zip", "7-Zip")],
        };
        cfg.save(&path).unwrap();
        let loaded = AppConfig::load(&path);
        assert_eq!(loaded.catalog_url, cfg.catalog_url);
        assert!(!loaded.check_updates_on_launch);
        assert!(loaded.minimize_to_tray);
        assert_eq!(loaded.theme, ThemeMode::Dark);
        assert_eq!(loaded.custom_apps.len(), 1);
    }

    #[test]
    fn release_cache_respects_ttl() {
        let mut cache = ReleaseCache::default();
        let rel = ReleaseInfo {
            tag_name: "v1.0.0".into(),
            name: "1.0".into(),
            html_url: "https://github.com/o/r/releases/tag/v1.0.0".into(),
            setup_download_url: None,
            setup_asset_name: None,
            setup_size_bytes: None,
            setup_sha256: None,
            body: String::new(),
        };
        cache.insert("o/r".into(), rel, 1000);
        assert!(cache.get_fresh("o/r", 1500, 900).is_some());
        assert!(cache.get_fresh("o/r", 1901, 900).is_none());
    }
}
