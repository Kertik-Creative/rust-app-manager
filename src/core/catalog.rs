use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_CATALOG_URL: &str = "http://173.212.209.99:8090/catalog.json";
pub const FALLBACK_GITHUB_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json";
pub const BUNDLED_CATALOG_JSON: &str = include_str!("../../catalog.json");

fn default_schema_version() -> u32 {
    1
}

fn default_silent_install_args() -> Vec<String> {
    vec!["--silent".to_string()]
}

fn default_silent_uninstall_args() -> Vec<String> {
    vec!["--uninstall".to_string(), "--silent".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub apps: Vec<CatalogApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub grade_override: Option<String>,
    #[serde(default)]
    pub grade_note: Option<String>,
    #[serde(default)]
    pub homepage: String,
    pub source: AppSource,
}

fn default_category() -> String {
    "Utilities".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppSource {
    GithubRelease(GithubSource),
    Winget(WingetSource),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GithubSource {
    pub owner: String,
    pub repo: String,
    #[serde(default)]
    pub asset_name: Option<String>,
    #[serde(default)]
    pub asset_pattern: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub uninstall_key: Option<String>,
    #[serde(default)]
    pub exe_name: Option<String>,
    #[serde(default)]
    pub install_dir_name: Option<String>,
    #[serde(default)]
    pub app_paths_exe: Option<String>,
    #[serde(default = "default_silent_install_args")]
    pub silent_install_args: Vec<String>,
    #[serde(default = "default_silent_uninstall_args")]
    pub silent_uninstall_args: Vec<String>,
    #[serde(default)]
    pub supports_wait_pid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WingetSource {
    pub package_id: String,
    #[serde(default)]
    pub launch_exe: Option<String>,
    #[serde(default)]
    pub display_match: Option<String>,
}

impl CatalogApp {
    /// Returns a 1-2 character uppercase monogram for the icon tile.
    pub fn effective_badge(&self) -> String {
        let trimmed = self.badge.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(2).collect();
        }
        self.name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }

    /// Parses `#RRGGBB` / `#AARRGGBB` into `0xAARRGGBB`, falling back to `fallback`.
    pub fn accent_argb(&self, fallback: u32) -> u32 {
        parse_hex_color(&self.accent).unwrap_or(fallback)
    }

    /// Returns `true` if this entry corresponds to a GitHub release source.
    pub fn is_github(&self) -> bool {
        matches!(self.source, AppSource::GithubRelease(_))
    }

    /// Returns `true` if this entry corresponds to a winget source.
    pub fn is_winget(&self) -> bool {
        matches!(self.source, AppSource::Winget(_))
    }

    /// Constructs a catalog entry for a user-added `owner/repo` GitHub release.
    pub fn from_user_github(owner: &str, repo: &str, asset_name: Option<String>) -> Self {
        let owner = owner.trim().to_string();
        let repo = repo.trim().to_string();
        let pretty = humanize_repo_name(&repo);
        let id = format!("gh-{}-{}", slug(&owner), slug(&repo));
        let badge = pretty
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "G".to_string());
        Self {
            id,
            name: pretty.clone(),
            tagline: format!("{owner}/{repo}"),
            description: format!("Custom GitHub release app from {owner}/{repo}."),
            category: "Custom".to_string(),
            featured: false,
            badge,
            accent: "#6366F1".to_string(),
            icon_url: None,
            grade_override: None,
            grade_note: None,
            homepage: format!("https://github.com/{owner}/{repo}"),
            source: AppSource::GithubRelease(GithubSource {
                owner,
                repo: repo.clone(),
                asset_name,
                asset_pattern: Some("-setup.exe".to_string()),
                sha256: None,
                uninstall_key: None,
                exe_name: Some(format!("{repo}.exe")),
                install_dir_name: Some(pretty),
                app_paths_exe: Some(format!("{repo}.exe")),
                silent_install_args: default_silent_install_args(),
                silent_uninstall_args: default_silent_uninstall_args(),
                supports_wait_pid: false,
            }),
        }
    }

    /// Constructs a catalog entry for a user-added or discovered `winget` package.
    pub fn from_winget(package_id: &str, name: &str) -> Self {
        let pkg = package_id.trim().to_string();
        let display = if name.trim().is_empty() {
            pkg.clone()
        } else {
            name.trim().to_string()
        };
        let badge = display
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "W".to_string());
        Self {
            id: format!("wg-{}", slug(&pkg)),
            name: display,
            tagline: pkg.clone(),
            description: format!("Installed and updated via winget ({pkg})."),
            category: "Custom".to_string(),
            featured: false,
            badge,
            accent: "#0284C7".to_string(),
            icon_url: None,
            grade_override: None,
            grade_note: None,
            homepage: String::new(),
            source: AppSource::Winget(WingetSource {
                package_id: pkg,
                launch_exe: None,
                display_match: None,
            }),
        }
    }
}

pub fn parse_hex_color(raw: &str) -> Option<u32> {
    let hex = raw.trim().trim_start_matches('#');
    match hex.len() {
        6 => u32::from_str_radix(hex, 16)
            .ok()
            .map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn humanize_repo_name(repo: &str) -> String {
    repo.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses an `"owner/repo"` or `"https://github.com/owner/repo"` string into `(owner, repo)`.
pub fn parse_github_repo_spec(raw: &str) -> Option<(String, String)> {
    let trimmed = raw
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let rest = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .unwrap_or(trimmed);
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty()
        || repo.is_empty()
        || owner.contains(char::is_whitespace)
        || repo.contains(char::is_whitespace)
    {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

pub fn parse_catalog_json(json_str: &str) -> Result<Catalog, String> {
    let catalog: Catalog = serde_json::from_str(json_str)
        .map_err(|e| format!("Failed to parse catalog.json: {e}"))?;
    if catalog.schema_version != 1 {
        return Err(format!(
            "Unsupported catalog schema_version: {}",
            catalog.schema_version
        ));
    }
    let mut seen = HashSet::new();
    for app in &catalog.apps {
        if app.id.trim().is_empty() || app.name.trim().is_empty() {
            return Err("Catalog entry is missing id or name.".to_string());
        }
        if !seen.insert(app.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate catalog app id: {}", app.id));
        }
        match &app.source {
            AppSource::GithubRelease(gh) => {
                if gh.owner.trim().is_empty() || gh.repo.trim().is_empty() {
                    return Err(format!(
                        "Catalog entry '{}' is missing GitHub owner/repo.",
                        app.id
                    ));
                }
            }
            AppSource::Winget(wg) => {
                if wg.package_id.trim().is_empty() {
                    return Err(format!(
                        "Catalog entry '{}' is missing winget package_id.",
                        app.id
                    ));
                }
            }
        }
    }
    Ok(catalog)
}

pub fn load_bundled_catalog() -> Catalog {
    parse_catalog_json(BUNDLED_CATALOG_JSON).expect("bundled catalog.json must be valid")
}

pub fn load_catalog_cache(path: &Path) -> Option<Catalog> {
    let raw = fs::read_to_string(path).ok()?;
    parse_catalog_json(&raw).ok()
}

pub fn save_catalog_cache(path: &Path, json_str: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create cache dir: {e}"))?;
    }
    fs::write(path, json_str).map_err(|e| format!("Failed to write catalog cache: {e}"))
}

/// Merges base catalog apps with user-added apps, deduplicating by id or source identity.
pub fn merge_apps(base: &[CatalogApp], user_apps: &[CatalogApp]) -> Vec<CatalogApp> {
    let mut merged = base.to_vec();
    for custom in user_apps {
        let already_exists = merged.iter().any(|existing| {
            existing.id.eq_ignore_ascii_case(&custom.id)
                || match (&existing.source, &custom.source) {
                    (AppSource::GithubRelease(a), AppSource::GithubRelease(b)) => {
                        a.owner.eq_ignore_ascii_case(&b.owner)
                            && a.repo.eq_ignore_ascii_case(&b.repo)
                    }
                    (AppSource::Winget(a), AppSource::Winget(b)) => {
                        a.package_id.eq_ignore_ascii_case(&b.package_id)
                    }
                    _ => false,
                }
        });
        if !already_exists {
            merged.push(custom.clone());
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalog_is_valid() {
        let cat = load_bundled_catalog();
        assert_eq!(cat.schema_version, 1);
        assert!(cat.apps.iter().any(|a| a.id == "rust-explorer"));
        assert!(cat.apps.iter().any(|a| a.id == "rust-notepad"));
        assert!(cat.apps.iter().any(|a| a.id == "rust-snip"));
        assert!(cat.apps.iter().any(|a| a.id == "rust-app-manager"));
        assert!(cat.apps.iter().any(|a| a.is_winget()));
    }

    #[test]
    fn rejects_duplicate_ids_and_bad_schema() {
        let bad_schema = r#"{"schema_version": 2, "apps": []}"#;
        assert!(parse_catalog_json(bad_schema).is_err());

        let dup = r#"{
            "schema_version": 1,
            "apps": [
                {"id":"a","name":"A","source":{"type":"winget","package_id":"Foo.Bar"}},
                {"id":"A","name":"B","source":{"type":"winget","package_id":"Baz.Qux"}}
            ]
        }"#;
        assert!(parse_catalog_json(dup).is_err());
    }

    #[test]
    fn parses_github_repo_specs() {
        assert_eq!(
            parse_github_repo_spec("Kertik-Creative/rust-explorer"),
            Some(("Kertik-Creative".into(), "rust-explorer".into()))
        );
        assert_eq!(
            parse_github_repo_spec("https://github.com/Kertik-Creative/rust-snip.git/"),
            Some(("Kertik-Creative".into(), "rust-snip".into()))
        );
        assert_eq!(parse_github_repo_spec("only-one"), None);
    }

    #[test]
    fn merges_without_duplicating_same_source() {
        let base = load_bundled_catalog().apps;
        let dup_explorer =
            CatalogApp::from_user_github("kertik-creative", "RUST-EXPLORER", None);
        let custom = CatalogApp::from_winget("Example.UniqueApp", "UniqueApp");
        let merged = merge_apps(&base, &[dup_explorer, custom]);
        assert_eq!(merged.len(), base.len() + 1);
        assert_eq!(merged.last().unwrap().name, "UniqueApp");
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex_color("#0078D4"), Some(0xFF00_78D4));
        assert_eq!(parse_hex_color("80112233"), Some(0x8011_2233));
        assert_eq!(parse_hex_color("nope"), None);
    }
}
