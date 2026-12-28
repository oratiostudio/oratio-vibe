//! The org view as data (spec: docs/specs/org-view.md, sections 5 and 8.1), for the MCP server and the command line.
//! The desktop app draws the same four bands from `src/lib/org.ts`; this is the Rust twin, read-only like the rest of the crate.
//!
//! Private repositories: a repository whose visibility is not `public` (so private or unknown) gives counts, row ids,
//! priority and `file:line`, but **never its item text**. `text` is `None` there, unless the owner turned on "share private
//! items" for that repository (spec 8.3, `share::text_open`).

use crate::links::{self, Link, LinkReport};
use crate::manifest::{ManifestState, TrackerKind, Visibility};
use crate::model::{Item, Project, State};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// An item that another row in the org cites by id. The text is withheld when that row's repository is private.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Blocks {
    pub project: String,
    pub text: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub project: String,
    pub private: bool,
    /// `None` for a private or unknown-visibility repository.
    pub text: Option<String>,
    /// The item's acceptance check, withheld with its text.
    pub done_when: Option<String>,
    #[serde(rename = "where")]
    pub at: String,
    pub hash: String,
    pub row_id: Option<String>,
    pub priority: Option<String>,
    /// Its goal, value and effort, withheld with its text, which leaves them out.
    #[serde(flatten)]
    pub marks: crate::marks::Marks,
    /// Rows in the org that cite this row's id, so what it holds up.
    pub blocks: Vec<Blocks>,
    /// Why a queue item is held, when it is.
    pub why: Option<String>,
    /// Days since the row's line was last changed, on "Needs you" rows whose history can be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_days: Option<u64>,
}

pub fn is_public(p: &Project) -> bool {
    links::visibility_of(p) == Visibility::Public
}

/// Whether item text of `p` may be returned: public, or shared by the owner.
fn open(p: &Project) -> bool {
    crate::share::text_open(p)
}

pub fn priority_of(text: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\bP[0-3]\b").unwrap())
        .find(text)
        .map(|m| m.as_str().to_string())
}

/// One tracker row as the org tools return it: item text only when the repository is public.
pub fn row(p: &Project, it: &Item) -> Row {
    let open = open(p);
    Row {
        project: p.name.clone(),
        private: !is_public(p),
        text: open.then(|| it.title().to_string()),
        done_when: it.done_when.clone().filter(|_| open),
        at: format!("{}:{}", it.file, it.line),
        hash: it.hash.clone(),
        row_id: it.row_id.clone(),
        priority: priority_of(it.title()),
        marks: match open {
            true => it.source.marks.clone(),
            false => Default::default(),
        },
        blocks: vec![],
        why: None,
        age_days: None,
    }
}

/// Whether `text` holds `id` as a whole token (not inside a longer id such as `Q540` or `Q54-b`).
fn cites(text: &str, id: &str) -> bool {
    let b = text.as_bytes();
    let edge = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
    text.match_indices(id).any(|(i, _)| {
        let before = i == 0 || !edge(b[i - 1]);
        let after = i + id.len() >= b.len() || !edge(b[i + id.len()]);
        before && after
    })
}

fn citing(all: &[&Project], id: &str, own_hash: &str, own_project: &str) -> Vec<Blocks> {
    let mut out = vec![];
    for p in all {
        for it in p.items.iter().chain(p.tracked.iter().map(|t| &t.item)) {
            if it.state != State::Done
                && !(p.name == own_project && it.hash == own_hash)
                && cites(it.title(), id)
            {
                out.push(Blocks {
                    project: p.name.clone(),
                    text: open(p).then(|| it.title().to_string()),
                });
            }
        }
    }
    out
}

fn prio(r: &Row) -> u32 {
    r.priority
        .as_deref()
        .and_then(|s| s[1..].parse().ok())
        .unwrap_or(9)
}

/// A hold that is not the owner's to clear.
pub(crate) fn waits_for_others(reason: &str) -> bool {
    ["claimed by", "stale claim", "depends on"]
        .iter()
        .any(|s| reason.starts_with(s))
}

/// Band 1: open owner and decision rows, and queue items held because a person must act. Highest priority first,
/// then the rows that hold up the most work.
pub fn needs_you(all: &[&Project]) -> Vec<Row> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let age = |p: &Project, it: &Item| {
        p.changed
            .get(&crate::ages::key(&it.file, it.line))
            .map(|t| crate::ages::days(*t, now))
    };
    let mut rows = vec![];
    for p in all {
        for t in &p.tracked {
            if !matches!(t.kind, TrackerKind::Owner | TrackerKind::Decisions)
                || t.item.state == State::Done
            {
                continue;
            }
            let mut r = row(p, &t.item);
            r.age_days = age(p, &t.item);
            if let Some(id) = &t.item.row_id {
                r.blocks = citing(all, id, &t.item.hash, &p.name);
            }
            rows.push(r);
        }
        for h in &p.queue.on_hold {
            let reason = h.reason.as_str();
            if waits_for_others(reason) {
                continue;
            }
            let Some(it) = p.items.iter().find(|i| i.id == h.id) else {
                continue;
            };
            let mut r = row(p, it);
            r.age_days = age(p, it);
            r.why = Some(if open(p) {
                h.reason.clone()
            } else {
                crate::share::safe_reason(&h.reason)
            });
            if let Some(id) = &it.row_id {
                r.blocks = citing(all, id, &it.hash, &p.name);
            }
            rows.push(r);
        }
    }
    rows.sort_by(|a, b| {
        prio(a)
            .cmp(&prio(b))
            .then(b.blocks.len().cmp(&a.blocks.len()))
    });
    rows
}

/// Band 2 totals: blocked items by what blocks them.
pub fn blocked(all: &[&Project]) -> Vec<(String, Vec<Row>)> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| {
        Regex::new(r"(?i)\b(?:blocked (?:by|on)|waiting (?:on|for)|depends on)\s+([^.;,()]+)")
            .unwrap()
    });
    let mut groups: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for p in all {
        for it in p.items.iter().filter(|i| i.state == State::Blocked) {
            // the group name quotes the row, so a repository that is not shared falls into one group
            let by = if !open(p) {
                "(reason withheld)".to_string()
            } else {
                re.captures(it.title())
                    .map(|c| {
                        c[1].split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(80)
                            .collect()
                    })
                    .unwrap_or_else(|| "No reason given".to_string())
            };
            groups.entry(by).or_default().push(row(p, it));
        }
    }
    let mut v: Vec<_> = groups.into_iter().collect();
    v.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    v
}

fn bot(s: &str) -> bool {
    let s = s.to_lowercase();
    s.contains("dependabot") || s.contains("renovate")
}

/// Band 3 total: claims, partly done items and open pull requests that are not bots'.
pub fn in_flight_count(all: &[&Project]) -> usize {
    all.iter()
        .map(|p| {
            p.tracked
                .iter()
                .filter(|t| t.kind == TrackerKind::InFlight)
                .count()
                + p.items.iter().filter(|i| i.state == State::Partial).count()
                + p.prs
                    .iter()
                    .filter(|x| !bot(&x.author) && !bot(&x.branch))
                    .count()
        })
        .sum()
}

/// Band 4 and the `next_item` tool: the first `per_repo` ready queue items of each repository, with why each is ready.
pub fn next_up(all: &[&Project], per_repo: usize) -> Vec<Row> {
    let mut rows = vec![];
    for p in all {
        for (n, e) in p.queue.ready.iter().take(per_repo).enumerate() {
            let Some(it) = p.items.iter().find(|i| i.id == e.id) else {
                continue;
            };
            let mut r = row(p, it);
            r.why = Some(if n == 0 {
                "first ready item in the queue".into()
            } else {
                format!("ready item {} in the queue", n + 1)
            });
            rows.push(r);
        }
    }
    rows
}

/// Orgs found, with how many repositories each holds.
pub fn orgs(all: &[Project]) -> Vec<(String, Vec<&Project>)> {
    let mut by: BTreeMap<String, Vec<&Project>> = BTreeMap::new();
    for p in all {
        by.entry(links::org_of(p)).or_default().push(p);
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| {
        (a.0 == links::LOCAL_ORG)
            .cmp(&(b.0 == links::LOCAL_ORG))
            .then(a.0.cmp(&b.0))
    });
    v
}

/// Names that look like `want`, for an error that helps.
pub fn closest(names: &[String], want: &str) -> Vec<String> {
    let w = want.to_lowercase();
    let mut v: Vec<String> = names
        .iter()
        .filter(|n| {
            let n = n.to_lowercase();
            n.contains(&w) || w.contains(&n) || n.chars().next() == w.chars().next()
        })
        .cloned()
        .collect();
    v.truncate(5);
    if v.is_empty() {
        v = names.iter().take(5).cloned().collect();
    }
    v
}

pub fn role_of(p: &Project) -> Option<String> {
    match &p.manifest {
        ManifestState::Valid(m) => m
            .role
            .and_then(|r| serde_json::to_value(r).ok())
            .and_then(|v| v.as_str().map(String::from)),
        _ => None,
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Dependencies {
    pub links: Vec<Link>,
    /// Links left out because they name a private repository in an answer about a public one.
    pub withheld: usize,
}

/// Links that start or end in `subjects` (declared and inferred). A link from a public repository to one that is not
/// public is left out and counted, so an answer about a public repository never names a private one.
pub fn dependencies(report: &LinkReport, all: &[Project], subjects: &[&Project]) -> Dependencies {
    let paths: Vec<&str> = subjects.iter().map(|p| p.path.as_str()).collect();
    let in_subjects = |x: &Option<String>| x.as_deref().is_some_and(|x| paths.contains(&x));
    // Whether an endpoint may be named next to a public repository: public, or shared by the owner (spec 8.3). A repository we
    // did not scan has no manifest we can read, so it counts as not public.
    let public = |x: &Option<String>| {
        x.as_deref()
            .and_then(|x| all.iter().find(|p| p.path == x))
            .is_some_and(open)
    };
    let mut links = vec![];
    let mut withheld = 0;
    for l in &report.links {
        if !in_subjects(&l.from_path) && !in_subjects(&l.to_path) {
            continue;
        }
        // A public repository that is a subject must not be shown a link to one that is not public, even when both are subjects
        // (an org-wide answer). A link whose only subject is the private side is fine: the answer is about that repository.
        let leaks = |from: &Option<String>, to: &Option<String>| {
            in_subjects(from) && public(from) && !public(to)
        };
        if leaks(&l.from_path, &l.to_path) || leaks(&l.to_path, &l.from_path) {
            withheld += 1;
            continue;
        }
        let mut l = l.clone();
        // a declared link's `what` is free text written in the `from` repository
        if !l.inferred
            && !l
                .from_path
                .as_deref()
                .and_then(|x| all.iter().find(|p| p.path == x))
                .is_some_and(open)
        {
            l.what = String::new();
        }
        links.push(l);
    }
    links.sort_by_key(|l| l.inferred);
    Dependencies { links, withheld }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use crate::model::{Kind, TrackedItem};
    use crate::queue::{OnHold, QueueEntry};

    fn item(text: &str, state: State, row_id: Option<&str>) -> Item {
        Item {
            id: format!("i-{text}"),
            text: text.into(),
            state,
            kind: Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 3,
            section: String::new(),
            refs: vec![],
            tag: None,
            hash: crate::queue::item_hash(text),
            row_id: row_id.map(String::from),
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        }
    }

    fn project(name: &str, vis: Visibility) -> Project {
        Project {
            name: name.into(),
            path: format!("/r/{name}"),
            manifest: ManifestState::Valid(Manifest {
                schema: 1,
                org: Some("acme".into()),
                role: None,
                visibility: vis,
                trackers: vec![],
                links: vec![],
            }),
            ..Default::default()
        }
    }

    #[test]
    fn needs_you_withholds_private_text_and_counts_what_each_row_holds_up() {
        let mut owner = project("private-repo", Visibility::Private);
        owner.tracked.push(TrackedItem {
            kind: TrackerKind::Owner,
            item: item("Q54 P1 sign the certificate", State::Todo, Some("Q54")),
        });
        let mut cite = project("pub", Visibility::Public);
        cite.items
            .push(item("ship the build, blocked by Q54", State::Blocked, None));
        let mut unk = project("no-manifest", Visibility::Unknown);
        unk.manifest = ManifestState::Absent;
        unk.items.push(item("secret plan", State::Todo, Some("Q9")));
        unk.queue.on_hold.push(OnHold {
            id: "i-secret plan".to_string(),
            reason: "needs: legal".into(),
            stale: false,
        });

        let all = [&owner, &cite, &unk];
        let rows = needs_you(&all);
        assert_eq!(rows.len(), 2);
        let q54 = &rows[0];
        assert_eq!(q54.row_id.as_deref(), Some("Q54"));
        assert_eq!(q54.priority.as_deref(), Some("P1"));
        assert!(
            q54.private && q54.text.is_none(),
            "private text must be withheld"
        );
        assert_eq!(q54.blocks.len(), 1);
        assert_eq!(q54.blocks[0].project, "pub");
        assert!(
            q54.blocks[0].text.is_some(),
            "the citing row is in a public repository"
        );
        let held = &rows[1];
        assert!(held.text.is_none(), "unknown visibility counts as private");
        assert!(
            held.why.as_deref().unwrap().starts_with("held"),
            "a reason can quote the row: {:?}",
            held.why
        );
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("certificate"));
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("secret plan"));
    }

    #[test]
    fn the_share_switch_opens_text_and_links_for_that_private_repository_only() {
        let mut owner = project("private-repo", Visibility::Private);
        owner.tracked.push(TrackedItem {
            kind: TrackerKind::Owner,
            item: item("Q54 P1 sign the certificate", State::Todo, Some("Q54")),
        });
        assert!(needs_you(&[&owner])[0].text.is_none());
        owner.share_private_items = true;
        let r = &needs_you(&[&owner])[0];
        assert_eq!(r.text.as_deref(), Some("Q54 P1 sign the certificate"));
        assert!(
            r.private,
            "it is still a private repository, only its text is shared"
        );

        let public = project("pub", Visibility::Public);
        let mut private = project("priv", Visibility::Private);
        let other = project("other", Visibility::Private);
        let link = |from: &Project, to: &Project| Link {
            from: from.name.clone(),
            to: to.name.clone(),
            from_path: Some(from.path.clone()),
            to_path: Some(to.path.clone()),
            kind: None,
            what: "secret words".into(),
            inferred: false,
            evidence: vec![],
        };
        let report = LinkReport {
            links: vec![link(&public, &private), link(&private, &other)],
            warnings: vec![],
        };
        let mut all = vec![public, private.clone(), other];
        assert_eq!(dependencies(&report, &all, &[&all[0]]).links.len(), 0);
        all[2].share_private_items = true; // a different private repository
        assert_eq!(
            dependencies(&report, &all, &[&all[0]]).links.len(),
            0,
            "sharing another repository does not open this link"
        );
        private.share_private_items = true;
        all[1] = private;
        let d = dependencies(&report, &all, &[&all[0]]);
        assert_eq!((d.links.len(), d.withheld), (1, 0));
        // the free text of a declared link written in a repository that is not shared is dropped
        let d = dependencies(&report, &all, &[&all[2]]);
        assert_eq!(d.links.len(), 1);
        assert_eq!(
            d.links[0].what, "secret words",
            "other is shared, so its text may go"
        );
        all[2].share_private_items = false;
        all[1].share_private_items = false;
        let d = dependencies(&report, &all, &[&all[1]]);
        assert!(
            d.links.iter().all(|l| l.what.is_empty() || l.from == "pub"),
            "{:?}",
            d.links
        );
    }

    #[test]
    fn a_row_id_is_only_cited_as_a_whole_token() {
        assert!(cites("blocked by Q54.", "Q54"));
        assert!(cites("Q54", "Q54"));
        assert!(!cites("Q540 is separate", "Q54"));
        assert!(!cites("see Q54-b", "Q54"));
        assert!(!cites("xQ54", "Q54"));
    }

    #[test]
    fn next_up_takes_the_first_ready_items_and_says_why() {
        let mut p = project("pub", Visibility::Public);
        for n in 0..4 {
            let it = item(&format!("task {n}"), State::Todo, None);
            p.queue.ready.push(QueueEntry {
                id: it.id.clone(),
                hash: it.hash.clone(),
            });
            p.items.push(it);
        }
        let rows = next_up(&[&p], 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text.as_deref(), Some("task 0"));
        assert!(rows[0].why.as_deref().unwrap().contains("first"));
        assert_eq!(rows[0].at, "ROADMAP.md:3");
    }

    #[test]
    fn blocked_groups_by_blocker_largest_first() {
        let mut p = project("pub", Visibility::Public);
        p.items
            .push(item("a, blocked by certificate", State::Blocked, None));
        p.items
            .push(item("b, waiting on certificate", State::Blocked, None));
        p.items.push(item("c has no reason", State::Blocked, None));
        let g = blocked(&[&p]);
        assert_eq!(g[0].0, "certificate");
        assert_eq!(g[0].1.len(), 2);
        assert_eq!(g[1].0, "No reason given");
    }

    #[test]
    fn dependencies_never_name_a_private_repository_in_an_answer_about_a_public_one() {
        let public = project("pub", Visibility::Public);
        let private = project("priv", Visibility::Private);
        let other = project("other", Visibility::Public);
        let link = |from: &Project, to: &Project| Link {
            from: from.name.clone(),
            to: to.name.clone(),
            from_path: Some(from.path.clone()),
            to_path: Some(to.path.clone()),
            kind: None,
            what: String::new(),
            inferred: false,
            evidence: vec![],
        };
        let report = LinkReport {
            links: vec![
                link(&public, &private),
                link(&public, &other),
                link(&private, &public),
            ],
            warnings: vec![],
        };
        let all = vec![public.clone(), private.clone(), other.clone()];

        let d = dependencies(&report, &all, &[&all[0]]);
        assert_eq!(
            d.withheld, 2,
            "both the outbound and the inbound link name the private repository"
        );
        assert!(
            d.links.iter().all(|l| l.to != "priv" && l.from != "priv"),
            "{:?}",
            d.links
        );
        assert!(d.links.iter().any(|l| l.to == "other"));
        // an org-wide answer holds both ends, and still leaves out what a public repository would name
        let d = dependencies(&report, &all, &[&all[0], &all[1], &all[2]]);
        assert_eq!(d.links.len(), 1, "{:?}", d.links);
        assert_eq!(d.links[0].to, "other");
        assert_eq!(d.withheld, 2);
        // asked about the private repository itself, its own links are fine
        let d = dependencies(&report, &all, &[&all[1]]);
        assert_eq!(d.withheld, 0);
        assert_eq!(d.links.len(), 2);
    }

    #[test]
    fn closest_names_help_after_a_miss() {
        let names = vec!["alpha".to_string(), "beta".to_string()];
        assert_eq!(closest(&names, "alp"), vec!["alpha"]);
        assert_eq!(closest(&names, "zzz").len(), 2);
    }
}
