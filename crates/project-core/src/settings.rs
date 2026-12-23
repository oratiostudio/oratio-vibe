//! What the app watches: the folder and the "GitHub PRs" switch, in one small file in the app's data folder. A file that is
//! missing or damaged is never read as "GitHub on".

use crate::record;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 64 * 1024;
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub root: String,
    pub use_gh: bool,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    v: u32,
    #[serde(flatten)]
    settings: Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Never written on this computer, or deleted.
    Missing,
    Damaged(String),
    Read(Settings),
}

pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

pub fn read(data_dir: &Path) -> Saved {
    let path = file(data_dir);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Saved::Missing,
        _ => {}
    }
    let text = record::open(&path, OpenOptions::new().read(true)).and_then(|f| {
        let mut text = String::new();
        f.take(MAX_BYTES)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        Ok(text)
    });
    let contents =
        text.and_then(|t| serde_json::from_str::<Contents>(&t).map_err(|e| e.to_string()));
    match contents {
        Ok(c) if c.v == VERSION && !c.settings.root.trim().is_empty() => Saved::Read(c.settings),
        Ok(_) => Saved::Damaged("it is empty or from another version of the app".into()),
        Err(e) => Saved::Damaged(e),
    }
}

/// Replace the file as a whole, so that a reader never sees half of it.
pub fn write(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    if settings.root.trim().is_empty() {
        return Err("no folder was given".into());
    }
    let bytes = serde_json::to_vec_pretty(&Contents {
        v: VERSION,
        settings: settings.clone(),
    })
    .map_err(|e| e.to_string())?;
    replace_file(&file(data_dir), &bytes)
}

/// Put `bytes` in the place of a file of the app's data folder, all at once. A link there is refused, not followed.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    record::make_dir(path.parent().ok_or("no folder")?)?;
    record::refuse_link(path)?;
    let temp = path.with_extension(format!("tmp{}", std::process::id()));
    let _ = fs::remove_file(&temp);
    let done = record::open(&temp, OpenOptions::new().write(true).create_new(true))
        .and_then(|mut f| {
            f.write_all(bytes)
                .and_then(|()| f.sync_data())
                .map_err(|e| e.to_string())
        })
        .and_then(|()| fs::rename(&temp, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Settings {
        Settings {
            root: "/work".into(),
            use_gh: true,
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        assert_eq!(read(&data), Saved::Missing);
        write(&data, &some()).unwrap();
        assert_eq!(read(&data), Saved::Read(some()));
        let off = Settings {
            use_gh: false,
            ..some()
        };
        write(&data, &off).unwrap();
        assert_eq!(read(&data), Saved::Read(off));
        assert_eq!(fs::read_dir(&data).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_file_never_says_that_github_is_on() {
        let t = tempfile::tempdir().unwrap();
        for text in [
            "",
            "{",
            r#"{"v":1,"useGh":true}"#,
            r#"{"v":1,"root":"/work"}"#,
            r#"{"v":1,"root":" ","useGh":true}"#,
            r#"{"v":2,"root":"/work","useGh":true}"#,
        ] {
            fs::write(file(t.path()), text).unwrap();
            assert!(matches!(read(t.path()), Saved::Damaged(_)), "{text}");
        }
    }

    #[test]
    fn an_empty_folder_is_not_saved() {
        let t = tempfile::tempdir().unwrap();
        let none = Settings {
            root: " ".into(),
            use_gh: false,
        };
        assert!(write(t.path(), &none).is_err());
        assert_eq!(read(t.path()), Saved::Missing);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_neither_followed_nor_replaced() {
        let t = tempfile::tempdir().unwrap();
        let elsewhere = t.path().join("elsewhere.json");
        fs::write(&elsewhere, r#"{"v":1,"root":"/work","useGh":true}"#).unwrap();
        let data = t.path().join("data");
        fs::create_dir(&data).unwrap();
        std::os::unix::fs::symlink(&elsewhere, file(&data)).unwrap();
        assert!(matches!(read(&data), Saved::Damaged(_)));
        assert!(write(&data, &some()).is_err());
        assert!(fs::read_to_string(&elsewhere).unwrap().contains("/work"));
    }
}
