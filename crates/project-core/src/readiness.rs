//! "Is this project ready?" (docs/specs/guided-start.md, sections 3 and 6): one list of what a project should have before new work
//! starts, for a new project and for one under way. Read-only: files, two `git` queries, and what Guardrails already asked GitHub.
//!
//! Every need is met, missing or not checked. Finding a file shows that it is there, never that what it says is right, and
//! what could not be read is "not checked", which never counts as met. The questions are in `readiness.json`, which the window reads too.

use crate::decisions::LogKind;
use crate::guardrails::Guardrails;
use crate::links::visibility_of;
use crate::manifest::{resolve_inside, Visibility};
use crate::toolchain::{self, Availability};
use crate::visibility::github_repo;
use crate::{git, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

const MAX_BYTES: u64 = 600_000;
/// Entries of one folder that are looked at.
const MAX_ENTRIES: usize = 2000;
const MAX_WORKFLOWS: usize = 50;
const WORKFLOWS: &str = ".github/workflows";
/// Names a design document has, in the root or in `docs`, in any letter case.
const DESIGNS: [&str; 4] = ["design.md", "prd.md", "spec.md", "product.md"];
/// The files secrets are usually kept in.
const SECRET_FILES: [&str; 3] = [".env", ".env.local", ".env.production"];
const OTHER_RULES: [&str; 4] = [
    "CLAUDE.md",
    "GEMINI.md",
    ".cursorrules",
    ".github/copilot-instructions.md",
];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NeedState {
    Met,
    Missing,
    NotChecked,
}
use NeedState::{Met, Missing, NotChecked};

/// One need and what was found.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    /// As in `readiness.json`.
    pub id: String,
    pub state: NeedState,
    /// In fixed words.
    pub detail: String,
    /// File, tool and language names. As private as an item's text.
    pub found: Vec<String>,
}

type Said = (NeedState, String, Vec<String>);

fn said(state: NeedState, detail: &str) -> Said {
    (state, detail.into(), vec![])
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The list for a checked-out project, in the order of `readiness.json`; empty for one that is not. Without `guard`, what only
/// GitHub knows is not checked. What only a repository on GitHub can have is left out for any other.
pub fn read(p: &Project, guard: Option<&Guardrails>) -> Vec<Need> {
    if p.remote_only {
        return vec![];
    }
    let root = Path::new(&p.path);
    let on_github = p.remote.as_deref().and_then(github_repo).is_some();
    let mut out: Vec<Need> = vec![];
    let mut add = |id: &str, (state, detail, found): Said| {
        out.push(Need {
            id: id.into(),
            state,
            detail,
            found,
        })
    };
    add("purpose", purpose(root));
    add("success", success(p));
    add("kind", kind(root));
    add("tools", tools(root));
    add("data", said(NotChecked, "Nobody was asked yet"));
    add("secrets", secrets(root, p.git));
    add("agentRules", agent_rules(root));
    add("tests", pull_tests(root));
    if on_github {
        add("protected", protected(guard));
    }
    add("risks", logged(p, LogKind::Risk));
    add("decisions", logged(p, LogKind::Decision));
    if on_github {
        add("reviewers", reviewers(root));
        add("alerts", alerts(guard));
    }
    add("licence", licence(root, p));
    add(
        "leadPrompt",
        match &p.lead_prompt {
            Some(f) => (Met, "Found".into(), vec![f.clone()]),
            None => said(Missing, "None was found"),
        },
    );
    out
}

/// The files the list is read from, so that a scan notices when one changes.
pub(crate) fn watched_files(root: &Path) -> Vec<String> {
    let mut files = design_files(root);
    files.extend(workflow_files(root));
    files.extend(
        [".gitignore", "AGENTS.md"]
            .into_iter()
            .chain(OTHER_RULES)
            .chain(CODEOWNERS)
            .map(String::from),
    );
    files.extend(licence_files(root));
    files
}

/// Names in one folder of the project, sorted. A folder that a link leads out of the project is not looked at.
fn names(root: &Path, dir: &str) -> Vec<String> {
    let at = root.join(dir);
    let inside = match (std::fs::canonicalize(root), std::fs::canonicalize(&at)) {
        (Ok(base), Ok(real)) => real.starts_with(base),
        _ => false,
    };
    if !inside {
        return vec![];
    }
    let mut all: Vec<String> = std::fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_ENTRIES)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    all.sort();
    all
}

/// The text of a file inside the project. `None` when it is absent, too long or not text.
fn text(root: &Path, rel: &str) -> Option<String> {
    let full = resolve_inside(root, rel)?;
    if std::fs::metadata(&full).ok()?.len() > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(full).ok()
}

fn design_files(root: &Path) -> Vec<String> {
    let mut out = vec![];
    for dir in ["", "docs"] {
        for n in names(root, dir) {
            if DESIGNS.contains(&n.to_lowercase().as_str()) {
                out.push(if dir.is_empty() {
                    n
                } else {
                    format!("{dir}/{n}")
                });
            }
        }
    }
    out
}

/// The headings of a Markdown text in lower case, without those inside code blocks.
fn headings(md: &str) -> Vec<String> {
    let mut fence: Option<&str> = None;
    let mut out = vec![];
    for line in md.lines() {
        let t = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
        match (fence, mark) {
            (Some(open), Some(m)) if open == m => fence = None,
            (None, Some(m)) => fence = Some(m),
            (None, None) if line.starts_with('#') => out.push(t.to_lowercase()),
            _ => {}
        }
    }
    out
}

/// What the headings of a design document do not cover, in fixed words.
fn uncovered(md: &str) -> Vec<&'static str> {
    static R: OnceLock<[Regex; 3]> = OnceLock::new();
    let [not, purpose, who] = R.get_or_init(|| {
        [
            r"\bnon[- ]?goals?\b|\bout of scope\b|\bnot in scope\b|\b(will|does|do|would) not\b|\bwon['’]t\b|\bdoesn['’]t\b|\bnot do(ing)?\b|\blimits\b",
            r"\bgoals?\b|\bpurpose\b|\bwhat (it is|it's|it does|this is)\b|\bwhy\b|\boverview\b|\bproblem\b|\bvision\b|\bsummary\b|\babout\b|\bintroduction\b",
            r"\bwho\b|\busers?\b|\baudience\b|\bcustomers?\b|\bpersonas?\b",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let all = headings(md);
    // "Non-goals" alone does not say what the goals are
    let rest: Vec<String> = all
        .iter()
        .map(|h| not.replace_all(h, " ").into_owned())
        .collect();
    let mut out = vec![];
    if !rest.iter().any(|h| purpose.is_match(h)) {
        out.push("what it is for");
    }
    if !rest.iter().any(|h| who.is_match(h)) {
        out.push("who uses it");
    }
    if !all.iter().any(|h| not.is_match(h)) {
        out.push("what it will not do");
    }
    out
}

fn purpose(root: &Path) -> Said {
    let files = design_files(root);
    let best = files
        .iter()
        .filter_map(|f| Some((uncovered(&text(root, f)?), f)))
        .min_by_key(|(gaps, _)| gaps.len());
    match best {
        None if files.is_empty() => said(Missing, "No design document was found"),
        None => (
            NotChecked,
            "The design document could not be read".into(),
            files,
        ),
        Some((gaps, f)) if gaps.is_empty() => (
            Met,
            "The design document has a heading for each part".into(),
            vec![f.clone()],
        ),
        Some((gaps, f)) => (
            Missing,
            format!(
                "The design document has no heading on {}",
                gaps.join(", or on ")
            ),
            vec![f.clone()],
        ),
    }
}

fn success(p: &Project) -> Said {
    let all = p.goals.list.len();
    let open = p.goals.list.iter().filter(|g| g.check.is_none()).count();
    match (all, open) {
        (0, _) => said(Missing, "No goals were found"),
        (_, 0) => (
            Met,
            format!("{} with a success check", plural(all, "goal", "goals")),
            vec![],
        ),
        _ => (
            Missing,
            format!(
                "{open} of {} {} no success check",
                plural(all, "goal", "goals"),
                if open == 1 { "has" } else { "have" }
            ),
            vec![],
        ),
    }
}

fn kind(root: &Path) -> Said {
    let found = toolchain::languages(root);
    if found.is_empty() {
        return said(NotChecked, "Nobody was asked yet");
    }
    let detail = "The files show the language, but nobody was asked yet";
    (NotChecked, detail.into(), found)
}

fn tools(root: &Path) -> Said {
    let (listed, whole) = toolchain::declared_status(root);
    let of = |s: Availability| -> Vec<String> {
        listed
            .iter()
            .filter(|(_, x)| *x == s)
            .map(|(n, _)| n.clone())
            .collect()
    };
    let (gone, unsure) = (of(Availability::Missing), of(Availability::Unknown));
    if !gone.is_empty() {
        let detail = format!(
            "{} not found on this computer",
            plural(gone.len(), "listed tool was", "listed tools were")
        );
        return (Missing, detail, gone);
    }
    if !whole {
        return said(NotChecked, "The list of tools could not be read in full");
    }
    if listed.is_empty() {
        return said(
            NotChecked,
            "None are listed, and nobody was asked yet whether it needs any",
        );
    }
    if !unsure.is_empty() {
        let detail = "It cannot be told whether every listed tool is installed";
        return (NotChecked, detail.into(), unsure);
    }
    let detail = format!(
        "{} listed, and found on this computer",
        plural(listed.len(), "tool", "tools")
    );
    (Met, detail, of(Availability::Found))
}

/// Of `files`, those that a `.gitignore` in the repository covers. A personal ignore file protects nobody else.
fn ignored(root: &Path, files: &[&str]) -> Result<Vec<String>, String> {
    let mut args = vec!["check-ignore", "-v", "--no-index", "--"];
    args.extend(files);
    // it fails without a word when it ignores none of them
    let out = match git::run(root, &args) {
        Err(why) if why.is_empty() => return Ok(vec![]),
        other => other?,
    };
    Ok(out
        .lines()
        .filter_map(|l| {
            let (rule, file) = l.split_once('\t')?;
            let mut parts = rule.splitn(3, ':');
            let (from, _, pattern) = (parts.next()?, parts.next()?, parts.next()?);
            (from == ".gitignore" && !pattern.starts_with('!')).then(|| file.to_string())
        })
        .collect())
}

fn secrets(root: &Path, is_git: bool) -> Said {
    if !is_git {
        return said(NotChecked, "There is no Git here");
    }
    let mut args = vec!["ls-files", "--"];
    args.extend(SECRET_FILES);
    let (Ok(kept), Ok(safe)) = (git::run(root, &args), ignored(root, &SECRET_FILES)) else {
        return said(NotChecked, "Git could not say");
    };
    let kept: Vec<String> = kept.lines().map(String::from).collect();
    if !kept.is_empty() {
        let detail = "A file that usually holds secrets is in the repository";
        return (Missing, detail.into(), kept);
    }
    if safe.len() < SECRET_FILES.len() {
        let detail = ".gitignore does not cover the files that usually hold secrets";
        return said(Missing, detail);
    }
    said(
        NotChecked,
        ".gitignore covers the usual files, but nobody was asked yet where secrets are kept",
    )
}

fn agent_rules(root: &Path) -> Said {
    let written = |f: &str| resolve_inside(root, f).is_some_and(|_| !blank(root, f));
    if written("AGENTS.md") {
        return said(Met, "Found AGENTS.md");
    }
    if OTHER_RULES.into_iter().any(written) {
        let detail = "There are rules for one AI tool, but no AGENTS.md, which most tools read";
        return said(Missing, detail);
    }
    said(Missing, "No AGENTS.md was found")
}

/// It could be read and holds nothing.
fn blank(root: &Path, rel: &str) -> bool {
    text(root, rel).is_some_and(|t| t.trim().is_empty())
}

fn workflow_files(root: &Path) -> Vec<String> {
    names(root, WORKFLOWS)
        .into_iter()
        .filter(|n| n.ends_with(".yml") || n.ends_with(".yaml"))
        .take(MAX_WORKFLOWS)
        .map(|n| format!("{WORKFLOWS}/{n}"))
        .collect()
}

/// Whether a workflow runs on pull requests, and whether its jobs mention tests. Told from its lines: nothing is run.
fn workflow(yaml: &str) -> (bool, bool) {
    static R: OnceLock<[Regex; 3]> = OnceLock::new();
    let [on, pull, test] = R.get_or_init(|| {
        [
            r#"^["']?on["']?\s*:"#,
            r"\bpull_request\b",
            r"(?i)\b(tests?|pytest|vitest|jest|rspec|phpunit|tox|nox|playwright|cypress|ctest|unittest)\b",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let (mut in_on, mut pulls, mut tests) = (false, false, false);
    for line in yaml.lines() {
        let line = if line.trim_start().starts_with('#') {
            ""
        } else {
            line.split(" #").next().unwrap_or("")
        };
        if line.trim().is_empty() {
            continue;
        }
        // a list may stand at the same depth as the key it belongs to
        if !line.starts_with([' ', '\t', '-']) {
            in_on = on.is_match(line);
        }
        if in_on {
            pulls |= pull.is_match(line);
        } else {
            tests |= test.is_match(line);
        }
    }
    (pulls, tests)
}

fn pull_tests(root: &Path) -> Said {
    let files = workflow_files(root);
    let read: Vec<(&String, (bool, bool))> = files
        .iter()
        .filter_map(|f| Some((f, workflow(&text(root, f)?))))
        .collect();
    let pick = |want: (bool, bool)| -> Vec<String> {
        read.iter()
            .filter(|(_, x)| *x == want)
            .map(|(f, _)| (*f).clone())
            .collect()
    };
    let (both, only_pulls) = (pick((true, true)), pick((true, false)));
    if !both.is_empty() {
        return (
            Met,
            "A workflow for pull requests mentions tests".into(),
            both,
        );
    }
    if !only_pulls.is_empty() {
        let detail =
            "A workflow runs on pull requests, but it cannot be told whether it runs tests";
        return (NotChecked, detail.into(), only_pulls);
    }
    if read.len() < files.len() {
        return (NotChecked, "A workflow could not be read".into(), files);
    }
    if files.is_empty() && resolve_inside(root, ".gitlab-ci.yml").is_some() {
        return said(NotChecked, "Only GitHub workflows are read");
    }
    said(Missing, "No workflow runs on pull requests")
}

/// Guardrails' answers to some of its questions, and whether all are there.
fn guard_says(guard: Option<&Guardrails>, ids: &[&str]) -> (Vec<&'static str>, bool) {
    let states: Vec<&'static str> = guard
        .into_iter()
        .flat_map(|g| &g.answers)
        .filter(|a| ids.contains(&a.id))
        .map(|a| a.state)
        .collect();
    let whole = states.len() == ids.len();
    (states, whole)
}

const UNASKED: &str = "GitHub was not asked, or did not say";

fn protected(guard: Option<&Guardrails>) -> Said {
    match guard_says(guard, &["protected"]).0.first() {
        Some(&"yes") => said(Met, "GitHub says so"),
        Some(&"no") => said(Missing, "GitHub says it is not"),
        _ => said(NotChecked, UNASKED),
    }
}

fn alerts(guard: Option<&Guardrails>) -> Said {
    let ids = ["secretScanning", "pushProtection", "dependencyAlerts"];
    let (states, whole) = guard_says(guard, &ids);
    let off = states.iter().filter(|s| **s == "no").count();
    if off > 0 {
        let detail = format!(
            "{off} of {} {} off",
            plural(ids.len(), "setting", "settings"),
            if off == 1 { "is" } else { "are" }
        );
        return (Missing, detail, vec![]);
    }
    if whole && states.iter().all(|s| *s == "yes") {
        return said(Met, "GitHub says so");
    }
    said(NotChecked, UNASKED)
}

fn logged(p: &Project, kind: LogKind) -> Said {
    match p.log.iter().filter(|e| e.kind == kind).count() {
        0 => said(Missing, "None were found"),
        n => (Met, format!("{n} written down"), vec![]),
    }
}

/// Where GitHub looks for it, in its order.
const CODEOWNERS: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];

fn reviewers(root: &Path) -> Said {
    // only the first one that exists counts
    let Some(file) = CODEOWNERS
        .into_iter()
        .find(|f| resolve_inside(root, f).is_some())
    else {
        return said(Missing, "No CODEOWNERS file was found");
    };
    let Some(t) = text(root, file) else {
        return said(NotChecked, "The CODEOWNERS file could not be read");
    };
    let rule = |l: &str| !l.trim().is_empty() && !l.trim_start().starts_with('#');
    if t.lines().any(rule) {
        said(Met, "Found a CODEOWNERS file")
    } else {
        said(Missing, "The CODEOWNERS file names nobody")
    }
}

fn licence_files(root: &Path) -> Vec<String> {
    let named = |n: &String| {
        let n = n.to_lowercase();
        ["license", "licence", "copying"]
            .iter()
            .any(|w| n == *w || n.starts_with(&format!("{w}.")) || n.starts_with(&format!("{w}-")))
    };
    names(root, "")
        .into_iter()
        .filter(|n| named(n) && resolve_inside(root, n).is_some())
        .collect()
}

fn licence(root: &Path, p: &Project) -> Said {
    let files = licence_files(root);
    match (visibility_of(p), files.is_empty()) {
        (Visibility::Unknown, _) => (
            NotChecked,
            "It is not known whether it is public".into(),
            files,
        ),
        (Visibility::Public, true) => said(Missing, "It is public and has no licence file"),
        (Visibility::Public, false) => (Met, "It is public, with a licence file".into(), files),
        _ => (Met, "It is not public, so a licence can wait".into(), files),
    }
}

#[cfg(test)]
#[path = "readiness_tests.rs"]
mod tests;
