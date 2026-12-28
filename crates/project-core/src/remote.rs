//! Repositories that are not checked out (spec: docs/specs/org-view.md, sections 6 and 11, "Remote reads").
//!
//! Off by default. It is opt-in per org (a list in the app's data folder, never in a repository) and only runs when the
//! caller also has "GitHub PRs" (`use_gh`) on. For repositories that the scanned projects link to, in an opted-in org,
//! the person's own `gh` is asked for three things only: whether the repository is private, the manifest, and the tracker
//! files. Every call is `gh api --method GET repos/<owner>/<name>[/contents/<path>]` with an argv array (no shell), a
//! validated `owner/name` and a path from a fixed allow-list or a manifest-named `.md` file that passes the same checks.
//! Nothing is written into any repository, and nothing the remote returns is ever run.
//!
//! A repository that cannot be read (no access, no `gh`, a timeout, an odd answer) is left out, so it stays the placeholder
//! box it was. Its visibility comes from `gh`; anything but a clear "public" counts as private.

use crate::git::{find_bin, run_timeout};
use crate::links;
use crate::manifest::{self, ManifestState, TrackerKind, Visibility};
use crate::model::{Counts, Kind, Project, State, TrackedItem};
use crate::parse;
use crate::planning::Planned;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Scheme of a remote project's `path`, so nothing mistakes it for a folder.
pub const PATH_PREFIX: &str = "remote:";
/// Repositories read per org and scan.
pub const MAX_REPOS: usize = 20;
/// Largest tracker file read, in bytes.
pub const MAX_FILE_BYTES: u64 = 200_000;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_FILES_PER_REPO: usize = 12;
const MAX_ITEMS: usize = 3000;
const MAX_TRACKED: usize = 1000;
const TIMEOUT_SECS: u64 = 12;
/// Total time one scan may spend asking `gh`; repositories left over wait for the next scan.
const BUDGET_SECS: u64 = 90;
const OK_TTL: Duration = Duration::from_secs(600);
const FAIL_TTL: Duration = Duration::from_secs(120);
/// Tracker names tried at the root of a repository, besides the ones its manifest names.
pub const STANDARD_TRACKERS: &[&str] = &[
    "ROADMAP.md",
    "BACKLOG.md",
    "TODO.md",
    "TASKS.md",
    "PLAN.md",
    "STATE.md",
    "IN_FLIGHT.md",
    "PROGRESS.md",
    "CHECKLIST.md",
];

pub fn is_remote_path(path: &str) -> bool {
    path.starts_with(PATH_PREFIX)
}

#[derive(Clone, Debug)]
pub struct Options {
    /// The `gh` program; found on the usual paths when `None`.
    pub gh: Option<PathBuf>,
    pub max_repos: usize,
    pub max_file_bytes: u64,
    pub timeout_secs: u64,
    pub budget_secs: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gh: None,
            max_repos: MAX_REPOS,
            max_file_bytes: MAX_FILE_BYTES,
            timeout_secs: TIMEOUT_SECS,
            budget_secs: BUDGET_SECS,
        }
    }
}

/// Results per repository, kept for a while so a re-scan does not ask GitHub again. A failed read is kept for less time.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<String, (Instant, Option<Project>)>>);

impl Cache {
    fn get(&self, key: &str) -> Option<Option<Project>> {
        let m = self.0.lock().ok()?;
        let (at, v) = m.get(key)?;
        let ttl = if v.is_some() { OK_TTL } else { FAIL_TTL };
        (at.elapsed() < ttl).then(|| v.clone())
    }
    fn put(&self, key: String, v: Option<Project>) {
        if let Ok(mut m) = self.0.lock() {
            m.insert(key, (Instant::now(), v));
        }
    }
    pub fn clear(&self) {
        if let Ok(mut m) = self.0.lock() {
            m.clear();
        }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRead {
    pub projects: Vec<Project>,
    /// `owner/name` left unread because the per-org cap or the time budget was reached.
    pub skipped: Vec<String>,
    /// `owner/name` that could not be read; they stay placeholders.
    pub unreadable: Vec<String>,
}

// ---- the opt-in list ----

fn orgs_file(data_dir: &Path) -> PathBuf {
    data_dir.join("remote_orgs.json")
}

/// A GitHub account name: letters, digits and hyphens, up to 39, not starting with a hyphen.
pub fn valid_owner(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A repository name: letters, digits, `-`, `_` and `.`, never `.` or `..` and never starting with `-`.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s != "."
        && s != ".."
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Strict `owner/name`; returns the two parts.
pub fn split_repo(s: &str) -> Option<(&str, &str)> {
    let (o, n) = s.split_once('/')?;
    (valid_owner(o) && valid_name(n)).then_some((o, n))
}

/// Orgs the person opted in. A missing or malformed file means none.
pub fn enabled_orgs(data_dir: &Path) -> Vec<String> {
    let v: Vec<String> = fs::read_to_string(orgs_file(data_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    v.into_iter()
        .filter(|o| valid_owner(o) && o != links::LOCAL_ORG)
        .collect()
}

/// Turn the option on or off for one org. Returns the new list.
pub fn set_org(data_dir: &Path, org: &str, on: bool) -> Result<Vec<String>, String> {
    if !valid_owner(org) || org == links::LOCAL_ORG {
        return Err("that is not a GitHub organisation or account name".into());
    }
    let mut list = enabled_orgs(data_dir);
    list.retain(|o| !o.eq_ignore_ascii_case(org));
    if on {
        list.push(org.to_string());
    }
    list.sort();
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    fs::write(
        orgs_file(data_dir),
        serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(list)
}

// ---- paths ----

/// A path this module will ask for: the manifest, or a `.md` file with plain segments only. No `..`, no absolute path,
/// no hidden folder, and no character that could change the request (`?`, `#`, `%`, spaces, backslashes).
pub fn allowed_path(p: &str) -> bool {
    if p == manifest::MANIFEST_PATH {
        return true;
    }
    if p.len() > 200 || !p.to_ascii_lowercase().ends_with(".md") || !manifest::safe_rel_path(p) {
        return false;
    }
    p.split('/').all(|seg| {
        !seg.is_empty()
            && !seg.starts_with('.')
            && seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    })
}

// ---- gh ----

enum Fetched {
    Text(String),
    Absent,
    TooBig,
    /// `gh` failed in a way that is not "no such file" (no access, timeout, bad output).
    Failed,
}

struct Gh<'a> {
    bin: &'a Path,
    opts: &'a Options,
    started: Instant,
}

impl Gh<'_> {
    fn out_of_time(&self) -> bool {
        self.started.elapsed() >= Duration::from_secs(self.opts.budget_secs)
    }

    /// `gh api --method GET <endpoint> [--jq <filter>]`, with fixed words and an endpoint built only from validated parts.
    fn get(&self, endpoint: &str, jq: Option<&str>) -> Result<String, String> {
        if self.out_of_time() {
            return Err("out of time".into());
        }
        let mut args = vec!["api", "--method", "GET", endpoint];
        if let Some(j) = jq {
            args.extend(["--jq", j]);
        }
        run_timeout(
            self.bin,
            &std::env::temp_dir(),
            &args,
            self.opts.timeout_secs,
        )
    }

    fn visibility(&self, slug: &str) -> Result<Visibility, String> {
        let out = self.get(&format!("repos/{slug}"), Some(".visibility"))?;
        Ok(crate::visibility::parse_visibility(&out))
    }

    fn file(&self, slug: &str, path: &str, cap: u64) -> Fetched {
        if !allowed_path(path) || split_repo(slug).is_none() {
            return Fetched::Absent;
        }
        match self.get(&format!("repos/{slug}/contents/{path}"), None) {
            Ok(out) => decode_contents(&out, cap),
            Err(e) if e.contains("404") || e.to_ascii_lowercase().contains("not found") => {
                Fetched::Absent
            }
            Err(_) => Fetched::Failed,
        }
    }
}

fn decode_contents(json: &str, cap: u64) -> Fetched {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Fetched::Failed;
    };
    // a folder comes back as a list, a link or a submodule as another type: none of them is a tracker file
    if v["type"].as_str() != Some("file") || v["encoding"].as_str() != Some("base64") {
        return Fetched::Absent;
    }
    if v["size"].as_u64().is_none_or(|s| s > cap) {
        return Fetched::TooBig;
    }
    let Some(bytes) = v["content"].as_str().and_then(base64_decode) else {
        return Fetched::Failed;
    };
    if bytes.len() as u64 > cap {
        return Fetched::TooBig;
    }
    match String::from_utf8(bytes) {
        Ok(t) => Fetched::Text(t),
        Err(_) => Fetched::Absent,
    }
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---- reading ----

/// Repositories the scanned projects name that are not on disk, in an org the person opted in.
fn candidates(locals: &[Project], org: &str) -> Vec<String> {
    let report = links::build(locals);
    let mut out: Vec<String> = Vec::new();
    for l in &report.links {
        if l.to_path.is_some() {
            continue;
        }
        let Some((owner, _)) = split_repo(&l.to) else {
            continue;
        };
        if !owner.eq_ignore_ascii_case(org) {
            continue;
        }
        let from_in_org = l
            .from_path
            .as_deref()
            .and_then(|fp| locals.iter().find(|p| p.path == fp))
            .is_some_and(|p| links::org_of(p).eq_ignore_ascii_case(org));
        if from_in_org && !out.iter().any(|x| x.eq_ignore_ascii_case(&l.to)) {
            out.push(l.to.clone());
        }
    }
    out
}

/// Read the repositories of every opted-in org. Nothing happens, and `gh` is never started, when `use_gh` is off or no
/// org is opted in.
pub fn read_enabled(
    data_dir: &Path,
    locals: &[Project],
    use_gh: bool,
    opts: &Options,
    cache: &Cache,
) -> RemoteRead {
    let mut res = RemoteRead::default();
    if !use_gh {
        return res;
    }
    let orgs = enabled_orgs(data_dir);
    if orgs.is_empty() {
        return res;
    }
    let local_only: Vec<Project> = locals.iter().filter(|p| !p.remote_only).cloned().collect();
    let Some(bin) = opts.gh.clone().or_else(|| find_bin("gh")) else {
        return res;
    };
    let gh = Gh {
        bin: &bin,
        opts,
        started: Instant::now(),
    };
    for org in orgs {
        for (n, slug) in candidates(&local_only, &org).into_iter().enumerate() {
            let key = slug.to_ascii_lowercase();
            if let Some(hit) = cache.get(&key) {
                match hit {
                    Some(p) => res.projects.push(p),
                    None => res.unreadable.push(slug),
                }
                continue;
            }
            if n >= opts.max_repos || gh.out_of_time() {
                res.skipped.push(slug);
                continue;
            }
            let read = read_repo(&gh, &org, &slug);
            // a run that ran out of time says nothing about the repository, so it is not remembered
            if read.is_some() || !gh.out_of_time() {
                cache.put(key, read.clone());
            }
            match read {
                Some(p) => res.projects.push(p),
                // out of time is a limit being reached, not a failure of this repository
                None if gh.out_of_time() => res.skipped.push(slug),
                None => res.unreadable.push(slug),
            }
        }
    }
    res
}

fn read_repo(gh: &Gh, org: &str, slug: &str) -> Option<Project> {
    let (owner, name) = split_repo(slug)?;
    // the first call also proves the person can read the repository
    let mut vis = gh.visibility(slug).ok()?;

    let mut mstate = match gh.file(slug, manifest::MANIFEST_PATH, MAX_MANIFEST_BYTES) {
        Fetched::Text(t) => manifest::parse(&t),
        Fetched::TooBig => ManifestState::Invalid("the manifest is larger than 64 KiB".into()),
        Fetched::Absent => ManifestState::Absent,
        Fetched::Failed => return None,
    };
    // gh's word, which the manifest can only tighten; an answer gh did not give stays unknown whatever the file says
    if vis != Visibility::Unknown {
        vis = crate::visibility::combined(&mstate, vis);
    }
    if let ManifestState::Valid(m) = &mut mstate {
        // the repository is in this org because of where it lives, whatever its own file claims
        m.org = Some(org.to_string());
        m.visibility = vis;
    }
    let declared: Vec<manifest::ManifestTracker> = match &mstate {
        ManifestState::Valid(m) => m.trackers.clone(),
        _ => vec![],
    };

    let mut wanted: Vec<(String, Option<TrackerKind>)> = Vec::new();
    for t in &declared {
        let rel = t.path.trim_start_matches("./").to_string();
        if allowed_path(&rel) && !wanted.iter().any(|(r, _)| r == &rel) {
            wanted.push((rel, Some(t.kind)));
        }
    }
    for s in STANDARD_TRACKERS {
        if !wanted.iter().any(|(r, _)| r == s) {
            wanted.push(((*s).to_string(), None));
        }
    }
    wanted.truncate(MAX_FILES_PER_REPO);

    let mut p = Project {
        path: format!("{PATH_PREFIX}{slug}"),
        name: name.to_string(),
        remote: Some(format!("https://github.com/{owner}/{name}")),
        gh: "remote".into(),
        remote_only: true,
        remote_visibility: vis,
        manifest: mstate.clone(),
        ..Default::default()
    };
    let mut roadmap_found = false;
    let mut texts = std::collections::HashMap::new();
    for (rel, kind) in wanted {
        let text = match gh.file(slug, &rel, gh.opts.max_file_bytes) {
            Fetched::Text(t) => t,
            Fetched::Absent | Fetched::TooBig => continue,
            Fetched::Failed => return None,
        };
        if kind == Some(TrackerKind::Goals) {
            let goals = crate::goals::parse(&rel, &text);
            if !goals.is_empty() {
                crate::goals::add(&mut p.goals.list, goals);
                p.sources.push(rel);
            }
            continue;
        }
        let role = match kind {
            Some(k) => parse::role_for_kind(&rel, k),
            None => match parse::role_for(&rel) {
                Some(r) => r,
                None => continue,
            },
        };
        let found = parse::parse_markdown(&rel, &text, &role);
        let logged = kind.is_some_and(|k| crate::scan::add_log(&mut p, &rel, &text, k));
        if found.is_empty() && !logged {
            continue;
        }
        p.sources.push(rel.clone());
        match kind {
            Some(k) if k != TrackerKind::Roadmap => {
                for item in found {
                    if p.tracked.len() < MAX_TRACKED {
                        p.tracked.push(TrackedItem { kind: k, item });
                    }
                }
            }
            _ => {
                roadmap_found = true;
                p.items.extend(found);
                p.items.truncate(MAX_ITEMS);
                texts.insert(rel, text);
            }
        }
    }
    if p.sources.is_empty() && matches!(mstate, ManifestState::Absent) {
        // nothing readable to show: a placeholder says the same
        return None;
    }
    finish(&mut p, roadmap_found, &texts);
    Some(p)
}

fn finish(p: &mut Project, roadmap_found: bool, texts: &HashMap<String, String>) {
    for (n, t) in p.tracked.iter_mut().enumerate() {
        t.item.id = format!("t{n}");
    }
    for (n, it) in p.items.iter_mut().enumerate() {
        it.id = format!("i{n}");
    }
    let plan = crate::planning::read_from(&p.items, |file| texts.get(file).cloned());
    p.cuts = plan.cuts;
    // owners, dates and milestones are not read for such a repository
    let marks = |(id, all): (String, Planned)| {
        let own = Planned {
            owner: None,
            due: None,
            milestone: None,
            bad_due: None,
            ..all
        };
        (own != Planned::default()).then_some((id, own))
    };
    p.planned = plan.planned.into_iter().filter_map(marks).collect();
    p.goals = crate::goals::tie(std::mem::take(&mut p.goals.list), &p.items, &p.planned);
    p.counts = Counts::default();
    for it in &p.items {
        match it.state {
            State::Done => p.counts.done += 1,
            State::Partial => p.counts.partial += 1,
            State::Todo => p.counts.todo += 1,
            State::Blocked => p.counts.blocked += 1,
        }
    }
    p.percent = p.counts.percent();
    p.no_tracker = !roadmap_found && !p.items.iter().any(|i| i.kind == Kind::Issue);
    p.queue = crate::queue::build_queue(p);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::manifest::{LinkType, Manifest, ManifestLink, Role};

    /// A fake `gh` that answers from files and logs every call. `repos/<o>/<n>` answers `.private` from `<o>__<n>.private`;
    /// `repos/<o>/<n>/contents/<path>` answers from `<o>__<n>__<path with / as _>`. A missing file is a 404.
    struct Fake {
        dir: tempfile::TempDir,
        bin: PathBuf,
    }

    impl Fake {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path().display();
            let script = format!(
                r#"#!/bin/sh
echo "$*" >> "{d}/calls.log"
ep="$4"
[ "$1" = api ] && [ "$2" = --method ] && [ "$3" = GET ] || {{ echo "bad argv" >&2; exit 2; }}
key=$(printf '%s' "$ep" | sed -e 's#^repos/##' -e 's#/contents/#__#' -e 's#/#__#' -e 's#/#_#g')
case "$ep" in
  repos/*/*/contents/*) f="{d}/$key" ;;
  repos/*/*) f="{d}/$key.private" ;;
esac
if [ -f "{d}/$(printf '%s' "$ep" | sed -e 's#^repos/##' -e 's#/#__#g').sleep" ]; then sleep 5; fi
if [ -f "$f" ]; then cat "$f"; else echo "gh: Not Found (HTTP 404)" >&2; exit 1; fi
"#
            );
            let bin = dir.path().join("gh");
            crate::git::write_program(&bin, &script);
            Fake { dir, bin }
        }
        fn repo(&self, slug: &str, visibility: &str) {
            fs::write(
                self.dir
                    .path()
                    .join(format!("{}.private", slug.replace('/', "__"))),
                format!("{visibility}\n"),
            )
            .unwrap();
        }
        fn file(&self, slug: &str, path: &str, text: &str) {
            let body = format!(
                r#"{{"type":"file","encoding":"base64","size":{},"content":"{}"}}"#,
                text.len(),
                b64(text.as_bytes())
            );
            self.raw(slug, path, &body);
        }
        fn raw(&self, slug: &str, path: &str, body: &str) {
            let name = format!("{}__{}", slug.replace('/', "__"), path.replace('/', "_"));
            fs::write(self.dir.path().join(name), body).unwrap();
        }
        fn slow(&self, slug: &str) {
            fs::write(
                self.dir
                    .path()
                    .join(format!("{}.sleep", slug.replace('/', "__"))),
                "",
            )
            .unwrap();
        }
        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.dir.path().join("calls.log"))
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect()
        }
        fn opts(&self) -> Options {
            Options {
                gh: Some(self.bin.clone()),
                timeout_secs: 2,
                ..Default::default()
            }
        }
    }

    fn b64(b: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        // the API wraps its base64 in lines, written here as the JSON escape
        s.as_bytes()
            .chunks(60)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("\\n")
    }

    fn local(name: &str, links: Vec<ManifestLink>, row: Option<&str>) -> Project {
        let mut p = Project {
            path: format!("/r/{name}"),
            name: name.into(),
            remote: Some(format!("git@github.com:acme/{name}.git")),
            manifest: ManifestState::Valid(Manifest {
                schema: 1,
                org: Some("acme".into()),
                role: Some(Role::Code),
                visibility: Visibility::Private,
                trackers: vec![],
                links,
            }),
            ..Default::default()
        };
        if let Some(t) = row {
            p.items.push(crate::model::Item {
                id: "i0".into(),
                text: t.into(),
                state: State::Todo,
                kind: Kind::Checkbox,
                file: "ROADMAP.md".into(),
                line: 2,
                section: String::new(),
                refs: vec![],
                tag: None,
                hash: String::new(),
                row_id: None,
                full_text: None,
                depends: None,
                bare: None,
                source: Default::default(),
                done_when: None,
            });
        }
        p
    }

    fn is_empty(r: &RemoteRead) -> bool {
        r.projects.is_empty() && r.skipped.is_empty() && r.unreadable.is_empty()
    }

    fn link(to: &str) -> ManifestLink {
        ManifestLink {
            to: to.into(),
            kind: LinkType::DependsOn,
            what: "x".into(),
            docs: vec![],
        }
    }

    fn setup(links: &[&str]) -> (tempfile::TempDir, Vec<Project>) {
        let data = tempfile::tempdir().unwrap();
        (
            data,
            vec![local("web", links.iter().map(|l| link(l)).collect(), None)],
        )
    }

    const MANIFEST: &str = "schema = 1\nvisibility = \"public\"\norg = \"someone-else\"\n[[trackers]]\npath = \"docs/OWNER_ACTIONS.md\"\nkind = \"owner\"\n";

    fn full_fake() -> Fake {
        let f = Fake::new();
        f.repo("acme/api", "private");
        f.file("acme/api", ".agentic/project.toml", MANIFEST);
        f.file("acme/api", "ROADMAP.md", "# Plan\n- [x] one\n- [ ] two\n");
        f.file(
            "acme/api",
            "docs/OWNER_ACTIONS.md",
            "- [ ] Q9 sign the contract\n",
        );
        f
    }

    #[test]
    fn off_by_default_and_gh_is_never_started() {
        let f = full_fake();
        let (data, locals) = setup(&["acme/api"]);
        let cache = Cache::default();
        // no org opted in
        assert!(is_empty(&read_enabled(
            data.path(),
            &locals,
            true,
            &f.opts(),
            &cache
        )));
        // opted in but "GitHub PRs" is off
        set_org(data.path(), "acme", true).unwrap();
        assert!(is_empty(&read_enabled(
            data.path(),
            &locals,
            false,
            &f.opts(),
            &cache
        )));
        assert!(f.calls().is_empty(), "{:?}", f.calls());
    }

    #[test]
    fn opted_in_org_reads_manifest_and_trackers_with_fixed_arguments() {
        let f = full_fake();
        let (data, locals) = setup(&["acme/api"]);
        set_org(data.path(), "acme", true).unwrap();
        let r = read_enabled(data.path(), &locals, true, &f.opts(), &Cache::default());
        assert!(r.skipped.is_empty() && r.unreadable.is_empty(), "{r:?}");
        let p = &r.projects[0];
        assert_eq!(
            (p.path.as_str(), p.name.as_str(), p.remote_only, p.git),
            ("remote:acme/api", "api", true, false)
        );
        assert_eq!(p.remote.as_deref(), Some("https://github.com/acme/api"));
        assert_eq!(
            p.counts,
            Counts {
                done: 1,
                partial: 0,
                todo: 1,
                blocked: 0
            }
        );
        assert_eq!(p.tracked.len(), 1);
        assert!(p.sources.contains(&"docs/OWNER_ACTIONS.md".to_string()));
        assert!(
            p.branches.is_empty()
                && p.worktree_detail.is_empty()
                && p.code_todos.is_empty()
                && p.worktrees == 0
        );
        // private per gh, whatever the file says; the org is where it lives
        assert_eq!(links::visibility_of(p), Visibility::Private);
        assert!(!crate::org::is_public(p));
        assert_eq!(links::org_of(p), "acme");
        // every call is `api --method GET repos/acme/api...`, nothing else
        let calls = f.calls();
        assert_eq!(calls[0], "api --method GET repos/acme/api --jq .visibility");
        assert!(
            calls
                .iter()
                .all(|c| c.starts_with("api --method GET repos/acme/api")),
            "{calls:?}"
        );
        assert!(calls
            .iter()
            .any(|c| c.ends_with("/contents/.agentic/project.toml")));
        // the link now resolves to the remote project
        let mut all = locals.clone();
        all.extend(r.projects.clone());
        let report = links::build(&all);
        assert_eq!(report.links[0].to_path.as_deref(), Some("remote:acme/api"));
    }

    #[test]
    fn only_a_clear_public_answer_is_public() {
        for (answer, want) in [
            // the fake's manifest says public, which cannot open a repository gh will not confirm
            ("PUBLIC", Visibility::Public),
            ("PRIVATE", Visibility::Private),
            ("INTERNAL", Visibility::Internal),
            ("null", Visibility::Unknown),
            ("", Visibility::Unknown),
        ] {
            let f = full_fake();
            f.repo("acme/api", answer);
            let (data, locals) = setup(&["acme/api"]);
            set_org(data.path(), "acme", true).unwrap();
            let r = read_enabled(data.path(), &locals, true, &f.opts(), &Cache::default());
            assert_eq!(links::visibility_of(&r.projects[0]), want, "{answer}");
            assert_eq!(
                crate::org::is_public(&r.projects[0]),
                want == Visibility::Public
            );
        }
    }

    #[test]
    fn the_cap_on_repositories_and_the_other_orgs_rule() {
        let f = Fake::new();
        for n in ["a", "b", "c"] {
            f.repo(&format!("acme/{n}"), "private");
            f.file(&format!("acme/{n}"), "ROADMAP.md", "- [ ] item\n");
        }
        f.repo("other/x", "public");
        f.file("other/x", "ROADMAP.md", "- [ ] item\n");
        let (data, locals) = setup(&["acme/a", "acme/b", "acme/c", "other/x"]);
        set_org(data.path(), "acme", true).unwrap();
        let opts = Options {
            max_repos: 2,
            ..f.opts()
        };
        let r = read_enabled(data.path(), &locals, true, &opts, &Cache::default());
        assert_eq!(r.projects.len(), 2);
        assert_eq!(r.skipped, vec!["acme/c".to_string()]);
        assert!(
            f.calls()
                .iter()
                .all(|c| !c.contains("acme/c") && !c.contains("other/x")),
            "{:?}",
            f.calls()
        );
    }

    #[test]
    fn a_file_over_the_size_limit_is_skipped_and_a_folder_is_not_a_tracker() {
        let f = Fake::new();
        f.repo("acme/api", "private");
        f.file(
            "acme/api",
            "ROADMAP.md",
            &format!("- [ ] big\n{}", "x".repeat(300)),
        );
        f.file("acme/api", "BACKLOG.md", "- [ ] small\n");
        f.raw("acme/api", "TODO.md", r#"[{"type":"file","name":"x"}]"#);
        let (data, locals) = setup(&["acme/api"]);
        set_org(data.path(), "acme", true).unwrap();
        let opts = Options {
            max_file_bytes: 100,
            ..f.opts()
        };
        let r = read_enabled(data.path(), &locals, true, &opts, &Cache::default());
        let p = &r.projects[0];
        assert_eq!(p.sources, vec!["BACKLOG.md".to_string()]);
        assert_eq!(p.items.len(), 1);
        // the size is judged from the answer's own size field too, so a lying content field does not get past it
        assert!(matches!(
            decode_contents(
                r#"{"type":"file","encoding":"base64","size":999999,"content":"eA=="}"#,
                100
            ),
            Fetched::TooBig
        ));
        assert!(matches!(
            decode_contents(
                r#"{"type":"file","encoding":"base64","size":1,"content":"!!"}"#,
                100
            ),
            Fetched::Failed
        ));
    }

    #[test]
    fn bad_owner_name_and_path_never_reach_gh() {
        for ok in ["acme/api", "a/b.c", "A-1/x_y-z"] {
            assert!(split_repo(ok).is_some(), "{ok}");
        }
        for bad in [
            "",
            "acme",
            "acme/",
            "/api",
            "acme/..",
            "acme/.",
            "../api",
            "acme/a/b",
            "-x/api",
            "acme/-x",
            "ac me/api",
            "acme/a?b",
            "acme/a#1",
            "acme/a%2f",
            "acme/api;ls",
            "ac_me/api",
            &"a".repeat(40),
        ] {
            assert!(split_repo(bad).is_none(), "{bad}");
        }
        for ok in [
            ".agentic/project.toml",
            "ROADMAP.md",
            "docs/specs/ROADMAP.md",
        ] {
            assert!(allowed_path(ok), "{ok}");
        }
        for bad in [
            "",
            "../ROADMAP.md",
            "/etc/passwd",
            "docs/../../x.md",
            "a//b.md",
            "./ROADMAP.md",
            "ROADMAP.md?ref=x",
            "ROADMAP.md#x",
            "a%2e%2e/b.md",
            "docs\\x.md",
            ".git/x.md",
            ".agentic/other.toml",
            "x.txt",
            "a b.md",
            "x.md\n",
            "docs/.hidden/x.md",
        ] {
            assert!(!allowed_path(bad), "{bad:?}");
        }
        // a hostile manifest in a remote repository names bad trackers; they are dropped before any call
        let f = Fake::new();
        f.repo("acme/api", "private");
        let m = "schema = 1\n[[trackers]]\npath = \".hidden/x.md\"\nkind = \"owner\"\n[[trackers]]\npath = \"a b%2e.md\"\nkind = \"owner\"\n[[trackers]]\npath = \"docs/good.md\"\nkind = \"owner\"\n";
        f.file("acme/api", ".agentic/project.toml", m);
        let (data, locals) = setup(&["acme/api", "acme/.."]);
        set_org(data.path(), "acme", true).unwrap();
        let _ = read_enabled(data.path(), &locals, true, &f.opts(), &Cache::default());
        let calls = f.calls();
        assert!(calls.len() > 3, "{calls:?}");
        assert!(
            calls.iter().all(|c| c.contains("repos/acme/api")
                && !c.contains("..")
                && !c.contains('?')
                && !c.contains(".hidden")
                && !c.contains('%')),
            "{calls:?}"
        );
        assert!(
            calls.iter().any(|c| c.ends_with("docs/good.md")),
            "{calls:?}"
        );
        // org names are checked on the way in
        assert!(
            set_org(data.path(), "../x", true).is_err()
                && set_org(data.path(), "Local", true).is_err()
        );
        assert_eq!(enabled_orgs(data.path()), vec!["acme".to_string()]);
    }

    #[test]
    fn failure_and_timeout_leave_a_placeholder() {
        let f = full_fake();
        f.repo("acme/slow", "private");
        f.file("acme/slow", "ROADMAP.md", "- [ ] item\n");
        f.slow("acme/slow");
        let (data, locals) = setup(&["acme/slow", "acme/gone", "acme/api"]);
        set_org(data.path(), "acme", true).unwrap();
        let opts = Options {
            timeout_secs: 1,
            ..f.opts()
        };
        let r = read_enabled(data.path(), &locals, true, &opts, &Cache::default());
        assert_eq!(r.projects.len(), 1, "{r:?}");
        assert_eq!(r.projects[0].path, "remote:acme/api");
        assert_eq!(r.unreadable.len(), 2);
        // the placeholder is still in the link report, with no items
        let mut all = locals.clone();
        all.extend(r.projects.clone());
        let report = links::build(&all);
        let gone = report.links.iter().find(|l| l.to == "acme/gone").unwrap();
        assert!(gone.to_path.is_none());
        // no gh at all is the same
        let none = Options {
            gh: Some(PathBuf::from("/nonexistent/gh")),
            ..f.opts()
        };
        let r = read_enabled(data.path(), &locals, true, &none, &Cache::default());
        assert!(r.projects.is_empty() && r.unreadable.len() == 3);
    }

    #[test]
    fn a_budget_that_runs_out_mid_repository_reports_it_as_skipped_and_is_not_cached() {
        let f = full_fake();
        f.repo("acme/slow", "private");
        f.slow("acme/slow");
        let (data, locals) = setup(&["acme/slow"]);
        set_org(data.path(), "acme", true).unwrap();
        let opts = Options {
            budget_secs: 1,
            timeout_secs: 2,
            ..f.opts()
        };
        let cache = Cache::default();
        let r = read_enabled(data.path(), &locals, true, &opts, &cache);
        assert_eq!(r.skipped, vec!["acme/slow".to_string()], "{r:?}");
        assert!(r.unreadable.is_empty() && r.projects.is_empty());
        assert!(cache.get("acme/slow").is_none(), "not remembered");
    }

    #[test]
    fn results_are_cached_and_a_cache_can_be_cleared() {
        let f = full_fake();
        let (data, locals) = setup(&["acme/api"]);
        set_org(data.path(), "acme", true).unwrap();
        let cache = Cache::default();
        let a = read_enabled(data.path(), &locals, true, &f.opts(), &cache);
        let n = f.calls().len();
        let b = read_enabled(data.path(), &locals, true, &f.opts(), &cache);
        assert_eq!(f.calls().len(), n, "the second scan asked nothing");
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        cache.clear();
        read_enabled(data.path(), &locals, true, &f.opts(), &cache);
        assert!(f.calls().len() > n);
    }

    #[test]
    fn remote_projects_are_not_candidates_themselves_and_turning_off_stops_reads() {
        let f = full_fake();
        let (data, locals) = setup(&["acme/api"]);
        set_org(data.path(), "acme", true).unwrap();
        let cache = Cache::default();
        let r = read_enabled(data.path(), &locals, true, &f.opts(), &cache);
        let mut again = locals.clone();
        again.extend(r.projects);
        let n = f.calls().len();
        let r2 = read_enabled(data.path(), &again, true, &f.opts(), &cache);
        assert_eq!(r2.projects.len(), 1);
        assert_eq!(f.calls().len(), n);
        set_org(data.path(), "acme", false).unwrap();
        assert!(is_empty(&read_enabled(
            data.path(),
            &again,
            true,
            &f.opts(),
            &cache
        )));
    }

    #[test]
    fn base64_round_trips_with_line_breaks() {
        let text = "héllo wörld\n".repeat(20);
        let enc = b64(text.as_bytes()).replace("\\n", "\n");
        assert_eq!(base64_decode(&enc).unwrap(), text.as_bytes());
        assert!(base64_decode("a$b").is_none());
    }
}
