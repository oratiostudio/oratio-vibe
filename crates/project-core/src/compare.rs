//! What became of the changes made with each coding tool, for the comparison on the Agents page (docs/specs/always-on.md,
//! AO11). Counted from the permanent record of each project: nothing is asked of GitHub and nothing is written.
//!
//! A tool is told by its signs as the author (see [`crate::agents`]). They can be typed by anyone, so this reports and
//! never ranks. A change without a sign is counted as such, never as made by a person.

use crate::record::{self, Change, Log};
use crate::Project;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Counts of landed changes. Of each question only what is known is in its two numbers, so a missing fact is neither.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    /// `None`: no sign of a tool.
    pub tool: Option<String>,
    pub changes: u32,
    /// Changes where the sign is easy to imitate, such as a branch name.
    pub weak: u32,
    /// Through a pull request into the default branch, of those where the way is known.
    pub by_pull: u32,
    pub way_known: u32,
    /// Checks passed before the change landed, of those where checks ran to an end. A direct push has none before.
    pub passed: u32,
    pub checked: u32,
    /// No check ran at all.
    pub no_checks: u32,
    /// A check failed on the commit on the default branch, of those where that is known.
    pub broke: u32,
    pub after_known: u32,
    /// Another person reviewed it, of those where that is known.
    pub reviewed: u32,
    pub review_known: u32,
    /// Spot checks by the owner.
    pub spot_passed: u32,
    pub spot_failed: u32,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub path: String,
    pub tools: Vec<Count>,
    /// The same for each model that the commits name, `tool` being its name, and `None` for work with a sign of a tool that
    /// names no model.
    pub models: Vec<Count>,
    /// Changes that name more than one model: counted under each.
    pub several_models: u32,
    /// Changes signed by more than one tool: counted under each.
    pub several: u32,
    /// Changes by dependency bots, and by others without a sign of a tool, in no row.
    pub bots: u32,
    /// How far the record reaches, in seconds; `None` when nothing was read.
    pub read_to: Option<i64>,
    /// The last time GitHub answered in full, in seconds: until then nothing newer is missing.
    pub asked_at: Option<i64>,
    /// Nothing between the start of the period and `read_to` is missing.
    pub whole: bool,
    pub error: Option<String>,
}

/// One answer for each folder, in the same order. A change in two clones of a repository counts once, from
/// the clone that knows more of it.
pub fn compare(data_dir: &Path, paths: &[String], since: i64, now: i64) -> Vec<Compared> {
    let each = |path: &String| {
        let project = Project {
            path: path.clone(),
            ..Default::default()
        };
        match record::log_of(data_dir, &project) {
            Ok(log) => of_log(path, &log, since, now),
            Err(e) => {
                let failed = Compared {
                    path: path.clone(),
                    error: Some(e),
                    ..Default::default()
                };
                (failed, Vec::new())
            }
        }
    };
    let mut all: Vec<(Compared, Vec<Change>)> = paths.iter().map(each).collect();
    count_once(&mut all);
    all.into_iter()
        .map(|(read, changes)| Compared {
            path: read.path,
            read_to: read.read_to,
            asked_at: read.asked_at,
            whole: read.whole,
            error: read.error,
            ..count(&changes)
        })
        .collect()
}

/// Leaves each change only with the clone that knows most of it, the first of equals.
fn count_once(all: &mut [(Compared, Vec<Change>)]) {
    let mut best: HashMap<String, (u8, usize)> = HashMap::new();
    for (n, (_, changes)) in all.iter().enumerate() {
        for c in changes {
            let had = best.entry(c.facts.sha.clone()).or_insert((known(c), n));
            if known(c) > had.0 {
                *had = (known(c), n);
            }
        }
    }
    for (n, (_, changes)) in all.iter_mut().enumerate() {
        changes.retain(|c| best[&c.facts.sha].1 == n);
    }
}

/// How much one clone's record says of a change: your verdict first, then each question it answers,
/// then the model.
fn known(c: &Change) -> u8 {
    let f = &c.facts;
    let said = |s: &str| !matches!(s, "" | "unknown" | "pending");
    let answers = [
        said(&f.how.kind),
        said(&f.checks),
        f.failed_after_merge.is_some() && f.after_open.is_none(),
        said(&f.review_people),
    ];
    let n = answers.into_iter().filter(|known| *known).count() as u8;
    let verdict = if c.verdicts.is_empty() { 0 } else { 10 };
    (n + verdict) * 2 + u8::from(!f.models.is_empty())
}

/// How far the record reaches, and its changes in the period.
fn of_log(path: &str, log: &Log, since: i64, now: i64) -> (Compared, Vec<Change>) {
    let mut changes = record::entries(log).0;
    changes.retain(|c| c.facts.part_of.is_none() && c.time() >= since);
    // what GitHub said only in part, or git alone, is counted too, so it is read
    let last = record::coverage(log, false, now).pop();
    let read = Compared {
        path: path.to_string(),
        read_to: last.map(|s| s.to),
        asked_at: record::coverage(log, true, now).pop().map(|s| s.to),
        whole: last.is_some_and(|s| s.from <= since) && !log.truncated && log.damaged.is_empty(),
        ..Default::default()
    };
    (read, changes)
}

fn count(changes: &[Change]) -> Compared {
    let mut by: BTreeMap<Option<&str>, Count> = BTreeMap::new();
    let mut by_model: BTreeMap<Option<&str>, Count> = BTreeMap::new();
    let mut out = Compared::default();
    for c in changes {
        let mut tools: BTreeMap<Option<&str>, bool> = BTreeMap::new();
        for a in c.facts.agents.iter().filter(|a| a.role == "authored") {
            // one strong sign is enough
            let weak = tools.entry(Some(a.agent.as_str())).or_insert(true);
            *weak &= a.confidence != "high";
        }
        // some tools open pull requests as a bot of their own
        match c.facts.bot.as_deref() {
            Some("other") if !tools.is_empty() => {}
            None => {}
            Some(_) => {
                out.bots += 1;
                continue;
            }
        }
        let named = &c.facts.models;
        out.several_models += u32::from(named.len() > 1);
        for m in named {
            add(by_model.entry(Some(m)).or_default(), c);
        }
        if named.is_empty() && !tools.is_empty() {
            add(by_model.entry(None).or_default(), c);
        }
        out.several += u32::from(tools.len() > 1);
        if tools.is_empty() {
            tools.insert(None, false);
        }
        for (tool, weak) in tools {
            let n = by.entry(tool).or_default();
            n.weak += u32::from(weak);
            add(n, c);
        }
    }
    let rows = |by: BTreeMap<Option<&str>, Count>| {
        by.into_iter()
            .map(|(tool, n)| Count {
                tool: tool.map(String::from),
                ..n
            })
            .collect()
    };
    out.tools = rows(by);
    out.models = rows(by_model);
    out
}

fn add(n: &mut Count, c: &Change) {
    let f = &c.facts;
    let one = |yes: bool| u32::from(yes);
    n.changes += 1;
    n.way_known += one(f.how.kind != "unknown" && !f.how.kind.is_empty());
    n.by_pull += one(f.how.kind == "pull");
    // without a pull request into the default branch, the checks ran on the commit that had landed
    if matches!(f.how.kind.as_str(), "direct" | "otherBranch") {
        n.after_known += one(matches!(f.checks.as_str(), "passed" | "failed"));
        n.broke += one(f.checks == "failed");
    } else {
        n.passed += one(f.checks == "passed");
        n.checked += one(matches!(
            f.checks.as_str(),
            "passed" | "failed" | "cancelled"
        ));
    }
    n.no_checks += one(f.checks == "none");
    // still running or not read is not "nothing broke"
    if f.after_open.is_none() {
        n.after_known += one(f.failed_after_merge.is_some());
        n.broke += one(f.failed_after_merge == Some(true));
    }
    let people = f.review_people.as_str();
    n.review_known += one(!matches!(people, "" | "unknown"));
    n.reviewed += one(matches!(
        people,
        "approved" | "changesRequested" | "commented"
    ));
    match c.verdicts.last().map(|s| s.verdict.verdict.as_str()) {
        Some("pass") => n.spot_passed += 1,
        Some(_) => n.spot_failed += 1,
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{Facts, HowFact, Sign};

    fn sign(agent: &str, role: &str, confidence: &str) -> Sign {
        Sign {
            agent: agent.into(),
            role: role.into(),
            confidence: confidence.into(),
        }
    }

    fn change(agents: Vec<Sign>, set: impl Fn(&mut Facts)) -> Change {
        let mut facts = Facts {
            agents,
            how: HowFact {
                kind: "pull".into(),
                ..Default::default()
            },
            checks: "passed".into(),
            failed_after_merge: Some(false),
            review_people: "none".into(),
            ..Default::default()
        };
        set(&mut facts);
        Change {
            recorded_at: String::new(),
            facts,
            attention: vec![],
            corrections: vec![],
            verdicts: vec![],
        }
    }

    fn claude() -> Vec<Sign> {
        vec![sign("claude", "authored", "high")]
    }

    #[test]
    fn changes_are_counted_under_the_model_their_commits_name() {
        let named = |models: &[&str]| {
            let models: Vec<String> = models.iter().map(|m| m.to_string()).collect();
            change(claude(), move |f| f.models = models.clone())
        };
        let c = count(&[
            named(&["Claude Opus 5.6"]),
            named(&["Claude Opus 5.6", "Claude Sonnet 5.6"]),
            named(&[]),
            // no sign of a tool: in no row
            change(vec![], |_| {}),
        ]);
        let rows: Vec<_> = c
            .models
            .iter()
            .map(|t| (t.tool.as_deref(), t.changes, t.passed))
            .collect();
        assert_eq!(
            rows,
            [
                (None, 1, 1),
                (Some("Claude Opus 5.6"), 2, 2),
                (Some("Claude Sonnet 5.6"), 1, 1)
            ]
        );
        assert_eq!((c.several_models, c.tools.len()), (1, 2));
    }

    #[test]
    fn a_change_in_two_clones_is_taken_from_the_one_that_knows_more() {
        let of = |sha: &str, kind: &str, said: bool| {
            let mut c = change(claude(), |f| {
                f.sha = sha.into();
                f.how.kind = kind.into();
            });
            if said {
                let pass = r#"{"sha":"c","verdict":"pass","rate":10,"why":"sample"}"#;
                c.verdicts = vec![crate::spot::Said {
                    at: String::new(),
                    verdict: serde_json::from_str(pass).unwrap(),
                }];
            }
            c
        };
        let mut all = vec![
            (
                Compared::default(),
                vec![
                    of("a", "unknown", false),
                    of("b", "pull", false),
                    of("c", "pull", false),
                ],
            ),
            (
                Compared::default(),
                vec![
                    of("a", "pull", false),
                    of("b", "pull", false),
                    of("c", "unknown", true),
                ],
            ),
        ];
        // read by the first while its checks were running
        let mut early = of("d", "pull", false);
        early.facts.checks = "pending".into();
        all[0].1.push(early);
        all[1].1.push(of("d", "pull", false));
        count_once(&mut all);
        let left = |n: usize| -> Vec<&str> {
            all[n]
                .1
                .iter()
                .map(|c: &Change| c.facts.sha.as_str())
                .collect()
        };
        assert_eq!((left(0), left(1)), (vec!["b"], vec!["a", "c", "d"]));
    }

    #[test]
    fn changes_are_counted_under_the_tool_that_made_them() {
        let all = [
            change(claude(), |_| {}),
            change(claude(), |f| f.checks = "failed".into()),
            change(vec![sign("codex", "authored", "medium")], |_| {}),
            // helped only, so there is no sign of who made it
            change(vec![sign("copilot", "involved", "high")], |_| {}),
            change(vec![], |f| f.bot = Some("dependabot".into())),
        ];
        let c = count(&all);
        let rows: Vec<_> = c
            .tools
            .iter()
            .map(|t| (t.tool.as_deref(), t.changes, t.passed, t.weak))
            .collect();
        assert_eq!(
            rows,
            [
                (None, 1, 1, 0),
                (Some("claude"), 2, 1, 0),
                (Some("codex"), 1, 1, 1)
            ]
        );
        assert_eq!((c.bots, c.several), (1, 0));
    }

    #[test]
    fn a_tool_that_opens_pull_requests_as_a_bot_has_its_row() {
        let bot = |name: &'static str| move |f: &mut Facts| f.bot = Some(name.into());
        let c = count(&[
            change(vec![sign("copilot", "authored", "high")], bot("other")),
            change(vec![], bot("other")),
            change(claude(), bot("dependabot")),
        ]);
        assert_eq!((c.tools.len(), c.tools[0].changes, c.bots), (1, 1, 2));
        assert_eq!(c.tools[0].tool.as_deref(), Some("copilot"));
    }

    #[test]
    fn a_strong_sign_stays_strong_beside_a_weak_one() {
        for order in [["high", "medium"], ["medium", "high"]] {
            let signs = order.map(|c| sign("claude", "authored", c)).to_vec();
            let c = count(&[change(signs, |_| {})]);
            assert_eq!((c.tools[0].changes, c.tools[0].weak), (1, 0));
        }
    }

    #[test]
    fn checks_of_a_direct_push_ran_after_it_landed() {
        let push = |checks: &'static str| {
            change(claude(), move |f| {
                f.how.kind = "direct".into();
                f.failed_after_merge = None;
                f.checks = checks.into();
            })
        };
        // as when a branch that took a pull request reaches the default branch
        let through = |f: &mut Facts| {
            f.how.kind = "otherBranch".into();
            f.how.number = Some(12);
            f.failed_after_merge = None;
        };
        let c = count(&[
            push("passed"),
            push("failed"),
            push("pending"),
            change(claude(), through),
        ]);
        let t = &c.tools[0];
        assert_eq!((t.passed, t.checked, t.broke, t.after_known), (0, 0, 1, 3));
    }

    #[test]
    fn a_change_of_two_tools_counts_for_each() {
        let mut both = claude();
        both.push(sign("codex", "authored", "high"));
        let c = count(&[change(both, |_| {})]);
        assert_eq!((c.tools.len(), c.several), (2, 1));
    }

    #[test]
    fn what_is_not_known_is_in_neither_number() {
        let c = count(&[
            change(claude(), |f| {
                f.how.kind = "unknown".into();
                f.checks = "pending".into();
                f.failed_after_merge = None;
                f.review_people = "unknown".into();
            }),
            change(claude(), |f| {
                f.checks = "none".into();
                f.after_open = Some("pending".into());
            }),
        ]);
        let t = &c.tools[0];
        assert_eq!(
            (t.changes, t.way_known, t.checked, t.no_checks),
            (2, 1, 0, 1)
        );
        assert_eq!((t.after_known, t.review_known), (0, 1));
    }

    #[test]
    fn a_project_that_was_never_read_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_string_lossy().into_owned();
        let c = compare(&tmp.path().join("data"), &[path], 0, 100);
        assert_eq!(
            (c[0].read_to, c[0].whole, c[0].tools.len()),
            (None, false, 0)
        );
        assert!(!tmp.path().join("data").exists());
    }
}
