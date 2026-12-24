//! Whether the app stays on when its window is closed, and whether it reads by itself: one small file in the app's data
//! folder, apart from the settings, because it is there before a folder was chosen.

use crate::{record, settings};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Staying {
    /// Closing the window keeps the app on. `None` until the owner has said so.
    pub keep: Option<bool>,
    /// Nothing is read by itself.
    pub paused: bool,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    #[serde(flatten)]
    staying: Staying,
}

pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("staying.json")
}

/// A file that cannot be read may have said "paused", so it is taken to: nothing is read until the owner resumes.
pub fn read(data_dir: &Path) -> Staying {
    let path = file(data_dir);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Staying::default(),
        _ => {}
    }
    let read = || -> Option<Staying> {
        let mut text = String::new();
        record::open(&path, OpenOptions::new().read(true))
            .ok()?
            .take(MAX_BYTES)
            .read_to_string(&mut text)
            .ok()?;
        let c: Contents = serde_json::from_str(&text).ok()?;
        (c.v == VERSION).then_some(c.staying)
    };
    read().unwrap_or(Staying {
        keep: None,
        paused: true,
    })
}

pub fn write(data_dir: &Path, staying: Staying) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&Contents {
        v: VERSION,
        staying,
    })
    .map_err(|e| e.to_string())?;
    settings::replace_file(&file(data_dir), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back_and_nothing_means_on_and_not_asked() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(read(t.path()), Staying::default());
        for keep in [None, Some(true), Some(false)] {
            for paused in [true, false] {
                let s = Staying { keep, paused };
                write(t.path(), s).unwrap();
                assert_eq!(read(t.path()), s);
            }
        }
    }

    #[test]
    fn a_damaged_file_never_starts_reading() {
        let t = tempfile::tempdir().unwrap();
        for text in [
            "",
            "{",
            r#"{"v":1}"#,
            r#"{"v":2,"keep":true,"paused":false}"#,
        ] {
            std::fs::write(file(t.path()), text).unwrap();
            let s = read(t.path());
            assert!(s.paused && s.keep.is_none(), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_neither_read_nor_written_through() {
        let t = tempfile::tempdir().unwrap();
        let other = t.path().join("other");
        std::fs::write(&other, r#"{"v":1,"keep":true,"paused":false}"#).unwrap();
        std::os::unix::fs::symlink(&other, file(t.path())).unwrap();
        assert!(read(t.path()).paused);
        assert!(write(t.path(), Staying::default()).is_err());
        assert!(std::fs::read_to_string(&other).unwrap().contains("true"));
    }
}
