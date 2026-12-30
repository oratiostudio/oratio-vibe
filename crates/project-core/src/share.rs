//! What item text may leave the app (spec: docs/specs/org-view.md, section 8.3).
//!
//! A repository whose visibility is `public` may have its item text returned by the MCP server, the command line and
//! exports. A repository that is private or unknown may not, unless the owner turned on "share private items" for that
//! repository in the app (`exposure::share_enabled`). A missing, unreadable or malformed setting means off.
//!
//! What stays out for a repository that is not shared: item text, headings, pull request titles, commit subjects, hold
//! reasons that quote a row, ledger item names and notes, the names a need of `readiness` found and what the owner answered about the project, and the free-text `what` of a declared link. What stays in: counts,
//! row ids, hashes, priority, `file:line`, states, pull request numbers and branch names. Cost, token and minute figures
//! follow their own switch and are not touched here. The long form of a row (`Item::full_text`) is for the app's own window:
//! it never leaves, not even for a repository whose text is open.
//!
//! Read-only like the rest of the crate: nothing in this file writes anywhere.

use crate::exposure;
use crate::ledger::Ledger;
use crate::links;
use crate::manifest::{self, Visibility};
use crate::model::{Item, Project};
use crate::visibility;
use std::path::{Path, PathBuf};

/// Shown in place of text that is withheld.
pub const WITHHELD: &str = "(private: text withheld)";

/// Is `p`'s item text open? Public by its manifest, or the owner turned on sharing for it. Unknown counts as private.
pub fn text_open(p: &Project) -> bool {
    links::visibility_of(p) == Visibility::Public || p.share_private_items
}

/// Set `share_private_items` on every project from the list in `data_dir`, off for all others. Call it on every answer, not
/// once per scan, so turning the setting off takes effect on the next call.
pub fn apply(projects: &mut [Project], data_dir: Option<&Path>) {
    let list: Vec<PathBuf> = data_dir
        .map(exposure::load_share)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect();
    for p in projects.iter_mut() {
        p.share_private_items =
            !list.is_empty() && std::fs::canonicalize(&p.path).is_ok_and(|c| list.contains(&c));
    }
}

/// Is the item text of the project at `root` open? Shared by the owner, or public by the same rule as everywhere else:
/// its manifest and, with `use_gh`, what GitHub says. Without a confirmed "public" it is closed.
pub fn root_text_open(root: &Path, data_dir: Option<&Path>, use_gh: bool) -> bool {
    if exposure::share_enabled(data_dir, root) {
        return true;
    }
    let github = if use_gh && root.join(".git").exists() {
        visibility::origin_visibility(root)
    } else {
        Visibility::Unknown
    };
    visibility::combined(&manifest::read(root), github) == Visibility::Public
}

/// As [`root_text_open`] for a repository read remotely, which has no folder to share: only one that GitHub confirms is
/// public now is open. What was read at the last scan is not used.
pub fn remote_text_open(project: &Project, use_gh: bool) -> bool {
    use_gh && remote_public(project, visibility::github_visibility)
}

fn remote_public(project: &Project, ask: impl Fn(&str) -> Visibility) -> bool {
    let Some(slug) = project
        .path
        .strip_prefix(crate::remote::PATH_PREFIX)
        .filter(|s| crate::remote::split_repo(s).is_some())
    else {
        return false;
    };
    let github = ask(&format!("https://github.com/{slug}"));
    visibility::combined(&project.manifest, github) == Visibility::Public
}

/// A hold reason that does not quote a row. Claims name a pull request or a branch, which are not item text; every other reason
/// can carry a snippet of a row, so it is replaced.
pub fn safe_reason(reason: &str) -> String {
    if reason.starts_with("claimed by") || reason.starts_with("stale claim: claimed by") {
        reason.to_string()
    } else {
        "held (reason withheld with the item text)".to_string()
    }
}

fn blank(it: &mut Item) {
    it.text = match crate::org::priority_of(it.title()) {
        Some(p) => format!("{WITHHELD} {p}"),
        None => WITHHELD.to_string(),
    };
    it.section = String::new();
    it.full_text = None;
    it.depends = None;
    it.bare = None;
    it.done_when = None;
    it.source = Default::default();
}

fn all_items(p: &mut Project) -> impl Iterator<Item = &mut Item> {
    p.items
        .iter_mut()
        .chain(p.code_todos.iter_mut())
        .chain(p.tracked.iter_mut().map(|t| &mut t.item))
}

/// A copy of `p` with its text left out, for command-line output of a repository that is not shared. Counts, hashes,
/// row ids, `file:line`, states, priority and ages stay.
pub fn redact(p: &Project) -> Project {
    let mut q = p.clone();
    all_items(&mut q).for_each(blank);
    q.prs.iter_mut().for_each(|x| x.title = String::new());
    q.branches
        .iter_mut()
        .for_each(|b| b.last_subject = String::new());
    q.queue
        .on_hold
        .iter_mut()
        .for_each(|h| h.reason = safe_reason(&h.reason));
    for e in &mut q.log {
        e.text = WITHHELD.to_string();
        e.answer = e.answer.as_ref().map(|_| WITHHELD.to_string());
        e.by = e.by.as_ref().map(|_| WITHHELD.to_string());
    }
    for g in &mut q.goals.list {
        g.text = WITHHELD.to_string();
        g.check = g.check.as_ref().map(|_| WITHHELD.to_string());
    }
    q.planned.clear();
    crate::readiness::hide_answers(&mut q.readiness);
    // how many are open tells whether personal data is kept
    q.unanswered = 0;
    q.worktree_detail.clear();
    if let manifest::ManifestState::Valid(m) = &mut q.manifest {
        m.links.iter_mut().for_each(|l| l.what = String::new());
    }
    q
}

/// `p` as it may leave: itself when its text is open, else the redacted copy. Either way without `full_text` and `depends`,
/// and with the acceptance check beside the text and not in it.
pub fn for_output(p: &Project) -> Project {
    if !text_open(p) {
        return redact(p);
    }
    let mut q = p.clone();
    all_items(&mut q).for_each(|i| {
        i.full_text = None;
        i.depends = None;
        i.source = Default::default();
        // the check has a field of its own
        if let Some(title) = i.bare.take() {
            i.text = title;
        }
    });
    q
}

/// Leave item names and notes out of a ledger. Rows become "row N"; status, pull request numbers and cost figures stay (cost
/// has its own switch). The status cell as written can hold free text, so it is replaced by the status word.
pub fn redact_ledger(l: &mut Ledger) {
    for (n, r) in l.rows.iter_mut().enumerate() {
        r.item = format!("row {}", n + 1);
        r.note = String::new();
        r.raw_status = r.status.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_repository_is_open_only_while_github_says_public() {
        let mut p = Project {
            path: format!("{}example/app", crate::remote::PATH_PREFIX),
            remote_only: true,
            remote_visibility: Visibility::Public,
            ..Project::default()
        };
        let said = |v: Visibility| {
            move |url: &str| {
                assert_eq!(url, "https://github.com/example/app");
                v
            }
        };
        assert!(remote_public(&p, said(Visibility::Public)));
        // made private since the scan, or not confirmed
        assert!(!remote_public(&p, said(Visibility::Private)));
        assert!(!remote_public(&p, said(Visibility::Unknown)));
        assert!(!remote_text_open(&p, false));
        p.path = "/not/remote".into();
        assert!(!remote_public(&p, |_| Visibility::Public));
    }

    #[test]
    fn a_reason_that_quotes_a_row_is_replaced() {
        assert_eq!(
            safe_reason("claimed by branch claude/x"),
            "claimed by branch claude/x"
        );
        assert!(safe_reason("depends on api: Ship the v2 endpoint").starts_with("held"));
        assert!(safe_reason("needs: legal").starts_with("held"));
        assert!(
            !safe_reason("stale claim: claimed by branch b but no commit for 30 days")
                .contains("held")
        );
    }

    fn private_project() -> Project {
        use crate::manifest::{Manifest, ManifestState};
        use crate::model::{Kind, State};
        let it = |text: &str| Item {
            id: "i1".into(),
            text: text.into(),
            state: State::Todo,
            kind: Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 4,
            section: "Secret heading".into(),
            refs: vec![7],
            tag: None,
            hash: crate::queue::item_hash(text),
            row_id: Some("Q7".into()),
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        };
        let mut p = Project {
            name: "priv".into(),
            manifest: ManifestState::Valid(Manifest {
                schema: 1,
                org: None,
                role: None,
                visibility: Visibility::Private,
                trackers: vec![],
                links: vec![],
            }),
            items: vec![Item {
                bare: Some("Q7 P1 launch the secret thing".into()),
                done_when: Some("secret P0 is gone".into()),
                ..it("Q7 P1 launch the secret thing (done when: secret P0 is gone)")
            }],
            ..Default::default()
        };
        p.prs.push(crate::model::Pr {
            number: 7,
            title: "secret title".into(),
            branch: "b".into(),
            fork: false,
            is_draft: false,
            url: "u".into(),
            updated_at: String::new(),
            author: "a".into(),
        });
        p
    }

    #[test]
    fn the_long_form_never_leaves() {
        let mut p = private_project();
        let long = Some("TAILWORD".to_string());
        p.items[0].depends = Some("DEPENDSTAIL".into());
        p.items[0].full_text = long.clone();
        p.code_todos = p.items.clone();
        p.tracked = vec![crate::model::TrackedItem {
            kind: crate::manifest::TrackerKind::Owner,
            item: p.items[0].clone(),
        }];
        // closed, then open: neither answer holds it
        for shared in [false, true] {
            p.share_private_items = shared;
            let json = serde_json::to_string(&for_output(&p)).unwrap();
            assert!(
                !json.contains("TAILWORD")
                    && !json.contains("fullText")
                    && !json.contains("DEPENDSTAIL"),
                "{shared}: {json}"
            );
        }
        assert!(!serde_json::to_string(&redact(&p))
            .unwrap()
            .contains("TAILWORD"));
        // a repository read through gh is withheld the same way
        p.remote_only = true;
        p.share_private_items = false;
        assert!(!serde_json::to_string(&for_output(&p))
            .unwrap()
            .contains("TAILWORD"));
        p.remote_only = false;
        assert_eq!(
            p.items[0].full_text, long,
            "the app's own copy is untouched"
        );
    }

    #[test]
    fn redaction_keeps_ids_hashes_priority_and_places_and_drops_the_words() {
        let p = private_project();
        assert!(!text_open(&p));
        let out = for_output(&p);
        let json = serde_json::to_string(&out).unwrap();
        assert!(
            !json.contains("secret") && !json.contains("Secret"),
            "{json}"
        );
        let i = &out.items[0];
        assert_eq!(
            (
                i.file.as_str(),
                i.line,
                i.row_id.as_deref(),
                i.hash.as_str()
            ),
            ("ROADMAP.md", 4, Some("Q7"), p.items[0].hash.as_str())
        );
        assert!(
            i.text.contains("P1") && i.text.contains(WITHHELD),
            "{}",
            i.text
        );
        assert_eq!(out.prs[0].number, 7);
        // shared, or public: nothing is taken out
        let mut shared = p.clone();
        shared.share_private_items = true;
        assert!(serde_json::to_string(&for_output(&shared))
            .unwrap()
            .contains("launch the secret thing"));
    }

    #[test]
    fn a_ledger_loses_item_names_and_notes_but_keeps_status_and_pull_requests() {
        let mut l = crate::ledger::parse_ledger("A_RUN.md", "| Item | Status | PR | Note |\n|---|---|---|---|\n| secret name | parked (secret why) | #4 | secret note |\n");
        redact_ledger(&mut l);
        let json = serde_json::to_string(&l).unwrap();
        assert!(!json.contains("secret"), "{json}");
        assert_eq!(
            (
                l.rows[0].item.as_str(),
                l.rows[0].status.as_str(),
                l.rows[0].pr
            ),
            ("row 1", "parked", Some(4))
        );
    }

    #[test]
    fn a_root_is_open_only_when_its_manifest_says_public_or_it_is_shared() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        let mk = |name: &str, vis: Option<&str>| {
            let p = t.path().join(name);
            std::fs::create_dir_all(p.join(".git")).unwrap();
            if let Some(v) = vis {
                std::fs::create_dir_all(p.join(".agentic")).unwrap();
                std::fs::write(
                    p.join(".agentic/project.toml"),
                    format!("schema = 1\nvisibility = \"{v}\"\n"),
                )
                .unwrap();
            }
            p
        };
        let (pubr, privr, none) = (
            mk("pub", Some("public")),
            mk("priv", Some("private")),
            mk("none", None),
        );
        assert!(root_text_open(&pubr, Some(&data), false) && root_text_open(&pubr, None, false));
        assert!(
            !root_text_open(&privr, Some(&data), false)
                && !root_text_open(&none, Some(&data), false)
                && !root_text_open(&none, None, false)
        );
        exposure::set_share(&data, privr.to_str().unwrap(), true).unwrap();
        assert!(
            root_text_open(&privr, Some(&data), false)
                && !root_text_open(&none, Some(&data), false)
        );
        std::fs::write(exposure::share_file(&data), "{").unwrap();
        assert!(
            !root_text_open(&privr, Some(&data), false),
            "malformed means off"
        );
    }

    #[test]
    fn githubs_answer_opens_and_closes_item_text() {
        let text = |p: &Project| serde_json::to_string(&for_output(p)).unwrap();
        let mut p = private_project();
        // a manifest "private" holds against GitHub "public"
        p.github_visibility = Visibility::Public;
        assert!(!text(&p).contains("secret"));
        // no manifest: GitHub alone confirms it
        p.manifest = manifest::ManifestState::Absent;
        assert!(text(&p).contains("launch the secret thing"));
        for v in [
            Visibility::Private,
            Visibility::Internal,
            Visibility::Unknown,
        ] {
            p.github_visibility = v;
            assert!(!text(&p).contains("secret"), "{v:?}");
        }
    }

    #[test]
    fn apply_fails_closed() {
        let t = tempfile::tempdir().unwrap();
        let (data, a, b) = (
            t.path().join("data"),
            t.path().join("a"),
            t.path().join("b"),
        );
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let mk = |p: &Path| Project {
            path: p.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut ps = vec![mk(&a), mk(&b)];
        ps[0].share_private_items = true;
        apply(&mut ps, Some(&data));
        assert!(
            !ps[0].share_private_items,
            "no file: off, and an earlier on is cleared"
        );
        exposure::set_share(&data, a.to_str().unwrap(), true).unwrap();
        apply(&mut ps, Some(&data));
        assert!(ps[0].share_private_items && !ps[1].share_private_items);
        std::fs::write(exposure::share_file(&data), "{").unwrap();
        apply(&mut ps, Some(&data));
        assert!(!ps[0].share_private_items, "malformed: off");
        apply(&mut ps, None);
        assert!(!ps[0].share_private_items && !ps[1].share_private_items);
    }

    #[test]
    fn redaction_drops_how_many_questions_are_open() {
        let p = Project {
            unanswered: 7,
            ..Default::default()
        };
        assert_eq!(redact(&p).unanswered, 0);
    }

    #[test]
    fn redaction_drops_owners_milestones_and_goals() {
        let mut p = private_project();
        p.planned.insert(
            "i0".into(),
            crate::planning::Planned {
                owner: Some("LLAMA".into()),
                milestone: Some("LLAMA".into()),
                goal: Some("LLAMA".into()),
                ..Default::default()
            },
        );
        assert!(!serde_json::to_string(&redact(&p))
            .unwrap()
            .contains("LLAMA"));
    }
}
