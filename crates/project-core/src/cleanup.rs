//! Cleanup candidates: worktrees and branches that `worktree-core` already calls removable AND that Oratio Vibe has a reason to
//! remove from intent (items done, a merged ledger row). Read-only: this module only decides what to *show*. Whether a removal is
//! allowed is decided again by `worktree-core` at the moment it runs, and nothing here calls its write actions.

use crate::ledger::LedgerRow;
use crate::model::{Project, WorktreeInfo};
use crate::{queue, worktrees};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use worktree_core::git;
use worktree_core::prmerge::{self, MergedPr};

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

/// removeWorktree | deleteBranch | deleteGoneBranch | deleteMergedByPr | prune
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub kind: String,
    /// The worktree folder or the branch name. Empty for `prune`.
    pub target: String,
    pub label: String,
    /// Why Oratio Vibe thinks it is finished (from intent). Empty for `prune`, which is housekeeping.
    pub reason: String,
    /// The git command that will run, for the confirmation dialog.
    pub command: String,
    /// The command that restores it, as `worktree-core` will return it afterwards.
    pub undo: Option<String>,
    /// A warning the owner must tick before this can run.
    pub warning: Option<String>,
    /// The live-program check is unavailable here, so removal needs the owner's separate acknowledgement.
    pub process_ack: bool,
    /// The pull request that GitHub says merged this branch's exact tip (`deleteMergedByPr` only). Shown as the proof; never an input to a write.
    #[serde(default)]
    pub merged_pr: Option<u64>,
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

/// The pull request that settles a squash- or rebase-merged branch: merged into the default branch with this branch's current tip
/// as its head commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedProof {
    pub number: u64,
    pub base: String,
}

/// Merged-PR proofs for branches, and what could not be checked. Empty when GitHub was not asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proofs {
    pub found: HashMap<String, MergedProof>,
    pub skipped: Vec<NotOffered>,
}

/// Looks up the merged pull requests whose head branch is the second argument, in the repository at the first.
pub type MergedLookup<'a> = dyn Fn(&str, &str) -> Result<Vec<MergedPr>, String> + 'a;

/// How many branches are checked against GitHub for one plan, and how long the checking may take in all. The rest are listed.
const MAX_LOOKUPS: usize = 15;
const LOOKUP_BUDGET: Duration = Duration::from_secs(60);

/// Ask who merged what: for each branch git cannot call merged, look up its merged pull requests and keep a proof only when one
/// into the default branch has this branch's current tip as its head commit. A read-only `gh pr list` per branch, and only when the
/// project's pull request state is known to be good (`gh` ok). `lookup` is a parameter so tests can stand in for GitHub; the write
/// itself never takes evidence from here, `worktree-core` asks GitHub again when it deletes.
pub fn squash_proofs(
    default_branch: &str,
    branches: &[BranchFacts],
    p: &Project,
    lookup: &MergedLookup<'_>,
) -> Proofs {
    let mut out = Proofs::default();
    if p.gh != "ok" {
        return out;
    }
    let started = Instant::now();
    let mut asked = 0;
    for b in branches
        .iter()
        .filter(|b| !b.is_default && !b.is_current && !b.checked_out && !b.name.starts_with('-'))
    {
        if (b.action == "Delete" && b.deletable)
            || b.status == "merged"
            || p.prs.iter().any(|x| x.branch == b.name)
        {
            continue; // git already settles it, or an open pull request means it is not finished
        }
        if asked >= MAX_LOOKUPS || started.elapsed() > LOOKUP_BUDGET {
            out.skipped.push(NotOffered { label: format!("branch {}", b.name), why: "not checked against GitHub this time (too many branches); refresh to check more".into() });
            continue;
        }
        asked += 1;
        match lookup(&p.path, &b.name) {
            Ok(prs) => {
                if let Some(pr) = prmerge::proves(&prs, &b.sha, default_branch) {
                    out.found.insert(
                        b.name.clone(),
                        MergedProof {
                            number: pr.number,
                            base: pr.base_ref_name.clone(),
                        },
                    );
                }
            }
            Err(e) => {
                out.skipped.push(NotOffered {
                    label: "branches merged by pull request".into(),
                    why: format!("could not ask GitHub: {e}"),
                });
                break;
            }
        }
    }
    out
}

/// Quote one word for a POSIX shell, for display. Safe words stay bare.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-:@=+,".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn name_of(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// A reason from intent that the work is finished, or `None`. Items come from a PR citation or an agent-named branch.
fn intent_reason(
    items: &[&crate::model::Item],
    p: &Project,
    ledger: &[LedgerRow],
) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let merged = |i: &crate::model::Item| {
        let mut rows = ledger.iter().filter(|r| r.status == "merged");
        rows.any(|r| i.is_named(&r.item, &p.items))
    };
    // the branch can be of another row, which only its goal, value or effort tells apart
    let open = |i: &crate::model::Item| {
        let mut others = items.iter().filter(|o| o.id != i.id);
        others.any(|o| o.state != crate::model::State::Done && o.name() == i.name() && !merged(o))
    };
    if items.iter().any(|i| merged(i) && !open(i)) {
        return Some("its run ledger row says merged".into());
    }
    if items.iter().all(|i| i.state == crate::model::State::Done) {
        return Some(format!("every item it carries is done ({})", items.len()));
    }
    None
}

/// Why the state of pull requests cannot be trusted for this project, if so. `gh` off or failing means an open PR could be missed.
fn pr_unknown(p: &Project) -> Option<String> {
    (!matches!(p.gh.as_str(), "ok" | "no-remote"))
        .then(|| format!("pull request state unknown (gh: {})", p.gh))
}

/// Decide the candidates without any merged-pull-request proof (git's own verdicts and intent only).
pub fn plan(
    repo: &str,
    wts: &[WorktreeInfo],
    branches: &[BranchFacts],
    p: &Project,
    ledger: &[LedgerRow],
) -> Plan {
    plan_with(repo, wts, branches, p, ledger, &Proofs::default())
}

/// Decide the candidates. `wts` must already be linked (`worktrees::link`) and, where the platform allows, live-checked.
pub fn plan_with(
    repo: &str,
    wts: &[WorktreeInfo],
    branches: &[BranchFacts],
    p: &Project,
    ledger: &[LedgerRow],
    proofs: &Proofs,
) -> Plan {
    let mut out = Plan::default();
    let item_by_id = |id: &String| p.items.iter().find(|i| &i.id == id);
    let unknown = pr_unknown(p);
    let open_pr_for = |branch: &str| p.prs.iter().find(|x| x.branch == branch).map(|x| x.number);

    for w in wts.iter().filter(|w| !w.is_main && !w.missing) {
        let label = format!("worktree {}", name_of(&w.path));
        let Some(branch) = w.branch.as_deref() else {
            continue;
        };
        let blocked = |why: String, out: &mut Plan| {
            out.not_offered.push(NotOffered {
                label: label.clone(),
                why,
            })
        };
        if matches!(
            w.status.as_str(),
            "NEEDS COMMIT" | "NEEDS PUSH" | "NEEDS MERGE" | "CONFLICTED"
        ) {
            blocked(
                format!(
                    "{}: {}",
                    w.status.to_lowercase(),
                    if w.reasons.is_empty() {
                        "finish that first".into()
                    } else {
                        w.reasons.join("; ")
                    }
                ),
                &mut out,
            );
            continue;
        }
        if let Some(n) =
            w.pr.filter(|_| w.pr_state.is_some())
                .or_else(|| open_pr_for(branch))
        {
            blocked(format!("linked to open pull request #{n}"), &mut out);
            continue;
        }
        if w.live.as_ref().is_some_and(|l| !l.is_empty()) {
            blocked(
                format!(
                    "a program is running in it ({})",
                    w.live.as_ref().unwrap().join(", ")
                ),
                &mut out,
            );
            continue;
        }
        if w.status != "SAFE" {
            continue;
        }
        let items: Vec<&crate::model::Item> = w.items.iter().filter_map(item_by_id).collect();
        let Some(reason) = intent_reason(&items, p, ledger) else {
            continue;
        };
        if let Some(u) = &unknown {
            blocked(u.clone(), &mut out);
            continue;
        }
        if !w.ignored_files.is_empty() {
            blocked(
                format!(
                    "holds ignored files that removal would delete: {}",
                    w.ignored_files.join(", ")
                ),
                &mut out,
            );
            continue;
        }
        out.candidates.push(Candidate {
            kind: "removeWorktree".into(),
            target: w.path.clone(),
            label,
            reason,
            command: format!(
                "git -C {} worktree remove -- {}",
                sh_quote(repo),
                sh_quote(&w.path)
            ),
            undo: Some(format!(
                "git -C {} worktree add {} {}",
                sh_quote(repo),
                sh_quote(&w.path),
                sh_quote(branch)
            )),
            warning: None,
            process_ack: w.live.is_none(),
            merged_pr: None,
        });
    }

    for b in branches
        .iter()
        .filter(|b| !b.is_default && !b.is_current && !b.checked_out)
    {
        let label = format!("branch {}", b.name);
        let items: Vec<&crate::model::Item> = p
            .items
            .iter()
            .filter(|i| queue::branch_names_item(&b.name, i))
            .collect();
        // A squash- or rebase-merged branch: GitHub says a pull request merged exactly this tip. The pull request is the reason, and
        // it replaces the "remote branch is gone" warning because the commits are provably in the default branch.
        if let (Some(pr), None) = (proofs.found.get(&b.name), &unknown) {
            if open_pr_for(&b.name).is_none() {
                let extra = intent_reason(&items, p, ledger)
                    .map(|r| format!("; {r}"))
                    .unwrap_or_default();
                out.candidates.push(Candidate {
                    kind: "deleteMergedByPr".into(),
                    target: b.name.clone(),
                    label,
                    reason: format!("pull request #{} merged this branch's latest commit into {}{extra}; GitHub is asked again when you confirm", pr.number, pr.base),
                    command: format!("git -C {} branch -D -- {}", sh_quote(repo), sh_quote(&b.name)),
                    undo: Some(format!("git -C {} branch {} {}", sh_quote(repo), sh_quote(&b.name), b.sha)),
                    warning: None,
                    process_ack: false,
                    merged_pr: Some(pr.number),
                });
                continue;
            }
        }
        let Some(reason) = intent_reason(&items, p, ledger) else {
            continue;
        };
        let gone = b.status == "gone" && !(b.action == "Delete" && b.deletable);
        if !(b.action == "Delete" && b.deletable) && !gone {
            continue;
        }
        if let Some(n) = open_pr_for(&b.name) {
            out.not_offered.push(NotOffered {
                label,
                why: format!("linked to open pull request #{n}"),
            });
            continue;
        }
        if let Some(u) = &unknown {
            out.not_offered.push(NotOffered {
                label,
                why: u.clone(),
            });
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
            merged_pr: None,
        });
    }

    let stale = wts.iter().filter(|w| !w.is_main && w.missing).count();
    if stale > 0 {
        out.candidates.push(Candidate {
            kind: "prune".into(),
            target: String::new(),
            label: format!(
                "{stale} worktree record{} whose folder is gone",
                if stale == 1 { "" } else { "s" }
            ),
            reason: String::new(),
            command: format!("git -C {} worktree prune", sh_quote(repo)),
            undo: None,
            warning: None,
            process_ack: false,
            merged_pr: None,
        });
    }
    out
}

/// The plan for a repository right now, from one read-only snapshot: worktrees linked to intent and live-checked, plus branch facts.
/// The live error says why the program check did not run (Windows, no `lsof`); candidates then ask for the owner's acknowledgement
/// instead of assuming nobody is there.
pub fn load_plan(
    repo: &str,
    p: &Project,
    ledger: &[LedgerRow],
) -> Result<(Vec<WorktreeInfo>, Plan, Option<String>), String> {
    load_plan_with(repo, p, ledger, &prmerge::lookup_gh)
}

/// `load_plan` where GitHub is asked only until `deadline`, so a caller that plans several repositories shares one time budget.
/// Branches not checked in time are listed as not offered, as with the lookup cap.
pub fn load_plan_until(
    repo: &str,
    p: &Project,
    ledger: &[LedgerRow],
    deadline: Instant,
) -> Result<(Vec<WorktreeInfo>, Plan, Option<String>), String> {
    load_plan_with(repo, p, ledger, &|path: &str, branch: &str| {
        if Instant::now() >= deadline {
            Err("the time for GitHub lookups in this call is used up".to_string())
        } else {
            prmerge::lookup_gh(path, branch)
        }
    })
}

fn load_plan_with(
    repo: &str,
    p: &Project,
    ledger: &[LedgerRow],
    lookup: &MergedLookup<'_>,
) -> Result<(Vec<WorktreeInfo>, Plan, Option<String>), String> {
    let snap = git::snapshot(repo)?;
    let mut list: Vec<WorktreeInfo> = snap.worktrees.iter().map(worktrees::map).collect();
    list.sort_by_key(|w| !w.is_main);
    worktrees::link(&mut list, p, ledger);
    let live_error = worktrees::check_live(&mut list).err();
    let branches: Vec<BranchFacts> = snap.branches.iter().map(branch_facts).collect();
    let proofs = squash_proofs(&snap.default_branch, &branches, p, lookup);
    let mut plan = plan_with(repo, &list, &branches, p, ledger, &proofs);
    plan.not_offered.extend(proofs.skipped);
    Ok((list, plan, live_error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, Kind, Pr, State};

    fn item(id: &str, text: &str, state: State, refs: Vec<u32>) -> Item {
        Item {
            id: id.into(),
            text: text.into(),
            state,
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
        }
    }

    fn wt(branch: &str, status: &str, items: &[&str]) -> WorktreeInfo {
        WorktreeInfo {
            path: format!("/r/{}", branch.replace('/', "-")),
            branch: Some(branch.into()),
            is_main: false,
            status: status.into(),
            reasons: vec!["why".into()],
            owner: "agent".into(),
            dirty: 0,
            ahead: 0,
            behind: 0,
            last_commit_ts: 0,
            missing: false,
            ignored_files: vec![],
            live: Some(vec![]),
            pr: None,
            pr_state: None,
            items: items.iter().map(|s| s.to_string()).collect(),
            ledger_row: None,
            evidence: None,
        }
    }

    fn br(name: &str, action: &str, deletable: bool, status: &str) -> BranchFacts {
        BranchFacts {
            name: name.into(),
            sha: "abc123".into(),
            merged: true,
            deletable,
            action: action.into(),
            status: status.into(),
            is_default: false,
            is_current: false,
            checked_out: false,
        }
    }

    fn proj(items: Vec<Item>) -> Project {
        let mut p = queue::tests::project(items);
        p.gh = "ok".into();
        p
    }

    fn row(item: &str, status: &str) -> LedgerRow {
        LedgerRow {
            item: item.into(),
            status: status.into(),
            raw_status: String::new(),
            pr: None,
            pr_state: None,
            note: String::new(),
            cost: None,
            tokens: None,
            minutes: None,
        }
    }

    fn kinds(p: &Plan) -> Vec<(&str, &str)> {
        p.candidates
            .iter()
            .map(|c| (c.kind.as_str(), c.target.as_str()))
            .collect()
    }

    fn tip(name: &str) -> String {
        format!("{:0<40}", format!("{}", name.len()))
    }

    fn sq(name: &str, status: &str) -> BranchFacts {
        BranchFacts {
            sha: tip(name),
            merged: false,
            ..br(name, "Review", false, status)
        }
    }

    fn merged_pr(n: u64, oid: &str, base: &str) -> MergedPr {
        MergedPr {
            number: n,
            head_ref_oid: oid.into(),
            base_ref_name: base.into(),
        }
    }

    #[test]
    fn evidence_is_advice_and_never_changes_what_cleanup_offers() {
        use crate::model::EvidenceInfo;
        let p = proj(vec![]);
        let mut wts = vec![
            wt("claude/busy", "NEEDS COMMIT", &[]),
            wt("claude/safe", "SAFE", &[]),
            wt("claude/pr", "SAFE", &[]),
        ];
        wts[2].pr = Some(4);
        wts[2].pr_state = Some("open".into());
        let bs = vec![
            br("claude/merged", "Delete", true, "merged"),
            sq("claude/ahead", "ahead"),
        ];
        let base = plan("/r", &wts, &bs, &p, &[]);
        for verdict in [
            "superseded",
            "superseded-but-dirty",
            "partly-on-default",
            "unique-work",
            "unknown",
        ] {
            for w in wts.iter_mut() {
                w.evidence = Some(EvidenceInfo {
                    verdict: verdict.into(),
                    reasons: vec!["content-identical: everything is on the default branch".into()],
                });
            }
            let with = plan("/r", &wts, &bs, &p, &[]);
            assert_eq!(
                kinds(&with),
                kinds(&base),
                "verdict {verdict} changed the candidates"
            );
            assert_eq!(
                with.not_offered.len(),
                base.not_offered.len(),
                "verdict {verdict} changed what is not offered"
            );
        }
    }

    #[test]
    fn a_branch_is_proved_merged_only_by_a_pull_request_with_its_exact_tip_into_the_default_branch()
    {
        let p = proj(vec![]);
        let bs = vec![
            sq("claude/proved", "ahead"),
            sq("claude/moved", "ahead"),
            sq("claude/other-base", "ahead"),
            sq("claude/none", "ahead"),
        ];
        let lookup = |_: &str, b: &str| -> Result<Vec<MergedPr>, String> {
            Ok(match b {
                "claude/proved" => vec![merged_pr(7, &tip(b), "main")],
                "claude/moved" => vec![merged_pr(8, &"f".repeat(40), "main")],
                "claude/other-base" => vec![merged_pr(9, &tip(b), "release")],
                _ => vec![],
            })
        };
        let pr = squash_proofs("main", &bs, &p, &lookup);
        assert_eq!(pr.found.len(), 1, "{pr:?}");
        assert_eq!(
            pr.found["claude/proved"],
            MergedProof {
                number: 7,
                base: "main".into()
            }
        );
        assert!(pr.skipped.is_empty());
    }

    #[test]
    fn no_one_is_asked_about_branches_git_settles_or_that_are_not_finished_and_nothing_runs_when_gh_is_not_ok(
    ) {
        let mut p = proj(vec![]);
        p.prs = vec![Pr {
            number: 3,
            title: "t".into(),
            branch: "claude/open".into(),
            fork: false,
            is_draft: false,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }];
        let mut cur = sq("claude/current", "ahead");
        cur.is_current = true;
        let mut out = sq("claude/checked-out", "ahead");
        out.checked_out = true;
        let bs = vec![
            br("claude/git-merged", "Delete", true, "merged"),
            sq("claude/open", "ahead"),
            cur,
            out,
            sq("-evil", "ahead"),
            sq("claude/ok", "ahead"),
        ];
        let asked = std::cell::RefCell::new(Vec::new());
        let lookup = |_: &str, b: &str| -> Result<Vec<MergedPr>, String> {
            asked.borrow_mut().push(b.to_string());
            Ok(vec![])
        };
        squash_proofs("main", &bs, &p, &lookup);
        assert_eq!(*asked.borrow(), vec!["claude/ok"]);
        for gh in ["off", "failed", "no-remote"] {
            p.gh = gh.into();
            let never = |_: &str, _: &str| -> Result<Vec<MergedPr>, String> {
                panic!("GitHub must not be asked when gh is {gh}")
            };
            assert_eq!(squash_proofs("main", &bs, &p, &never), Proofs::default());
        }
    }

    #[test]
    fn a_failed_lookup_stops_asking_and_says_so_and_the_number_of_lookups_is_capped() {
        let p = proj(vec![]);
        let bs: Vec<BranchFacts> = (0..20)
            .map(|i| sq(&format!("claude/b{i}"), "ahead"))
            .collect();
        let calls = std::cell::Cell::new(0);
        let fail = |_: &str, _: &str| -> Result<Vec<MergedPr>, String> {
            calls.set(calls.get() + 1);
            Err("gh is not signed in".into())
        };
        let pr = squash_proofs("main", &bs, &p, &fail);
        assert_eq!(calls.get(), 1);
        assert!(
            pr.found.is_empty()
                && pr.skipped.len() == 1
                && pr.skipped[0].why.contains("not signed in"),
            "{pr:?}"
        );
        calls.set(0);
        let none = |_: &str, _: &str| -> Result<Vec<MergedPr>, String> {
            calls.set(calls.get() + 1);
            Ok(vec![])
        };
        let pr = squash_proofs("main", &bs, &p, &none);
        assert_eq!(calls.get(), MAX_LOOKUPS);
        assert_eq!(pr.skipped.len(), 20 - MAX_LOOKUPS);
    }

    #[test]
    fn a_proved_branch_is_offered_without_a_warning_and_replaces_the_gone_branch_offer() {
        let p = proj(vec![item("i1", "Add export to pdf", State::Done, vec![])]);
        let gone = BranchFacts {
            sha: tip("claude/add-export-pdf"),
            ..br("claude/add-export-pdf", "Review", false, "gone")
        };
        let bs = vec![gone, sq("claude/unrelated", "ahead")];
        let before = plan("/r", &[], &bs, &p, &[]);
        assert_eq!(
            kinds(&before),
            vec![("deleteGoneBranch", "claude/add-export-pdf")]
        );
        assert!(before.candidates[0].warning.is_some());

        let mut proofs = Proofs::default();
        proofs.found.insert(
            "claude/add-export-pdf".into(),
            MergedProof {
                number: 12,
                base: "main".into(),
            },
        );
        proofs.found.insert(
            "claude/unrelated".into(),
            MergedProof {
                number: 13,
                base: "main".into(),
            },
        );
        let after = plan_with("/r", &[], &bs, &p, &[], &proofs);
        assert_eq!(
            kinds(&after),
            vec![
                ("deleteMergedByPr", "claude/add-export-pdf"),
                ("deleteMergedByPr", "claude/unrelated")
            ],
            "a proof is a reason by itself"
        );
        let c = &after.candidates[0];
        assert!(c.warning.is_none() && !c.process_ack);
        assert!(c.reason.starts_with("pull request #12 merged this branch's latest commit into main; every item it carries is done"), "{}", c.reason);
        assert_eq!(c.command, "git -C /r branch -D -- claude/add-export-pdf");
        assert_eq!(
            c.undo,
            Some(format!(
                "git -C /r branch claude/add-export-pdf {}",
                tip("claude/add-export-pdf")
            ))
        );
        assert!(
            !after.candidates[1].reason.contains("; every item"),
            "no intent reason, only the pull request"
        );
    }

    #[test]
    fn a_proof_is_not_offered_when_pull_request_state_is_unknown_or_one_is_open() {
        let mut p = proj(vec![]);
        let bs = vec![sq("claude/x", "ahead")];
        let mut proofs = Proofs::default();
        proofs.found.insert(
            "claude/x".into(),
            MergedProof {
                number: 1,
                base: "main".into(),
            },
        );
        assert_eq!(
            plan_with("/r", &[], &bs, &p, &[], &proofs).candidates.len(),
            1
        );
        p.gh = "off".into();
        assert!(plan_with("/r", &[], &bs, &p, &[], &proofs)
            .candidates
            .is_empty());
        p.gh = "ok".into();
        p.prs = vec![Pr {
            number: 4,
            title: "t".into(),
            branch: "claude/x".into(),
            fork: false,
            is_draft: true,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }];
        assert!(
            plan_with("/r", &[], &bs, &p, &[], &proofs)
                .candidates
                .is_empty(),
            "a draft or open pull request means it is not finished"
        );
    }

    #[test]
    fn a_safe_worktree_is_offered_only_with_a_reason_from_intent() {
        let p = proj(vec![
            item("i1", "Add export", State::Done, vec![]),
            item("i2", "Add search", State::Partial, vec![]),
        ]);
        let w = vec![
            wt("claude/a", "SAFE", &["i1"]),
            wt("claude/b", "SAFE", &["i2"]),
            wt("claude/c", "SAFE", &[]),
        ];
        let plan = plan("/r", &w, &[], &p, &[]);
        assert_eq!(
            kinds(&plan),
            vec![("removeWorktree", "/r/claude-a")],
            "unfinished or unlinked work gets no offer"
        );
        assert_eq!(
            plan.candidates[0].reason,
            "every item it carries is done (1)"
        );
        assert_eq!(
            plan.candidates[0].command,
            "git -C /r worktree remove -- /r/claude-a"
        );
        assert_eq!(
            plan.candidates[0].undo.as_deref(),
            Some("git -C /r worktree add /r/claude-a claude/a")
        );
        assert!(!plan.candidates[0].process_ack);
        // a merged ledger row is a reason too, even when the item is not ticked
        let q = super::plan("/r", &w[1..2], &[], &p, &[row("Add search", "merged")]);
        assert_eq!(q.candidates[0].reason, "its run ledger row says merged");
        // but not when the branch can be of an open row that only a mark tells apart
        let p = proj(vec![
            item("i1", "Write tests (value: high)", State::Done, vec![]),
            item("i2", "Write tests (value: low)", State::Todo, vec![]),
        ]);
        let w = [wt("queue/write-tests-j2a1", "SAFE", &["i1", "i2"])];
        let high = row("Write tests (value: high)", "merged");
        assert!(super::plan("/r", &w, &[], &p, std::slice::from_ref(&high))
            .candidates
            .is_empty());
        let both = [high, row("Write tests (value: low)", "merged")];
        assert_eq!(super::plan("/r", &w, &[], &p, &both).candidates.len(), 1);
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
        let w = vec![
            wt("claude/dirty", "NEEDS COMMIT", &["i1"]),
            wt("claude/push", "NEEDS PUSH", &["i1"]),
            wt("claude/merge", "NEEDS MERGE", &["i1"]),
            wt("claude/conf", "CONFLICTED", &["i1"]),
            busy,
            prd,
            ign,
        ];
        let plan = plan("/r", &w, &[], &p, &[]);
        assert!(plan.candidates.is_empty(), "{:#?}", plan.candidates);
        let why = |l: &str| {
            plan.not_offered
                .iter()
                .find(|n| n.label.ends_with(l))
                .unwrap_or_else(|| panic!("{l}"))
                .why
                .clone()
        };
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
        assert_eq!(
            plan("/r", &[wt("claude/a", "SAFE", &["i1"])], &[], &none, &[])
                .candidates
                .len(),
            1,
            "no remote means no PRs to miss"
        );
    }

    #[test]
    fn branches_need_core_to_call_them_deletable_and_a_reason_from_intent() {
        let p = proj(vec![
            item("i1", "Add export to pdf", State::Done, vec![]),
            item("i2", "Add dark mode", State::Todo, vec![]),
        ]);
        let b = vec![
            br("claude/add-export-pdf", "Delete", true, "merged"),
            br("claude/add-dark-mode", "Delete", true, "merged"),
            br("claude/unrelated-thing", "Delete", true, "merged"),
            br("feature/x", "Review", false, "ahead"),
        ];
        let plan = plan("/r", &[], &b, &p, &[]);
        assert_eq!(
            kinds(&plan),
            vec![("deleteBranch", "claude/add-export-pdf")]
        );
        assert_eq!(
            plan.candidates[0].command,
            "git -C /r branch -d -- claude/add-export-pdf"
        );
        assert_eq!(
            plan.candidates[0].undo.as_deref(),
            Some("git -C /r branch claude/add-export-pdf abc123")
        );
        let mut d = br("claude/add-export-pdf", "Delete", true, "merged");
        d.checked_out = true;
        assert!(
            super::plan("/r", &[], &[d], &p, &[]).candidates.is_empty(),
            "checked out in a worktree"
        );
        let mut cur = br("claude/add-export-pdf", "Delete", true, "merged");
        cur.is_current = true;
        assert!(super::plan("/r", &[], &[cur], &p, &[])
            .candidates
            .is_empty());
    }

    #[test]
    fn a_gone_branch_carries_a_warning_and_a_branch_with_an_open_pr_is_not_offered() {
        let mut p = proj(vec![item("i1", "Add export to pdf", State::Done, vec![])]);
        let gone = br("claude/add-export-pdf", "Review", false, "gone");
        let plan1 = plan("/r", &[], std::slice::from_ref(&gone), &p, &[]);
        let c = &plan1.candidates[0];
        assert_eq!(c.kind, "deleteGoneBranch");
        assert!(c
            .warning
            .as_deref()
            .unwrap()
            .contains("may exist nowhere else"));
        assert_eq!(c.command, "git -C /r branch -D -- claude/add-export-pdf");
        p.prs = vec![Pr {
            number: 4,
            title: "x".into(),
            branch: "claude/add-export-pdf".into(),
            fork: false,
            is_draft: false,
            url: String::new(),
            updated_at: String::new(),
            author: String::new(),
        }];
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
        assert_eq!(
            plan.candidates[0].label,
            "2 worktree records whose folder is gone"
        );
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
        assert_eq!(
            c.command,
            "git -C '/my repo' worktree remove -- '/r/my tree; rm -rf ~'"
        );
    }
}
