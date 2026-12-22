//! Writes the runner's state as ledger files in the app's data folder, one per repository, in the format
//! `project_core::ledger` reads (spec sections 4.2 and 4.8). Never inside a repository.
//!
//! Tokens and minutes only: no dollar figure is written, so nothing here is a cost record.

use crate::store::{Job, JobUsage, Store};
use project_core::runner_ledger::{file_name, ledger_dir};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn render(repository: &str, jobs: &[&Job], usage: &BTreeMap<i64, JobUsage>) -> String {
    let status = if jobs.iter().any(|j| j.state.is_running()) {
        "running"
    } else if jobs.iter().all(|j| j.state == crate::state::State::Done) {
        "finished"
    } else {
        "paused"
    };
    // Item ids are plain text, but a `|` would move the cells.
    let cell = |s: &str| {
        s.replace('|', "/")
            .replace(crate::store::is_unsafe_to_show, "?")
    };
    let mut out = format!(
        "# Runner jobs: {repository}\n\nStatus: {status}\n\n| Item | Status | PR | Tokens | Minutes | Note |\n|---|---|---|---|---|---|\n"
    );
    for j in jobs {
        let u = usage.get(&j.id);
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | job {} |\n",
            cell(&j.item_id),
            j.state.ledger_word(),
            j.pr.map(|p| format!("#{}", p.number)).unwrap_or_default(),
            u.and_then(|u| u.tokens)
                .map(|t| t.to_string())
                .unwrap_or_default(),
            u.and_then(|u| u.seconds)
                .map(|s| format!("{:.1}", s as f64 / 60.0))
                .unwrap_or_default(),
            j.id,
        ));
    }
    out
}

/// Replaces the file whole, so a reader never sees half of it. Owner-only on Unix.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let new = path.with_extension(format!(
        "new-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts
        .open(&new)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|()| fs::rename(&new, path));
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    written
}

/// Writes every repository's ledger and returns the files.
pub fn write(store: &Store, data_dir: &Path) -> crate::store::Result<Vec<PathBuf>> {
    let dir = ledger_dir(data_dir);
    fs::create_dir_all(&dir)?;
    if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
        return Err(crate::store::Error::Refused(
            "the ledger folder is not a folder",
        ));
    }
    let jobs = store.jobs()?;
    let usage: BTreeMap<i64, JobUsage> =
        store.usage()?.into_iter().map(|u| (u.job_id, u)).collect();
    let mut by_repository: BTreeMap<&str, Vec<&Job>> = BTreeMap::new();
    for j in &jobs {
        by_repository.entry(&j.repository).or_default().push(j);
    }
    let mut files = Vec::new();
    for (repository, jobs) in by_repository {
        // A database edited by hand can hold any name; such a repository gets no file.
        let Some(name) = file_name(repository) else {
            continue;
        };
        let path = dir.join(name);
        replace(&path, &render(repository, &jobs, &usage))?;
        files.push(path);
    }
    Ok(files)
}
