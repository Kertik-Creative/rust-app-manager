use serde::{Deserialize, Serialize};

use crate::core::catalog::GithubSource;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub html_url: String,
    pub setup_download_url: Option<String>,
    pub setup_asset_name: Option<String>,
    pub setup_size_bytes: Option<u64>,
    pub setup_sha256: Option<String>,
    pub body: String,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

pub fn latest_release_api_url(owner: &str, repo: &str) -> String {
    format!("https://api.github.com/repos/{owner}/{repo}/releases/latest")
}

pub fn releases_list_api_url(owner: &str, repo: &str) -> String {
    format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=15")
}

pub fn releases_page_url(owner: &str, repo: &str) -> String {
    format!("https://github.com/{owner}/{repo}/releases")
}

/// Parses either a single GitHub release JSON object or a `/releases?per_page=N` array
/// and selects the newest non-draft, non-prerelease entry containing a matching Windows installer.
pub fn parse_github_releases_json(
    json_str: &str,
    source: &GithubSource,
) -> Result<ReleaseInfo, String> {
    let list: Vec<GhRelease> = serde_json::from_str(json_str)
        .map_err(|e| format!("Failed to parse GitHub releases JSON: {e}"))?;
    for rel in list {
        if rel.draft || rel.prerelease || rel.tag_name.trim().is_empty() {
            continue;
        }
        if let Some(asset) = pick_installer_asset(&rel.assets, source) {
            let setup_sha256 = source
                .sha256
                .clone()
                .or_else(|| extract_sha256_digest(asset.digest.as_deref()));
            return Ok(ReleaseInfo {
                tag_name: rel.tag_name.clone(),
                name: rel
                    .name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| rel.tag_name.clone()),
                html_url: if rel.html_url.starts_with("https://") {
                    rel.html_url
                } else {
                    releases_page_url(&source.owner, &source.repo)
                },
                setup_download_url: Some(asset.browser_download_url.clone()),
                setup_asset_name: Some(asset.name.clone()),
                setup_size_bytes: Some(asset.size),
                setup_sha256,
                body: rel.body.unwrap_or_default(),
            });
        }
    }
    Err("No published Windows installer release found on GitHub.".to_string())
}

/// Parses GitHub `/releases/latest` JSON and selects the matching Windows installer asset.
pub fn parse_github_release_json(json_str: &str, source: &GithubSource) -> Result<ReleaseInfo, String> {
    let parsed: GhRelease = serde_json::from_str(json_str)
        .map_err(|e| format!("Failed to parse GitHub release JSON: {e}"))?;
    if parsed.draft || parsed.prerelease {
        return Err("Latest release is marked draft or prerelease.".to_string());
    }
    if parsed.tag_name.trim().is_empty() {
        return Err("Release metadata is missing tag_name.".to_string());
    }

    let asset = pick_installer_asset(&parsed.assets, source);
    let setup_sha256 = source
        .sha256
        .clone()
        .or_else(|| asset.and_then(|a| extract_sha256_digest(a.digest.as_deref())));

    Ok(ReleaseInfo {
        tag_name: parsed.tag_name.clone(),
        name: parsed
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| parsed.tag_name.clone()),
        html_url: if parsed.html_url.starts_with("https://") {
            parsed.html_url
        } else {
            releases_page_url(&source.owner, &source.repo)
        },
        setup_download_url: asset.map(|a| a.browser_download_url.clone()),
        setup_asset_name: asset.map(|a| a.name.clone()),
        setup_size_bytes: asset.map(|a| a.size),
        setup_sha256,
        body: parsed.body.unwrap_or_default(),
    })
}

fn pick_installer_asset<'a>(assets: &'a [GhAsset], source: &GithubSource) -> Option<&'a GhAsset> {
    let https_assets: Vec<&GhAsset> = assets
        .iter()
        .filter(|a| a.browser_download_url.starts_with("https://"))
        .collect();

    if let Some(exact) = source.asset_name.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some(found) = https_assets
            .iter()
            .copied()
            .find(|a| a.name.eq_ignore_ascii_case(exact.trim()))
        {
            return Some(found);
        }
    }

    if let Some(pattern) = source
        .asset_pattern
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let needle = pattern.trim().to_ascii_lowercase();
        if let Some(found) = https_assets
            .iter()
            .copied()
            .find(|a| a.name.to_ascii_lowercase().contains(&needle))
        {
            return Some(found);
        }
    }

    https_assets
        .iter()
        .copied()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.ends_with("-setup.exe") || low.ends_with("_setup.exe") || low.ends_with("setup.exe")
        })
        .or_else(|| {
            https_assets
                .iter()
                .copied()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
}

fn extract_sha256_digest(digest: Option<&str>) -> Option<String> {
    let d = digest?.trim();
    let hex = d
        .strip_prefix("sha256:")
        .or_else(|| d.strip_prefix("SHA256:"))?;
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// Generates a readable error message for GitHub HTTP status codes.
pub fn format_github_http_error(status_code: u32, rate_remaining: Option<u64>, rate_reset: Option<u64>) -> String {
    if status_code == 403 && rate_remaining == Some(0) {
        if let Some(reset) = rate_reset {
            format!("GitHub API rate limit reached (resets at unix {reset}).")
        } else {
            "GitHub API rate limit reached. Try again later.".to_string()
        }
    } else if status_code == 404 {
        "No published release found on GitHub (HTTP 404).".to_string()
    } else {
        format!("GitHub returned HTTP {status_code}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_source() -> GithubSource {
        GithubSource {
            owner: "Kertik-Creative".into(),
            repo: "rust-explorer".into(),
            asset_name: Some("rust-explorer-setup.exe".into()),
            asset_pattern: None,
            sha256: None,
            uninstall_key: Some("RustExplorer".into()),
            exe_name: Some("rust-explorer.exe".into()),
            install_dir_name: Some("Rust Explorer".into()),
            app_paths_exe: None,
            silent_install_args: vec!["--silent".into()],
            silent_uninstall_args: vec!["--uninstall".into(), "--silent".into()],
            supports_wait_pid: true,
        }
    }

    #[test]
    fn parses_release_and_extracts_sha256_digest() {
        let json = r#"{
            "tag_name": "v0.4.0",
            "name": "Rust Explorer 0.4.0",
            "html_url": "https://github.com/Kertik-Creative/rust-explorer/releases/tag/v0.4.0",
            "draft": false,
            "prerelease": false,
            "body": "Bug fixes",
            "assets": [
                {
                    "name": "rust-explorer-macos.dmg",
                    "browser_download_url": "https://github.com/Kertik-Creative/rust-explorer/releases/download/v0.4.0/rust-explorer-macos.dmg",
                    "size": 100
                },
                {
                    "name": "rust-explorer-setup.exe",
                    "browser_download_url": "https://github.com/Kertik-Creative/rust-explorer/releases/download/v0.4.0/rust-explorer-setup.exe",
                    "size": 1234567,
                    "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                }
            ]
        }"#;
        let info = parse_github_release_json(json, &sample_source()).unwrap();
        assert_eq!(info.tag_name, "v0.4.0");
        assert_eq!(info.setup_asset_name.as_deref(), Some("rust-explorer-setup.exe"));
        assert_eq!(info.setup_size_bytes, Some(1234567));
        assert_eq!(
            info.setup_sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
    }

    #[test]
    fn skips_draft_and_prerelease() {
        let json = r#"{"tag_name":"v1.0.0-rc1","prerelease":true,"assets":[]}"#;
        assert!(parse_github_release_json(json, &sample_source()).is_err());
    }

    #[test]
    fn picks_windows_release_over_newer_macos_only_release() {
        let json = r#"[
            {
                "tag_name": "rust-explorer-macos-feat-v0.3.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {"name": "Mac.Explorer.Installer.pkg", "browser_download_url": "https://github.com/Kertik-Creative/rust-explorer/releases/download/m/Mac.Explorer.Installer.pkg", "size": 100}
                ]
            },
            {
                "tag_name": "v0.3.0",
                "name": "Rust Explorer v0.3.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {"name": "rust-explorer-setup.exe", "browser_download_url": "https://github.com/Kertik-Creative/rust-explorer/releases/download/v0.3.0/rust-explorer-setup.exe", "size": 200}
                ]
            }
        ]"#;
        let info = parse_github_releases_json(json, &sample_source()).unwrap();
        assert_eq!(info.tag_name, "v0.3.0");
        assert_eq!(info.setup_asset_name.as_deref(), Some("rust-explorer-setup.exe"));
    }

    #[test]
    fn falls_back_to_setup_exe_pattern() {
        let mut src = sample_source();
        src.asset_name = None;
        let json = r#"{
            "tag_name": "v1.0.0",
            "assets": [
                {"name": "app-portable.zip", "browser_download_url": "https://example.com/p.zip", "size": 1},
                {"name": "MyApp-setup.exe", "browser_download_url": "https://example.com/s.exe", "size": 2}
            ]
        }"#;
        let info = parse_github_release_json(json, &src).unwrap();
        assert_eq!(info.setup_asset_name.as_deref(), Some("MyApp-setup.exe"));
    }
}
