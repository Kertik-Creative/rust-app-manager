use std::collections::HashMap;

/// A parsed row from `winget list`, `winget upgrade`, or `winget search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WingetPackage {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: Option<String>,
}

/// Builds `winget list` arguments scoped strictly to `--source winget`.
pub fn args_list() -> Vec<String> {
    vec![
        "list".into(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
    ]
}

/// Builds `winget upgrade` arguments scoped strictly to `--source winget`.
pub fn args_upgrade_list() -> Vec<String> {
    vec![
        "upgrade".into(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
    ]
}

/// Builds `winget search` arguments scoped strictly to `--source winget`.
pub fn args_search(query: &str) -> Vec<String> {
    vec![
        "search".into(),
        query.trim().to_string(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
    ]
}

/// Builds `winget install` arguments for an exact package ID.
pub fn args_install(package_id: &str) -> Vec<String> {
    vec![
        "install".into(),
        "--id".into(),
        package_id.trim().to_string(),
        "--exact".into(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
        "--accept-package-agreements".into(),
        "--disable-interactivity".into(),
    ]
}

/// Builds `winget upgrade` arguments for an exact package ID.
pub fn args_upgrade(package_id: &str) -> Vec<String> {
    vec![
        "upgrade".into(),
        "--id".into(),
        package_id.trim().to_string(),
        "--exact".into(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
        "--accept-package-agreements".into(),
        "--disable-interactivity".into(),
    ]
}

/// Builds `winget uninstall` arguments for an exact package ID.
pub fn args_uninstall(package_id: &str) -> Vec<String> {
    vec![
        "uninstall".into(),
        "--id".into(),
        package_id.trim().to_string(),
        "--exact".into(),
        "--source".into(),
        "winget".into(),
        "--accept-source-agreements".into(),
        "--disable-interactivity".into(),
    ]
}

/// Parses `winget` table output in a locale-independent way by anchoring on the
/// `----` separator line and slicing rows at the header column start offsets.
pub fn parse_winget_table(output: &str) -> Vec<WingetPackage> {
    let lines: Vec<String> = output
        .replace('\r', "\n")
        .lines()
        .map(strip_ansi)
        .collect();

    // Find the first separator line composed of at least 10 dashes (and spaces).
    let Some(sep_idx) = lines.iter().position(|line| is_separator_line(line)) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }

    // Header line is the non-empty line immediately above the separator line.
    let header_line = lines[..sep_idx]
        .iter()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(String::as_str)
        .unwrap_or("");
    let col_starts = detect_column_starts(header_line);
    if col_starts.len() < 3 {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for raw_line in &lines[sep_idx + 1..] {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Stop at trailing summary lines like "12 upgrades available." (no valid id column).
        let chars: Vec<char> = raw_line.chars().collect();
        if chars.len() <= col_starts[1] {
            continue;
        }

        let name = slice_col(&chars, col_starts[0], Some(col_starts[1]));
        let id_end = col_starts.get(2).copied();
        let id = slice_col(&chars, col_starts[1], id_end);
        let version_end = col_starts.get(3).copied();
        let version = slice_col(&chars, col_starts[2], version_end);
        let available = col_starts
            .get(3)
            .map(|&start| slice_col(&chars, start, col_starts.get(4).copied()))
            .filter(|s| !s.is_empty() && !s.starts_with("Tag:") && !s.starts_with("Command:"));

        // Valid winget package IDs do not contain spaces and must be non-empty.
        if id.is_empty() || id.contains(char::is_whitespace) || version.is_empty() {
            continue;
        }

        rows.push(WingetPackage {
            name,
            id,
            version,
            available,
        });
    }

    rows
}

/// Converts a list of `winget` rows into a case-insensitive map keyed by package ID.
/// When duplicate IDs appear (e.g. x64 + x86 builds), rows with an available update win.
pub fn index_by_id(packages: Vec<WingetPackage>) -> HashMap<String, WingetPackage> {
    let mut map: HashMap<String, WingetPackage> = HashMap::new();
    for pkg in packages {
        let key = pkg.id.to_ascii_lowercase();
        match map.get(&key) {
            Some(existing) if existing.available.is_some() && pkg.available.is_none() => {}
            _ => {
                map.insert(key, pkg);
            }
        }
    }
    map
}

fn is_separator_line(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 10 && t.chars().all(|c| c == '-' || c == '─')
}

fn detect_column_starts(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut prev_space = true;
    for (idx, ch) in header.chars().enumerate() {
        let is_space = ch.is_whitespace();
        if prev_space && !is_space {
            starts.push(idx);
        }
        prev_space = is_space;
    }
    starts
}

fn slice_col(chars: &[char], start: usize, end: Option<usize>) -> String {
    if start >= chars.len() {
        return String::new();
    }
    let stop = end.unwrap_or(chars.len()).min(chars.len());
    if stop <= start {
        return String::new();
    }
    chars[start..stop]
        .iter()
        .collect::<String>()
        .trim()
        .to_string()
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for esc_ch in chars.by_ref() {
                    if ('@'..='~').contains(&esc_ch) {
                        break;
                    }
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Winget exit code indicating "no matching package found".
pub const WINGET_EXIT_NO_APPLICABLE: i32 = -1978335212; // 0x8A150014

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_winget_list_with_duplicates() {
        let sample = "\
- \r\\ \rName                                                           Id                                      Version                   Available\r\n\
--------------------------------------------------------------------------------------------------------------------------------------------------\r\n\
7-Zip 26.06 (x64)                                              7zip.7zip                               26.06                     \r\n\
Amazon Corretto 8 (x64)                                        Amazon.Corretto.8.JDK                   1.8.0.512                 1.8.0.514\r\n\
Amazon Corretto 8 (x86)                                        Amazon.Corretto.8.JDK                   1.8.0.512                 \r\n\
AnyDesk                                                        AnyDesk.AnyDesk                         ad 9.8.2                  9.8.6\r\n";

        let rows = parse_winget_table(sample);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].id, "7zip.7zip");
        assert_eq!(rows[0].version, "26.06");
        assert_eq!(rows[0].available, None);
        assert_eq!(rows[3].version, "ad 9.8.2");
        assert_eq!(rows[3].available.as_deref(), Some("9.8.6"));

        let indexed = index_by_id(rows);
        assert_eq!(
            indexed["amazon.corretto.8.jdk"].available.as_deref(),
            Some("1.8.0.514")
        );
    }

    #[test]
    fn parses_non_english_winget_headers() {
        let german = "\
Name                  ID                 Version     Verfügbar\n\
-----------------------------------------------------------------\n\
Git                   Git.Git            2.56.0.4    2.56.1.2\n\
1 Aktualisierung verfügbar.\n";
        let rows = parse_winget_table(german);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "Git.Git");
        assert_eq!(rows[0].available.as_deref(), Some("2.56.1.2"));
    }

    #[test]
    fn handles_search_output_with_match_column() {
        let sample = "\
Name                       Id                        Version    Match\n\
---------------------------------------------------------------------------------\n\
Mozilla Firefox            Mozilla.Firefox           135.0      Moniker: firefox\n";
        let rows = parse_winget_table(sample);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "Mozilla.Firefox");
        assert_eq!(rows[0].version, "135.0");
    }

    #[test]
    fn handles_empty_or_no_separator_output() {
        assert!(parse_winget_table("No installed package found matching input criteria.").is_empty());
    }

    #[test]
    fn builders_always_scope_to_winget_source() {
        for args in [
            args_list(),
            args_upgrade_list(),
            args_search("vlc"),
            args_install("VideoLAN.VLC"),
            args_upgrade("VideoLAN.VLC"),
            args_uninstall("VideoLAN.VLC"),
        ] {
            let pair = args.windows(2).any(|w| w[0] == "--source" && w[1] == "winget");
            assert!(pair, "expected --source winget in {args:?}");
        }
    }
}
