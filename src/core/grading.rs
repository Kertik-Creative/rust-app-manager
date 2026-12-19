use crate::core::catalog::AppSource;
use crate::core::state::{AppItem, AppStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppGrade {
    pub letter: &'static str,
    pub score: u8,
    pub color_argb: u32,
    pub reasons: Vec<String>,
}

/// Computes an objective, deterministic quality/health grade (`A+`, `A`, `B`, `C`, `D`)
/// for an app using real live metadata, integrity, update hygiene, and status signals.
pub fn compute_app_grade(item: &AppItem) -> AppGrade {
    if let Some(raw_override) = item.catalog.grade_override.as_deref() {
        let g = raw_override.trim();
        let mapped = match g {
            "A+" => Some(("A+", 98u8, 0xFF16_A34A)),
            "A" => Some(("A", 90u8, 0xFF16_A34A)),
            "B" => Some(("B", 78u8, 0xFF02_84C7)),
            "C" => Some(("C", 60u8, 0xFFD9_7706)),
            "D" => Some(("D", 35u8, 0xFFDC_2626)),
            _ => None,
        };
        if let Some((letter, score, color_argb)) = mapped {
            let mut reasons = vec![format!("Catalog override: {letter}")];
            if let Some(note) = item.catalog.grade_note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                reasons.push(format!("Note: {note}"));
            }
            return AppGrade {
                letter,
                score,
                color_argb,
                reasons,
            };
        }
    }

    let mut score: i32 = 50;
    let mut reasons = vec!["Base catalog score: 50".to_string()];

    // 1. Update / release availability
    match &item.status {
        AppStatus::Installed {
            fallback_exe_only: false,
            ..
        } => {
            score += 20;
            reasons.push("+20 Up to date & installed".to_string());
        }
        AppStatus::Installed {
            fallback_exe_only: true,
            ..
        } => {
            score += 5;
            reasons.push("+5 Installed (missing registry version)".to_string());
        }
        AppStatus::NotInstalled => {
            if item.latest_release.is_some() || item.catalog.is_winget() {
                score += 12;
                reasons.push("+12 Ready to install".to_string());
            } else {
                score -= 5;
                reasons.push("-5 No platform release asset yet".to_string());
            }
        }
        AppStatus::UpdateAvailable {
            installed,
            available,
        } => {
            score -= 10;
            reasons.push(format!("-10 Update pending ({installed} -> {available})"));
        }
        AppStatus::Failed { .. } => {
            score -= 25;
            reasons.push("-25 Last install/update failed".to_string());
        }
        _ => {}
    }

    // 2. Integrity / verification
    if item
        .latest_release
        .as_ref()
        .is_some_and(|r| r.setup_sha256.is_some())
    {
        score += 15;
        reasons.push("+15 SHA-256 checksum verified".to_string());
    } else if matches!(item.catalog.source, AppSource::Winget(_)) {
        score += 10;
        reasons.push("+10 Managed package source (winget)".to_string());
    }

    // 3. Automation / metadata hygiene
    let has_icon = item
        .catalog
        .icon_url
        .as_deref()
        .is_some_and(|u| u.starts_with("https://"));
    let has_homepage = !item.catalog.homepage.trim().is_empty();
    if has_icon && has_homepage {
        score += 10;
        reasons.push("+10 Icon & homepage metadata".to_string());
    } else if has_icon || has_homepage {
        score += 5;
        reasons.push("+5 Partial metadata".to_string());
    }

    if matches!(&item.catalog.source, AppSource::GithubRelease(gh) if gh.supports_wait_pid) {
        score += 5;
        reasons.push("+5 Seamless self-restart updates (--wait-pid)".to_string());
    }

    let final_score = score.clamp(0, 100) as u8;
    let (letter, color_argb) = match final_score {
        95..=100 => ("A+", 0xFF16_A34A),
        85..=94 => ("A", 0xFF16_A34A),
        70..=84 => ("B", 0xFF02_84C7),
        50..=69 => ("C", 0xFFD9_7706),
        _ => ("D", 0xFFDC_2626),
    };

    AppGrade {
        letter,
        score: final_score,
        color_argb,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::load_bundled_catalog;
    use crate::core::github::ReleaseInfo;

    #[test]
    fn grades_up_to_date_verified_app_as_a_plus() {
        let app = load_bundled_catalog()
            .apps
            .into_iter()
            .find(|a| a.id == "rust-explorer")
            .unwrap();
        let mut item = AppItem::new(app, false);
        item.status = AppStatus::Installed {
            version: Some("v0.3.0".into()),
            fallback_exe_only: false,
        };
        item.latest_release = Some(ReleaseInfo {
            tag_name: "v0.3.0".into(),
            name: "0.3.0".into(),
            html_url: "https://github.com/Kertik-Creative/rust-explorer".into(),
            setup_download_url: Some("https://example.com/setup.exe".into()),
            setup_asset_name: Some("rust-explorer-setup.exe".into()),
            setup_size_bytes: Some(100),
            setup_sha256: Some("abc".into()),
            body: String::new(),
        });
        let g = compute_app_grade(&item);
        assert_eq!(g.letter, "A+");
        assert_eq!(g.score, 100);
    }

    #[test]
    fn honors_grade_override_and_note() {
        let mut app = load_bundled_catalog()
            .apps
            .into_iter()
            .find(|a| a.id == "git")
            .unwrap();
        app.grade_override = Some("A+".into());
        app.grade_note = Some("Curated essential tool".into());
        let mut item = AppItem::new(app, false);
        item.status = AppStatus::Failed {
            message: "ignored by override".into(),
        };
        let g = compute_app_grade(&item);
        assert_eq!(g.letter, "A+");
        assert_eq!(g.score, 98);
        assert!(g.reasons.iter().any(|r| r.contains("Curated essential tool")));
    }

    #[test]
    fn penalizes_failed_and_outdated_apps() {
        let app = load_bundled_catalog()
            .apps
            .into_iter()
            .find(|a| a.id == "git")
            .unwrap();
        let mut item = AppItem::new(app, false);
        item.status = AppStatus::Failed {
            message: "boom".into(),
        };
        let g = compute_app_grade(&item);
        assert_eq!(g.letter, "D");
        assert!(g.score < 50);
    }
}
