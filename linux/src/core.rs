use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const LIVE_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json";
pub const EMBEDDED_CATALOG: &str = include_str!("../../catalog.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Catalog {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub apps: Vec<CatalogApp>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub badge: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default)]
    pub icon_url: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub grade_override: Option<String>,
    pub source: AppSource,
}

fn default_accent() -> String {
    "#5B5FC7".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AppSource {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub package_id: String,
    #[serde(default)]
    pub brew_formula: String,
    #[serde(default)]
    pub brew_cask: String,
    #[serde(default)]
    pub linux_asset_name: String,
    #[serde(default)]
    pub linux_bin_name: String,
    #[serde(default)]
    pub linux_package: String,
}

impl CatalogApp {
    pub fn bin_candidate(&self) -> String {
        if !self.source.linux_bin_name.trim().is_empty() {
            return self.source.linux_bin_name.trim().to_string();
        }
        if !self.source.brew_formula.trim().is_empty() {
            return self.source.brew_formula.trim().to_string();
        }
        self.id.to_lowercase()
    }

    pub fn system_pkg_candidate(&self) -> Option<String> {
        if !self.source.linux_package.trim().is_empty() {
            return Some(self.source.linux_package.trim().to_string());
        }
        if !self.source.brew_formula.trim().is_empty() {
            return Some(self.source.brew_formula.trim().to_string());
        }
        if self.source.kind == "winget" && !self.source.brew_cask.trim().is_empty() {
            return Some(self.source.brew_cask.trim().to_string());
        }
        None
    }

    pub fn supports_github_linux(&self) -> bool {
        self.source.kind == "github_release"
            && !self.source.owner.is_empty()
            && !self.source.repo.is_empty()
            && !self.source.linux_asset_name.is_empty()
    }

    pub fn grade(&self) -> &str {
        self.grade_override.as_deref().unwrap_or("B")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgManager {
    Apt,
    Dnf,
    Pacman,
    Flatpak,
    None,
}

impl PkgManager {
    pub fn detect() -> Self {
        for (bin, pm) in [
            ("apt-get", Self::Apt),
            ("dnf", Self::Dnf),
            ("pacman", Self::Pacman),
            ("flatpak", Self::Flatpak),
        ] {
            if command_exists(bin) {
                return pm;
            }
        }
        Self::None
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            Self::Dnf => "dnf",
            Self::Pacman => "pacman",
            Self::Flatpak => "flatpak",
            Self::None => "none",
        }
    }
}

pub fn command_exists(name: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {name} >/dev/null 2>&1")])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn local_bin_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".local").join("bin")
}

pub fn detect_installed_ids(apps: &[CatalogApp]) -> HashSet<String> {
    let mut installed = HashSet::new();
    let bin_dir = local_bin_dir();
    for app in apps {
        let bin = app.bin_candidate();
        if bin_dir.join(&bin).exists() || command_exists(&bin) {
            installed.insert(app.id.clone());
        }
    }
    installed
}

pub fn fetch_catalog() -> (Catalog, String) {
    if let Ok(out) = Command::new("curl")
        .args(["-fsSL", "--max-time", "8", LIVE_CATALOG_URL])
        .output()
    {
        if out.status.success() {
            if let Ok(cat) = serde_json::from_slice::<Catalog>(&out.stdout) {
                return (cat, "Live catalog synced".to_string());
            }
        }
    }
    let fallback: Catalog =
        serde_json::from_str(EMBEDDED_CATALOG).expect("embedded catalog.json must be valid");
    (fallback, "Loaded offline bundled catalog".to_string())
}

pub fn install_app(app: &CatalogApp, pm: PkgManager) -> Result<String, String> {
    if app.supports_github_linux() {
        let url = find_github_linux_asset_url(
            &app.source.owner,
            &app.source.repo,
            &app.source.linux_asset_name,
        )?;
        let tmp_path = std::env::temp_dir().join(&app.source.linux_asset_name);
        let dl = Command::new("curl")
            .args(["-fL", "--max-time", "120", "-o", tmp_path.to_str().unwrap_or(""), &url])
            .output()
            .map_err(|e| format!("Failed to invoke curl: {e}"))?;
        if !dl.status.success() {
            return Err(format!("Download failed: {}", String::from_utf8_lossy(&dl.stderr)));
        }
        let _ = fs::set_permissions(&tmp_path, fs_exec_perms());
        let run = Command::new("bash")
            .arg(&tmp_path)
            .args(["--silent"])
            .output()
            .map_err(|e| format!("Installer execution failed: {e}"))?;
        let _ = fs::remove_file(&tmp_path);
        if !run.status.success() {
            return Err(format!(
                "Installer exited with error: {}",
                String::from_utf8_lossy(&run.stderr)
            ));
        }
        return Ok(format!("Installed {} from GitHub Releases", app.name));
    }

    if let Some(pkg) = app.system_pkg_candidate() {
        let cmd_str = match pm {
            PkgManager::Apt => format!("pkexec apt-get install -y {pkg}"),
            PkgManager::Dnf => format!("pkexec dnf install -y {pkg}"),
            PkgManager::Pacman => format!("pkexec pacman -S --noconfirm {pkg}"),
            PkgManager::Flatpak => format!("flatpak install -y flathub {pkg}"),
            PkgManager::None => return Err("No supported Linux package manager found (apt/dnf/pacman/flatpak)".to_string()),
        };
        let status = Command::new("sh")
            .args(["-c", &cmd_str])
            .status()
            .map_err(|e| format!("Failed to run {cmd_str}: {e}"))?;
        if !status.success() {
            return Err(format!("Package manager install failed for {pkg}"));
        }
        return Ok(format!("Installed {} via {}", app.name, pm.label()));
    }

    Err(format!(
        "No Linux installer configured yet for {} (try opening homepage)",
        app.name
    ))
}

pub fn uninstall_app(app: &CatalogApp, pm: PkgManager) -> Result<String, String> {
    if app.supports_github_linux() {
        let bin = local_bin_dir().join(app.bin_candidate());
        let home = std::env::var("HOME").unwrap_or_default();
        let desktop = PathBuf::from(&home)
            .join(".local/share/applications")
            .join(format!("{}.desktop", app.bin_candidate()));
        let _ = fs::remove_file(&bin);
        let _ = fs::remove_file(&desktop);
        return Ok(format!("Removed {}", app.name));
    }
    if let Some(pkg) = app.system_pkg_candidate() {
        let cmd_str = match pm {
            PkgManager::Apt => format!("pkexec apt-get remove -y {pkg}"),
            PkgManager::Dnf => format!("pkexec dnf remove -y {pkg}"),
            PkgManager::Pacman => format!("pkexec pacman -R --noconfirm {pkg}"),
            PkgManager::Flatpak => format!("flatpak uninstall -y {pkg}"),
            PkgManager::None => return Err("No supported Linux package manager found".to_string()),
        };
        let status = Command::new("sh")
            .args(["-c", &cmd_str])
            .status()
            .map_err(|e| format!("Uninstall failed: {e}"))?;
        if !status.success() {
            return Err(format!("Package removal failed for {pkg}"));
        }
        return Ok(format!("Uninstalled {}", app.name));
    }
    Err(format!("No automatic uninstaller for {}", app.name))
}

pub fn launch_app(app: &CatalogApp) -> Result<String, String> {
    let bin = app.bin_candidate();
    Command::new(&bin)
        .spawn()
        .map_err(|e| format!("Could not launch '{bin}': {e}"))?;
    Ok(format!("Launched {}", app.name))
}

pub fn open_url(url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

#[derive(Deserialize)]
struct GhRelease {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn find_github_linux_asset_url(owner: &str, repo: &str, asset_name: &str) -> Result<String, String> {
    let api = format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=20");
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            "User-Agent: rust-app-manager-linux/0.1.0",
            &api,
        ])
        .output()
        .map_err(|e| format!("Failed contacting GitHub API: {e}"))?;
    if !out.status.success() {
        return Err("GitHub API request failed".to_string());
    }
    let releases: Vec<GhRelease> =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("Invalid GitHub JSON: {e}"))?;
    for rel in releases {
        if rel.draft || rel.prerelease {
            continue;
        }
        for asset in rel.assets {
            if asset.name == asset_name && asset.browser_download_url.starts_with("https://") {
                return Ok(asset.browser_download_url);
            }
        }
    }
    Err(format!(
        "Release asset '{asset_name}' not found in {owner}/{repo}"
    ))
}

#[cfg(unix)]
fn fs_exec_perms() -> fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    fs::Permissions::from_mode(0o755)
}

#[cfg(not(unix))]
fn fs_exec_perms() -> fs::Permissions {
    fs::Permissions::default()
}
