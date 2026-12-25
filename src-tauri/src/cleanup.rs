//! The only place Oratio Vibe writes to a repository: guarded worktree and branch cleanup, desktop app only.
//!
//! Every write goes through `worktree_core::actions`, which re-reads the repository and re-proves safety at the moment it runs
//! (for a squash-merged branch that includes asking GitHub, through `gh`, whether a pull request merged exactly this tip).
//! This module adds three gates in front of that, each failing closed:
//!   1. the owner turned cleanup on for this project (a per-project setting in the app's data folder);
//!   2. the project is one the current scan found (Oratio Vibe's scan is the allow-list, not any other tool's list);
//!   3. each requested action is exactly one of the candidates computed right now from a fresh snapshot.
//!
//! Nothing here is reachable from the CLI or the MCP server.

use project_core::cleanup::{Candidate, Plan};
use project_core::{discover, exposure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use worktree_core::actions::{self, ActionResult};

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub kind: String,
    pub target: String,
    /// The owner ticked the warning (a gone branch) or the live-check acknowledgement (no process detector here).
    pub ack: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub kind: String,
    pub target: String,
    pub label: String,
    pub command: String,
    pub ok: bool,
    /// `worktree-core`'s message, word for word, including a refusal.
    pub message: String,
    pub undo: Option<String>,
}

/// Gates 1 and 2. Returns the project's real folder.
pub fn authorize(data_dir: Option<&Path>, root: &str, project: &Path) -> Result<PathBuf, String> {
    let dir = std::fs::canonicalize(project).map_err(|e| format!("{}: {e}", project.display()))?;
    if !exposure::cleanup_enabled(data_dir, &dir) {
        return Err(
            "cleanup is off for this project; turn it on under Advanced, then Worktrees, first"
                .into(),
        );
    }
    in_scan(root, &dir)?;
    Ok(dir)
}

/// `dir`, a canonical folder, has to be a repository that the scan of `root` finds.
pub(crate) fn in_scan(root: &str, dir: &Path) -> Result<(), String> {
    let found = discover(root)?;
    let is = |f: &project_core::discover::Found| {
        f.git && std::fs::canonicalize(&f.path).is_ok_and(|p| p == dir)
    };
    if !found.iter().any(is) {
        return Err(
            "this project is not one the current scan found, so it is not allowed to be written to"
                .into(),
        );
    }
    Ok(())
}

/// Gate 3. Every request must match a current candidate by kind and target, and a candidate that needs an acknowledgement must
/// have it. Nothing is returned unless every request qualifies, so a stale or forged request runs nothing at all.
pub fn select<'a>(
    plan: &'a Plan,
    reqs: &'a [Request],
) -> Result<Vec<(&'a Candidate, &'a Request)>, String> {
    if reqs.is_empty() {
        return Err("nothing was selected".into());
    }
    let mut out = Vec::new();
    for r in reqs {
        let c = plan
            .candidates
            .iter()
            .find(|c| c.kind == r.kind && c.target == r.target)
            .ok_or_else(|| format!("{} {} is not a current cleanup candidate (it may have changed since you looked); refresh and try again", r.kind, r.target))?;
        if (c.warning.is_some() || c.process_ack) && !r.ack {
            return Err(format!("{} needs your acknowledgement first", c.label));
        }
        if out
            .iter()
            .any(|(o, _): &(&Candidate, &Request)| o.kind == c.kind && o.target == c.target)
        {
            return Err(format!("{} was selected twice", c.label));
        }
        out.push((c, r));
    }
    Ok(out)
}

/// Run one selected candidate through `worktree-core`, which checks everything again itself.
pub fn execute(repo: &str, c: &Candidate, ack: bool) -> ActionResult {
    match c.kind.as_str() {
        "removeWorktree" => actions::remove_worktree(repo, &c.target, c.process_ack && ack),
        "deleteBranch" => actions::delete_branch(repo, &c.target),
        "deleteGoneBranch" => actions::delete_gone_branch(repo, &c.target, ack),
        // worktree-core asks GitHub itself, now, and refuses unless a merged pull request has this branch's current tip as its head
        "deleteMergedByPr" => actions::delete_branch_merged_by_pr(repo, &c.target),
        "prune" => actions::prune_worktrees(repo),
        other => ActionResult {
            ok: false,
            message: format!("unknown cleanup kind {other}"),
            undo: None,
        },
    }
}

pub fn run(repo: &str, plan: &Plan, reqs: &[Request]) -> Result<Vec<Outcome>, String> {
    let chosen = select(plan, reqs)?;
    Ok(chosen
        .into_iter()
        .map(|(c, r)| {
            let res = execute(repo, c, r.ack);
            Outcome {
                kind: c.kind.clone(),
                target: c.target.clone(),
                label: c.label.clone(),
                command: c.command.clone(),
                ok: res.ok,
                message: res.message,
                undo: res.undo,
            }
        })
        .collect())
}

/// Keep the undo commands of what was removed in the app's data folder (outside every repository), so they survive closing the app.
pub fn remember_undo(
    data_dir: &Path,
    repo: &str,
    outcomes: &[Outcome],
    when: &str,
) -> Result<(), String> {
    let lines: Vec<String> = outcomes
        .iter()
        .filter(|o| o.ok)
        .filter_map(|o| {
            o.undo
                .as_ref()
                .map(|u| format!("{when}\t{repo}\t{}\t{u}", o.label))
        })
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let file = data_dir.join("cleanup-undo.log");
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    for l in lines {
        text.push_str(&l.replace(['\r', '\n'], " "));
        text.push('\n');
    }
    std::fs::write(file, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@e.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    fn repo(root: &Path) -> PathBuf {
        let r = root.join("scan").join("proj");
        std::fs::create_dir_all(&r).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        git(&r, &["commit", "-q", "--allow-empty", "-m", "first"]);
        std::fs::canonicalize(r).unwrap()
    }

    fn cand(kind: &str, target: &str) -> Candidate {
        Candidate {
            kind: kind.into(),
            target: target.into(),
            label: format!("{kind} {target}"),
            reason: "r".into(),
            command: "c".into(),
            undo: None,
            warning: None,
            process_ack: false,
            merged_pr: None,
        }
    }

    fn req(kind: &str, target: &str, ack: bool) -> Request {
        Request {
            kind: kind.into(),
            target: target.into(),
            ack,
        }
    }

    #[test]
    fn writes_need_the_switch_and_a_project_the_scan_found() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let proj = repo(t.path());
        let root = t.path().join("scan");
        let (root_s, outside) = (root.to_str().unwrap(), tempfile::tempdir().unwrap());
        assert!(
            authorize(Some(&data), root_s, &proj)
                .unwrap_err()
                .contains("cleanup is off"),
            "off by default"
        );
        assert!(authorize(None, root_s, &proj).is_err(), "no data folder");
        exposure::set_cleanup(&data, proj.to_str().unwrap(), true).unwrap();
        assert_eq!(authorize(Some(&data), root_s, &proj).unwrap(), proj);
        // a repo the owner switched on but the current scan did not find is refused
        let other = repo(outside.path());
        exposure::set_cleanup(&data, other.to_str().unwrap(), true).unwrap();
        assert!(authorize(Some(&data), root_s, &other)
            .unwrap_err()
            .contains("not one the current scan found"));
        assert!(authorize(Some(&data), "/nonexistent-root", &proj).is_err());
        std::fs::write(exposure::cleanup_file(&data), "{").unwrap();
        assert!(
            authorize(Some(&data), root_s, &proj).is_err(),
            "a malformed setting means off"
        );
    }

    #[test]
    fn only_current_candidates_run_and_acknowledgements_are_required() {
        let mut gone = cand("deleteGoneBranch", "claude/x");
        gone.warning = Some("careful".into());
        let mut win = cand("removeWorktree", "/r/wt");
        win.process_ack = true;
        let plan = Plan {
            candidates: vec![
                cand("removeWorktree", "/r/a"),
                cand("deleteBranch", "claude/b"),
                gone,
                win,
            ],
            not_offered: vec![],
        };
        assert_eq!(
            select(
                &plan,
                &[
                    req("removeWorktree", "/r/a", false),
                    req("deleteBranch", "claude/b", false)
                ]
            )
            .unwrap()
            .len(),
            2
        );
        assert!(select(&plan, &[]).is_err());
        assert!(select(&plan, &[req("removeWorktree", "/etc", false)])
            .unwrap_err()
            .contains("not a current cleanup candidate"));
        assert!(
            select(&plan, &[req("deleteBranch", "/r/a", false)]).is_err(),
            "kind and target must match together"
        );
        assert!(
            select(&plan, &[req("deleteBranch", "main", true)]).is_err(),
            "an ack never makes something a candidate"
        );
        assert!(select(&plan, &[req("deleteGoneBranch", "claude/x", false)])
            .unwrap_err()
            .contains("acknowledgement"));
        assert!(select(&plan, &[req("deleteGoneBranch", "claude/x", true)]).is_ok());
        assert!(select(&plan, &[req("removeWorktree", "/r/wt", false)])
            .unwrap_err()
            .contains("acknowledgement"));
        assert!(select(
            &plan,
            &[
                req("removeWorktree", "/r/a", false),
                req("removeWorktree", "/r/a", false)
            ]
        )
        .unwrap_err()
        .contains("twice"));
        // one bad request in a batch runs nothing
        assert!(select(
            &plan,
            &[
                req("removeWorktree", "/r/a", false),
                req("prune", "", false)
            ]
        )
        .is_err());
    }

    #[test]
    fn a_merged_by_pr_deletion_needs_a_current_candidate_and_worktree_core_proving_it_with_github()
    {
        let plan = Plan {
            candidates: vec![cand("deleteMergedByPr", "claude/squashed")],
            not_offered: vec![],
        };
        assert_eq!(
            select(&plan, &[req("deleteMergedByPr", "claude/squashed", false)])
                .unwrap()
                .len(),
            1,
            "no tick box: the proof is the point"
        );
        assert!(
            select(&plan, &[req("deleteMergedByPr", "claude/other", false)])
                .unwrap_err()
                .contains("not a current cleanup candidate")
        );
        assert!(
            select(&plan, &[req("deleteBranch", "claude/squashed", false)]).is_err(),
            "kind and target must match together"
        );

        // A repository with no GitHub remote cannot prove anything: worktree-core refuses, and the branch is still there.
        let t = tempfile::tempdir().unwrap();
        let proj = repo(t.path());
        git(&proj, &["branch", "claude/squashed"]);
        let c = cand("deleteMergedByPr", "claude/squashed");
        let out = run(
            proj.to_str().unwrap(),
            &Plan {
                candidates: vec![c.clone()],
                not_offered: vec![],
            },
            &[req("deleteMergedByPr", "claude/squashed", true)],
        )
        .unwrap();
        assert!(
            !out[0].ok && out[0].message.starts_with("not deleting"),
            "{out:?}"
        );
        assert!(out[0].undo.is_none());
        let branches = Command::new("git")
            .current_dir(&proj)
            .args(["branch", "--list", "claude/squashed"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&branches.stdout).contains("claude/squashed"),
            "a refused deletion leaves the branch alone"
        );
        // the default and current branches are refused whatever a caller passes
        let main = execute(
            proj.to_str().unwrap(),
            &cand("deleteMergedByPr", "main"),
            true,
        );
        assert!(!main.ok, "{main:?}");
    }

    #[test]
    fn removes_a_safe_worktree_and_its_merged_branch_and_remembers_the_undo() {
        let t = tempfile::tempdir().unwrap();
        let proj = repo(t.path());
        let wt = t.path().join("wt");
        git(
            &proj,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "claude/done",
                wt.to_str().unwrap(),
            ],
        );
        let repo_s = proj.to_str().unwrap();
        // where no process detector exists (Windows) core refuses without the owner's acknowledgement, so the test gives it there
        let no_detector = !worktree_core::proc::available();
        let rm = Candidate {
            command: String::new(),
            process_ack: no_detector,
            ..cand(
                "removeWorktree",
                &std::fs::canonicalize(&wt).unwrap().to_string_lossy(),
            )
        };
        let plan = Plan {
            candidates: vec![rm.clone(), cand("deleteBranch", "claude/done")],
            not_offered: vec![],
        };
        // the branch is still checked out in the worktree, so core refuses it; the worktree goes first
        let first = run(
            repo_s,
            &plan,
            &[req("removeWorktree", &rm.target, no_detector)],
        )
        .unwrap();
        assert!(first[0].ok, "{first:?}");
        assert!(!wt.exists());
        assert!(first[0].undo.as_deref().unwrap().contains("worktree add"));
        let second = run(repo_s, &plan, &[req("deleteBranch", "claude/done", false)]).unwrap();
        assert!(second[0].ok, "{second:?}");
        let data = t.path().join("data");
        remember_undo(
            &data,
            repo_s,
            &[first[0].clone(), second[0].clone()],
            "2026-12-15T00:00:00Z",
        )
        .unwrap();
        let log = std::fs::read_to_string(data.join("cleanup-undo.log")).unwrap();
        assert_eq!(log.lines().count(), 2);
        // worktree-core quotes the undo command for the shell it runs on: single quotes, or double quotes on Windows
        let quoted = |s: &str| log.contains(&format!("'{s}'")) || log.contains(&format!("\"{s}\""));
        assert!(
            log.contains("worktree add") && log.contains("branch") && quoted("claude/done"),
            "{log}"
        );
    }

    #[test]
    fn core_still_refuses_what_it_does_not_prove_even_when_a_candidate_says_so() {
        let t = tempfile::tempdir().unwrap();
        let proj = repo(t.path());
        let wt = t.path().join("wt");
        git(
            &proj,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "claude/dirty",
                wt.to_str().unwrap(),
            ],
        );
        std::fs::write(wt.join("new.txt"), "work").unwrap();
        let no_detector = !worktree_core::proc::available();
        let c = Candidate {
            process_ack: no_detector,
            ..cand(
                "removeWorktree",
                &std::fs::canonicalize(&wt).unwrap().to_string_lossy(),
            )
        };
        let out = run(
            proj.to_str().unwrap(),
            &Plan {
                candidates: vec![c.clone()],
                not_offered: vec![],
            },
            &[req("removeWorktree", &c.target, no_detector)],
        )
        .unwrap();
        assert!(!out[0].ok && out[0].message.contains("refusing"), "{out:?}");
        assert!(wt.join("new.txt").exists(), "nothing was deleted");
        let main_branch = run(
            proj.to_str().unwrap(),
            &Plan {
                candidates: vec![cand("deleteBranch", "main")],
                not_offered: vec![],
            },
            &[req("deleteBranch", "main", false)],
        )
        .unwrap();
        assert!(!main_branch[0].ok, "{main_branch:?}");
        let unwritten = run(
            proj.to_str().unwrap(),
            &Plan {
                candidates: vec![cand("removeWorktree", proj.to_str().unwrap())],
                not_offered: vec![],
            },
            &[req("removeWorktree", proj.to_str().unwrap(), false)],
        )
        .unwrap();
        assert!(
            !unwritten[0].ok && proj.exists(),
            "the main checkout is never removed"
        );
    }
}
