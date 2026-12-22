//! The owner's global stop: a file in the app's data folder. While it is there no agent turn starts
//! and a running one is ended (see [`crate::supervise`]). It works with the runner on or off, needs no
//! database, and can also be made by hand.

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
}
