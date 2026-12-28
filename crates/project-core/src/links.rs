//! Links between repositories (spec: docs/specs/org-view.md, sections 4.3 and 4.4).
//!
//! Declared links come from each project's manifest. Inferred links come from what tracker rows cite:
//! `owner/name#12`, `depends on <project>: ...`, or the id of an owner or decisions row in another repository of the
//! same org. Nothing here reads a file other than to check a `docs` path, and nothing is ever written: the app joins
//! the links on the person's machine from manifests it can already read.
//!
//! The direction rule: a manifest may only name repositories at least as visible as its own. This module cannot stop a
//! repository's author committing such a file, so it **warns** when a public (or unknown-visibility) manifest names a
//! repository it knows to be private. Evidence never carries item text, only a file, a line and the cited reference.

use crate::manifest::{self, LinkType, ManifestState, Visibility};
use crate::model::{Item, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

pub const LOCAL_ORG: &str = "Local";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    /// Path of the scanned project the evidence is in.
    pub project: String,
    pub file: String,
    pub line: u32,
    /// What was found: a reference such as `acme/api#12` or `Q54`, never the row's text.
    pub note: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// `owner/name` when known, else the project's folder name.
    pub from: String,
    pub to: String,
    pub from_path: Option<String>,
    /// Set when the target is a scanned project. Otherwise it is a placeholder with no items.
    pub to_path: Option<String>,
    /// Declared links only.
    #[serde(rename = "type")]
    pub kind: Option<LinkType>,
    pub what: String,
    /// Drawn dashed and labelled "inferred"; never written anywhere.
    pub inferred: bool,
    pub evidence: Vec<Evidence>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WarningKind {
    /// A public or unknown-visibility manifest names a repository known to be private.
    PrivateTarget,
    /// A `docs` path points outside the repository.
    DocsOutside,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkWarning {
    /// Path of the project whose card shows the warning.
    pub project: String,
    pub kind: WarningKind,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkReport {
    pub links: Vec<Link>,
    pub warnings: Vec<LinkWarning>,
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

/// `owner/name` from a GitHub remote URL.
pub fn remote_slug(remote: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let c = re(
        &R,
        r"github\.com[:/]([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?/?$",
    )
    .captures(remote.trim())?;
    Some(format!("{}/{}", &c[1], &c[2]))
}

/// The org of a project: the manifest's `org`, else the owner of its remote, else "Local".
pub fn org_of(p: &Project) -> String {
    if let ManifestState::Valid(m) = &p.manifest {
        if let Some(o) = &m.org {
            return o.clone();
        }
    }
    p.remote
        .as_deref()
        .and_then(remote_slug)
        .and_then(|s| s.split('/').next().map(String::from))
        .unwrap_or_else(|| LOCAL_ORG.into())
}

/// How the project is named in links: its remote's `owner/name`, else `org/folder` when the manifest names an org.
pub fn slug_of(p: &Project) -> Option<String> {
    p.remote
        .as_deref()
        .and_then(remote_slug)
        .or_else(|| match &p.manifest {
            ManifestState::Valid(m) => m.org.as_ref().map(|o| format!("{o}/{}", p.name)),
            _ => None,
        })
}

fn label(p: &Project) -> String {
    slug_of(p).unwrap_or_else(|| p.name.clone())
}

/// The one answer to "who can see this repository" (see `visibility::combined`).
pub fn visibility_of(p: &Project) -> Visibility {
    // a repository read through gh was combined with its manifest when it was read
    if p.remote_only {
        return p.remote_visibility;
    }
    crate::visibility::combined(&p.manifest, p.github_visibility)
}

fn rows(p: &Project) -> impl Iterator<Item = &Item> {
    p.items.iter().chain(p.tracked.iter().map(|t| &t.item))
}

/// Build every link and warning from the projects the app has read.
pub fn build(projects: &[Project]) -> LinkReport {
    let by_slug: BTreeMap<String, usize> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| slug_of(p).map(|s| (s.to_lowercase(), i)))
        .collect();
    let mut report = LinkReport::default();
    let mut declared: Vec<Link> = Vec::new();

    for p in projects {
        let ManifestState::Valid(m) = &p.manifest else {
            continue;
        };
        let from = label(p);
        let own = slug_of(p).map(|s| s.to_lowercase());
        for l in &m.links {
            if own.as_deref() == Some(&l.to.to_lowercase()) {
                continue;
            }
            let target = by_slug.get(&l.to.to_lowercase()).map(|&i| &projects[i]);
            if let Some(t) = target {
                let (mine, theirs) = (visibility_of(p), visibility_of(t));
                // a repository read through gh that would not say is not public either
                let hidden = matches!(theirs, Visibility::Private | Visibility::Internal)
                    || (t.remote_only && theirs == Visibility::Unknown);
                let same_audience = mine == Visibility::Private
                    || (mine == Visibility::Internal && theirs == Visibility::Internal);
                if hidden && !same_audience {
                    let own_vis = match mine {
                        Visibility::Public => "public",
                        Visibility::Internal => "internal",
                        _ => "unknown-visibility",
                    };
                    let word = match theirs {
                        Visibility::Internal => "internal",
                        _ => "private",
                    };
                    report.warnings.push(LinkWarning {
                        project: p.path.clone(),
                        kind: WarningKind::PrivateTarget,
                        message: format!("This {own_vis} manifest names the {word} repository {}. Remove it here and declare the link from the private side.", l.to),
                    });
                }
            }
            for d in &l.docs {
                // a repository that is not checked out has no folder to look in; only the path text is checked
                let outside = if p.remote_only {
                    !manifest::safe_rel_path(d)
                } else {
                    docs_outside(Path::new(&p.path), d)
                };
                if outside {
                    report.warnings.push(LinkWarning {
                        project: p.path.clone(),
                        kind: WarningKind::DocsOutside,
                        message: format!(
                            "A docs path for the link to {} points outside the repository: {d}",
                            l.to
                        ),
                    });
                }
            }
            let mut evidence = vec![Evidence {
                project: p.path.clone(),
                file: manifest::MANIFEST_PATH.into(),
                line: 0,
                note: format!("declares {}", l.to),
            }];
            evidence.extend(
                l.docs
                    .iter()
                    .filter(|d| manifest::safe_rel_path(d))
                    .map(|d| Evidence {
                        project: p.path.clone(),
                        file: d.clone(),
                        line: 0,
                        note: "document behind the link".into(),
                    }),
            );
            declared.push(Link {
                from: from.clone(),
                to: l.to.clone(),
                from_path: Some(p.path.clone()),
                to_path: target.map(|t| t.path.clone()),
                kind: Some(l.kind),
                what: l.what.clone(),
                inferred: false,
                evidence,
            });
        }
    }
    declared.sort_by_key(|a| (a.from.to_lowercase(), a.to.to_lowercase()));

    let mut inferred: BTreeMap<(String, String), Link> = BTreeMap::new();
    let mut add =
        |from: &Project, to_label: String, to_path: Option<String>, ev: Evidence, what: &str| {
            let key = (label(from).to_lowercase(), to_label.to_lowercase());
            inferred
                .entry(key)
                .and_modify(|l| l.evidence.push(ev.clone()))
                .or_insert_with(|| Link {
                    from: label(from),
                    to: to_label,
                    from_path: Some(from.path.clone()),
                    to_path,
                    kind: None,
                    what: what.into(),
                    inferred: true,
                    evidence: vec![ev],
                });
        };

    // owner and decisions rows by id, per org, so an opaque id can be resolved when the repository is readable
    let mut owners: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, p) in projects.iter().enumerate() {
        for t in &p.tracked {
            if matches!(
                t.kind,
                manifest::TrackerKind::Owner | manifest::TrackerKind::Decisions
            ) {
                if let Some(id) = &t.item.row_id {
                    let v = owners.entry((org_of(p), id.clone())).or_default();
                    if !v.contains(&i) {
                        v.push(i);
                    }
                }
            }
        }
    }

    static REPO_REF: OnceLock<Regex> = OnceLock::new();
    static ID_ANY: OnceLock<Regex> = OnceLock::new();
    let repo_ref = re(
        &REPO_REF,
        r"(?:^|[^A-Za-z0-9_./-])([A-Za-z0-9-]{1,39}/[A-Za-z0-9_.-]{1,100})#(\d{1,6})\b",
    );
    let id_any = re(
        &ID_ANY,
        r"(?:^|[^A-Za-z0-9-])([A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})\b",
    );

    for (i, p) in projects.iter().enumerate() {
        let own = slug_of(p).map(|s| s.to_lowercase());
        let org = org_of(p);
        for it in rows(p) {
            let at = |note: String| Evidence {
                project: p.path.clone(),
                file: it.file.clone(),
                line: it.line,
                note,
            };
            for c in repo_ref.captures_iter(it.title()) {
                let target = c[1].to_string();
                if looks_like_file(target.split('/').nth(1).unwrap_or("")) {
                    continue;
                }
                if own.as_deref() == Some(&target.to_lowercase()) {
                    continue;
                }
                let tp = by_slug
                    .get(&target.to_lowercase())
                    .map(|&j| projects[j].path.clone());
                add(
                    p,
                    target.clone(),
                    tp,
                    at(format!("cites {target}#{}", &c[2])),
                    "cites its issues or pull requests",
                );
            }
            for (name, _) in crate::depends::in_other_projects(it) {
                if name.len() < 2 {
                    continue;
                }
                let other = projects.iter().enumerate().find(|(j, o)| {
                    *j != i && org_of(o) == org && crate::parse::norm(&o.name).trim() == name
                });
                if let Some((_, o)) = other {
                    add(
                        p,
                        label(o),
                        Some(o.path.clone()),
                        at(format!("depends on {}", o.name)),
                        "depends on its items",
                    );
                }
            }
            for c in id_any.captures_iter(it.title()) {
                let Some(owner) = owners.get(&(org.clone(), c[1].to_string())) else {
                    continue;
                };
                // an id that two repositories both use is ambiguous: leave it unresolved rather than guess
                if let [j] = owner.as_slice() {
                    if *j != i {
                        add(
                            p,
                            label(&projects[*j]),
                            Some(projects[*j].path.clone()),
                            at(format!("cites {}", &c[1])),
                            "cites its owner and decision rows",
                        );
                    }
                }
            }
        }
    }

    let declared_pairs: Vec<(String, String)> = declared
        .iter()
        .map(|l| (l.from.to_lowercase(), l.to.to_lowercase()))
        .collect();
    report.links = declared;
    report.links.extend(
        inferred
            .into_iter()
            .filter(|(k, _)| !declared_pairs.contains(k))
            .map(|(_, l)| l),
    );
    report
}

fn docs_outside(root: &Path, rel: &str) -> bool {
    if !manifest::safe_rel_path(rel) {
        return true;
    }
    let full = root.join(rel);
    // a path that does not exist points nowhere; anything that exists (a file, a folder, a link, even a dangling link)
    // must resolve to a place inside the repository
    if std::fs::symlink_metadata(&full).is_err() {
        return false;
    }
    match (std::fs::canonicalize(&full), std::fs::canonicalize(root)) {
        (Ok(f), Ok(r)) => !f.starts_with(r),
        _ => true,
    }
}

/// A file name such as `docs/SPEC.md` followed by `#4` is not a repository reference.
fn looks_like_file(name: &str) -> bool {
    const EXT: &[&str] = &[
        "md", "rs", "ts", "tsx", "js", "jsx", "json", "toml", "txt", "yml", "yaml", "html", "css",
        "lock", "sh", "py",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, e)| EXT.contains(&e.to_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Manifest, ManifestLink, Role};
    use crate::model::{Kind, State, TrackedItem};
    use manifest::TrackerKind;

    fn item(text: &str, row_id: Option<&str>) -> Item {
        Item {
            id: "i0".into(),
            text: text.into(),
            state: State::Todo,
            kind: Kind::Checkbox,
            file: "ROADMAP.md".into(),
            line: 3,
            section: String::new(),
            refs: vec![],
            tag: None,
            hash: String::new(),
            row_id: row_id.map(String::from),
            full_text: None,
            depends: None,
            bare: None,
            source: Default::default(),
            done_when: None,
        }
    }

    fn proj(name: &str, org: &str, vis: Visibility, links: Vec<ManifestLink>) -> Project {
        Project {
            path: format!("/r/{name}"),
            name: name.into(),
            remote: Some(format!("git@github.com:{org}/{name}.git")),
            manifest: ManifestState::Valid(Manifest {
                schema: 1,
                org: Some(org.into()),
                role: Some(Role::Code),
                visibility: vis,
                trackers: vec![],
                links,
            }),
            ..Default::default()
        }
    }

    fn link(to: &str, kind: LinkType, docs: &[&str]) -> ManifestLink {
        ManifestLink {
            to: to.into(),
            kind,
            what: "decisions".into(),
            docs: docs.iter().map(|d| d.to_string()).collect(),
        }
    }

    #[test]
    fn what_github_says_decides_who_a_named_repository_is_hidden_from() {
        let warned = |own: Visibility, theirs: Visibility| {
            let l = ManifestLink {
                to: "acme/decisions".into(),
                kind: LinkType::DependsOn,
                what: String::new(),
                docs: vec![],
            };
            let mut a = proj("web", "acme", Visibility::Public, vec![l]);
            a.github_visibility = own;
            let mut b = proj("decisions", "acme", Visibility::Public, vec![]);
            b.github_visibility = theirs;
            build(&[a, b]).warnings.pop().map(|w| w.message)
        };
        use Visibility::{Internal, Private, Public};
        assert!(warned(Public, Private)
            .unwrap()
            .contains("public manifest names the private"));
        assert!(warned(Public, Internal)
            .unwrap()
            .contains("public manifest names the internal"));
        assert!(warned(Internal, Private)
            .unwrap()
            .contains("internal manifest"));
        assert_eq!(warned(Internal, Internal), None);
        assert_eq!(warned(Private, Private), None);
        assert_eq!(warned(Public, Public), None);
    }

    #[test]
    fn what_a_check_names_is_no_link() {
        let mut api = proj("api", "acme", Visibility::Public, vec![]);
        let row = item("Q54 sign it", Some("Q54"));
        api.tracked.push(TrackedItem {
            kind: TrackerKind::Owner,
            item: row,
        });
        let links = |own: Item| {
            let mut web = proj("web", "acme", Visibility::Public, vec![]);
            web.items.push(own);
            build(&[web, api.clone()]).links.len()
        };
        let text = "Ship (done when: Q54 and acme/api#4 are closed)";
        assert_eq!(links(item(text, None)), 1);
        let bare = Some("Ship".into());
        assert_eq!(
            links(Item {
                bare,
                ..item(text, None)
            }),
            0
        );
    }

    #[test]
    fn slugs_and_orgs() {
        assert_eq!(
            remote_slug("git@github.com:acme/api.git").as_deref(),
            Some("acme/api")
        );
        assert_eq!(
            remote_slug("https://github.com/acme/api").as_deref(),
            Some("acme/api")
        );
        assert_eq!(remote_slug("https://example.com/acme/api"), None);
        assert!(
            looks_like_file("SPEC.md") && !looks_like_file("api") && !looks_like_file("web.app")
        );
        let mut p = Project {
            name: "x".into(),
            ..Default::default()
        };
        assert_eq!(org_of(&p), "Local");
        p.remote = Some("https://github.com/oratio/x.git".into());
        assert_eq!(org_of(&p), "oratio");
        assert_eq!(slug_of(&p).as_deref(), Some("oratio/x"));
    }

    #[test]
    fn a_private_repository_may_declare_a_link_to_a_public_one() {
        let decisions = proj(
            "decisions",
            "acme",
            Visibility::Private,
            vec![link("acme/api", LinkType::Informs, &["DECISION_LOG.md"])],
        );
        let api = proj("api", "acme", Visibility::Public, vec![]);
        let r = build(&[decisions, api]);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.links.len(), 1);
        let l = &r.links[0];
        assert!(!l.inferred);
        assert_eq!(
            (l.from.as_str(), l.to.as_str(), l.kind),
            ("acme/decisions", "acme/api", Some(LinkType::Informs))
        );
        assert_eq!(l.to_path.as_deref(), Some("/r/api"));
        assert!(l.evidence.iter().any(|e| e.file == "DECISION_LOG.md"));
    }

    #[test]
    fn a_public_or_unknown_manifest_naming_a_private_repository_is_warned() {
        for vis in [Visibility::Public, Visibility::Unknown] {
            let api = proj(
                "api",
                "acme",
                vis,
                vec![link("acme/decisions", LinkType::DependsOn, &[])],
            );
            let decisions = proj("decisions", "acme", Visibility::Private, vec![]);
            let r = build(&[api, decisions]);
            assert_eq!(r.warnings.len(), 1, "{vis:?}");
            assert_eq!(r.warnings[0].kind, WarningKind::PrivateTarget);
            assert_eq!(r.warnings[0].project, "/r/api");
            assert!(r.warnings[0].message.contains("acme/decisions"));
        }
        // private naming private is fine; a target that is not scanned cannot be judged
        let a = proj(
            "a",
            "acme",
            Visibility::Private,
            vec![link("acme/b", LinkType::Shares, &[])],
        );
        let b = proj("b", "acme", Visibility::Private, vec![]);
        assert!(build(&[a, b]).warnings.is_empty());
        let lone = proj(
            "lone",
            "acme",
            Visibility::Public,
            vec![link("acme/missing", LinkType::Informs, &[])],
        );
        let r = build(&[lone]);
        assert!(r.warnings.is_empty());
        assert_eq!(r.links[0].to_path, None);
    }

    #[test]
    fn docs_outside_the_repository_are_warned() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("OK.md"), "x").unwrap();
        let mut p = proj(
            "repo",
            "acme",
            Visibility::Private,
            vec![link(
                "acme/x",
                LinkType::Informs,
                &["OK.md", "../secret.md", "/etc/hosts", "missing.md"],
            )],
        );
        p.path = root.to_string_lossy().into_owned();
        let r = build(&[p]);
        let msgs: Vec<&str> = r.warnings.iter().map(|w| w.message.as_str()).collect();
        assert_eq!(r.warnings.len(), 2, "{msgs:?}");
        assert!(r
            .warnings
            .iter()
            .all(|w| w.kind == WarningKind::DocsOutside));
        #[cfg(unix)]
        {
            // a link to a folder outside, and a dangling link, are outside too
            let outside = t.path().join("elsewhere");
            std::fs::create_dir_all(&outside).unwrap();
            std::os::unix::fs::symlink(&outside, root.join("notes")).unwrap();
            std::os::unix::fs::symlink(t.path().join("nope"), root.join("dangling")).unwrap();
            std::fs::create_dir_all(root.join("inside")).unwrap();
            assert!(docs_outside(&root, "notes") && docs_outside(&root, "dangling"));
            assert!(
                !docs_outside(&root, "inside")
                    && !docs_outside(&root, "OK.md")
                    && !docs_outside(&root, "missing.md")
            );
        }
        // unsafe paths are not offered as evidence
        assert!(r.links[0]
            .evidence
            .iter()
            .all(|e| e.file != "../secret.md" && e.file != "/etc/hosts"));
    }

    #[test]
    fn remote_projects_never_probe_the_local_disk_for_docs() {
        // a folder that would exist if `remote:acme/repo` were taken as a local path (a colon is not allowed in a Windows folder name)
        #[cfg(unix)]
        {
            let t = tempfile::tempdir().unwrap();
            let local = t.path().join("remote:acme").join("repo");
            std::fs::create_dir_all(&local).unwrap();
            std::fs::write(local.join("OK.md"), "x").unwrap();
        }
        let mut p = proj(
            "repo",
            "acme",
            Visibility::Private,
            vec![link(
                "acme/x",
                LinkType::Informs,
                &["OK.md", "../secret.md"],
            )],
        );
        p.path = "remote:acme/repo".into();
        p.remote_only = true;
        let r = build(&[p]);
        // only the unsafe path is warned about, and no filesystem call decides it
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.warnings[0].message.contains("../secret.md"));
    }

    #[test]
    fn inferred_links_from_repository_references_depends_on_and_opaque_ids() {
        let mut api = proj("api", "acme", Visibility::Public, vec![]);
        api.items = vec![
            item("Fix the bug from acme/web#12", None),
            item("Blocked (owner decision Q54)", None),
            item("Ship v2, depends on decisions: pricing", None),
            item("Mentions api/self#3 and nothing else", None),
            item("See docs/SPEC.md#4 and docs/ROADMAP.md#12-notes", None),
        ];
        let web = proj("web", "acme", Visibility::Private, vec![]);
        let mut decisions = proj("decisions", "acme", Visibility::Private, vec![]);
        decisions.tracked = vec![TrackedItem {
            kind: TrackerKind::Owner,
            item: item("Q54 Decide pricing", Some("Q54")),
        }];
        let r = build(&[api, web, decisions]);
        assert!(r.warnings.is_empty());
        assert!(r.links.iter().all(|l| l.inferred && l.kind.is_none()));
        let pairs: Vec<(&str, &str)> = r
            .links
            .iter()
            .map(|l| (l.from.as_str(), l.to.as_str()))
            .collect();
        assert!(pairs.contains(&("acme/api", "acme/web")));
        assert!(pairs.contains(&("acme/api", "acme/decisions")));
        let to_decisions = r.links.iter().find(|l| l.to == "acme/decisions").unwrap();
        // the opaque id and the depends-on rule both point at it: one link with both pieces of evidence
        assert_eq!(to_decisions.evidence.len(), 2);
        assert_eq!(to_decisions.to_path.as_deref(), Some("/r/decisions"));
        // evidence carries references, never the row text
        assert!(r
            .links
            .iter()
            .flat_map(|l| &l.evidence)
            .all(|e| !e.note.contains("pricing") && !e.note.contains("bug")));
        // citing its own repository is not a link
        assert!(!pairs.iter().any(|(f, t)| f == t));
        // a file name with an anchor is not a repository
        assert!(!r.links.iter().any(|l| l.to.starts_with("docs/")));
    }

    #[test]
    fn a_declared_link_wins_over_an_inferred_one() {
        let mut api = proj(
            "api",
            "acme",
            Visibility::Private,
            vec![link("acme/web", LinkType::DependsOn, &[])],
        );
        api.items = vec![item("Fix the bug from acme/web#12", None)];
        let web = proj("web", "acme", Visibility::Private, vec![]);
        let r = build(&[api, web]);
        assert_eq!(r.links.len(), 1);
        assert!(!r.links[0].inferred);
    }

    #[test]
    fn ids_are_resolved_only_inside_the_org_and_never_when_ambiguous() {
        let mut a = proj("a", "acme", Visibility::Public, vec![]);
        a.items = vec![item("Waiting on Q1", None)];
        let mut d1 = proj("d1", "acme", Visibility::Private, vec![]);
        d1.tracked = vec![TrackedItem {
            kind: TrackerKind::Decisions,
            item: item("Q1 Pick", Some("Q1")),
        }];
        let mut other_org = proj("d2", "other", Visibility::Private, vec![]);
        other_org.tracked = vec![TrackedItem {
            kind: TrackerKind::Decisions,
            item: item("Q9 Elsewhere", Some("Q9")),
        }];
        a.items.push(item("Also Q9", None));
        let r = build(&[a.clone(), d1.clone(), other_org]);
        let tos: Vec<&str> = r.links.iter().map(|l| l.to.as_str()).collect();
        assert_eq!(tos, vec!["acme/d1"]);
        // two repositories in the org use Q1: ambiguous, so nothing is resolved
        let mut d3 = proj("d3", "acme", Visibility::Private, vec![]);
        d3.tracked = vec![TrackedItem {
            kind: TrackerKind::Owner,
            item: item("Q1 Same id", Some("Q1")),
        }];
        assert!(build(&[a, d1, d3]).links.is_empty());
    }
}
