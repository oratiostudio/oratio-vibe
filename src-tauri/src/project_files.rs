//! Creates the files a new project starts with, or those a project under way lacks (docs/specs/guided-start.md, sections 5 and 6), on the owner's click after a preview. One of the
//! documented exceptions to the read-only rule in AGENTS.md.
//!
//! The text comes from `project_core::project_draft`. A file is created only at one of its fixed paths, never over anything that is there,
//! never through a link and never outside the folder. Nothing is removed, committed or pushed.
//!
//! For a project whose "Edit items" switch is on, [`edit`] also changes one row or adds rows in one tracker file (docs/specs/managed-program.md,
//! section 6.5), or changes one goal or what the product will not do (docs/specs/companion.md, section 9), as planned and shown by
//! `project_core::edit_items`.
//!
//! Nothing here is reachable from the CLI or the MCP server.

use project_core::edit_items::{self, Edit, Gate, MAX_FILE};
use project_core::project_draft::{self, About, Draft, FileDraft, PATHS};
use project_core::survey::Survey;
use project_core::{exposure, Project};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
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

/// What saving did.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub file: String,
    pub line: u32,
    /// Why the record has no line about it. The change is saved.
    pub not_noted: Option<String>,
}

/// Save one change to a tracker, goals or design file. `root` is the folder that is scanned, `shown` the digest of the preview: when the file or the change is
/// another one by now, nothing is written. New items also need `gate` to be open, which is worked out now and not taken from the window.
pub fn edit(
    data_dir: &Path,
    root: &str,
    p: &Project,
    edit: &Edit,
    shown: &str,
    gate: Option<&Gate>,
    now: i64,
) -> Result<Saved, String> {
    let dir = std::fs::canonicalize(&p.path).map_err(|e| format!("{}: {e}", p.path))?;
    if !exposure::edit_items_enabled(Some(data_dir), &dir) {
        return Err(
            "\"Edit items\" is off for this project. Turn it on, on the board, first".into(),
        );
    }
    crate::cleanup::in_scan(root, &dir)?;
    // two saves at once would each start from the file without the other
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut early = 0;
    if edit.adds() {
        let gate = gate.ok_or("what the project still needs could not be looked at")?;
        gate.check()?;
        early = gate.left.len();
    }
    let mut file = open_tracker(&dir, edit.file())?;
    let old = whole(&mut file).map_err(|e| format!("{}: {e}", edit.file()))?;
    let change = edit_items::plan(&dir, &old, edit, now)?;
    if change.digest != shown {
        return Err(CHANGED.into());
    }
    still(&dir, edit.file(), &old)?;
    overwrite(&mut file, &old, &change.new).map_err(|e| format!("{}: {e}", edit.file()))?;
    let not_noted = edit_items::note(data_dir, p, &change, early, now).err();
    Ok(Saved {
        file: change.file,
        line: change.line,
        not_noted,
    })
}

const CHANGED: &str =
    "The file changed since the preview was made, so nothing was written. Look at it again";

fn whole(file: &mut File) -> std::io::Result<Vec<u8>> {
    let mut all = vec![];
    file.seek(SeekFrom::Start(0))?;
    file.take(MAX_FILE + 1).read_to_end(&mut all)?;
    Ok(all)
}

/// Planning takes a moment, in which an agent or an editor can save the same file, also by putting a new one in its place. So the file at
/// this path is opened and compared once more, right before writing. What is left between is too short to close without a lock that others keep.
fn still(dir: &Path, rel: &str, old: &[u8]) -> Result<(), String> {
    match whole(&mut open_tracker(dir, rel)?) {
        Ok(now) if now == old => Ok(()),
        Ok(_) => Err(CHANGED.into()),
        Err(e) => Err(format!("{rel}: {e}")),
    }
}

/// Open a file of the project to read and change it in place. Every folder on the way has to be a real one, and the file an ordinary one that
/// has no second name elsewhere.
fn open_tracker(dir: &Path, rel: &str) -> Result<File, String> {
    if !project_core::manifest::safe_rel_path(rel) {
        return Err(format!("{rel} is not a file of the project"));
    }
    let fail = |e: std::io::Error| format!("{rel}: {e}");
    let mut at = dir.to_path_buf();
    let mut parts = Path::new(rel).components().peekable();
    let mut seen = None;
    while let Some(part) = parts.next() {
        at.push(part);
        let meta = std::fs::symlink_metadata(&at).map_err(fail)?;
        let kind = meta.file_type();
        let last = parts.peek().is_none();
        if kind.is_symlink() || (last && !kind.is_file()) || (!last && !kind.is_dir()) {
            return Err(format!(
                "{rel} is a link, or is reached through one: it was left as it is"
            ));
        }
        seen = Some(meta);
    }
    // neither `create` nor `truncate`
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&at)
        .map_err(fail)?;
    let real = std::fs::canonicalize(&at).map_err(fail)?;
    if !real.starts_with(dir) {
        return Err(format!("{rel} is outside the project"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let open = file.metadata().map_err(fail)?;
        let seen = seen.ok_or("no file")?;
        if (open.dev(), open.ino()) != (seen.dev(), seen.ino()) {
            return Err(format!(
                "{rel} was replaced while it was opened, so nothing was written"
            ));
        }
        if open.nlink() > 1 {
            return Err(format!(
                "{rel} has a second name elsewhere on this computer (a hard link): it was left as it is"
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = seen;
    Ok(file)
}

/// Write only from the first byte that is another one. When that fails half way, what was there is put back.
fn overwrite(file: &mut File, old: &[u8], new: &[u8]) -> Result<(), String> {
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let mut write = |tail: &[u8], len: usize| -> std::io::Result<()> {
        file.seek(SeekFrom::Start(same as u64))?;
        file.write_all(tail)?;
        file.set_len(len as u64)?;
        file.sync_all()
    };
    write(&new[same..], new.len()).map_err(|e| match write(&old[same..], old.len()) {
        Ok(()) => format!("it could not be saved and is as it was: {e}"),
        Err(again) => format!(
            "it could not be saved ({e}), and what was there could not be put back ({again}). Look at it in Git"
        ),
    })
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

    const LIST: &str = "# Plan\r\n\r\n- [ ] One\r\n- [ ] Two\r\n";

    /// A scanned folder with one project in it, whose switch is on.
    struct Under {
        data: tempfile::TempDir,
        root: tempfile::TempDir,
    }

    impl Under {
        fn new() -> Under {
            let u = Under {
                data: tempfile::tempdir().unwrap(),
                root: tempfile::tempdir().unwrap(),
            };
            std::fs::create_dir(u.dir()).unwrap();
            project_core::git::run(&u.dir(), &["init", "-q"]).unwrap();
            std::fs::write(u.at("ROADMAP.md"), LIST).unwrap();
            u.switch(true);
            u
        }
        fn dir(&self) -> PathBuf {
            self.root.path().join("own")
        }
        fn at(&self, f: &str) -> PathBuf {
            self.dir().join(f)
        }
        fn switch(&self, on: bool) {
            exposure::set_edit_items(self.data.path(), &self.dir().to_string_lossy(), on).unwrap();
        }
        fn p(&self) -> Project {
            let options = project_core::ScanOptions { use_gh: false };
            project_core::scan_project(&self.dir().to_string_lossy(), &options).unwrap()
        }
        fn done(&self, n: usize) -> Edit {
            let i = &self.p().items[n];
            Edit::State {
                file: i.file.clone(),
                line: i.line,
                hash: i.hash.clone(),
                to: project_core::State::Done,
            }
        }
        fn add(&self) -> Edit {
            Edit::Add {
                file: "ROADMAP.md".into(),
                after: 4,
                section: Some("Plan".into()),
                items: vec!["Three".into()],
            }
        }
        fn shown(&self, e: &Edit) -> String {
            edit_items::preview(&self.dir(), e, NOW).unwrap().digest
        }
        fn save(&self, e: &Edit, shown: &str, gate: Option<&Gate>) -> Result<Saved, String> {
            let root = self.root.path().to_string_lossy();
            edit(self.data.path(), &root, &self.p(), e, shown, gate, NOW)
        }
        fn text(&self) -> String {
            std::fs::read_to_string(self.at("ROADMAP.md")).unwrap()
        }
    }

    fn gate(left: &[&str]) -> Gate {
        Gate {
            left: left.iter().map(|s| s.to_string()).collect(),
            aside: None,
            under_way: true,
        }
    }

    #[test]
    fn a_saved_edit_changes_only_what_was_shown_and_is_noted() {
        let u = Under::new();
        let e = u.done(0);
        let out = u.save(&e, &u.shown(&e), None).unwrap();
        assert_eq!((out.line, out.not_noted), (3, None));
        assert_eq!(u.text(), LIST.replace("[ ] One", "[x] One"));
        let git = |args: &[&str]| project_core::git::run(&u.dir(), args);
        assert!(git(&["rev-parse", "HEAD"]).is_err(), "no commit");
        assert_eq!(git(&["diff", "--cached", "--name-only"]).unwrap(), "");
        let all: Vec<_> = std::fs::read_dir(u.dir()).unwrap().collect();
        assert_eq!(all.len(), 2, "no other file");
        let record = project_core::record::record_file(u.data.path(), &u.p());
        let record = std::fs::read_to_string(record).unwrap();
        assert_eq!(record.matches("\"kind\":\"itemEdit\"").count(), 1);
    }

    #[test]
    fn nothing_is_saved_while_the_switch_is_off_or_the_scan_has_no_such_project() {
        let u = Under::new();
        let e = u.done(0);
        let shown = u.shown(&e);
        let other = tempfile::tempdir().unwrap();
        let root = other.path().to_string_lossy();
        assert!(edit(u.data.path(), &root, &u.p(), &e, &shown, None, NOW)
            .unwrap_err()
            .contains("current scan"));
        u.switch(false);
        assert!(u.save(&e, &shown, None).unwrap_err().contains("is off"));
        assert_eq!(u.text(), LIST);
    }

    #[test]
    fn a_file_that_changed_since_the_preview_is_left_alone() {
        let u = Under::new();
        let e = u.done(0);
        let shown = u.shown(&e);
        // another row than the one that is edited
        let now = LIST.replace("Two", "Two and more");
        std::fs::write(u.at("ROADMAP.md"), &now).unwrap();
        assert!(u
            .save(&e, &shown, None)
            .unwrap_err()
            .contains("changed since"));
        assert!(u.save(&e, "", None).is_err());
        assert_eq!(u.text(), now);
    }

    #[test]
    fn new_items_are_saved_only_when_the_required_needs_are_met_or_set_aside() {
        let u = Under::new();
        let (e, held) = (u.add(), gate(&["Tests? (missing)"]));
        let shown = u.shown(&e);
        assert!(u.save(&e, &shown, None).is_err());
        assert!(u
            .save(&e, &shown, Some(&held))
            .unwrap_err()
            .contains("Tests?"));
        assert_eq!(u.text(), LIST);
        let aside = Some(survey::Aside {
            why: "x".into(),
            at: String::new(),
        });
        let open = Gate { aside, ..held };
        u.save(&e, &shown, Some(&open)).unwrap();
        assert_eq!(u.text(), format!("{LIST}- [ ] Three\r\n"));
        let record = project_core::record::record_file(u.data.path(), &u.p());
        assert!(std::fs::read_to_string(record)
            .unwrap()
            .contains("\"early\":1"));
        // the same item twice
        assert!(edit_items::preview(&u.dir(), &e, NOW).is_err());
    }

    /// One change of each kind of words, with the file it is in.
    fn words(u: &Under) -> Vec<(&'static str, Edit)> {
        let to = |s: &str| s.to_string();
        std::fs::write(u.at("GOALS.md"), "- G1 Fast\r\n- G2 Calm\r\n").unwrap();
        std::fs::write(u.at("DESIGN.md"), "# Shop\n## Non-goals\n- No tea\n").unwrap();
        let i = u.p().items[0].clone();
        let item = |part, was: &str, new: &str| Edit::Words {
            file: i.file.clone(),
            line: i.line,
            hash: i.hash.clone(),
            part,
            was: to(was),
            to: to(new),
        };
        let goal = |part, was: &str, new: &str| Edit::Goal {
            file: to("GOALS.md"),
            line: 1,
            id: to("G1"),
            part,
            was: to(was),
            to: to(new),
        };
        use edit_items::Part::{Check, Text};
        let not_for = Edit::NotFor {
            file: to("DESIGN.md"),
            line: 2,
            was: to("- No tea"),
            to: to("- No jam"),
        };
        vec![
            ("ROADMAP.md", item(Text, "One", "Uno")),
            ("ROADMAP.md", item(Check, "", "it runs")),
            ("GOALS.md", goal(Text, "Fast", "Faster")),
            ("GOALS.md", goal(Check, "", "1 s")),
            ("DESIGN.md", not_for),
        ]
    }

    #[test]
    fn saved_words_change_only_what_was_shown_and_are_noted() {
        for (n, want) in [
            LIST.replace("One", "Uno"),
            LIST.replace("One", "One (done when: it runs)"),
            "- G1 Faster\r\n- G2 Calm\r\n".into(),
            "- G1 Fast. Success check: 1 s\r\n- G2 Calm\r\n".into(),
            "# Shop\n## Non-goals\n- No jam\n".into(),
        ]
        .into_iter()
        .enumerate()
        {
            let u = Under::new();
            let (file, e) = words(&u).swap_remove(n);
            let read = |f: &str| std::fs::read_to_string(u.at(f)).unwrap();
            let all = ["ROADMAP.md", "GOALS.md", "DESIGN.md"];
            let others = |f: &&str| *f != file;
            let old: Vec<String> = all.into_iter().filter(others).map(read).collect();
            let out = u.save(&e, &u.shown(&e), None).unwrap();
            assert_eq!((out.file.as_str(), out.not_noted), (file, None));
            assert_eq!(read(file), want);
            let now: Vec<String> = all.into_iter().filter(others).map(read).collect();
            assert_eq!(old, now);
            assert_eq!(std::fs::read_dir(u.dir()).unwrap().count(), 4);
            let git = |args: &[&str]| project_core::git::run(&u.dir(), args);
            assert!(git(&["rev-parse", "HEAD"]).is_err(), "no commit");
            assert_eq!(git(&["diff", "--cached", "--name-only"]).unwrap(), "");
            let record = project_core::record::record_file(u.data.path(), &u.p());
            let record = std::fs::read_to_string(record).unwrap();
            assert_eq!(record.matches("\"kind\":\"itemEdit\"").count(), 1);
        }
    }

    #[test]
    fn words_are_not_saved_with_the_switch_off_or_into_a_file_that_changed() {
        let u = Under::new();
        for (file, e) in words(&u) {
            let shown = u.shown(&e);
            let old = std::fs::read_to_string(u.at(file)).unwrap();
            u.switch(false);
            assert!(u.save(&e, &shown, None).unwrap_err().contains("is off"));
            u.switch(true);
            assert!(u.save(&e, "", None).is_err(), "without a preview");
            // elsewhere in the file
            let other = format!("{old}\nMore\n");
            std::fs::write(u.at(file), &other).unwrap();
            assert!(u.save(&e, &shown, None).is_err());
            assert_eq!(std::fs::read_to_string(u.at(file)).unwrap(), other);
            std::fs::write(u.at(file), &old).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn words_never_go_through_a_link_or_out_of_the_project() {
        let u = Under::new();
        let out = tempfile::tempdir().unwrap();
        for (n, (file, e)) in words(&u).into_iter().enumerate() {
            let (shown, real) = (u.shown(&e), out.path().join(format!("{n}.md")));
            let old = std::fs::read_to_string(u.at(file)).unwrap();
            std::fs::rename(u.at(file), &real).unwrap();
            std::os::unix::fs::symlink(&real, u.at(file)).unwrap();
            assert!(u.save(&e, &shown, None).unwrap_err().contains("link"));
            assert_eq!(std::fs::read_to_string(&real).unwrap(), old);
            std::fs::remove_file(u.at(file)).unwrap();
            std::fs::write(u.at(file), &old).unwrap();
            let mut e = e;
            let (Edit::Words { file, .. } | Edit::Goal { file, .. } | Edit::NotFor { file, .. }) =
                &mut e
            else {
                unreachable!()
            };
            *file = format!("../{file}");
            assert!(u.save(&e, &shown, None).is_err());
        }
    }

    #[test]
    fn overwriting_can_shorten_a_file() {
        let t = tempfile::tempdir().unwrap();
        let at = t.path().join("a");
        for (old, new) in [("abcdef", "abX"), ("ab", "abcd"), ("ab", ""), ("", "x")] {
            std::fs::write(&at, old).unwrap();
            let mut f = OpenOptions::new().read(true).write(true).open(&at).unwrap();
            overwrite(&mut f, old.as_bytes(), new.as_bytes()).unwrap();
            assert_eq!(std::fs::read_to_string(&at).unwrap(), new);
        }
    }

    #[test]
    fn a_file_that_another_program_saved_meanwhile_is_left() {
        let t = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(t.path()).unwrap();
        let at = dir.join("ROADMAP.md");
        std::fs::write(&at, "- [ ] One\n").unwrap();
        assert!(still(&dir, "ROADMAP.md", b"- [ ] One\n").is_ok());
        // a new file in its place, as many editors save
        std::fs::write(dir.join("new"), "- [ ] Two\n").unwrap();
        std::fs::rename(dir.join("new"), &at).unwrap();
        assert_eq!(
            still(&dir, "ROADMAP.md", b"- [ ] One\n").unwrap_err(),
            CHANGED
        );
        std::fs::remove_file(&at).unwrap();
        assert!(still(&dir, "ROADMAP.md", b"- [ ] One\n").is_err());
    }

    #[test]
    fn a_write_that_fails_is_said_and_leaves_the_file() {
        let t = tempfile::tempdir().unwrap();
        let at = t.path().join("a.md");
        std::fs::write(&at, "old").unwrap();
        let mut only_read = File::open(&at).unwrap();
        let e = overwrite(&mut only_read, b"old", b"new").unwrap_err();
        assert!(e.contains("could not be saved"), "{e}");
        assert_eq!(std::fs::read(&at).unwrap(), b"old");
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_never_goes_through_a_link() {
        use std::os::unix::fs::symlink;
        let u = Under::new();
        let e = u.done(0);
        let shown = u.shown(&e);
        let out = tempfile::tempdir().unwrap();
        let real = out.path().join("ROADMAP.md");
        std::fs::rename(u.at("ROADMAP.md"), &real).unwrap();
        symlink(&real, u.at("ROADMAP.md")).unwrap();
        assert!(u.save(&e, &shown, None).is_err());
        assert!(open_tracker(&u.dir(), "ROADMAP.md")
            .unwrap_err()
            .contains("link"));
        std::fs::remove_file(u.at("ROADMAP.md")).unwrap();
        std::fs::hard_link(&real, u.at("ROADMAP.md")).unwrap();
        assert!(u.save(&e, &shown, None).unwrap_err().contains("hard link"));
        symlink(out.path(), u.at("docs")).unwrap();
        let dir = std::fs::canonicalize(u.dir()).unwrap();
        for bad in [
            "docs/ROADMAP.md",
            "../x",
            "/etc/hosts",
            "docs",
            "",
            "gone.md",
        ] {
            assert!(open_tracker(&dir, bad).is_err(), "{bad}");
        }
        assert_eq!(std::fs::read_to_string(&real).unwrap(), LIST);
    }
}
