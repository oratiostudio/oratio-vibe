//! The lead runner's figures, read from the ledger it writes in the app's data folder (lead runner spec, sections 4.2
//! and 4.5). Read-only, like the rest of this crate: `project-runner` writes these files, nothing here does.
//!
//! The file holds job ids, item ids, states, pull request numbers, tokens and minutes. It holds no dollar figure: the app
//! prices the tokens itself, behind the cost switch.

use crate::ledger::{parse_ledger, Ledger};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 1024 * 1024;

pub fn ledger_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("runner-ledgers")
}

/// `owner__name_RUN.md` for `owner/name`, lower-cased. `None` for anything else, so a name cannot leave the folder.
/// An owner cannot hold `_`, so two repositories never share a file.
pub fn file_name(repository: &str) -> Option<String> {
    let (owner, name) = repository.split_once('/')?;
    let part = |s: &str, extra: &[u8]| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
    };
    (part(owner, b"-") && part(name, b"-_."))
        .then(|| format!("{}_RUN.md", format!("{owner}__{name}").to_lowercase()))
}

/// The runner's ledger for one repository. `Ok(None)` when the runner has written none. A link, a folder or an oversized
/// file is refused. `path` in the answer is the file name only.
pub fn read(data_dir: &Path, repository: &str) -> Result<Option<Ledger>, String> {
    let Some(name) = file_name(repository) else {
        return Ok(None);
    };
    let path = ledger_dir(data_dir).join(&name);
    let meta = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other.map_err(|e| format!("{name}: {e}"))?,
    };
    if !meta.file_type().is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{name}: not a runner ledger"));
    }
    let mut text = String::new();
    fs::File::open(&path)
        .and_then(|f| f.take(MAX_BYTES).read_to_string(&mut text))
        .map_err(|e| format!("{name}: {e}"))?;
    Ok(Some(parse_ledger(&name, &text)))
}

/// `owner/name` of the project's `origin` remote on GitHub.
pub fn repository_of(root: &Path) -> Option<String> {
    let url = crate::git::run(root, &["config", "--get", "remote.origin.url"]).ok()?;
    crate::links::remote_slug(&url).map(|s| s.to_lowercase())
}

/// The runner's ledger for the project at `root`.
pub fn for_project(data_dir: &Path, root: &Path) -> Result<Option<Ledger>, String> {
    match repository_of(root) {
        Some(repository) => read(data_dir, &repository),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Status: running\n\n| Item | Status | PR | Tokens | Minutes | Note |\n|---|---|---|---|---|---|\n| i1 | merged | #4 | 1200 | 2.5 | job 1 |\n";

    #[test]
    fn only_plain_repository_names_map_to_a_file() {
        assert_eq!(file_name("O-x/N.y_z").unwrap(), "o-x__n.y_z_RUN.md");
        for bad in ["", "a", "a/", "/b", "a/b/c", "../x/y", "a_b/c", "a/b c"] {
            assert_eq!(file_name(bad), None, "{bad}");
        }
        // `..` as a name stays inside the file name
        assert_eq!(file_name("a/..").unwrap(), "a__.._RUN.md");
    }

    #[test]
    fn reads_the_runners_file_and_refuses_anything_else() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(read(t.path(), "o/n"), Ok(None));
        fs::create_dir_all(ledger_dir(t.path())).unwrap();
        let file = ledger_dir(t.path()).join("o__n_RUN.md");
        fs::write(&file, TEXT).unwrap();
        let l = read(t.path(), "O/N").unwrap().unwrap();
        assert_eq!(l.path, "o__n_RUN.md");
        assert_eq!(
            (l.rows[0].tokens, l.rows[0].minutes),
            (Some(1200), Some(2.5))
        );
        assert_eq!((l.rows[0].pr, l.rows[0].cost), (Some(4), None));

        fs::write(&file, "x".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert!(read(t.path(), "o/n").is_err());
        #[cfg(unix)]
        {
            fs::remove_file(&file).unwrap();
            let elsewhere = t.path().join("elsewhere.md");
            fs::write(&elsewhere, TEXT).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
            assert!(read(t.path(), "o/n").is_err());
        }
    }

    #[test]
    fn a_project_is_matched_by_its_origin_remote() {
        let t = tempfile::tempdir().unwrap();
        let repo = t.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        crate::git::run(&repo, &["init", "-q"]).unwrap();
        fs::create_dir_all(ledger_dir(t.path())).unwrap();
        fs::write(ledger_dir(t.path()).join("o__n_RUN.md"), TEXT).unwrap();
        assert_eq!(for_project(t.path(), &repo), Ok(None));
        crate::git::run(
            &repo,
            &["remote", "add", "origin", "git@github.com:O/N.git"],
        )
        .unwrap();
        assert_eq!(for_project(t.path(), &repo).unwrap().unwrap().rows.len(), 1);
    }
}
