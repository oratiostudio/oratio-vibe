//! Creates the files a new project starts with, or those a project under way lacks (docs/specs/guided-start.md, sections 5 and 6), on the owner's click after a preview. One of the
//! documented exceptions to the read-only rule in AGENTS.md.
//!
//! The text comes from `project_core::project_draft`. A file is created only at one of its fixed paths, never over anything that is there,
//! never through a link and never outside the folder. Nothing is changed, removed, committed or pushed.
//!
//! Nothing here is reachable from the CLI or the MCP server.

use project_core::project_draft::{self, About, Draft, FileDraft, PATHS};
use project_core::survey::Survey;
use project_core::Project;
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A folder the owner chose.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: String,
    pub name: String,
    /// `None` while it is not the root of a Git checkout.
    pub project: Option<Project>,
    /// The root of the repository that this folder is only a part of.
    pub inside: Option<String>,
    /// Whether the folder that is scanned has it among its projects, so that the app can show it.
    pub listed: bool,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub created: Vec<String>,
    /// Why it stopped before the end. The files in `created` are there.
    pub error: Option<String>,
    /// Why the record has no line about it.
    pub not_noted: Option<String>,
}

/// Look at a folder. `scanned` is the folder whose projects the app shows. Read-only.
pub fn look(path: &str, home: Option<&Path>, scanned: Option<&str>) -> Result<Folder, String> {
    let dir = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
    if !dir.is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    let own = home.and_then(|h| std::fs::canonicalize(h).ok());
    let name = dir.file_name().and_then(|n| n.to_str());
    let (Some(name), false) = (name, own.as_deref() == Some(&dir)) else {
        return Err("Choose a folder of its own for the project".into());
    };
    if dir.join(".git").is_file() {
        return Err("This folder is a second checkout of a repository, or a part of one. Choose its main folder".into());
    }
    let git = dir.join(".git").exists();
    let above = dir.ancestors().skip(1).find(|a| a.join(".git").exists());
    let project = if git {
        let options = project_core::ScanOptions { use_gh: false };
        Some(project_core::scan_project(
            &dir.to_string_lossy(),
            &options,
        )?)
    } else {
        None
    };
    let listed = git
        && scanned
            .and_then(|root| project_core::discover::discover(root).ok())
            .is_some_and(|found| found.iter().any(|f| Path::new(&f.path) == dir));
    Ok(Folder {
        listed,
        path: dir.to_string_lossy().into_owned(),
        name: name.into(),
        project,
        inside: above
            .filter(|_| !git)
            .map(|a| a.to_string_lossy().into_owned()),
    })
}

/// Create the files of `about` that are not there: all of them, or `only` those picked for a project under way. `shown` is the digest of the preview: when the folder, an answer or a text is another
/// one by now, nothing is written.
pub fn create(
    data_dir: &Path,
    p: &Project,
    survey: &Survey,
    about: &About,
    only: Option<&[String]>,
    shown: &str,
    now: i64,
) -> Result<Created, String> {
    let dir = std::fs::canonicalize(&p.path).map_err(|e| format!("{}: {e}", p.path))?;
    if !dir.join(".git").exists() {
        return Err("the folder is not a Git checkout".into());
    }
    let draft: Draft = project_draft::draft(p, survey, about, only)?;
    if draft.digest != shown {
        return Err("Something changed since the preview was made, so nothing was written. Look at it again".into());
    }
    let new: Vec<&FileDraft> = draft.files.iter().filter(|f| f.there.is_none()).collect();
    // one that cannot be created stops all of them
    for f in &new {
        place(&dir, &f.path, false)?;
    }
    let (mut created, mut error) = (vec![], None);
    for f in new {
        match place(&dir, &f.path, true).and_then(|at| write_new(&at, f)) {
            Ok(()) => created.push(f.path.clone()),
            Err(e) => {
                error = Some(e);
                break;
            }
        }
    }
    let not_noted = project_draft::note(data_dir, p, &created, now).err();
    Ok(Created {
        created,
        error,
        not_noted,
    })
}

/// Where one of the fixed paths is in `dir`, a canonical folder. Every folder on the way has to be a real one, and nothing may be at the
/// end. With `make`, folders that are missing are created.
fn place(dir: &Path, rel: &str, make: bool) -> Result<PathBuf, String> {
    if !PATHS.contains(&rel) {
        return Err(format!("{rel} is not a file the app creates"));
    }
    let kind = |at: &Path| match std::fs::symlink_metadata(at) {
        Ok(m) => Ok(Some(m.file_type())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{rel}: {e}")),
    };
    let mut at = dir.to_path_buf();
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        at.push(part);
        let found = kind(&at)?;
        if parts.peek().is_none() {
            return match found {
                None => Ok(at),
                Some(_) => Err(format!("{rel} already exists: it was left as it is")),
            };
        }
        match found {
            Some(t) if t.is_dir() => {}
            Some(_) => return Err(format!("{part} is not a folder of the project itself")),
            None if make => std::fs::create_dir(&at).map_err(|e| format!("{part}: {e}"))?,
            None => {}
        }
    }
    Err(format!("{rel} is not a file"))
}

fn write_new(at: &Path, f: &FileDraft) -> Result<(), String> {
    // `create_new` also refuses a link that was put there in the meantime
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(at)
        .map_err(|e| format!("{}: {e}", f.path))?;
    file.write_all(f.text.as_bytes())
        .map_err(|e| format!("{} was started but not finished: {e}", f.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_core::project_draft::{draft, GoalText};
    use project_core::survey;

    const NOW: i64 = 1_798_000_000;

    struct Fix {
        data: tempfile::TempDir,
        dir: tempfile::TempDir,
    }

    fn about() -> About {
        let s = |x: &str| x.to_string();
        About {
            name: s("Bakery"),
            purpose: s("Order bread"),
            users: s("The street"),
            not_for: s("Delivery"),
            goals: vec![GoalText {
                text: s("Fast"),
                check: s("One minute"),
            }],
        }
    }

    fn fix() -> Fix {
        let f = Fix {
            data: tempfile::tempdir().unwrap(),
            dir: tempfile::tempdir().unwrap(),
        };
        project_core::git::run(f.dir.path(), &["init", "-q"]).unwrap();
        let p = f.p();
        survey::accept(f.data.path(), &p, NOW).unwrap();
        for (q, c) in [
            ("kind", "docs"),
            ("tools", "none"),
            ("data", "none"),
            ("secrets", "none"),
        ] {
            survey::answer(f.data.path(), &p, q, Some(c), None, &[], NOW).unwrap();
        }
        f
    }

    impl Fix {
        fn p(&self) -> Project {
            look(&self.dir.path().to_string_lossy(), None, None)
                .unwrap()
                .project
                .unwrap()
        }
        fn survey(&self) -> Survey {
            survey::read(self.data.path(), &self.p()).unwrap()
        }
        fn shown(&self) -> String {
            draft(&self.p(), &self.survey(), &about(), None)
                .unwrap()
                .digest
        }
        fn create(&self, shown: &str) -> Result<Created, String> {
            create(
                self.data.path(),
                &self.p(),
                &self.survey(),
                &about(),
                None,
                shown,
                NOW,
            )
        }
        fn files(&self) -> Vec<String> {
            let out = project_core::git::run(self.dir.path(), &["ls-files", "-o"]).unwrap();
            out.lines().map(String::from).collect()
        }
    }

    #[test]
    fn it_writes_exactly_what_was_shown_and_notes_it() {
        let f = fix();
        let seen = draft(&f.p(), &f.survey(), &about(), None).unwrap();
        let out = f.create(&seen.digest).unwrap();
        assert_eq!(out.created, PATHS);
        assert_eq!((out.error, out.not_noted), (None, None));
        for x in &seen.files {
            assert_eq!(
                std::fs::read_to_string(f.dir.path().join(&x.path)).unwrap(),
                x.text
            );
        }
        assert_eq!(f.files().len(), PATHS.len());
        let git = |args: &[&str]| project_core::git::run(f.dir.path(), args);
        assert!(git(&["rev-parse", "HEAD"]).is_err(), "no commit");
        assert_eq!(
            git(&["diff", "--cached", "--name-only"]).unwrap().trim(),
            ""
        );
        let record = project_core::record::record_file(f.data.path(), &f.p());
        assert!(std::fs::read_to_string(record)
            .unwrap()
            .contains("\"kind\":\"files\""));
    }

    #[test]
    fn a_project_under_way_gets_only_what_was_picked() {
        let f = fix();
        std::fs::write(f.dir.path().join("main.rs"), "fn main() {}").unwrap();
        let only = ["RISKS.md".to_string()];
        let (p, s) = (f.p(), f.survey());
        let make = |only: &[String], shown: &str| {
            create(f.data.path(), &p, &s, &about(), Some(only), shown, NOW)
        };
        // the preview of all files is not the one of this file
        assert!(make(&only, &f.shown()).is_err());
        let shown = draft(&p, &s, &about(), Some(&only)).unwrap().digest;
        assert_eq!(make(&only, &shown).unwrap().created, only);
        assert_eq!(f.files(), ["RISKS.md", "main.rs"]);
        assert!(make(&["main.rs".to_string()], &shown).is_err());
    }

    #[test]
    fn a_file_that_is_there_keeps_every_byte() {
        let f = fix();
        std::fs::write(f.dir.path().join("AGENTS.md"), b"mine\r\n").unwrap();
        let out = f.create(&f.shown()).unwrap();
        assert_eq!(out.created.len(), PATHS.len() - 1);
        assert_eq!(
            std::fs::read(f.dir.path().join("AGENTS.md")).unwrap(),
            b"mine\r\n"
        );
    }

    #[test]
    fn nothing_is_written_when_something_changed_since_the_preview() {
        let f = fix();
        let shown = f.shown();
        std::fs::write(f.dir.path().join("GOALS.md"), "x").unwrap();
        assert!(f
            .create(&shown)
            .unwrap_err()
            .contains("changed since the preview"));
        std::fs::remove_file(f.dir.path().join("GOALS.md")).unwrap();
        survey::answer(
            f.data.path(),
            &f.p(),
            "secrets",
            Some("env"),
            None,
            &[],
            NOW,
        )
        .unwrap();
        assert!(f.create(&shown).is_err());
        assert!(f.create("").is_err());
        assert!(f.files().is_empty());
    }

    #[test]
    fn a_file_in_the_place_of_a_folder_stops_all_of_them() {
        let f = fix();
        std::fs::write(f.dir.path().join("prompts"), "x").unwrap();
        assert!(f.create(&f.shown()).unwrap_err().contains("prompts"));
        assert_eq!(f.files(), ["prompts"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        use std::os::unix::fs::symlink;
        let f = fix();
        let out = tempfile::tempdir().unwrap();
        symlink(out.path(), f.dir.path().join("docs")).unwrap();
        assert!(f.create(&f.shown()).is_err());
        std::fs::remove_file(f.dir.path().join("docs")).unwrap();
        // a link that leads nowhere counts as a file that is there
        symlink(out.path().join("gone"), f.dir.path().join("RISKS.md")).unwrap();
        let made = f.create(&f.shown()).unwrap();
        assert!(!made.created.contains(&"RISKS.md".to_string()));
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
        assert!(write_new(
            &f.dir.path().join("RISKS.md"),
            &FileDraft {
                path: "RISKS.md".into(),
                text: "x".into(),
                there: None
            }
        )
        .is_err());
    }

    #[test]
    fn only_the_fixed_paths_have_a_place() {
        let f = fix();
        for bad in [
            "",
            "../GOALS.md",
            "/etc/x",
            "src/main.rs",
            ".github/workflows/ci.yml",
            "docs",
        ] {
            assert!(place(f.dir.path(), bad, true).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_folder_without_git_or_inside_another_repository_is_said() {
        let f = fix();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        assert!(look(&path(f.dir.path()), Some(f.dir.path()), None).is_err());
        let sub = f.dir.path().join("part");
        std::fs::create_dir(&sub).unwrap();
        let found = look(&path(&sub), None, None).unwrap();
        assert!(found.project.is_none() && found.inside.is_some());
        assert_eq!(found.name, "part");
        std::fs::write(f.dir.path().join("a.txt"), "").unwrap();
        assert!(look(&path(&f.dir.path().join("a.txt")), None, None).is_err());
        assert!(look("/", None, None).is_err());
    }

    #[test]
    fn it_says_whether_the_app_shows_the_folder() {
        let f = fix();
        let all = tempfile::tempdir().unwrap();
        let own = all.path().join("own");
        std::fs::create_dir(&own).unwrap();
        project_core::git::run(&own, &["init", "-q"]).unwrap();
        let root = all.path().to_string_lossy().into_owned();
        let listed = |p: &Path| {
            look(&p.to_string_lossy(), None, Some(&root))
                .unwrap()
                .listed
        };
        assert!(listed(&own) && !listed(f.dir.path()));
        assert!(!look(&own.to_string_lossy(), None, None).unwrap().listed);
        // the second checkout of a repository shares its record with the first
        let second = all.path().join("second");
        std::fs::create_dir(&second).unwrap();
        std::fs::write(second.join(".git"), "gitdir: x").unwrap();
        assert!(look(&second.to_string_lossy(), None, None)
            .unwrap_err()
            .contains("main folder"));
    }
}
