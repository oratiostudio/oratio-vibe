//! `runner.json` in the app's data folder. The owner writes it by hand; nothing in this crate creates or
//! changes it. Every problem with it means "off".
//!
//! ```json
//! { "enabled": true, "repositories": ["owner/name"] }
//! ```

use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_REPOSITORIES: usize = 100;

pub fn settings_file(data_dir: &Path) -> PathBuf {
    data_dir.join("runner.json")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    enabled: bool,
    #[serde(default)]
    repositories: Vec<String>,
}

/// Proof that the settings file turned the runner on. Only [`load`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enabled {
    repositories: BTreeSet<String>,
}

impl Enabled {
    pub fn repositories(&self) -> impl Iterator<Item = &str> {
        self.repositories.iter().map(String::as_str)
    }

    /// `repository` must already be in the form [`repository`] returns.
    pub fn allows(&self, repository: &str) -> bool {
        self.repositories.contains(repository)
    }
}

/// Why the runner is off. The messages never quote the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    Missing,
    Unreadable,
    Malformed,
    Disabled,
}

impl std::fmt::Display for Off {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Off::Missing => "there is no settings file",
            Off::Unreadable => "the settings file cannot be read",
            Off::Malformed => "the settings file is not valid",
            Off::Disabled => "the settings file says it is off",
        })
    }
}

/// A repository as `owner/name`, lower-cased so two spellings cannot hold two run locks.
pub fn repository(s: &str) -> Option<String> {
    let (owner, name) = s.split_once('/')?;
    let owner_ok = !owner.is_empty()
        && owner.len() <= 39
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let name_ok = !matches!(name, "" | "." | "..")
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    (owner_ok && name_ok).then(|| s.to_ascii_lowercase())
}

pub fn load(data_dir: &Path) -> Result<Enabled, Off> {
    let path = settings_file(data_dir);
    let meta = fs::metadata(&path).map_err(|e| {
        if e.kind() == ErrorKind::NotFound {
            Off::Missing
        } else {
            Off::Unreadable
        }
    })?;
    // A pipe or a device could block or never end.
    if !meta.is_file() {
        return Err(Off::Unreadable);
    }
    let mut text = String::new();
    fs::File::open(&path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|_| Off::Unreadable)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(Off::Malformed);
    }
    // Windows editors may add a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // serde also reads a struct from an array, so `[true]` would turn the runner on.
    if !text.trim_start().starts_with('{') {
        return Err(Off::Malformed);
    }
    let raw: Raw = serde_json::from_str(text).map_err(|_| Off::Malformed)?;
    if raw.repositories.len() > MAX_REPOSITORIES {
        return Err(Off::Malformed);
    }
    // One bad entry rejects the whole file: a typo must not leave a partly understood allow-list.
    let repositories = raw
        .repositories
        .iter()
        .map(|r| repository(r))
        .collect::<Option<BTreeSet<_>>>()
        .ok_or(Off::Malformed)?;
    if !raw.enabled {
        return Err(Off::Disabled);
    }
    Ok(Enabled { repositories })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_text(text: &str) -> Result<Enabled, Off> {
        let d = tempfile::tempdir().unwrap();
        fs::write(settings_file(d.path()), text).unwrap();
        load(d.path())
    }

    #[test]
    fn off_without_a_file() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), Err(Off::Missing));
        assert_eq!(load(&d.path().join("no-such-folder")), Err(Off::Missing));
    }

    #[test]
    fn off_when_malformed() {
        for text in [
            "",
            "{",
            "true",
            "[]",
            "[true]",
            r#"[true,["a/b"]]"#,
            r#"{"enabled":false,"enabled":true}"#,
            "{}",
            r#"{"enabled":"true"}"#,
            r#"{"enabled":1}"#,
            r#"{"enabled":true,"extra":1}"#,
            r#"{"enabled":true,"repositories":"a/b"}"#,
            r#"{"enabled":true,"repositories":["a/b","nope"]}"#,
            r#"{"enabled":true,"repositories":["a/.."]}"#,
            r#"{"enabled":true,"repositories":["a/b/c"]}"#,
        ] {
            assert_eq!(load_text(text), Err(Off::Malformed), "{text}");
        }
        let big = format!(r#"{{"enabled":true}}{}"#, " ".repeat(MAX_BYTES as usize));
        assert_eq!(load_text(&big), Err(Off::Malformed));
    }

    #[test]
    fn off_when_a_folder_is_in_the_way() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(settings_file(d.path())).unwrap();
        assert_eq!(load(d.path()), Err(Off::Unreadable));
    }

    #[test]
    fn a_byte_order_mark_is_accepted() {
        assert!(load_text("\u{feff}{\"enabled\":true}").is_ok());
    }

    #[test]
    fn disabled_and_enabled() {
        assert_eq!(
            load_text(r#"{"enabled":false,"repositories":["a/b"]}"#),
            Err(Off::Disabled)
        );
        let on = load_text(r#"{"enabled":true,"repositories":["Owner/Name.js"]}"#).unwrap();
        assert!(on.allows("owner/name.js"));
        assert!(!on.allows("owner/other"));
        assert_eq!(
            load_text(r#"{"enabled":true}"#)
                .unwrap()
                .repositories()
                .count(),
            0
        );
    }
}
