use std::collections::VecDeque;
use std::path::PathBuf;

use crate::core::catalog::CatalogApp;
use crate::core::github::ReleaseInfo;
use crate::core::registry::InstalledRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavView {
    AllApps,
    Installed,
    Updates,
    Discover,
    Drivers,
    Settings,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppStatus {
    Unknown,
    NotInstalled,
    Installed {
        version: Option<String>,
        fallback_exe_only: bool,
    },
    UpdateAvailable {
        installed: String,
        available: String,
    },
    Queued {
        action: JobKind,
    },
    Running {
        action: JobKind,
        label: String,
        progress: Option<f32>,
    },
    Failed {
        message: String,
    },
}

impl AppStatus {
    pub fn is_installed(&self) -> bool {
        matches!(
            self,
            Self::Installed { .. } | Self::UpdateAvailable { .. }
        )
    }

    pub fn has_update(&self) -> bool {
        matches!(self, Self::UpdateAvailable { .. })
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Queued { .. } | Self::Running { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Install,
    Update,
    Uninstall,
}

impl JobKind {
    pub fn verb_gerund(self) -> &'static str {
        match self {
            Self::Install => "Installing",
            Self::Update => "Updating",
            Self::Uninstall => "Uninstalling",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppItem {
    pub catalog: CatalogApp,
    pub is_custom: bool,
    pub status: AppStatus,
    pub installed_record: Option<InstalledRecord>,
    pub launch_path: Option<PathBuf>,
    pub latest_release: Option<ReleaseInfo>,
    pub last_error: Option<String>,
}

impl AppItem {
    pub fn new(catalog: CatalogApp, is_custom: bool) -> Self {
        Self {
            catalog,
            is_custom,
            status: AppStatus::Unknown,
            installed_record: None,
            launch_path: None,
            latest_release: None,
            last_error: None,
        }
    }

    pub fn matches_filter(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.catalog.name.to_ascii_lowercase().contains(&q)
            || self.catalog.tagline.to_ascii_lowercase().contains(&q)
            || self.catalog.category.to_ascii_lowercase().contains(&q)
            || self.catalog.id.to_ascii_lowercase().contains(&q)
            || self.catalog.description.to_ascii_lowercase().contains(&q)
    }

    pub fn is_self_app(&self) -> bool {
        self.catalog.id.eq_ignore_ascii_case("rust-app-manager")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedJob {
    pub app_id: String,
    pub app_name: String,
    pub kind: JobKind,
    pub from_batch: bool,
    pub is_self_update: bool,
}

/// Sequential single-lane job queue.
/// Guarantees self-updates always sit at the tail of the queue so other jobs complete first.
#[derive(Debug, Default)]
pub struct JobQueue {
    items: VecDeque<QueuedJob>,
    pub active: Option<QueuedJob>,
    pub batch_failures: usize,
    pub skipped_running: Vec<String>,
}

impl JobQueue {
    pub fn enqueue(&mut self, job: QueuedJob) -> bool {
        if self.active.as_ref().is_some_and(|a| a.app_id == job.app_id)
            || self.items.iter().any(|j| j.app_id == job.app_id)
        {
            return false;
        }
        if job.is_self_update {
            self.items.push_back(job);
        } else {
            // Insert before any trailing self-update job.
            if let Some(pos) = self.items.iter().position(|j| j.is_self_update) {
                self.items.insert(pos, job);
            } else {
                self.items.push_back(job);
            }
        }
        true
    }

    pub fn pop_next(&mut self) -> Option<QueuedJob> {
        let next = self.items.pop_front()?;
        self.active = Some(next.clone());
        Some(next)
    }

    pub fn finish_active(&mut self, failed: bool) -> Option<QueuedJob> {
        let finished = self.active.take()?;
        if failed && finished.from_batch {
            self.batch_failures += 1;
        }
        Some(finished)
    }

    pub fn should_pause_self_update(&self) -> bool {
        self.batch_failures > 0
            && self
                .items
                .front()
                .is_some_and(|j| j.is_self_update && j.from_batch)
    }

    pub fn cancel_pending(&mut self) -> Vec<QueuedJob> {
        self.items.drain(..).collect()
    }

    pub fn pending_len(&self) -> usize {
        self.items.len()
    }

    pub fn is_idle(&self) -> bool {
        self.active.is_none() && self.items.is_empty()
    }

    pub fn reset_batch_stats_if_idle(&mut self) {
        if self.is_idle() {
            self.batch_failures = 0;
            self.skipped_running.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, self_update: bool, from_batch: bool) -> QueuedJob {
        QueuedJob {
            app_id: id.into(),
            app_name: id.into(),
            kind: JobKind::Update,
            from_batch,
            is_self_update: self_update,
        }
    }

    #[test]
    fn self_update_always_runs_last_and_dedups() {
        let mut q = JobQueue::default();
        assert!(q.enqueue(job("rust-app-manager", true, true)));
        assert!(q.enqueue(job("rust-explorer", false, true)));
        assert!(!q.enqueue(job("rust-explorer", false, true)));
        assert!(q.enqueue(job("git", false, true)));

        assert_eq!(q.pop_next().unwrap().app_id, "rust-explorer");
        q.finish_active(false);
        assert_eq!(q.pop_next().unwrap().app_id, "git");
        q.finish_active(true);
        assert!(q.should_pause_self_update());
        assert_eq!(q.pop_next().unwrap().app_id, "rust-app-manager");
    }
}
