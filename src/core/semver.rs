#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Parses strings such as `"v0.3.0"`, `"1.2"`, or `"0.3.0-rc1+build.4"` into a [`SemVer`].
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

/// Returns `true` when `remote_tag` represents a strictly newer version than `current`.
/// Pre-release tags matching a stable version are treated as older.
pub fn is_newer_version(current: &str, remote_tag: &str) -> bool {
    let (Some(cur), Some(rem)) = (parse_semver(current), parse_semver(remote_tag)) else {
        return false;
    };
    if rem > cur {
        true
    } else if rem == cur {
        let cur_pre = current.split('+').next().unwrap_or(current).contains('-');
        let rem_pre = remote_tag.split('+').next().unwrap_or(remote_tag).contains('-');
        cur_pre && !rem_pre
    } else {
        false
    }
}

/// Normalizes a display tag for UI consistency (e.g. `"0.3.0"` -> `"v0.3.0"`, `"v0.3.0"` -> `"v0.3.0"`).
pub fn format_version_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if parse_semver(trimmed).is_some() && !trimmed.starts_with(['v', 'V']) {
        format!("v{trimmed}")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_prefixed_versions() {
        assert_eq!(
            parse_semver("v0.3.0"),
            Some(SemVer {
                major: 0,
                minor: 3,
                patch: 0
            })
        );
        assert_eq!(
            parse_semver("1.2"),
            Some(SemVer {
                major: 1,
                minor: 2,
                patch: 0
            })
        );
        assert_eq!(
            parse_semver("2.0.1-beta.1+meta"),
            Some(SemVer {
                major: 2,
                minor: 0,
                patch: 1
            })
        );
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver(""), None);
    }

    #[test]
    fn compares_versions_and_prereleases() {
        assert!(is_newer_version("0.3.0", "v0.4.0"));
        assert!(is_newer_version("v0.3.0", "v0.3.1"));
        assert!(is_newer_version("0.3.0-rc1", "0.3.0"));
        assert!(!is_newer_version("0.3.0", "0.3.0-rc1"));
        assert!(!is_newer_version("0.4.0", "v0.3.9"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
    }

    #[test]
    fn formats_version_tags() {
        assert_eq!(format_version_tag("0.3.0"), "v0.3.0");
        assert_eq!(format_version_tag("v0.3.0"), "v0.3.0");
        assert_eq!(format_version_tag("ad 9.8.2"), "ad 9.8.2");
    }
}
