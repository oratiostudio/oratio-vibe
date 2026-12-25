//! "Is this project ready?" (docs/specs/guided-start.md, sections 3 and 6): one list of what a project should have before new work
//! starts, for a new project and for one under way. Read-only: files, two `git` queries, what Guardrails already asked GitHub, and what the
//! owner answered in the survey ([`crate::survey`]).
//!
//! Every need is met, missing, not checked, or set aside: a recommended one by the owner, tests
//! where the owner said that the project holds only documents. Finding a file shows that it is there, never that what it says is right, and
//! what could not be read is "not checked", which never counts as met. The questions are in `readiness.json`, which the window reads too.

use crate::decisions::LogKind;
use crate::guardrails::Guardrails;
use crate::links::visibility_of;
use crate::manifest::{resolve_inside, ManifestState, Visibility};
use crate::survey::Survey;
use crate::toolchain::{self, Availability};
use crate::visibility::github_repo;
use crate::{decisions, git, goals, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

const MAX_BYTES: u64 = 600_000;
/// Entries of one folder that are looked at.
const MAX_ENTRIES: usize = 5000;
const MAX_WORKFLOWS: usize = 50;
/// Names given for one need.
const MAX_FOUND: usize = 5;
const WORKFLOWS: &str = ".github/workflows";
/// Names a design document has, in the root or in `docs`, in any letter case.
const DESIGNS: [&str; 4] = ["design.md", "prd.md", "spec.md", "product.md"];
/// The files secrets are usually kept in.
const SECRET_FILES: [&str; 3] = [".env", ".env.local", ".env.production"];
pub(crate) const OTHER_RULES: [&str; 4] = [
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
    /// The owner said why it is not needed, or it does not fit the kind of project they said it is.
    SetAside,
}
use NeedState::{Met, Missing, NotChecked, SetAside};

/// One need and what was found.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    /// As in `readiness.json`.
    pub id: String,
    pub state: NeedState,
    /// In fixed words.
    pub detail: String,
    /// File, tool and language names, and what the owner answered. As private as an item's text.
    pub found: Vec<String>,
    /// Questions of the survey about it that have no answer the app can use.
    #[serde(default)]
    pub asks: Vec<String>,
    /// Set when something the owner said changed this need: what it would be without. That is all a withheld repository may tell.
    #[serde(default)]
    pub without: Option<Without>,
}

/// A need as it is when nothing was answered or set aside.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Without {
    pub state: NeedState,
    pub detail: String,
}

/// The list as it is with nothing answered and nothing set aside, and without names. So neither a state, a sentence nor a missing need
/// tells what the owner said, or that they said anything.
pub(crate) fn hide_answers(needs: &mut Vec<Need>) {
    needs.retain(|n| !BY_ANSWER.contains(&n.id.as_str()));
    for n in needs {
        n.found.clear();
        n.asks = crate::survey::questions_about(&n.id);
        if let Some(w) = n.without.take() {
            (n.state, n.detail) = (w.state, w.detail);
        }
    }
}

/// Asked for only after a certain answer.
const BY_ANSWER: [&str; 2] = ["dataCare", "dataAccess"];

#[derive(Deserialize)]
struct Asked {
    id: String,
    required: bool,
    ask: String,
}

fn asked(id: &str) -> Option<&'static Asked> {
    static ALL: OnceLock<Vec<Asked>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("readiness.json")).expect("fixed text"))
        .iter()
        .find(|q| q.id == id)
}

/// The question of a need.
pub(crate) fn ask_of(id: &str) -> Option<&'static str> {
    asked(id).map(|q| q.ask.as_str())
}

/// Required needs stay on.
pub(crate) fn can_set_aside(id: &str) -> bool {
    asked(id).is_some_and(|q| !q.required)
}

/// The required needs that hold back new items, as question and state. Whether the default branch is protected is only known once GitHub was
/// asked, so not having asked does not hold anything back.
pub fn holding(needs: &[Need]) -> Vec<String> {
    let state = |n: &Need| match n.state {
        Missing => Some("missing"),
        NotChecked if n.id != "protected" => Some("not checked"),
        _ => None,
    };
    needs
        .iter()
        .filter(|n| !can_set_aside(&n.id))
        .filter_map(|n| {
            Some(format!(
                "{} ({})",
                ask_of(&n.id).unwrap_or(&n.id),
                state(n)?
            ))
        })
        .collect()
}

type Said = (NeedState, String, Vec<String>);

fn said(state: NeedState, detail: &str) -> Said {
    (state, detail.into(), vec![])
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The list for a checked-out project, in the order of `readiness.json`; empty for one that is not. Without `guard`, what only
/// GitHub knows is not checked; without `survey`, the saved answers could not be read. What only a repository on GitHub can have is left out for any other.
pub fn read(p: &Project, guard: Option<&Guardrails>, survey: Option<&Survey>) -> Vec<Need> {
    if p.remote_only {
        return vec![];
    }
    let root = Path::new(&p.path);
    let on_github = p.remote.as_deref().and_then(github_repo).is_some();
    let mut out: Vec<Need> = vec![];
    let nothing = Survey::default();
    let mut add = |id: &str, look: &dyn Fn(Option<&Survey>) -> Said| {
        let (mut state, mut detail, mut found) = look(survey);
        let mut without = None;
        // looked at a second time only where something was said
        if survey.is_none_or(|s| !s.said(id).0.is_empty()) {
            let (state, detail, _) = look(Some(&nothing));
            without = Some(Without { state, detail });
        }
        let aside = survey.and_then(|s| s.aside.get(id));
        if let Some(a) = aside.filter(|_| state != Met && can_set_aside(id)) {
            without = Some(Without { state, detail });
            (state, detail, found) = (SetAside, "You set this aside".into(), vec![a.why.clone()]);
        }
        if id == "tests" && state != Met && survey.is_some_and(Survey::only_documents) {
            without = Some(Without { state, detail });
            let why = "Not needed: you said it holds documents, no app";
            (state, detail, found) = (SetAside, why.into(), vec![]);
        }
        out.push(Need {
            id: id.into(),
            asks: match survey {
                Some(s) => s.open(id),
                None => crate::survey::questions_about(id),
            },
            without: without.filter(|w| (w.state, &w.detail) != (state, &detail)),
            state,
            detail,
            found,
        })
    };
    add("purpose", &|_| purpose(root));
    add("success", &|_| success(root));
    add("kind", &|s| kind(root, s));
    add("tools", &|s| tools(root, s));
    add("data", &|s| answered(s, "data"));
    for id in BY_ANSWER {
        if survey.is_some_and(|s| s.asks(id)) {
            add(id, &|s| answered(s, id));
        }
    }
    add("secrets", &|s| secrets(root, p.git, s));
    add("agentRules", &|_| agent_rules(root));
    add("tests", &|_| pull_tests(root));
    if on_github {
        add("protected", &|_| protected(guard));
    }
    add("risks", &|_| logged(root, p, LogKind::Risk));
    add("decisions", &|_| logged(root, p, LogKind::Decision));
    if on_github {
        add("reviewers", &|_| reviewers(root));
        add("alerts", &|_| alerts(guard));
    }
    add("licence", &|_| licence(root, p));
    add("leadPrompt", &|_| match &p.lead_prompt {
        Some(f) => (Met, "Found".into(), vec![f.clone()]),
        None => said(Missing, "None was found"),
    });
    out
}

/// The files the list is read from, so that a scan notices when one changes.
pub(crate) fn watched_files(root: &Path) -> Vec<String> {
    let mut files = design_files(root).0;
    files.extend(workflow_files(root).0);
    files.extend(
        [".gitignore", "AGENTS.md"]
            .into_iter()
            .chain(OTHER_RULES)
            .chain(CODEOWNERS)
            .map(String::from),
    );
    files.extend(licence_files(root).0);
    files
}

const UNLISTED: &str = "A folder could not be read in full";

/// Names in one folder of the project, sorted, and whether that is all of them. A folder that a link leads out of the project
/// is not looked at.
fn names(root: &Path, dir: &str) -> (Vec<String>, bool) {
    let at = root.join(dir);
    let inside = match (std::fs::canonicalize(root), std::fs::canonicalize(&at)) {
        (Ok(base), Ok(real)) => real.starts_with(base) && real.is_dir(),
        _ => false,
    };
    if !inside {
        return (vec![], true);
    }
    let Ok(entries) = std::fs::read_dir(at) else {
        return (vec![], false);
    };
    let (mut all, mut whole) = (vec![], true);
    for (n, e) in entries.enumerate() {
        match e {
            Ok(e) if n < MAX_ENTRIES => all.extend(e.file_name().into_string().ok()),
            _ => {
                whole = false;
                break;
            }
        }
    }
    all.sort();
    (all, whole)
}

/// The text of a file inside the project. `None` when it is absent, too long or not text.
fn text(root: &Path, rel: &str) -> Option<String> {
    let full = resolve_inside(root, rel)?;
    if std::fs::metadata(&full).ok()?.len() > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(full).ok()
}

pub(crate) fn design_files(root: &Path) -> (Vec<String>, bool) {
    let (mut out, mut whole) = (vec![], true);
    for dir in ["", "docs"] {
        let (all, complete) = names(root, dir);
        whole &= complete;
        for n in all {
            if DESIGNS.contains(&n.to_lowercase().as_str()) {
                out.push(if dir.is_empty() {
                    n
                } else {
                    format!("{dir}/{n}")
                });
            }
        }
    }
    (out, whole)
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
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let [not, case, purpose, who] = R.get_or_init(|| {
        let no = r"(?:will not|won['’]t|does not|doesn['’]t|do not|don['’]t|is not|isn['’]t)";
        let start = r"^#+[\s\d.):-]*";
        [
            &format!(
                r"\bnon[- ]?goals?\b|\b(?:out of|not in) scope\b|{start}(?:known )?limit(?:s|ations)\W*$|\bwhat (?:the )?(?:[\w-]+ ){{1,2}}{no}\b|{start}(?:it|this|we) {no}\b|{start}(?:will not|won['’]t|not) do(?:ing)?\b"
            ),
            // "When sync does not start" is about a fault
            r"\b(?:when|if)\b",
            r"\bgoals?\b|\bpurpose\b|\bwhat (it is|it's|it does|this is)\b|\bwhy\b|\boverview\b|\bproblem\b|\bvision\b|\bsummary\b|\babout\b|\bintroduction\b",
            // not "User interface" or "Users table"
            r"\bwho\b|\busers?\W*$|\busers? (?:and|or)\b|\baudience\b|\bcustomers?\W*$|\bpersonas?\b",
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
    if !all.iter().any(|h| not.is_match(h) && !case.is_match(h)) {
        out.push("what it will not do");
    }
    out
}

fn purpose(root: &Path) -> Said {
    let (files, whole) = design_files(root);
    let best = files
        .iter()
        .filter_map(|f| Some((uncovered(&text(root, f)?), f)))
        .min_by_key(|(gaps, _)| gaps.len());
    match best {
        None if files.is_empty() && whole => said(Missing, "No design document was found"),
        None if files.is_empty() => said(NotChecked, UNLISTED),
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
            if whole { Missing } else { NotChecked },
            format!(
                "The design document has no heading on {}",
                gaps.join(", or on ")
            ),
            vec![f.clone()],
        ),
    }
}

fn success(root: &Path) -> Said {
    let seen = goals::look(root);
    let all = seen.goals.len();
    let open = seen.goals.iter().filter(|g| g.check.is_none()).count();
    if open > 0 {
        let detail = format!(
            "{open} of {} {} no success check",
            plural(all, "goal", "goals"),
            if open == 1 { "has" } else { "have" }
        );
        return (Missing, detail, vec![]);
    }
    if seen.unread {
        return said(NotChecked, "A goals file could not be read");
    }
    if seen.unnamed > 0 {
        let detail = format!(
            "{} no id, such as G1, so it cannot be told whether that is a goal",
            plural(seen.unnamed, "row has", "rows have")
        );
        return (NotChecked, detail, vec![]);
    }
    if all == 0 {
        return said(Missing, "No goals were found");
    }
    let detail = format!("{} with a success check", plural(all, "goal", "goals"));
    (Met, detail, vec![])
}

/// They can say anything, "in the code" included.
const OWN_WORDS: &str =
    "You answered in your own words, which the app cannot judge. Choose one of the answers if one fits";
const UNREAD: &str = "The saved answers could not be read";

/// What the owner decided, for a need that no file can meet.
fn answered(survey: Option<&Survey>, need: &str) -> Said {
    let Some(s) = survey else {
        return said(NotChecked, UNREAD);
    };
    let (words, open) = s.said(need);
    match (words.len(), open) {
        (0, _) => said(NotChecked, "Not answered yet"),
        (_, 0) => (Met, "You answered".into(), words),
        (n, _) => (
            NotChecked,
            format!("{n} of {} questions answered", n + open),
            words,
        ),
    }
}

fn kind(root: &Path, survey: Option<&Survey>) -> Said {
    let (state, detail, found) = answered(survey, "kind");
    let shown = toolchain::languages(root);
    if survey.is_none() || !found.is_empty() || shown.is_empty() {
        return (state, detail, found);
    }
    let detail = "The files show the language. The rest is not answered yet";
    (state, detail.into(), shown)
}

fn tools(root: &Path, survey: Option<&Survey>) -> Said {
    let answer = survey.and_then(|s| s.answers.get("tools"));
    let named = answer.map_or(&[][..], |a| &a.names);
    let (programs, whole) = toolchain::declared_status(root, named);
    let (extra, listed): (Vec<_>, Vec<_>) = programs.into_iter().partition(|p| p.optional);
    // one that it can do without never changes the state
    let extra = extra.into_iter().map(|p| match p.status {
        Availability::Found => format!("{} (optional)", p.name),
        _ => format!("{} (optional, not found)", p.name),
    });
    let extra: Vec<String> = extra.collect();
    let of = |s: Availability| -> Vec<String> {
        listed
            .iter()
            .filter(|p| p.status == s)
            .map(|p| p.name.clone())
            .collect()
    };
    let (gone, unsure) = (of(Availability::Missing), of(Availability::Unknown));
    if !gone.is_empty() {
        let detail = format!(
            "{} not found on this computer",
            plural(gone.len(), "program was", "programs were")
        );
        return (Missing, detail, gone);
    }
    if !whole {
        return said(
            NotChecked,
            "The list in .agentic/project.toml could not be read in full",
        );
    }
    if listed.is_empty() && !extra.is_empty() {
        return (Met, "You named only optional programs".into(), extra);
    }
    if listed.is_empty() {
        if survey.is_none() {
            return said(NotChecked, UNREAD);
        }
        return match answer {
            None => said(
                NotChecked,
                "None are named, and it is not answered yet whether it needs any",
            ),
            Some(a) if a.choice.as_deref() == Some("none") => said(Met, "You said it needs none"),
            Some(a) => match &a.text {
                // the words may say yes or no
                Some(t) => (NotChecked, OWN_WORDS.into(), vec![t.clone()]),
                None => said(Missing, "You said it needs some, but not which ones"),
            },
        };
    }
    if !unsure.is_empty() {
        let detail = "It cannot be told whether each one is installed";
        return (NotChecked, detail.into(), unsure);
    }
    let detail = format!(
        "{} found on this computer",
        plural(listed.len(), "program was", "programs were")
    );
    let mut found = of(Availability::Found);
    found.extend(extra);
    (Met, detail, found)
}

/// Of `files`, those that a `.gitignore` in the repository covers. A personal ignore file protects nobody else.
pub(crate) fn ignored(root: &Path, files: &[&str]) -> Result<Vec<String>, String> {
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

fn secrets(root: &Path, is_git: bool, survey: Option<&Survey>) -> Said {
    if !is_git {
        return said(NotChecked, "There is no Git here");
    }
    // in any folder
    let anywhere = SECRET_FILES.map(|f| format!(":(glob)**/{f}"));
    let mut args = vec!["ls-files", "-z", "--"];
    args.extend(anywhere.iter().map(String::as_str));
    let kept = git::run_limited(root, &args, 20, 1_000_000);
    let (Ok(out), Ok(safe)) = (kept, ignored(root, &SECRET_FILES)) else {
        return said(NotChecked, "Git could not say");
    };
    // a folder of that name, such as a Python environment, is not such a file
    let kept: Vec<String> = out
        .stdout
        .split('\0')
        .filter(|f| SECRET_FILES.contains(&f.rsplit('/').next().unwrap_or(f)))
        .take(MAX_FOUND)
        .map(|f| f.replace(char::is_control, "?"))
        .collect();
    if kept.is_empty() && (!out.success || out.truncated) {
        return said(NotChecked, "Git could not say");
    }
    if !kept.is_empty() {
        let detail = "A file that usually holds secrets is in the repository";
        return (Missing, detail.into(), kept);
    }
    if safe.len() < SECRET_FILES.len() {
        let detail = ".gitignore does not cover the files that usually hold secrets";
        return said(Missing, detail);
    }
    let own_words = survey
        .and_then(|s| s.answers.get("secrets"))
        .and_then(|a| a.text.clone());
    if let Some(t) = own_words {
        return (NotChecked, OWN_WORDS.into(), vec![t]);
    }
    match answered(survey, "secrets") {
        (Met, _, words) => {
            let detail = ".gitignore covers the usual files, and you said where secrets are kept";
            (Met, detail.into(), words)
        }
        _ if survey.is_none() => said(NotChecked, UNREAD),
        _ => said(
            NotChecked,
            ".gitignore covers the usual files. Where secrets are kept is not answered yet",
        ),
    }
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

fn workflow_files(root: &Path) -> (Vec<String>, bool) {
    let (all, whole) = names(root, WORKFLOWS);
    let mut files: Vec<String> = all
        .into_iter()
        .filter(|n| n.ends_with(".yml") || n.ends_with(".yaml"))
        .map(|n| format!("{WORKFLOWS}/{n}"))
        .collect();
    let whole = whole && files.len() <= MAX_WORKFLOWS;
    files.truncate(MAX_WORKFLOWS);
    (files, whole)
}

/// Whether a workflow runs on pull requests, and whether its jobs mention tests. Told from its lines: nothing is run.
fn workflow(yaml: &str) -> (bool, bool) {
    static R: OnceLock<[Regex; 4]> = OnceLock::new();
    let [on, pull, shell, test] = R.get_or_init(|| {
        [
            r#"^["']?on["']?\s*:"#,
            r"\bpull_request\b",
            // the shell's own `test`, and what is only printed
            r#"(?:^\s*(?:-\s+)?(?:run:\s*)?["']?|[;&|(!]\s*|\b(?:if|elif|while|until|then|do)\s+)test\s+[-!"'$(]|\b(?:echo|printf)\b[^;&|]*"#,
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
            tests |= test.is_match(&shell.replace_all(line, " "));
        }
    }
    (pulls, tests)
}

fn pull_tests(root: &Path) -> Said {
    let (files, whole) = workflow_files(root);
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
    if !whole {
        return said(NotChecked, "Not every workflow was looked at");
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

fn logged(root: &Path, p: &Project, kind: LogKind) -> Said {
    let unread = || {
        let listed = match &p.manifest {
            ManifestState::Valid(m) => m.trackers.as_slice(),
            _ => &[],
        };
        listed
            .iter()
            .map(|t| (t.path.as_str(), t.kind))
            .chain(decisions::NAMED)
            .any(|(f, k)| {
                decisions::kind_of(k) == Some(kind)
                    && resolve_inside(root, f).is_some()
                    && text(root, f).is_none()
            })
    };
    match p.log.iter().filter(|e| e.kind == kind).count() {
        0 if unread() => said(NotChecked, "The file for them could not be read"),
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
    // a path without an owner assigns nobody
    let rule = |l: &str| {
        let mut words = l.split_whitespace().take_while(|w| !w.starts_with('#'));
        words.next().is_some() && words.any(|w| w.contains('@'))
    };
    if t.lines().any(rule) {
        said(Met, "Found a CODEOWNERS file")
    } else {
        said(Missing, "The CODEOWNERS file names nobody")
    }
}

fn licence_files(root: &Path) -> (Vec<String>, bool) {
    const CODE: [&str; 16] = [
        "cjs", "css", "go", "java", "js", "json", "jsx", "mjs", "py", "rb", "rs", "sh", "toml",
        "ts", "tsx", "yml",
    ];
    // "LICENSE.MIT" and "LICENSE-APACHE-2.0", but not "license-header.js"
    let named = |n: &str| {
        let n = n.to_lowercase();
        let (stem, end) = n.split_once('.').unwrap_or((&n, ""));
        let code = CODE.contains(&end.rsplit('.').next().unwrap_or(end));
        !code
            && !stem.contains("header")
            && (["copying", "unlicense", "unlicence"].contains(&stem)
                || ["license", "licence"].iter().any(|w| {
                    stem == *w
                        || stem.starts_with(&format!("{w}-"))
                        || stem.ends_with(&format!("-{w}"))
                }))
    };
    let (all, whole) = names(root, "");
    // the REUSE way: a folder with the text of each
    let folder = all.iter().any(|n| n == "LICENSES") && !names(root, "LICENSES").0.is_empty();
    let mut out: Vec<String> = all
        .into_iter()
        .filter(|n| named(n) && resolve_inside(root, n).is_some())
        .take(MAX_FOUND)
        .collect();
    if folder {
        out.push("LICENSES".into());
    }
    (out, whole)
}

fn licence(root: &Path, p: &Project) -> Said {
    let (files, whole) = licence_files(root);
    match (visibility_of(p), files.is_empty()) {
        (Visibility::Unknown, _) => (
            NotChecked,
            "It is not known whether it is public".into(),
            files,
        ),
        (Visibility::Public, true) if !whole => said(NotChecked, UNLISTED),
        (Visibility::Public, true) => said(Missing, "It is public and has no licence file"),
        (Visibility::Public, false) => (Met, "It is public, with a licence file".into(), files),
        _ => (Met, "It is not public, so a licence can wait".into(), files),
    }
}

#[cfg(test)]
#[path = "readiness_tests.rs"]
mod tests;
