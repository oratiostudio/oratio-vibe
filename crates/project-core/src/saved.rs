//! Answers from GitHub that cannot change for their key, kept between launches so they are not asked for again: what
//! was derived from a pull request's commits at one head and base commit, and the risk flags of a merged change's files
//! at its commit. One JSON file per repository in `<app data>/github-answers/`.
//!
//! Kept: commit ids, commit times, a digest that tells a rebased copy of a commit, agent signs, and the flagged file
//! paths. No messages, titles, names, e-mail addresses or tokens. Only whole answers are stored, never a failed, cut or
//! partial one. A file that is damaged, too large or written under other rules is ignored and written again.
//!
//! Writes go to the app's own data folder only, never into a repository. This is not the record ([`crate::record`]):
//! nothing here says what was read or when, so it is never evidence of the record's coverage. Only the window's page
//! reads use it; approving a run, the hand-off, cleanup, exports, the run snapshot, the command line and MCP do not.

use crate::record;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The layout of a file. A file of another version is ignored.
const VERSION: u32 = 1;
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
const MAX_REPOS: usize = 100;

static WRITER: Mutex<()> = Mutex::new(());
/// Raised by [`clear`], so a read still running does not write back what was just deleted.
static CLEARED: AtomicU64 = AtomicU64::new(0);

/// Where the saved answers may be read from and written to, for one page read.
#[derive(Clone, Copy)]
pub struct Store<'a> {
    pub data_dir: &'a Path,
    /// Read everything from GitHub again, and keep the new answers.
    pub fresh: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    /// When it was stored, in nanoseconds: the oldest go first.
    n: u64,
    value: Value,
}

#[derive(Serialize, Deserialize, Default)]
struct Contents {
    v: u32,
    rules: String,
    entries: BTreeMap<String, Entry>,
}

/// The saved answers of one repository.
pub struct Saved {
    path: PathBuf,
    fresh: bool,
    cleared: u64,
    held: BTreeMap<String, Entry>,
    added: Mutex<BTreeMap<String, Entry>>,
}

/// Names the code that derives what is stored, so a change to it drops what was derived before.
fn rules() -> String {
    let mut h = Sha256::new();
    h.update(include_str!("agents.rs"));
    h.update(include_str!("activity.rs"));
    h.update(include_str!("pull_view.rs"));
    h.finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("github-answers")
}

/// What a file holds, or nothing: a link, another version, damage and excess size all read as empty.
fn load(path: &Path) -> BTreeMap<String, Entry> {
    let read = || -> Option<BTreeMap<String, Entry>> {
        record::refuse_link(path.parent()?).ok()?;
        let mut bytes = Vec::new();
        record::open(path, OpenOptions::new().read(true))
            .ok()?
            .take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_FILE_BYTES {
            return None;
        }
        let c: Contents = serde_json::from_slice(&bytes).ok()?;
        (c.v == VERSION && c.rules == rules()).then_some(c.entries)
    };
    read().unwrap_or_default()
}

impl Store<'_> {
    /// The answers of the repository `owner/name`.
    pub fn open(&self, slug: &str) -> Saved {
        let name = record::record_name(&slug.to_ascii_lowercase());
        let path = dir(self.data_dir).join(name).with_extension("json");
        let cleared = CLEARED.load(Ordering::SeqCst);
        Saved {
            fresh: self.fresh,
            cleared,
            held: load(&path),
            added: Mutex::default(),
            path,
        }
    }
}

impl Saved {
    /// What is stored under `key`. Nothing when this read was asked to be fresh.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        if self.fresh {
            return None;
        }
        serde_json::from_value(self.held.get(key)?.value.clone()).ok()
    }

    /// Keep a whole answer that cannot change for `key`.
    pub fn put<T: Serialize>(&self, key: &str, value: &T) {
        let Ok(value) = serde_json::to_value(value) else {
            return;
        };
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        if let Ok(mut added) = self.added.lock() {
            added.insert(key.to_string(), Entry { n, value });
        }
    }

    /// Write what was added. A failure is not reported: the answer is only asked for again.
    pub fn save(&self) {
        let added = self.added.lock().map(|a| a.clone()).unwrap_or_default();
        if added.is_empty() {
            return;
        }
        let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if CLEARED.load(Ordering::SeqCst) != self.cleared {
            return;
        }
        let mut entries = load(&self.path);
        entries.extend(added);
        let _ = write(&self.path, entries);
    }
}

fn write(path: &Path, entries: BTreeMap<String, Entry>) -> Result<(), String> {
    let folder = path.parent().ok_or("no folder")?;
    record::make_dir(folder)?;
    // a link in the file's place is left as it is, not replaced
    record::refuse_link(path)?;
    let mut contents = Contents {
        v: VERSION,
        rules: rules(),
        entries,
    };
    let mut bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
    while contents.entries.len() > MAX_ENTRIES || bytes.len() > MAX_FILE_BYTES {
        let mut ages: Vec<(u64, String)> = contents
            .entries
            .iter()
            .map(|(k, e)| (e.n, k.clone()))
            .collect();
        ages.sort();
        // a tenth at a time, so the size is not measured once per entry
        for (_, key) in ages.into_iter().take(contents.entries.len() / 10 + 1) {
            contents.entries.remove(&key);
        }
        bytes = serde_json::to_vec(&contents).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension(format!("tmp{}", std::process::id()));
    let _ = fs::remove_file(&temp);
    let done = record::open(&temp, OpenOptions::new().write(true).create_new(true))
        .and_then(|mut f| {
            f.write_all(&bytes)
                .and_then(|()| f.sync_data())
                .map_err(|e| e.to_string())
        })
        .and_then(|()| fs::rename(&temp, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    prune(folder);
    done
}

/// Keep the files of the repositories written most recently.
fn prune(folder: &Path) {
    let Ok(read) = fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    for (_, path) in files.iter().take(files.len().saturating_sub(MAX_REPOS)) {
        let _ = fs::remove_file(path);
    }
}

/// Delete every saved answer. The record and everything else in the data folder is left alone.
pub fn clear(data_dir: &Path) -> Result<(), String> {
    let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    CLEARED.fetch_add(1, Ordering::SeqCst);
    let folder = dir(data_dir);
    record::refuse_link(&folder)?;
    let read = match fs::read_dir(&folder) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", folder.display())),
    };
    for entry in read.flatten() {
        let path = entry.path();
        let ours = path.extension().is_some_and(|x| {
            let x = x.to_string_lossy();
            x == "json" || x.starts_with("tmp")
        });
        if ours {
            // a link is removed itself, never what it points at
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // `clear` affects every open handle, so these run one at a time
    static ALONE: Mutex<()> = Mutex::new(());

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        ALONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(store: Store, key: &str, value: &str) {
        let s = store.open("o/r");
        s.put(key, &value);
        s.save();
    }

    fn get(store: Store, key: &str) -> Option<String> {
        store.open("O/R").get(key)
    }

    #[test]
    fn kept_between_opens_owner_only_and_not_read_when_fresh() {
        let _alone = alone();
        let t = tempfile::tempdir().unwrap();
        let store = Store {
            data_dir: t.path(),
            fresh: false,
        };
        put(store, "k", "v");
        assert_eq!(get(store, "k").as_deref(), Some("v"));
        assert_eq!(
            get(
                Store {
                    fresh: true,
                    ..store
                },
                "k"
            ),
            None
        );
        let file = store.open("o/r").path;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&file), 0o600);
            assert_eq!(mode(file.parent().unwrap()), 0o700);
        }
        clear(t.path()).unwrap();
        assert!(!file.exists());
        assert_eq!(get(store, "k"), None);
    }

    #[test]
    fn a_damaged_or_unknown_file_is_ignored_and_rebuilt() {
        let _alone = alone();
        let t = tempfile::tempdir().unwrap();
        let store = Store {
            data_dir: t.path(),
            fresh: false,
        };
        put(store, "k", "v");
        let file = store.open("o/r").path;
        for bad in ["not json", r#"{"v":99,"rules":"","entries":{}}"#] {
            fs::write(&file, bad).unwrap();
            assert_eq!(get(store, "k"), None);
            put(store, "k", "again");
            assert_eq!(get(store, "k").as_deref(), Some("again"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_neither_followed_nor_replaced() {
        let _alone = alone();
        let t = tempfile::tempdir().unwrap();
        let store = Store {
            data_dir: t.path(),
            fresh: false,
        };
        put(store, "k", "v");
        let file = store.open("o/r").path;
        let other = t.path().join("other");
        fs::rename(&file, &other).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        let before = fs::read(&other).unwrap();
        assert_eq!(get(store, "k"), None);
        put(store, "k2", "v2");
        assert_eq!(fs::read(&other).unwrap(), before);
        clear(t.path()).unwrap();
        assert!(other.exists());
    }

    #[test]
    fn the_oldest_entries_go_at_the_cap_and_a_delete_is_not_undone() {
        let _alone = alone();
        let t = tempfile::tempdir().unwrap();
        let store = Store {
            data_dir: t.path(),
            fresh: false,
        };
        let s = store.open("o/r");
        for i in 0..MAX_ENTRIES + 20 {
            s.put(&format!("k{i}"), &i);
        }
        s.save();
        let held = store.open("o/r");
        assert!(held.held.len() <= MAX_ENTRIES);
        assert_eq!(held.get::<usize>("k0"), None);
        assert_eq!(
            held.get::<usize>(&format!("k{}", MAX_ENTRIES + 19)),
            Some(MAX_ENTRIES + 19)
        );
        let late = store.open("o/r");
        late.put("late", &1);
        clear(t.path()).unwrap();
        late.save();
        assert_eq!(store.open("o/r").get::<i32>("late"), None);
    }
}
