use std::collections::HashMap;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;

use crossbeam_channel::Sender;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::core::catalog::{
    merge_apps, parse_catalog_json, save_catalog_cache, AppSource, Catalog, CatalogApp,
    FALLBACK_GITHUB_CATALOG_URL,
};
use crate::core::config::{AppPaths, ReleaseCache, GITHUB_CACHE_TTL_SECS};
use crate::core::drivers::{DriverUpdate, InstalledDriver};
use crate::core::github::{parse_github_releases_json, releases_list_api_url, ReleaseInfo};
use crate::core::registry::{split_command_line, InstalledRecord};
use crate::core::state::{AppItem, AppStatus, JobKind, QueuedJob};
use crate::core::winget::{
    args_install, args_list, args_search, args_uninstall, args_upgrade, args_upgrade_list,
    index_by_id, parse_winget_table, WingetPackage,
};
use crate::core::semver::{format_version_tag, is_newer_version};
use crate::platform::http::{http_download_file, http_get_catalog_text, http_get_text};
use crate::platform::process::{
    is_process_running, probe_winget, run_captured, run_installer_wait, run_streaming,
    spawn_self_update_installer,
};
use crate::platform::registry_win::{
    match_github_app, resolve_winget_launch, scan_uninstall_registry,
};
use crate::platform::sha256::sha256_file;
use crate::platform::unix_now_secs;

pub const WM_WORKER_EVENT: u32 = WM_APP + 30;

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    CatalogLoaded {
        catalog: Catalog,
        from_remote: bool,
        warning: Option<String>,
    },
    WingetProbed {
        version: Option<String>,
    },
    AppsRefreshed {
        items: Vec<AppItem>,
        errors: Vec<String>,
    },
    SearchResults {
        query: String,
        results: Result<Vec<WingetPackage>, String>,
    },
    JobLog {
        line: String,
    },
    JobProgress {
        app_id: String,
        kind: JobKind,
        label: String,
        progress: Option<f32>,
    },
    JobFinished {
        job: QueuedJob,
        outcome: JobOutcome,
    },
    DriversScanned {
        updates: Result<Vec<DriverUpdate>, String>,
        installed: Vec<InstalledDriver>,
        was_online: bool,
    },
    DriverInstallFinished {
        update_id: String,
        title: String,
        result: Result<(), String>,
        reboot_required: bool,
    },
    SelfUpdateLaunched,
}

#[derive(Debug, Clone)]
pub enum JobOutcome {
    Success,
    SkippedRunning { exe_name: String },
    Failed(String),
    Cancelled,
}

#[derive(Clone)]
pub struct EventSink {
    tx: Sender<WorkerEvent>,
    hwnd_raw: usize,
}

impl EventSink {
    pub fn new(tx: Sender<WorkerEvent>, hwnd: HWND) -> Self {
        Self {
            tx,
            hwnd_raw: hwnd.0 as usize,
        }
    }

    pub fn send(&self, event: WorkerEvent) {
        let _ = self.tx.send(event);
        unsafe {
            let hwnd = HWND(self.hwnd_raw as *mut core::ffi::c_void);
            if !hwnd.0.is_null() {
                let _ = PostMessageW(Some(hwnd), WM_WORKER_EVENT, Default::default(), Default::default());
            }
        }
    }
}

pub fn spawn_refresh(
    sink: EventSink,
    paths: AppPaths,
    catalog_url: String,
    base_catalog: Catalog,
    custom_apps: Vec<CatalogApp>,
    force_refresh: bool,
) {
    thread::spawn(move || {
        let mut warnings = Vec::new();

        // 1. Fetch remote catalog.json from primary URL (VPS), falling back to GitHub if unreachable.
        let active_catalog = if !catalog_url.trim().is_empty() {
            let primary = catalog_url.trim();
            let fetch_primary = http_get_catalog_text(primary, "Accept: application/json\r\n")
                .and_then(|raw| parse_catalog_json(&raw).map(|cat| (raw, cat)));
            match fetch_primary {
                Ok((raw, cat)) => {
                    let _ = save_catalog_cache(&paths.catalog_cache_file, &raw);
                    sink.send(WorkerEvent::CatalogLoaded {
                        catalog: cat.clone(),
                        from_remote: true,
                        warning: None,
                    });
                    cat
                }
                Err(primary_err) => {
                    let fallback_ok = if primary != FALLBACK_GITHUB_CATALOG_URL {
                        http_get_catalog_text(FALLBACK_GITHUB_CATALOG_URL, "Accept: application/json\r\n")
                            .and_then(|raw| parse_catalog_json(&raw).map(|cat| (raw, cat)))
                            .ok()
                    } else {
                        None
                    };
                    if let Some((raw, cat)) = fallback_ok {
                        let _ = save_catalog_cache(&paths.catalog_cache_file, &raw);
                        warnings.push(format!("Primary catalog unavailable ({primary_err}); used GitHub fallback."));
                        sink.send(WorkerEvent::CatalogLoaded {
                            catalog: cat.clone(),
                            from_remote: true,
                            warning: Some("VPS catalog unavailable — using GitHub fallback.".to_string()),
                        });
                        cat
                    } else {
                        let short = if primary_err.contains("HTTP 404") {
                            "Remote catalog.json not published yet — using bundled catalog.".to_string()
                        } else {
                            format!("Offline/cached catalog ({primary_err})")
                        };
                        warnings.push(format!("Catalog fetch skipped: {primary_err}"));
                        sink.send(WorkerEvent::CatalogLoaded {
                            catalog: base_catalog.clone(),
                            from_remote: false,
                            warning: Some(short),
                        });
                        base_catalog
                    }
                }
            }
        } else {
            base_catalog
        };

        // 2. Probe winget.
        let winget_ver = probe_winget();
        sink.send(WorkerEvent::WingetProbed {
            version: winget_ver.clone(),
        });

        // 3. Scan Windows Uninstall registry.
        let records = scan_uninstall_registry();

        // 4. Query winget list & upgrade (once for all winget apps).
        let (winget_installed, winget_upgrades) = if winget_ver.is_some() {
            let list_map = match run_captured("winget.exe", &args_list()) {
                Ok((_code, out)) => index_by_id(parse_winget_table(&out)),
                Err(e) => {
                    warnings.push(format!("winget list failed: {e}"));
                    HashMap::new()
                }
            };
            let upg_map = match run_captured("winget.exe", &args_upgrade_list()) {
                Ok((_code, out)) => index_by_id(parse_winget_table(&out)),
                Err(e) => {
                    warnings.push(format!("winget upgrade failed: {e}"));
                    HashMap::new()
                }
            };
            (list_map, upg_map)
        } else {
            (HashMap::new(), HashMap::new())
        };

        // 5. Merge base catalog + custom apps and resolve every item.
        let custom_ids: std::collections::HashSet<String> = custom_apps
            .iter()
            .map(|a| a.id.to_ascii_lowercase())
            .collect();
        let all_apps = merge_apps(&active_catalog.apps, &custom_apps);

        let mut release_cache = ReleaseCache::load(&paths.release_cache_file);
        let now = unix_now_secs();
        let mut cache_dirty = false;
        let mut items = Vec::with_capacity(all_apps.len());

        for app in all_apps {
            let is_custom = custom_ids.contains(&app.id.to_ascii_lowercase());
            let mut item = AppItem::new(app.clone(), is_custom);

            match &app.source {
                AppSource::GithubRelease(gh) => {
                    let (rec, launch, fallback_only) = match_github_app(&app, gh, &records);
                    item.launch_path = launch;
                    item.installed_record = rec.clone();

                    let cache_key = format!("{}/{}", gh.owner, gh.repo).to_ascii_lowercase();
                    let rel_opt = if !force_refresh {
                        release_cache
                            .get_fresh(&cache_key, now, GITHUB_CACHE_TTL_SECS)
                            .filter(|r| r.setup_download_url.is_some())
                            .cloned()
                    } else {
                        None
                    };

                    let release = match rel_opt {
                        Some(cached) => Some(cached),
                        None => {
                            let url = releases_list_api_url(&gh.owner, &gh.repo);
                            match http_get_text(&url, "Accept: application/vnd.github+json\r\n") {
                                Ok(json) => match parse_github_releases_json(&json, gh) {
                                    Ok(info) => {
                                        release_cache.insert(cache_key, info.clone(), now);
                                        cache_dirty = true;
                                        Some(info)
                                    }
                                    Err(e) => {
                                        warnings.push(format!("{}: {e}", app.name));
                                        None
                                    }
                                },
                                Err(e) => {
                                    // Keep stale cache entry if network/rate limit hit.
                                    if let Some(stale) = release_cache
                                        .entries
                                        .get(&cache_key)
                                        .filter(|c| c.release.setup_download_url.is_some())
                                    {
                                        Some(stale.release.clone())
                                    } else {
                                        item.last_error = Some(e.clone());
                                        warnings.push(format!("{}: {e}", app.name));
                                        None
                                    }
                                }
                            }
                        }
                    };

                    item.latest_release = release.clone();
                    item.status = compute_github_status(&rec, fallback_only, release.as_ref());
                }
                AppSource::Winget(wg) => {
                    let key = wg.package_id.to_ascii_lowercase();
                    item.launch_path = resolve_winget_launch(&app, wg, &records);
                    if let Some(upg) = winget_upgrades.get(&key) {
                        item.status = AppStatus::UpdateAvailable {
                            installed: upg.version.clone(),
                            available: upg
                                .available
                                .clone()
                                .unwrap_or_else(|| "newer".to_string()),
                        };
                    } else if let Some(inst) = winget_installed.get(&key) {
                        if let Some(avail) = inst.available.as_deref() {
                            item.status = AppStatus::UpdateAvailable {
                                installed: inst.version.clone(),
                                available: avail.to_string(),
                            };
                        } else {
                            item.status = AppStatus::Installed {
                                version: Some(inst.version.clone()),
                                fallback_exe_only: false,
                            };
                        }
                    } else if winget_ver.is_none() {
                        item.status = AppStatus::Unknown;
                    } else {
                        item.status = AppStatus::NotInstalled;
                    }
                }
            }

            items.push(item);
        }

        // 6. Cache catalog icon PNGs locally for apps that specify icon_url (covers uninstalled apps & Rust Explorer).
        let dummy_cancel = AtomicBool::new(false);
        let _ = fs::create_dir_all(&paths.icons_dir);
        for item in &items {
            if let Some(icon_url) = item.catalog.icon_url.as_deref() {
                if icon_url.starts_with("https://") {
                    let dest = paths.icons_dir.join(format!("{}.png", item.catalog.id));
                    if !dest.exists() {
                        let _ = http_download_file(icon_url, &dest, &dummy_cancel, |_, _| {});
                    }
                }
            }
        }

        if cache_dirty {
            let _ = release_cache.save(&paths.release_cache_file);
        }

        sink.send(WorkerEvent::AppsRefreshed {
            items,
            errors: warnings,
        });
    });
}

fn compute_github_status(
    record: &Option<InstalledRecord>,
    fallback_exe_only: bool,
    release: Option<&ReleaseInfo>,
) -> AppStatus {
    if let Some(rec) = record {
        let installed_ver = rec.display_version.as_deref().unwrap_or("").trim();
        if let Some(rel) = release {
            if !installed_ver.is_empty() && is_newer_version(installed_ver, &rel.tag_name) {
                return AppStatus::UpdateAvailable {
                    installed: format_version_tag(installed_ver),
                    available: format_version_tag(&rel.tag_name),
                };
            }
        }
        AppStatus::Installed {
            version: (!installed_ver.is_empty()).then(|| format_version_tag(installed_ver)),
            fallback_exe_only: false,
        }
    } else if fallback_exe_only {
        // Sibling binaries have no VS_VERSIONINFO resource: report unknown version honestly.
        AppStatus::Installed {
            version: None,
            fallback_exe_only: true,
        }
    } else {
        AppStatus::NotInstalled
    }
}

pub fn spawn_winget_search(sink: EventSink, query: String) {
    thread::spawn(move || {
        let q = query.trim().to_string();
        if q.is_empty() {
            sink.send(WorkerEvent::SearchResults {
                query: q,
                results: Ok(Vec::new()),
            });
            return;
        }
        let res = run_captured("winget.exe", &args_search(&q)).map(|(_code, out)| {
            parse_winget_table(&out)
                .into_iter()
                .take(30)
                .collect::<Vec<_>>()
        });
        sink.send(WorkerEvent::SearchResults {
            query: q,
            results: res,
        });
    });
}

pub fn spawn_job(
    sink: EventSink,
    paths: AppPaths,
    job: QueuedJob,
    item: AppItem,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let outcome = execute_job(&sink, &paths, &job, &item, &cancel);
        sink.send(WorkerEvent::JobFinished { job, outcome });
    });
}

fn execute_job(
    sink: &EventSink,
    paths: &AppPaths,
    job: &QueuedJob,
    item: &AppItem,
    cancel: &AtomicBool,
) -> JobOutcome {
    sink.send(WorkerEvent::JobLog {
        line: format!("=== {} {} ===", job.kind.verb_gerund(), item.catalog.name),
    });

    match &item.catalog.source {
        AppSource::GithubRelease(gh) => match job.kind {
            JobKind::Install | JobKind::Update => {
                // Guard running apps that do not implement --wait-pid.
                if job.kind == JobKind::Update && !job.is_self_update && !gh.supports_wait_pid {
                    if let Some(exe) = gh.exe_name.as_deref() {
                        if is_process_running(exe) {
                            sink.send(WorkerEvent::JobLog {
                                line: format!(
                                    "{} is currently running ({exe}) and cannot update while open.",
                                    item.catalog.name
                                ),
                            });
                            return JobOutcome::SkippedRunning {
                                exe_name: exe.to_string(),
                            };
                        }
                    }
                }

                // Resolve latest release if not yet cached.
                let release = match item.latest_release.clone() {
                    Some(r) => r,
                    None => {
                        let url = releases_list_api_url(&gh.owner, &gh.repo);
                        sink.send(WorkerEvent::JobProgress {
                            app_id: job.app_id.clone(),
                            kind: job.kind,
                            label: "Fetching release info...".into(),
                            progress: None,
                        });
                        match http_get_text(&url, "Accept: application/vnd.github+json\r\n")
                            .and_then(|json| parse_github_releases_json(&json, gh))
                        {
                            Ok(r) => r,
                            Err(e) => return JobOutcome::Failed(e),
                        }
                    }
                };

                let Some(dl_url) = release.setup_download_url.as_deref() else {
                    return JobOutcome::Failed(
                        "No matching Windows setup .exe asset found in latest release.".into(),
                    );
                };
                let asset_name = release
                    .setup_asset_name
                    .as_deref()
                    .unwrap_or("setup.exe");
                let dest = paths.download_dir.join(format!(
                    "{}-{}-{}",
                    item.catalog.id,
                    release.tag_name.replace(['/', '\\', ':'], "_"),
                    asset_name
                ));

                sink.send(WorkerEvent::JobLog {
                    line: format!("Downloading {dl_url}"),
                });
                let sink_dl = sink.clone();
                let app_id_dl = job.app_id.clone();
                let kind_dl = job.kind;
                let mut last_pct = 200u32;
                let dl_res = http_download_file(dl_url, &dest, cancel, |read, total| {
                    let frac = total.filter(|&t| t > 0).map(|t| (read as f32 / t as f32).clamp(0.0, 1.0));
                    let pct = frac.map(|f| (f * 100.0) as u32).unwrap_or(101);
                    if pct != last_pct {
                        last_pct = pct;
                        let label = match total {
                            Some(t) if t > 0 => {
                                format!("Downloading {:.1}/{:.1} MB", read as f64 / 1_048_576.0, t as f64 / 1_048_576.0)
                            }
                            _ => format!("Downloading {:.1} MB", read as f64 / 1_048_576.0),
                        };
                        sink_dl.send(WorkerEvent::JobProgress {
                            app_id: app_id_dl.clone(),
                            kind: kind_dl,
                            label,
                            progress: frac,
                        });
                    }
                });

                if let Err(e) = dl_res {
                    let _ = fs::remove_file(&dest);
                    if e.contains("cancelled") {
                        return JobOutcome::Cancelled;
                    }
                    return JobOutcome::Failed(e);
                }

                // Optional SHA-256 verification via Windows CNG.
                if let Some(expected) = release.setup_sha256.as_deref() {
                    sink.send(WorkerEvent::JobProgress {
                        app_id: job.app_id.clone(),
                        kind: job.kind,
                        label: "Verifying checksum...".into(),
                        progress: None,
                    });
                    sink.send(WorkerEvent::JobLog {
                        line: "Verifying SHA-256 checksum...".into(),
                    });
                    match sha256_file(&dest) {
                        Ok(actual) if actual.eq_ignore_ascii_case(expected) => {
                            sink.send(WorkerEvent::JobLog {
                                line: "SHA-256 verified OK.".into(),
                            });
                        }
                        Ok(actual) => {
                            let _ = fs::remove_file(&dest);
                            return JobOutcome::Failed(format!(
                                "SHA-256 mismatch (expected {expected}, got {actual})."
                            ));
                        }
                        Err(e) => {
                            let _ = fs::remove_file(&dest);
                            return JobOutcome::Failed(e);
                        }
                    }
                }

                if job.is_self_update {
                    sink.send(WorkerEvent::JobLog {
                        line: "Launching self-update installer and exiting...".into(),
                    });
                    return match spawn_self_update_installer(&dest, std::process::id()) {
                        Ok(()) => {
                            sink.send(WorkerEvent::SelfUpdateLaunched);
                            JobOutcome::Success
                        }
                        Err(e) => JobOutcome::Failed(e),
                    };
                }

                let mut args = gh.silent_install_args.clone();
                if args.is_empty() {
                    args.push("--silent".to_string());
                }
                sink.send(WorkerEvent::JobProgress {
                    app_id: job.app_id.clone(),
                    kind: job.kind,
                    label: "Running installer...".into(),
                    progress: None,
                });
                sink.send(WorkerEvent::JobLog {
                    line: format!("Running {} {}", dest.display(), args.join(" ")),
                });

                let exit = run_installer_wait(&dest, &args);
                let _ = fs::remove_file(&dest);
                match exit {
                    Ok(0) => {
                        sink.send(WorkerEvent::JobLog {
                            line: format!("{} completed successfully.", item.catalog.name),
                        });
                        JobOutcome::Success
                    }
                    Ok(code) => JobOutcome::Failed(format!("Installer exited with code {code}.")),
                    Err(e) => JobOutcome::Failed(e),
                }
            }
            JobKind::Uninstall => {
                if let Some(exe) = gh.exe_name.as_deref() {
                    if is_process_running(exe) {
                        return JobOutcome::SkippedRunning {
                            exe_name: exe.to_string(),
                        };
                    }
                }
                let rec = item.installed_record.as_ref();
                let mut cmd_pair: Option<(std::path::PathBuf, Vec<String>)> = None;

                if let Some(r) = rec {
                    if let Some(q) = r.quiet_uninstall_string.as_deref() {
                        if let Some((exe, args)) = split_command_line(q) {
                            cmd_pair = Some((exe.into(), args));
                        }
                    } else if let Some(u) = r.uninstall_string.as_deref() {
                        if let Some((exe, args)) = split_command_line(u) {
                            cmd_pair = Some((exe.into(), args));
                        }
                    } else if let Some(loc) = &r.install_location {
                        let p = loc.join("uninstall.exe");
                        if p.exists() {
                            cmd_pair = Some((p, gh.silent_uninstall_args.clone()));
                        }
                    }
                }

                let Some((exe, args)) = cmd_pair else {
                    return JobOutcome::Failed("Could not locate uninstaller executable.".into());
                };
                sink.send(WorkerEvent::JobProgress {
                    app_id: job.app_id.clone(),
                    kind: job.kind,
                    label: "Uninstalling...".into(),
                    progress: None,
                });
                sink.send(WorkerEvent::JobLog {
                    line: format!("Running {} {}", exe.display(), args.join(" ")),
                });
                match run_installer_wait(&exe, &args) {
                    Ok(0) => JobOutcome::Success,
                    Ok(code) => JobOutcome::Failed(format!("Uninstaller exited with code {code}.")),
                    Err(e) => JobOutcome::Failed(e),
                }
            }
        },
        AppSource::Winget(wg) => {
            let args = match job.kind {
                JobKind::Install => args_install(&wg.package_id),
                JobKind::Update => args_upgrade(&wg.package_id),
                JobKind::Uninstall => args_uninstall(&wg.package_id),
            };
            sink.send(WorkerEvent::JobProgress {
                app_id: job.app_id.clone(),
                kind: job.kind,
                label: format!("{} via winget...", job.kind.verb_gerund()),
                progress: None,
            });
            sink.send(WorkerEvent::JobLog {
                line: format!("winget.exe {}", args.join(" ")),
            });
            let sink_line = sink.clone();
            match run_streaming("winget.exe", &args, |line| {
                sink_line.send(WorkerEvent::JobLog { line });
            }) {
                Ok(0) => JobOutcome::Success,
                Ok(code) => JobOutcome::Failed(format!("winget exited with code {code} (see log).")),
                Err(e) => JobOutcome::Failed(e),
            }
        }
    }
}
