use std::path::PathBuf;

/// Metadata extracted from a Windows Uninstall registry key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRecord {
    pub key_name: String,
    pub display_name: String,
    pub display_version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub display_icon: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub is_hkcu: bool,
}

/// Splits a Windows command-line string into `(program_path, args)` respecting quoted paths.
pub fn split_command_line(raw: &str) -> Option<(String, Vec<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        let mut token = String::new();
        if ch == '"' {
            chars.next();
            while let Some(c) = chars.next() {
                if c == '"' {
                    break;
                }
                token.push(c);
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                token.push(c);
                chars.next();
            }
        }
        if !token.is_empty() {
            parts.push(token);
        }
    }
    let mut iter = parts.into_iter();
    let program = iter.next()?;
    let args = iter.collect();
    Some((program, args))
}

/// Extracts an executable path from `DisplayIcon` (stripping trailing `,0` index and quotes).
pub fn parse_display_icon_exe(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split(',').next().unwrap_or("")
    }
    .trim();
    if cleaned.to_ascii_lowercase().ends_with(".exe") {
        Some(PathBuf::from(cleaned))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_uninstall_commands() {
        let (exe, args) =
            split_command_line(r#""C:\Users\Alice\AppData\Local\Programs\Rust Explorer\uninstall.exe" --uninstall --silent"#)
                .unwrap();
        assert_eq!(
            exe,
            r"C:\Users\Alice\AppData\Local\Programs\Rust Explorer\uninstall.exe"
        );
        assert_eq!(args, vec!["--uninstall", "--silent"]);
    }

    #[test]
    fn extracts_exe_from_display_icon() {
        assert_eq!(
            parse_display_icon_exe(r#""C:\Apps\rust-snip.exe",0"#),
            Some(PathBuf::from(r"C:\Apps\rust-snip.exe"))
        );
        assert_eq!(
            parse_display_icon_exe(r"C:\Apps\rust-snip.exe,0"),
            Some(PathBuf::from(r"C:\Apps\rust-snip.exe"))
        );
        assert_eq!(parse_display_icon_exe(r"C:\Apps\icon.ico"), None);
    }
}
