//! The owner's global stop: a file in the app's data folder. While it is there no agent turn starts
//! and a running one is ended (see [`crate::supervise`]). It works with the runner on or off, needs no
//! database, and can also be made by hand.
//!
//! A pause is the same for one repository, except that a running turn is left to finish.

use crate::settings;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub fn stop_file(data_dir: &Path) -> PathBuf {
    data_dir.join("stop")
}

/// Anything at that path counts, and so does not being able to tell.
pub fn is_stopped(data_dir: &Path) -> bool {
    !matches!(
        fs::symlink_metadata(stop_file(data_dir)),
        Err(e) if e.kind() == ErrorKind::NotFound
    )
}

pub fn stop(data_dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    // Whatever is there already stops; opening a folder fails differently on each system.
    if is_stopped(data_dir) {
        return Ok(());
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(stop_file(data_dir))
    {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
        _ => Ok(()),
    }
}

pub fn resume(data_dir: &Path) -> std::io::Result<()> {
    match fs::remove_file(stop_file(data_dir)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// `repository` in the form [`settings::repository`] returns. The suffix keeps Windows from dropping
/// a trailing dot of the name, and `+` is in no GitHub name.
fn pause_file(data_dir: &Path, repository: &str) -> Option<PathBuf> {
    let name = settings::repository(repository)?.replace('/', "+");
    Some(data_dir.join("paused").join(format!("{name}.pause")))
}

/// Anything at that path counts, and so does not being able to tell.
pub fn is_paused(data_dir: &Path, repository: &str) -> bool {
    pause_file(data_dir, repository).is_none_or(|file| {
        !matches!(
            fs::symlink_metadata(file),
            Err(e) if e.kind() == ErrorKind::NotFound
        )
    })
}

pub fn pause(data_dir: &Path, repository: &str) -> std::io::Result<()> {
    let file = pause_file(data_dir, repository).ok_or(ErrorKind::InvalidInput)?;
    if is_paused(data_dir, repository) {
        return Ok(());
    }
    fs::create_dir_all(data_dir.join("paused"))?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
    {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
        _ => Ok(()),
    }
}

pub fn unpause(data_dir: &Path, repository: &str) -> std::io::Result<()> {
    let file = pause_file(data_dir, repository).ok_or(ErrorKind::InvalidInput)?;
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_until_resumed() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("data");
        assert!(!is_stopped(&dir));
        stop(&dir).unwrap();
        stop(&dir).unwrap();
        assert!(is_stopped(&dir));
        resume(&dir).unwrap();
        resume(&dir).unwrap();
        assert!(!is_stopped(&dir));
        // A folder in the way still stops, and is not silently removed.
        fs::create_dir(stop_file(&dir)).unwrap();
        assert!(is_stopped(&dir));
        stop(&dir).unwrap();
        assert!(resume(&dir).is_err());
    }

    #[test]
    fn a_pause_holds_one_repository_until_lifted() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("data");
        assert!(!is_paused(&dir, "o/a"));
        pause(&dir, "O/A").unwrap();
        pause(&dir, "o/a").unwrap();
        assert!(is_paused(&dir, "o/a"));
        assert!(!is_paused(&dir, "o/b"));
        unpause(&dir, "o/a").unwrap();
        unpause(&dir, "o/a").unwrap();
        assert!(!is_paused(&dir, "o/a"));
        // Not a repository name: never a path outside the folder.
        assert!(pause(&dir, "../a").is_err());
        assert!(is_paused(&dir, "../a"));
    }
}
