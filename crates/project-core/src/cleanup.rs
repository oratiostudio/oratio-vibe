//! Cleanup candidates: worktrees and branches that `worktree-core` already calls removable AND that Project Explorer has a reason to
//! remove from intent (items done, a merged ledger row). Read-only: this module only decides what to *show*. Whether a removal is
//! allowed is decided again by `worktree-core` at the moment it runs, and nothing here calls its write actions.

use crate::ledger::LedgerRow;
use crate::model::{Project, WorktreeInfo};
use crate::{queue, worktrees};
use serde::{Deserialize, Serialize};
use worktree_core::git;

/// What `worktree-core` says about one local branch, mapped so core types stay out of the frontend.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchFacts {
    pub name: String,
    pub sha: String,
    pub merged: bool,
    pub deletable: bool,
    /// worktree-core's verdict: Keep | Delete | Push | Open PR | Rebase | Review | Archive
    pub action: String,
    /// default | merged | ahead | diverged | gone | abandoned
    pub status: String,
    pub is_default: bool,
    pub is_current: bool,
    pub checked_out: bool,
}

pub fn branch_facts(b: &git::Branch) -> BranchFacts {
    BranchFacts {
        name: b.name.clone(),
        sha: b.sha.clone(),
        merged: b.merged,
        deletable: b.deletable,
        action: b.action.clone(),
        status: b.status.clone(),
        is_default: b.is_default,
        is_current: b.is_current,
        checked_out: b.worktree.is_some(),
    }
}

/// removeWorktree | deleteBranch | deleteGoneBranch | prune
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub kind: String,
    /// The worktree folder or the branch name. Empty for `prune`.
    pub target: String,
    pub label: String,
    /// Why Project Explorer thinks it is finished (from intent). Empty for `prune`, which is housekeeping.
    pub reason: String,
    /// The git command that will run, for the confirmation dialog.
    pub command: String,
    /// The command that restores it, as `worktree-core` will return it afterwards.
    pub undo: Option<String>,
    /// A warning the owner must tick before this can run.
    pub warning: Option<String>,
    /// The live-program check is unavailable here, so removal needs the owner's separate acknowledgement.
    pub process_ack: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NotOffered {
    pub label: String,
    pub why: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub candidates: Vec<Candidate>,
    /// Shown, never offered, each with what to finish first.
    pub not_offered: Vec<NotOffered>,
}

/// Quote one word for a POSIX shell, for display. Safe words stay bare.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-:@=+,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn name_of(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A reason from intent that the work is finished, or `None`. Items come from a PR citation or an agent-named branch.
fn intent_reason(items: &[&crate::model::Item], ledger: &[LedgerRow]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    if items.iter().any(|i| ledger.iter().any(|r| r.status == "merged" && r.item == i.text)) {
        return Some("its run ledger row says merged".into());
    }
    if items.iter().all(|i| i.state == crate::model::State::Done) {
        return Some(format!("every item it carries is done ({})", items.len()));
    }
    None
}

/// Why the state of pull requests cannot be trusted for this project, if so. `gh` off or failing means an open PR could be missed.
fn pr_unknown(p: &Project) -> Option<String> {
    (!matches!(p.gh.as_str(), "ok" | "no-remote")).then(|| format!("pull request state unknown (gh: {})", p.gh))
}

/// Decide the candidates. `wts` must already be linked (`worktrees::link`) and, where the platform allows, live-checked.
pub fn plan(repo: &str, wts: &[WorktreeInfo], branches: &[BranchFacts], p: &Project, ledger: &[LedgerRow]) -> Plan {
    let mut out = Plan::default();
    let item_by_id = |id: &String| p.items.iter().find(|i| &i.id == id);
    let unknown = pr_unknown(p);
    let open_pr_for = |branch: &str| p.prs.iter().find(|x| x.branch == branch).map(|x| x.number);

    for w in wts.iter().filter(|w| !w.is_main && !w.missing) {
        let label = format!("worktree {}", name_of(&w.path));
        let Some(branch) = w.branch.as_deref() else { continue };
        let blocked = |why: String, out: &mut Plan| out.not_offered.push(NotOffered { label: label.clone(), why });
        if matches!(w.status.as_str(), "NEEDS COMMIT" | "NEEDS PUSH" | "NEEDS MERGE" | "CONFLICTED") {
            blocked(format!("{}: {}", w.status.to_lowercase(), if w.reasons.is_empty() { "finish that first".into() } else { w.reasons.join("; ") }), &mut out);
            continue;
        }
        if let Some(n) = w.pr.filter(|_| w.pr_state.is_some()).or_else(|| open_pr_for(branch)) {
            blocked(format!("linked to open pull request #{n}"), &mut out);
            continue;
        }
        if w.live.as_ref().is_some_and(|l| !l.is_empty()) {
            blocked(format!("a program is running in it ({})", w.live.as_ref().unwrap().join(", ")), &mut out);
            continue;
        }
        if w.status != "SAFE" {
            continue;
        }
        let items: Vec<&crate::model::Item> = w.items.iter().filter_map(item_by_id).collect();
        let Some(reason) = intent_reason(&items, ledger) else { continue };
        if let Some(u) = &unknown {
            blocked(u.clone(), &mut out);
            continue;
        }
        if !w.ignored_files.is_empty() {
            blocked(format!("holds ignored files that removal would delete: {}", w.ignored_files.join(", ")), &mut out);
            continue;
        }
        out.candidates.push(Candidate {
            kind: "removeWorktree".into(),
            target: w.path.clone(),
            label,
            reason,
            command: format!("git -C {} worktree remove -- {}", sh_quote(repo), sh_quote(&w.path)),
            undo: Some(format!("git -C {} worktree add {} {}", sh_quote(repo), sh_quote(&w.path), sh_quote(branch))),
            warning: None,
            process_ack: w.live.is_none(),
        });
    }

    for b in branches.iter().filter(|b| !b.is_default && !b.is_current && !b.checked_out) {
        let label = format!("branch {}", b.name);
        let items: Vec<&crate::model::Item> = p.items.iter().filter(|i| queue::branch_names_item(&b.name, i)).collect();
        let Some(reason) = intent_reason(&items, ledger) else { continue };
        let gone = b.status == "gone" && !(b.action == "Delete" && b.deletable);
        if !(b.action == "Delete" && b.deletable) && !gone {
            continue;
        }
        if let Some(n) = open_pr_for(&b.name) {
            out.not_offered.push(NotOffered { label, why: format!("linked to open pull request #{n}") });
            continue;
        }
        if let Some(u) = &unknown {
            out.not_offered.push(NotOffered { label, why: u.clone() });
            continue;
        }
        let flag = if b.merged { "-d" } else { "-D" };
        out.candidates.push(Candidate {
            kind: if gone { "deleteGoneBranch" } else { "deleteBranch" }.into(),
            target: b.name.clone(),
            label,
            reason,
            command: format!("git -C {} branch {} -- {}", sh_quote(repo), if gone { "-D" } else { flag }, sh_quote(&b.name)),
            undo: Some(format!("git -C {} branch {} {}", sh_quote(repo), sh_quote(&b.name), b.sha)),
            warning: gone.then(|| "Its remote branch is gone and git cannot prove it was merged. This deletes commits that may exist nowhere else.".to_string()),
            process_ack: false,
        });
    }

    let stale = wts.iter().filter(|w| !w.is_main && w.missing).count();
    if stale > 0 {
        out.candidates.push(Candidate {
            kind: "prune".into(),
            target: String::new(),
            label: format!("{stale} worktree record{} whose folder is gone", if stale == 1 { "" } else { "s" }),
            reason: String::new(),
            command: format!("git -C {} worktree prune", sh_quote(repo)),
            undo: None,
            warning: None,
            process_ack: false,
        });
    }
    out
}

/// The plan for a repository right now, from one read-only snapshot: worktrees linked to intent and live-checked, plus branch facts.
/// The live error says why the program check did not run (Windows, no `lsof`); candidates then ask for the owner's acknowledgement
/// instead of assuming nobody is there.
pub fn load_plan(repo: &str, p: &Project, ledger: &[LedgerRow]) -> Result<(Vec<WorktreeInfo>, Plan, Option<String>), String> {
    let snap = git::snapshot(repo)?;
    let mut list: Vec<WorktreeInfo> = snap.worktrees.iter().map(worktrees::map).collect();
    list.sort_by_key(|w| !w.is_main);
    worktrees::link(&mut list, p, ledger);
    let live_error = worktrees::check_live(&mut list).err();
    let branches: Vec<BranchFacts> = snap.branches.iter().map(branch_facts).collect();
    let plan = plan(repo, &list, &branches, p, ledger);
    Ok((list, plan, live_error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, Kind, Pr, State};

    fn item(id: &str, text: &str, state: State, refs: Vec<u32>) -> Item {
        Item { id: id.into(), text: text.into(), state, kind: Kind::Checkbox, file: "ROADMAP.md".into(), line: 1, section: String::new(), refs, tag: None, hash: String::new() }
    }

    fn wt(branch: &str, status: &str, items: &[&str]) -> WorktreeInfo {
        WorktreeInfo { path: format!("/r/{}", branch.replace('/', "-")), branch: Some(branch.into()), is_main: false, status: status.into(), reasons: vec!["why".into()], owner: "agent".into(), dirty: 0, ahead: 0, behind: 0, last_commit_ts: 0, missing: false, ignored_files: vec![], live: Some(vec![]), pr: None, pr_state: None, items: items.iter().map(|s| s.to_string()).collect(), ledger_row: None }
    }

    fn br(name: &str, action: &str, deletable: bool, status: &str) -> BranchFacts {
        BranchFacts { name: name.into(), sha: "abc123".into(), merged: true, deletable, action: action.into(), status: status.into(), is_default: false, is_current: false, checked_out: false }
    }

    fn proj(items: Vec<Item>) -> Project {
        let mut p = queue::tests::project(items);
        p.gh = "ok".into();
        p
    }

    fn row(item: &str, status: &str) -> LedgerRow {
        LedgerRow { item: item.into(), status: status.into(), raw_status: String::new(), pr: None, pr_state: None, note: String::new(), cost: None, tokens: None, minutes: None }
    }

    fn kinds(p: &Plan) -> Vec<(&str, &str)> {
        p.candidates.iter().map(|c| (c.kind.as_str(), c.target.as_str())).collect()
    }

    #[test]
    fn a_safe_worktree_is_offered_only_with_a_reason_from_intent() {
        let p = proj(vec![item("i1", "Add export", State::Done, vec![]), item("i2", "Add search", State::Partial, vec![])]);
        let w = vec![wt("claude/a", "SAFE", &["i1"]), wt("claude/b", "SAFE", &["i2"]), wt("claude/c", "SAFE", &[])];
        let plan = plan("/r", &w, &[], &p, &[]);
        assert_eq!(kinds(&plan), vec![("removeWorktree", "/r/claude-a")], "unfinished or unlinked work gets no offer");
        assert_eq!(plan.candidates[0].reason, "every item it carries is done (1)");
        assert_eq!(plan.candidates[0].command, "git -C /r worktree remove -- /r/claude-a");
        assert_eq!(plan.candidates[0].undo.as_deref(), Some("git -C /r worktree add /r/claude-a claude/a"));
        assert!(!plan.candidates[0].process_ack);
        // a merged ledger row is a reason too, even when the item is not ticked
        let q = super::plan("/r", &w[1..2], &[], &p, &[row("Add search", "merged")]);
        assert_eq!(q.candidates[0].reason, "its run ledger row says merged");
    }

    #[test]
    fn unfinished_busy_or_pr_linked_worktrees_are_listed_but_never_offered() {
        let p = proj(vec![item("i1", "Add export", State::Done, vec![])]);
        let mut busy = wt("claude/busy", "SAFE", &["i1"]);
        busy.live = Some(vec!["claude".into()]);
        let mut prd = wt("claude/pr", "SAFE", &["i1"]);
        prd.pr = Some(9);
        prd.pr_state = Some("open".into());
        let mut ign = wt("claude/ign", "SAFE", &["i1"]);
        ign.ignored_files = vec![".env".into()];
        let w = vec![wt("claude/dirty", "NEEDS COMMIT", &["i1"]), wt("claude/push", "NEEDS PUSH", &["i1"]), wt("claude/merge", "NEEDS MERGE", &["i1"]), wt("claude/conf", "CONFLICTED", &["i1"]), busy, prd, ign];
        let plan = plan("/r", &w, &[], &p, &[]);
        assert!(plan.candidates.is_empty(), "{:#?}", plan.candidates);
        let why = |l: &str| plan.not_offered.iter().find(|n| n.label.ends_with(l)).unwrap_or_else(|| panic!("{l}")).why.clone();
        assert!(why("claude-dirty").starts_with("needs commit"));
        assert!(why("claude-conf").starts_with("conflicted"));
        assert!(why("claude-busy").contains("a program is running"));
        assert!(why("claude-pr").contains("open pull request #9"));
        assert!(why("claude-ign").contains(".env"));
        assert_eq!(plan.not_offered.len(), 7);
    }

    #[test]
    fn an_unchecked_live_state_needs_acknowledgement_and_unknown_pr_state_blocks() {
        let p = proj(vec![item("i1", "Add export", State::Done, vec![])]);
        let mut w = wt("claude/a", "SAFE", &["i1"]);
        w.live = None;
        assert!(plan("/r", &[w.clone()], &[], &p, &[]).candidates[0].process_ack);
        let mut off = p.clone();
        off.gh = "off".into();
        let q = plan("/r", &[w], &[], &off, &[]);
        assert!(q.candidates.is_empty());
        assert!(q.not_offered[0].why.contains("pull request state unknown"));
        let mut none = p;
        none.gh = "no-remote".into();
        assert_eq!(plan("/r", &[wt("claude/a", "SAFE", &["i1"])], &[], &none, &[]).candidates.len(), 1, "no remote means no PRs to miss");
    }

    #[test]
    fn branches_need_core_to_call_them_deletable_and_a_reason_from_intent() {
        let p = proj(vec![item("i1", "Add export to pdf", State::Done, vec![]), item("i2", "Add dark mode", State::Todo, vec![])]);
        let b = vec![
            br("claude/add-export-pdf", "Delete", true, "merged"),
            br("claude/add-dark-mode", "Delete", true, "merged"),
            br("claude/unrelated-thing", "Delete", true, "merged"),
            br("feature/x", "Review", false, "ahead"),
        ];
        let plan = plan("/r", &[], &b, &p, &[]);
        assert_eq!(kinds(&plan), vec![("deleteBranch", "claude/add-export-pdf")]);
        assert_eq!(plan.candidates[0].command, "git -C /r branch -d -- claude/add-export-pdf");
        assert_eq!(plan.candidates[0].undo.as_deref(), Some("git -C /r branch claude/add-export-pdf abc123"));
        let mut d = br("claude/add-export-pdf", "Delete", true, "merged");
        d.checked_out = true;
        assert!(super::plan("/r", &[], &[d], &p, &[]).candidates.is_empty(), "checked out in a worktree");
        let mut cur = br("claude/add-export-pdf", "Delete", true, "merged");
        cur.is_current = true;
        assert!(super::plan("/r", &[], &[cur], &p, &[]).candidates.is_empty());
    }

    #[test]
    fn a_gone_branch_carries_a_warning_and_a_branch_with_an_open_pr_is_not_offered() {
        let mut p = proj(vec![item("i1", "Add export to pdf", State::Done, vec![])]);
        let gone = br("claude/add-export-pdf", "Review", false, "gone");
        let plan1 = plan("/r", &[], std::slice::from_ref(&gone), &p, &[]);
        let c = &plan1.candidates[0];
        assert_eq!(c.kind, "deleteGoneBranch");
        assert!(c.warning.as_deref().unwrap().contains("may exist nowhere else"));
        assert_eq!(c.command, "git -C /r branch -D -- claude/add-export-pdf");
        p.prs = vec![Pr { number: 4, title: "x".into(), branch: "claude/add-export-pdf".into(), is_draft: false, url: String::new(), updated_at: String::new(), author: String::new() }];
        let plan2 = plan("/r", &[], &[gone], &p, &[]);
        assert!(plan2.candidates.is_empty());
        assert!(plan2.not_offered[0].why.contains("open pull request #4"));
    }

    #[test]
    fn missing_folders_are_offered_as_one_prune_without_an_intent_reason() {
        let p = proj(vec![]);
        let mut a = wt("claude/a", "ABANDONED", &[]);
        a.missing = true;
        let mut b = wt("claude/b", "ABANDONED", &[]);
        b.missing = true;
        let plan = plan("/r", &[a, b], &[], &p, &[]);
        assert_eq!(kinds(&plan), vec![("prune", "")]);
        assert_eq!(plan.candidates[0].label, "2 worktree records whose folder is gone");
        assert_eq!(plan.candidates[0].command, "git -C /r worktree prune");
    }

    #[test]
    fn commands_are_quoted_for_a_shell() {
        assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(sh_quote("$(rm -rf x)"), "'$(rm -rf x)'");
        assert_eq!(sh_quote(""), "''");
        assert_eq!(sh_quote("claude/a-b"), "claude/a-b");
        let p = proj(vec![item("i1", "Add export", State::Done, vec![])]);
        let mut w = wt("claude/a", "SAFE", &["i1"]);
        w.path = "/r/my tree; rm -rf ~".into();
        let c = &plan("/my repo", &[w], &[], &p, &[]).candidates[0];
        assert_eq!(c.command, "git -C '/my repo' worktree remove -- '/r/my tree; rm -rf ~'");
    }
}
