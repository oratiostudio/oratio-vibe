//! Worktree insight from `worktree-core`. Read-only: only `snapshot` is called, never anything from `worktree_core::actions`.
//! Core types are mapped into `model::WorktreeInfo` here so a change in the core breaks one function, not the frontend.

use crate::ledger::LedgerRow;
use crate::model::{EvidenceInfo, Project, WorktreeEvidenceRow, WorktreeInfo};
use std::path::{Path, PathBuf};
use worktree_core::evidence::{self, WorktreeEvidence, WorktreeVerdict};
use worktree_core::git::{self, Worktree};

/// Map one core worktree. Links to intent (PR, items, ledger row) and live processes are filled in later, not here.
pub fn map(w: &Worktree) -> WorktreeInfo {
    WorktreeInfo {
        path: w.path.clone(),
        branch: w.branch.clone(),
        is_main: w.is_main,
        status: w.status.clone(),
        reasons: w.reasons.clone(),
        owner: w.owner.kind.clone(),
        dirty: w.dirty.staged + w.dirty.modified + w.dirty.untracked + w.dirty.conflicted,
        ahead: w.ahead,
        behind: w.behind,
        last_commit_ts: w.last_commit_ts,
        missing: w.missing,
        ignored_files: w.ignored_files.clone(),
        live: None,
        pr: None,
        pr_state: None,
        items: vec![],
        ledger_row: None,
        evidence: None,
    }
}

/// One `snapshot` of the repository at `path`, mapped. The main checkout comes first.
pub fn load(path: &str) -> Result<Vec<WorktreeInfo>, String> {
    let snap = git::snapshot(path)?;
    let mut list: Vec<WorktreeInfo> = snap.worktrees.iter().map(map).collect();
    list.sort_by_key(|w| !w.is_main);
    Ok(list)
}

/// The verdict as a stable lowercase word for the frontend.
fn verdict_word(v: WorktreeVerdict) -> &'static str {
    match v {
        WorktreeVerdict::Superseded => "superseded",
        WorktreeVerdict::SupersededButDirty => "superseded-but-dirty",
        WorktreeVerdict::PartlyOnDefault => "partly-on-default",
        WorktreeVerdict::UniqueWork => "unique-work",
        WorktreeVerdict::Unknown => "unknown",
    }
}

/// Map worktree-core's evidence to what is shown. A reason that starts with `CHANGES_UNREADABLE` is cut to that prefix, because the rest
/// is git's own message and can name files in the worktree folder (worktree-core documents this for front ends).
pub fn map_evidence(e: &WorktreeEvidence) -> EvidenceInfo {
    // The proof that settles a branch ("content-identical: ...") is in the branch evidence's reasons, the worktree's own reasons
    // add dirt, locks and missing folders; show both, the worktree's first.
    let mut reasons: Vec<String> = Vec::new();
    for r in e
        .reasons
        .iter()
        .chain(e.branch_evidence.iter().flat_map(|b| b.reasons.iter()))
    {
        let r = if r.starts_with(evidence::CHANGES_UNREADABLE) {
            evidence::CHANGES_UNREADABLE.to_string()
        } else {
            r.clone()
        };
        if !reasons.contains(&r) {
            reasons.push(r);
        }
    }
    EvidenceInfo {
        verdict: verdict_word(e.verdict).into(),
        reasons,
    }
}

/// Shown when evidence cannot be read; the underlying error is not shown because it can carry paths or git output.
pub const EVIDENCE_UNREADABLE: &str = "evidence could not be read";

/// Fill `evidence` for each non-main worktree of the repository at `repo`. Read-only and offline (git only, no pull-request lookup).
/// Display only: nothing here or in the cleanup rules lets a verdict widen what cleanup offers. A worktree whose evidence cannot be
/// read gets verdict `unknown` with a fixed reason (git's own message can name paths), so a failure is never shown as "nothing to see".
pub fn attach_evidence(repo: &str, list: &mut [WorktreeInfo]) {
    for w in list.iter_mut().filter(|w| !w.is_main) {
        w.evidence = Some(match evidence::worktree_evidence(repo, &w.path) {
            Ok(e) => map_evidence(&e),
            Err(_) => EvidenceInfo {
                verdict: "unknown".into(),
                reasons: vec![EVIDENCE_UNREADABLE.into()],
            },
        });
    }
}

/// worktree-core's evidence for one local branch, mapped for display: verdict `allOnDefault`, `partlyOnDefault`, `uniqueWork` or
/// `unknown`. Read-only and offline (git only). Display only, like `attach_evidence`: a failure or an invalid name is `unknown` with a
/// fixed reason, because git's own message can carry paths.
pub fn branch_evidence_info(repo: &str, branch: &str) -> EvidenceInfo {
    match evidence::branch_evidence(repo, branch) {
        Ok(e) => {
            let verdict = match e.verdict {
                evidence::Verdict::AllOnDefault => "allOnDefault",
                evidence::Verdict::PartlyOnDefault => "partlyOnDefault",
                evidence::Verdict::UniqueWork => "uniqueWork",
                evidence::Verdict::Unknown => "unknown",
            };
            let mut reasons: Vec<String> = Vec::new();
            for r in &e.reasons {
                let r = if r.starts_with(evidence::CHANGES_UNREADABLE) {
                    evidence::CHANGES_UNREADABLE.to_string()
                } else {
                    r.clone()
                };
                if !reasons.contains(&r) {
                    reasons.push(r);
                }
            }
            EvidenceInfo {
                verdict: verdict.into(),
                reasons,
            }
        }
        Err(_) => EvidenceInfo {
            verdict: "unknown".into(),
            reasons: vec![EVIDENCE_UNREADABLE.into()],
        },
    }
}

/// Evidence for every non-main worktree of the repository at `repo`, as rows. Read-only and offline; display only.
pub fn evidence_rows(repo: &str) -> Result<Vec<WorktreeEvidenceRow>, String> {
    let mut list = load(repo)?;
    attach_evidence(repo, &mut list);
    Ok(list
        .into_iter()
        .filter_map(|w| {
            w.evidence.map(|evidence| WorktreeEvidenceRow {
                path: w.path,
                branch: w.branch,
                evidence,
            })
        })
        .collect())
}

/// Link each non-main worktree back to intent, in this order: branch to open pull request, pull request to items, pull request
/// to ledger row, then (agent-named branches only) branch name to items. A worktree that links to nothing stays unlinked.
pub fn link(list: &mut [WorktreeInfo], p: &Project, ledger: &[LedgerRow]) {
    for w in list.iter_mut().filter(|w| !w.is_main) {
        let Some(branch) = w.branch.clone() else {
            continue;
        };
        if let Some(pr) = p.prs.iter().find(|x| x.branch == branch) {
            w.pr = Some(pr.number);
            w.pr_state = Some(if pr.is_draft { "draft" } else { "open" }.into());
            w.items = p
                .items
                .iter()
                .filter(|i| i.refs.contains(&pr.number))
                .map(|i| i.id.clone())
                .collect();
            w.ledger_row = ledger
                .iter()
                .find(|r| r.pr == Some(pr.number))
                .map(|r| r.item.clone());
        }
        if w.items.is_empty() {
            w.items = p
                .items
                .iter()
                .filter(|i| crate::queue::branch_names_item(&branch, i))
                .map(|i| i.id.clone())
                .collect();
        }
    }
}

/// Fill `live` with the programs whose working directory is inside each worktree. Read-only (`lsof` and `ps`). Where the check
/// cannot run (Windows, no `lsof`) `live` stays `None` and the error says why, so "unknown" is never shown as "nobody".
pub fn check_live(list: &mut [WorktreeInfo]) -> Result<(), String> {
    let paths: Vec<String> = list
        .iter()
        .filter(|w| !w.missing)
        .map(|w| w.path.clone())
        .collect();
    let procs = worktree_core::proc::active(&paths)?;
    for w in list.iter_mut().filter(|w| !w.missing) {
        let root = std::fs::canonicalize(&w.path).unwrap_or_else(|_| PathBuf::from(&w.path));
        w.live = Some(
            procs
                .iter()
                .filter(|p| {
                    std::fs::canonicalize(&p.cwd)
                        .map(|c| c.starts_with(&root))
                        .unwrap_or_else(|_| Path::new(&p.cwd).starts_with(&w.path))
                })
                .map(|p| p.command.clone())
                .collect(),
        );
    }
    Ok(())
}

/// The folder of a worktree that belongs to the repository at `project`, for launchers. Anything git does not list as a
/// worktree of that repository, and any worktree whose folder is gone, is refused, so a launcher cannot be aimed elsewhere.
pub fn resolve(project: &str, worktree: &str) -> Result<PathBuf, String> {
    let wanted = std::fs::canonicalize(worktree).map_err(|e| format!("{worktree}: {e}"))?;
    let snap = git::snapshot(project)?;
    snap.worktrees
        .iter()
        .filter(|w| !w.missing)
        .find(|w| {
            std::fs::canonicalize(&w.path)
                .map(|c| c == wanted)
                .unwrap_or(false)
        })
        .map(|_| wanted)
        .ok_or_else(|| format!("{worktree} is not a worktree of this project"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    fn commit(dir: &Path, file: &str, msg: &str, days_ago: i64) {
        std::fs::write(dir.join(file), msg).unwrap();
        git(dir, &["add", file]);
        let when = format!(
            "{} +0000",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
                - days_ago * 86_400
        );
        let o = Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-q",
                "-m",
                msg,
            ])
            .env("GIT_AUTHOR_DATE", &when)
            .env("GIT_COMMITTER_DATE", &when)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }

    /// A repo with a bare "origin" so branches can have upstreams, and main pushed.
    fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let origin = t.path().join("origin.git");
        let main = t.path().join("main");
        std::fs::create_dir_all(&origin).unwrap();
        std::fs::create_dir_all(&main).unwrap();
        git(&origin, &["init", "-q", "--bare", "-b", "main"]);
        git(&main, &["init", "-q", "-b", "main"]);
        commit(&main, "a.txt", "first", 40);
        commit(&main, "b.txt", "second", 1);
        git(
            &main,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&main, &["push", "-q", "-u", "origin", "main"]);
        (t, main)
    }

    fn find<'a>(l: &'a [WorktreeInfo], branch: &str) -> &'a WorktreeInfo {
        l.iter()
            .find(|w| w.branch.as_deref() == Some(branch))
            .unwrap_or_else(|| panic!("no worktree on {branch}: {l:#?}"))
    }

    #[test]
    fn maps_safe_dirty_unpushed_abandoned_and_missing_worktrees() {
        let (t, main) = repo();
        let wt = |name: &str| t.path().join(name);

        // SAFE: nothing new, nothing uncommitted.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "safe",
                wt("safe").to_str().unwrap(),
            ],
        );
        // dirty: an uncommitted file.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "dirty",
                wt("dirty").to_str().unwrap(),
            ],
        );
        std::fs::write(wt("dirty").join("new.txt"), "x").unwrap();
        // unpushed: a commit that exists nowhere else.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "unpushed",
                wt("unpushed").to_str().unwrap(),
            ],
        );
        commit(&wt("unpushed"), "u.txt", "unpushed work", 1);
        // abandoned: clean, nothing of its own, and its last commit is 40 days old.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "abandoned",
                wt("abandoned").to_str().unwrap(),
                "HEAD~1",
            ],
        );
        // missing: the folder was deleted behind git's back.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "gone",
                wt("gone").to_str().unwrap(),
            ],
        );
        std::fs::remove_dir_all(wt("gone")).unwrap();

        let list = load(main.to_str().unwrap()).unwrap();
        assert_eq!(list.len(), 6);
        assert!(list[0].is_main, "main checkout first");
        assert!(list.iter().filter(|w| w.is_main).count() == 1);

        let safe = find(&list, "safe");
        assert_eq!(
            (safe.status.as_str(), safe.dirty, safe.ahead, safe.missing),
            ("SAFE", 0, 0, false)
        );
        assert!(
            safe.live.is_none()
                && safe.pr.is_none()
                && safe.items.is_empty()
                && safe.ledger_row.is_none()
        );

        let dirty = find(&list, "dirty");
        assert_eq!((dirty.status.as_str(), dirty.dirty), ("NEEDS COMMIT", 1));
        assert!(!dirty.reasons.is_empty());

        let unpushed = find(&list, "unpushed");
        assert!(!unpushed.reasons.is_empty(), "{unpushed:#?}");
        assert_eq!(unpushed.dirty, 0);
        assert_ne!(
            unpushed.status, "SAFE",
            "an unpushed commit must not read as safe: {unpushed:#?}"
        );

        let abandoned = find(&list, "abandoned");
        assert_eq!(abandoned.status, "ABANDONED", "{abandoned:#?}");
        assert!(!abandoned.missing);

        let gone = find(&list, "gone");
        assert!(gone.missing, "{gone:#?}");
        assert_eq!(gone.status, "ABANDONED");
    }

    #[test]
    fn evidence_gives_verdicts_and_reasons_for_each_linked_worktree() {
        let (t, main) = repo();
        let wt = |name: &str| t.path().join(name);
        // unique work: a commit nowhere else.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "unique",
                wt("unique").to_str().unwrap(),
            ],
        );
        commit(&wt("unique"), "u.txt", "unique work", 1);
        // squash-merged: same file content lands on main through a different commit.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "squashed",
                wt("squashed").to_str().unwrap(),
            ],
        );
        commit(&wt("squashed"), "s.txt", "same", 1);
        commit(&wt("squashed"), "s2.txt", "more", 1);
        std::fs::write(main.join("s.txt"), "same").unwrap();
        std::fs::write(main.join("s2.txt"), "more").unwrap();
        git(&main, &["add", "s.txt", "s2.txt"]);
        commit(&main, "s3.txt", "squash of squashed", 0);
        git(&main, &["push", "-q", "origin", "main"]);
        // nothing new, clean.
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "idle",
                wt("idle").to_str().unwrap(),
            ],
        );
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "dirty-idle",
                wt("dirty-idle").to_str().unwrap(),
            ],
        );
        std::fs::write(wt("dirty-idle").join("x.txt"), "x").unwrap();

        let mut list = load(main.to_str().unwrap()).unwrap();
        assert!(
            list.iter().all(|w| w.evidence.is_none()),
            "load alone reads no evidence"
        );
        attach_evidence(main.to_str().unwrap(), &mut list);
        assert!(
            list[0].is_main && list[0].evidence.is_none(),
            "the main checkout gets no verdict"
        );

        let e = |b: &str| {
            find(&list, b)
                .evidence
                .clone()
                .unwrap_or_else(|| panic!("no evidence for {b}"))
        };
        assert_eq!(e("unique").verdict, "unique-work", "{:?}", e("unique"));
        assert_eq!(e("squashed").verdict, "superseded", "{:?}", e("squashed"));
        assert!(
            e("squashed")
                .reasons
                .iter()
                .any(|r| r.starts_with("content-identical")),
            "{:?}",
            e("squashed")
        );
        assert_eq!(e("idle").verdict, "superseded", "{:?}", e("idle"));
        assert_eq!(
            e("dirty-idle").verdict,
            "superseded-but-dirty",
            "{:?}",
            e("dirty-idle")
        );
    }

    #[test]
    fn evidence_rows_cover_only_the_linked_worktrees() {
        let (t, main) = repo();
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "idle",
                t.path().join("idle").to_str().unwrap(),
            ],
        );
        let rows = evidence_rows(main.to_str().unwrap()).unwrap();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(
            (rows[0].branch.as_deref(), rows[0].evidence.verdict.as_str()),
            (Some("idle"), "superseded")
        );
        assert!(evidence_rows(t.path().join("nope").to_str().unwrap()).is_err());
    }

    #[test]
    fn evidence_that_cannot_be_read_is_unknown_with_the_error() {
        let t = tempfile::tempdir().unwrap();
        let mut l = vec![WorktreeInfo {
            path: "/nowhere/wt".into(),
            branch: Some("x".into()),
            is_main: false,
            status: "SAFE".into(),
            reasons: vec![],
            owner: "unknown".into(),
            dirty: 0,
            ahead: 0,
            behind: 0,
            last_commit_ts: 0,
            missing: false,
            ignored_files: vec![],
            live: None,
            pr: None,
            pr_state: None,
            items: vec![],
            ledger_row: None,
            evidence: None,
        }];
        attach_evidence(t.path().to_str().unwrap(), &mut l);
        let e = l[0].evidence.clone().unwrap();
        assert_eq!(e.verdict, "unknown");
        assert_eq!(e.reasons, vec![EVIDENCE_UNREADABLE.to_string()]);
    }

    #[test]
    fn unreadable_changes_reason_is_cut_to_its_prefix() {
        let ev = WorktreeEvidence {
            path: "/r/wt".into(),
            is_main: false,
            branch: Some("b".into()),
            detached: false,
            head: String::new(),
            locked: None,
            prunable: None,
            missing: false,
            branch_evidence: None,
            changes: None,
            verdict: WorktreeVerdict::Unknown,
            reasons: vec![
                format!("{}: secret-file.txt is bad", evidence::CHANGES_UNREADABLE),
                "fine".into(),
            ],
        };
        let m = map_evidence(&ev);
        assert_eq!(
            m.reasons,
            vec![evidence::CHANGES_UNREADABLE.to_string(), "fine".to_string()]
        );
    }

    #[test]
    fn a_path_that_is_not_a_repository_is_an_error() {
        let t = tempfile::tempdir().unwrap();
        assert!(load(t.path().to_str().unwrap()).is_err());
    }

    #[test]
    fn links_worktrees_to_pull_requests_items_and_ledger_rows() {
        use crate::model::{Item, Kind, Pr, State};
        let item = |id: &str, text: &str, refs: Vec<u32>| Item {
            id: id.into(),
            text: text.into(),
            state: State::Todo,
            kind: Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 1,
            section: String::new(),
            refs,
            tag: None,
            hash: String::new(),
            row_id: None,
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        };
        let mut p = crate::queue::tests::project(vec![
            item("i1", "Add CSV export", vec![7]),
            item("i2", "Build the pdf export page", vec![]),
            item("i3", "Unrelated", vec![]),
        ]);
        p.prs = vec![Pr {
            number: 7,
            title: "CSV".into(),
            branch: "feature/csv".into(),
            fork: false,
            is_draft: true,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }];
        let row = |pr| LedgerRow {
            item: "Add CSV export".into(),
            status: "inReview".into(),
            raw_status: String::new(),
            pr,
            pr_state: None,
            note: String::new(),
            cost: None,
            tokens: None,
            minutes: None,
        };
        let wt = |branch: &str, main: bool| WorktreeInfo {
            path: format!("/r/{branch}"),
            branch: Some(branch.into()),
            is_main: main,
            status: "SAFE".into(),
            reasons: vec![],
            owner: "unknown".into(),
            dirty: 0,
            ahead: 0,
            behind: 0,
            last_commit_ts: 0,
            missing: false,
            ignored_files: vec![],
            live: None,
            pr: None,
            pr_state: None,
            items: vec![],
            ledger_row: None,
            evidence: None,
        };
        let mut l = vec![
            wt("main", true),
            wt("feature/csv", false),
            wt("claude/build-pdf-export-page", false),
            wt("feature/other", false),
        ];
        link(&mut l, &p, &[row(Some(7))]);
        assert!(
            l[0].pr.is_none() && l[0].items.is_empty(),
            "the main checkout is never linked"
        );
        assert_eq!(
            (
                l[1].pr,
                l[1].pr_state.as_deref(),
                l[1].items.clone(),
                l[1].ledger_row.as_deref()
            ),
            (
                Some(7),
                Some("draft"),
                vec!["i1".to_string()],
                Some("Add CSV export")
            )
        );
        assert_eq!(
            l[2].items,
            vec!["i2".to_string()],
            "agent-named branch links by name"
        );
        assert!(l[2].pr.is_none());
        assert!(
            l[3].pr.is_none() && l[3].items.is_empty() && l[3].ledger_row.is_none(),
            "unlinked stays unlinked"
        );
    }

    #[test]
    fn resolve_accepts_only_this_repositorys_existing_worktrees() {
        let (t, main) = repo();
        let ok = t.path().join("ok");
        git(
            &main,
            &["worktree", "add", "-q", "-b", "ok", ok.to_str().unwrap()],
        );
        let gone = t.path().join("gone");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "gone",
                gone.to_str().unwrap(),
            ],
        );
        std::fs::remove_dir_all(&gone).unwrap();
        let m = main.to_str().unwrap();
        assert_eq!(
            resolve(m, ok.to_str().unwrap()).unwrap(),
            std::fs::canonicalize(&ok).unwrap()
        );
        assert!(resolve(m, m).is_ok(), "the main checkout is a worktree too");
        assert!(
            resolve(m, gone.to_str().unwrap()).is_err(),
            "a missing folder"
        );
        assert!(
            resolve(m, t.path().to_str().unwrap()).is_err(),
            "a folder that is not a worktree"
        );
        assert!(
            resolve(m, ok.join("..").to_str().unwrap()).is_err(),
            "a parent path"
        );
        let other = tempfile::tempdir().unwrap();
        assert!(
            resolve(m, other.path().to_str().unwrap()).is_err(),
            "an unrelated folder"
        );
        assert!(
            resolve(other.path().to_str().unwrap(), m).is_err(),
            "a project that is not a repository"
        );
    }

    #[cfg(unix)]
    #[test]
    fn live_check_finds_a_program_running_inside_a_worktree() {
        if !worktree_core::proc::available() {
            return;
        }
        let (t, main) = repo();
        let wt = t.path().join("busy");
        git(
            &main,
            &["worktree", "add", "-q", "-b", "busy", wt.to_str().unwrap()],
        );
        let mut child = Command::new("sleep")
            .arg("5")
            .current_dir(&wt)
            .spawn()
            .unwrap();
        let mut l = load(main.to_str().unwrap()).unwrap();
        let r = check_live(&mut l);
        child.kill().ok();
        child.wait().ok();
        r.unwrap();
        assert!(
            find(&l, "busy")
                .live
                .as_ref()
                .unwrap()
                .iter()
                .any(|c| c == "sleep"),
            "{l:#?}"
        );
        assert_eq!(
            find(&l, "main")
                .live
                .as_ref()
                .map(|v| v.iter().any(|c| c == "sleep")),
            Some(false)
        );
    }
}
