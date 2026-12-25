//! The files a project starts with (docs/specs/guided-start.md, section 5): their text, made from the owner's answers and a few sentences of
//! theirs. Text only: nothing here writes. The window shows it, and `project_files` in the app creates the files on the owner's click.

use crate::adopter::{kind_name, kind_of, q, ADOPTER_SNIPPET};
use crate::landed::slug_of;
use crate::manifest::{safe_rel_path, ManifestState, TrackerKind, MANIFEST_PATH};
use crate::record::{self, Event, Log};
use crate::starter::{STARTER_LEAD, STARTER_LEAD_PATH};
use crate::survey::Survey;
use crate::{decisions, goals, manifest, parse, queue, readiness, scan, Project};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Every path the app may create, in the order they are shown.
pub const PATHS: [&str; 9] = [
    "docs/DESIGN.md",
    "GOALS.md",
    "RISKS.md",
    "DECISIONS.md",
    "AGENTS.md",
    STARTER_LEAD_PATH,
    ".gitignore",
    MANIFEST_PATH,
    "ROADMAP.md",
];
/// Characters in one text.
pub const MAX_TEXT: usize = 1000;
pub const MAX_GOALS: usize = 10;
pub(crate) const MAX_LINE: usize = 300;
pub(crate) const MAX_NAME: usize = 80;

/// What the owner writes about the project.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub name: String,
    pub purpose: String,
    pub users: String,
    pub not_for: String,
    pub goals: Vec<GoalText>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalText {
    pub text: String,
    pub check: String,
}

/// One file as it would be written.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileDraft {
    pub path: String,
    pub text: String,
    /// The file in the project that already does this. Then nothing is written.
    pub there: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub files: Vec<FileDraft>,
    /// The secrets go into `.env`, and Git does not ignore it.
    pub env_open: bool,
    /// Of all that is shown. Creating the files needs the same one, so nothing is written that was not shown.
    pub digest: String,
}

/// One line, without control characters.
fn line(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::pull_view::plain_text(&one)
}

fn cell(s: &str) -> String {
    line(s).replace('|', "/").replace("<!--", "< !--")
}

/// The owner's paragraphs, which cannot start a heading, a table, a code block or a comment.
fn prose(s: &str) -> String {
    let lines = s.trim().lines().map(|l| {
        let l = line(l).replace("<!--", "< !--");
        if l.starts_with(['#', '|', '`', '~', '=']) || l.starts_with("---") {
            format!("\\{l}")
        } else {
            l
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn said(s: &str, what: &str, most: usize) -> Result<(), String> {
    if s.chars().count() > most {
        return Err(format!("{what} is longer than {most} characters"));
    }
    // the same words that a reader of the files takes for "not written down"
    if goals::said(&line(s)).is_none() {
        return Err(format!("{what} is missing"));
    }
    Ok(())
}

/// The files that say what the owner answered in the survey.
const FROM_ANSWERS: [&str; 3] = ["docs/DESIGN.md", "DECISIONS.md", "AGENTS.md"];

/// Only what goes into one of the files that are `wanted`.
fn check(about: &About, wanted: &dyn Fn(&str) -> bool) -> Result<(), String> {
    said(&about.name, "The name", MAX_NAME)?;
    if wanted("docs/DESIGN.md") {
        said(&about.purpose, "What it is for", MAX_TEXT)?;
        said(&about.users, "Who uses it", MAX_TEXT)?;
        said(&about.not_for, "What it will not do", MAX_TEXT)?;
    }
    if !wanted("GOALS.md") {
        return Ok(());
    }
    if about.goals.is_empty() {
        return Err("A goal is missing".into());
    }
    if about.goals.len() > MAX_GOALS {
        return Err(format!("At most {MAX_GOALS} goals can be written"));
    }
    for (n, g) in about.goals.iter().enumerate() {
        said(&g.text, &format!("Goal {}", n + 1), MAX_LINE)?;
        let check = format!("How you know that goal {} works", n + 1);
        said(&g.check, &check, MAX_LINE)?;
    }
    Ok(())
}

fn exists(root: &Path, rel: &str) -> bool {
    std::fs::symlink_metadata(root.join(rel)).is_ok()
}

/// The name of a file as the disk has it. macOS and Windows also find `roadmap.md` as `ROADMAP.md`; the scan and Git go by its own name.
fn on_disk(root: &Path, rel: &str) -> Option<String> {
    if !exists(root, rel) {
        return None;
    }
    let mut at = root.to_path_buf();
    let mut own = vec![];
    for part in rel.split('/') {
        let names: Vec<String> = std::fs::read_dir(&at)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let same = |n: &&String| n.to_lowercase() == part.to_lowercase();
        let name = match names.iter().find(|n| *n == part) {
            Some(n) => n.clone(),
            None => names.iter().find(same)?.clone(),
        };
        at.push(&name);
        own.push(name);
    }
    Some(own.join("/"))
}

/// A list of work by its name. A spec, a checklist or an in-flight list is none, though the scan reads items from it.
fn is_roadmap(rel: &str) -> bool {
    const NAMES: [&str; 7] = [
        "roadmap",
        "backlog",
        "todo",
        "tasks",
        "plan",
        "milestones",
        "kanban",
    ];
    let name = rel.rsplit('/').next().unwrap_or(rel).to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let named =
        words.iter().any(|w| NAMES.contains(w)) || words.windows(2).any(|w| w == ["task", "list"]);
    named && !parse::in_spec_dir(rel) && kind_of(rel) == TrackerKind::Roadmap
}

/// Whether a list of work is the one of the whole project. A project under way can hold many: `docs/test-plan.md` is none, and neither is
/// the `todo.md` of one part.
fn is_main_roadmap(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel).to_lowercase();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
    let mut words = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let own = ["roadmap", "backlog"];
    let plain = [
        "todo",
        "tasks",
        "task",
        "list",
        "plan",
        "milestones",
        "kanban",
    ];
    rel.rsplit_once('/')
        .is_none_or(|(dir, _)| dir.eq_ignore_ascii_case("docs"))
        && (words.clone().any(|w| own.contains(&w)) || words.all(|w| plain.contains(&w)))
}

/// The file that already does what `path` would do, by its own name.
fn there(root: &Path, path: &str, under_way: bool) -> Option<String> {
    let found = same_job(root, path, under_way)?;
    on_disk(root, &found).or(Some(found))
}

fn same_job(root: &Path, path: &str, under_way: bool) -> Option<String> {
    if exists(root, path) {
        return Some(path.into());
    }
    let declared = |kind: TrackerKind| match manifest::read(root) {
        ManifestState::Valid(m) => {
            let mut all = m.trackers.into_iter();
            all.find(|t| t.kind == kind && exists(root, &t.path))
                .map(|t| t.path)
        }
        _ => None,
    };
    let log = |kind: TrackerKind| {
        let mut named = decisions::NAMED.iter().filter(|(_, k)| *k == kind);
        let named = named.find(|(f, _)| exists(root, f));
        named.map(|(f, _)| f.to_string()).or_else(|| declared(kind))
    };
    match path {
        "docs/DESIGN.md" => readiness::design_files(root).0.into_iter().next(),
        "GOALS.md" => {
            let named = goals::NAMED.iter().find(|f| exists(root, f));
            named
                .map(|f| f.to_string())
                .or_else(|| declared(TrackerKind::Goals))
        }
        "RISKS.md" => log(TrackerKind::Risks),
        "DECISIONS.md" => log(TrackerKind::Decisions),
        STARTER_LEAD_PATH => queue::find_lead_prompt(root),
        "ROADMAP.md" => {
            let mut all = vec![];
            scan::collect_trackers(root, root, 0, &mut all);
            all.retain(|f| is_roadmap(f) && (!under_way || is_main_roadmap(f)));
            all.sort_by_key(|f| (f.matches('/').count(), f.clone()));
            all.into_iter()
                .next()
                .or_else(|| declared(TrackerKind::Roadmap))
        }
        _ => None,
    }
}

/// Whether Git leaves `.env` alone once the files are created. A file that Git already keeps is not ignored, whatever `.gitignore` says, and a
/// check that fails is no yes. `new`: whether a missing `.gitignore` is one of those files.
fn env_ignored(root: &Path, new: bool) -> bool {
    let covered = (new && !exists(root, ".gitignore"))
        || readiness::ignored(root, &[".env"]).is_ok_and(|f| !f.is_empty());
    let kept = crate::git::run(root, &["ls-files", "--", ".env"]);
    covered && kept.is_ok_and(|f| f.trim().is_empty())
}

/// How the disk names a path: `Docs/DESIGN.md` for a new file that goes into a folder `Docs`.
fn spelled(root: &Path, path: &str) -> String {
    let folder = path.rsplit_once('/');
    let own = folder.and_then(|(dir, name)| Some(format!("{}/{name}", on_disk(root, dir)?)));
    own.unwrap_or_else(|| path.to_string())
}

/// The files that a project under way lacks and the app can draft. Not the manifest: that one says which files are read, and the app has a
/// draft of it that goes by what is there. A roadmap only where no work items were found at all.
pub fn lacking(p: &Project) -> Vec<String> {
    if p.remote_only {
        return vec![];
    }
    let root = Path::new(&p.path);
    let mut out: Vec<String> = PATHS.map(String::from).into();
    out.retain(|f| f != MANIFEST_PATH && (f != "ROADMAP.md" || p.no_tracker));
    out.retain(|f| there(root, f, true).is_none());
    out
}

/// The files for a checked-out project: all of them for a new one, or `only` those the owner picked for one that is under way. Refused while
/// a question that one of them needs has no answer or a text is missing.
pub fn draft(
    p: &Project,
    survey: &Survey,
    about: &About,
    only: Option<&[String]>,
) -> Result<Draft, String> {
    if p.remote_only {
        return Err("this project is not checked out".into());
    }
    if let Some(picked) = only {
        if picked.is_empty() || !known(picked) || picked.iter().any(|f| f == MANIFEST_PATH) {
            return Err("Those are not files the app drafts for a project under way".into());
        }
    }
    let wanted = |f: &str| only.is_none_or(|o| o.iter().any(|x| x == f));
    let ask = FROM_ANSWERS.into_iter().any(wanted);
    if ask && survey.accepted.is_none() {
        return Err("The notice about tokens is not accepted yet".into());
    }
    let open = survey.unanswered();
    if ask && open > 0 {
        let (s, have) = if open == 1 {
            ("", "has")
        } else {
            ("s", "have")
        };
        return Err(format!("{open} question{s} still {have} no answer"));
    }
    check(about, &wanted)?;
    let root = Path::new(&p.path);
    let found: Vec<Option<String>> = PATHS
        .iter()
        .map(|f| there(root, f, only.is_some()))
        .collect();
    // where a file is, or will be; `None` when it is not there and not wanted
    let place = |path: &str| {
        let at = PATHS.iter().position(|f| *f == path);
        let known = at.and_then(|n| found[n].clone());
        known.or_else(|| wanted(path).then(|| spelled(root, path)))
    };
    // the answers are only in a file that is made now, not in one that was there
    let answers = ["DECISIONS.md", "docs/DESIGN.md"].into_iter().find(|path| {
        let at = PATHS.iter().position(|f| f == path);
        wanted(path) && at.is_some_and(|n| found[n].is_none())
    });
    let answers = answers.and_then(place);
    let env = choice(survey, "secrets") == Some("env");
    let env_open = env && !env_ignored(root, wanted(".gitignore"));
    let files: Vec<FileDraft> = PATHS
        .iter()
        .zip(&found)
        .filter(|(path, _)| wanted(path))
        .map(|(path, there)| FileDraft {
            path: path.to_string(),
            text: match *path {
                "docs/DESIGN.md" => design(about, survey),
                "GOALS.md" => goals_file(about),
                "RISKS.md" => risks(about),
                "DECISIONS.md" => decided(about, survey),
                "AGENTS.md" => rules(
                    root,
                    about,
                    survey,
                    env_open,
                    only.is_some(),
                    answers.as_deref(),
                    &place,
                ),
                STARTER_LEAD_PATH => STARTER_LEAD.to_string(),
                ".gitignore" => IGNORE.to_string(),
                MANIFEST_PATH => manifest_file(&place),
                _ => roadmap(about),
            },
            there: there.clone(),
        })
        .collect();
    let digest = digest(p, &files);
    Ok(Draft {
        files,
        env_open,
        digest,
    })
}

fn digest(p: &Project, files: &[FileDraft]) -> String {
    let seen = json!([p.path, files]).to_string();
    let hash = Sha256::digest(seen.as_bytes());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn design(a: &About, s: &Survey) -> String {
    let mut out = format!(
        "# {}\n\n## What it is for\n\n{}\n\n## Who uses it\n\n{}\n\n## What it will not do\n\n{}\n\n## What is decided\n\n",
        line(&a.name),
        prose(&a.purpose),
        prose(&a.users),
        prose(&a.not_for)
    );
    for (ask, words, _) in s.decided() {
        out.push_str(&format!("- {ask} {}\n", cell(&words)));
    }
    out
}

fn goals_file(a: &About) -> String {
    let mut out = format!(
        "# Goals of {}\n\nA work item names the goal it serves, for example G1.\n\n| ID | Goal | Success check |\n|---|---|---|\n",
        line(&a.name)
    );
    for (n, g) in a.goals.iter().enumerate() {
        out.push_str(&format!(
            "| G{} | {} | {} |\n",
            n + 1,
            cell(&g.text),
            cell(&g.check)
        ));
    }
    out
}

fn risks(a: &About) -> String {
    format!(
        "# Risks of {}\n\nWhat could go wrong, and what is done about it. Keep closed ones.\n\n| ID | Date | Risk | Mitigation | Owner | Status |\n|---|---|---|---|---|---|\n",
        line(&a.name)
    )
}

fn decided(a: &About, s: &Survey) -> String {
    let mut out = format!(
        "# Decisions of {}\n\nA later decision is a new row. The earlier one stays.\n\n| ID | Date | Question | Decision | By | Status |\n|---|---|---|---|---|---|\n",
        line(&a.name)
    );
    for (n, (ask, words, at)) in s.decided().into_iter().enumerate() {
        let day: String = at.chars().take(10).collect();
        let words = cell(&words);
        out.push_str(&format!(
            "| D{} | {day} | {ask} | {words} | Owner | Decided |\n",
            n + 1
        ));
    }
    out
}

fn choice<'a>(s: &'a Survey, q: &str) -> Option<&'a str> {
    s.answers.get(q).and_then(|a| a.choice.as_deref())
}

/// `under_way`: there is code already. `answers`: the file that will hold what the owner answered.
fn rules(
    root: &Path,
    a: &About,
    s: &Survey,
    env_open: bool,
    under_way: bool,
    answers: Option<&str>,
    place: &dyn Fn(&str) -> Option<String>,
) -> String {
    let docs = s.only_documents();
    let mut out = format!(
        "# Rules for coding agents\n\nThese rules hold for every AI tool that works on {}.\n\n## Before you start\n\n",
        line(&a.name)
    );
    let read: Vec<String> = ["docs/DESIGN.md", "GOALS.md", "DECISIONS.md"]
        .into_iter()
        .filter_map(|f| Some(format!("`{}`", place(f)?)))
        .collect();
    if let Some((last, first)) = read.split_last() {
        let all = if first.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", first.join(", "))
        };
        out.push_str(&format!(
            "- Read {all}. Do not decide again what is decided there; ask the owner.\n"
        ));
    }
    let older: Vec<String> = readiness::OTHER_RULES
        .into_iter()
        .filter_map(|f| Some(format!("`{}`", on_disk(root, f)?)))
        .collect();
    if !older.is_empty() {
        out.push_str(&format!(
            "- Read the older rules in {} as well. Ask the owner where they say something else than this file.\n",
            older.join(" and ")
        ));
    }
    out.push_str(&match place("ROADMAP.md") {
        Some(at) => format!("- Do only what an item in `{at}` asks for.\n"),
        None => "- Do only what a work item asks for.\n".into(),
    });
    out.push_str("\n## Build and test\n\n");
    out.push_str(if docs {
        "This project holds documents, so there is nothing to build or test.\n"
    } else if under_way {
        "Not written down yet. Find the commands that this project uses, write them here, and keep them right.\n\n- Add or change tests with every change in behaviour.\n- Run the tests before you say that something is done, and say so when one fails.\n"
    } else {
        "Not decided yet. Write the commands here with the first code, and keep them right.\n\n- Add or change tests with every change in behaviour.\n- Run the tests before you say that something is done, and say so when one fails.\n"
    });
    out.push_str("\n## Always\n\n- Work on a branch and open a pull request. Never push to the default branch, never force a push and never skip a check.\n");
    out.push_str(match choice(s, "secrets") {
        Some("none") => "- This project uses no password, key or token. Ask the owner before you add one.\n",
        Some("env") if env_open => "- Passwords, keys and tokens belong in `.env`. Git did not ignore that file when this was written: put that right before you write one there. Never write one into another file, a log or a message.\n",
        Some("env") => "- Passwords, keys and tokens belong in `.env`, which Git ignores. Never write one into another file, a log or a message.\n",
        Some("manager") => "- Passwords, keys and tokens belong in the secret manager or the hosting settings. Never write one into a file, a log or a message.\n",
        _ => "- Never write a password, key or token into a file, a log or a message.\n",
    });
    out.push_str(&match (choice(s, "data"), answers) {
        (Some("none"), _) => "- This project keeps no data about people. Ask the owner before you add any.\n".into(),
        (Some(_), None) => "- This project keeps data about people. Ask the owner how it is protected and who may see it, and never use real data in a test.\n".into(),
        (None, None) => "- Ask the owner what data about people this project keeps before you add any, and never use real data in a test.\n".into(),
        (Some(_), Some(at)) => format!("- This project keeps data about people. Follow what `{at}` says on how it is protected and who may see it, and never use real data in a test.\n"),
        // own words can say either
        (None, Some(at)) => format!("- Read in `{at}` what data about people this project keeps. Ask the owner before you add any other, and never use real data in a test.\n"),
    });
    out.push_str("- Ask the owner before you add a service that costs money, a new dependency or a licence.\n- Releases, payments and accounts belong to the owner.\n\n");
    out.push_str(ADOPTER_SNIPPET);
    out
}

const IGNORE: &str =
    "# Secrets\n.env\n.env.*\n!.env.example\n\n# Files of the system\n.DS_Store\nThumbs.db\n";

fn manifest_file(place: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::from("# Read by Oratio Vibe. Set the visibility once it is decided.\nschema = 1\n# visibility = \"private\"   # public | private\n");
    for (path, kind) in [
        ("ROADMAP.md", TrackerKind::Roadmap),
        ("GOALS.md", TrackerKind::Goals),
        ("DECISIONS.md", TrackerKind::Decisions),
        ("RISKS.md", TrackerKind::Risks),
    ] {
        if let Some(at) = place(path).filter(|at| safe_rel_path(at)) {
            out.push_str(&format!(
                "\n[[trackers]]\npath = {}\nkind = {}\n",
                q(&at),
                q(kind_name(kind))
            ));
        }
    }
    out
}

fn roadmap(a: &About) -> String {
    format!(
        "# Roadmap of {}\n\nMark an item `- [ ]` not started, `- [~]` in progress or `- [x]` done. Start it with an id that never changes, and name the goal it serves.\n\n## Items\n\nNone yet. Add them once everything the project needs is there.\n",
        line(&a.name)
    )
}

pub(crate) const KIND: &str = "files";

#[derive(Serialize, Deserialize)]
struct Created {
    by: String,
    /// Of [`PATHS`].
    created: Vec<String>,
}

fn known(files: &[String]) -> bool {
    files.iter().all(|f| PATHS.contains(&f.as_str()))
}

pub(crate) fn valid(data: &Value) -> bool {
    Created::deserialize(data).is_ok_and(|c| !c.created.is_empty() && known(&c.created))
}

/// Note in the project's record which files the owner had created.
pub fn note(data_dir: &Path, p: &Project, created: &[String], now: i64) -> Result<(), String> {
    if created.is_empty() {
        return Ok(());
    }
    let line = json!(Created {
        by: "owner".into(),
        created: created.to_vec(),
    });
    if !valid(&line) {
        return Err("that is not a file the app creates".into());
    }
    let mut line = line;
    line["repo"] = json!(slug_of(p));
    let path = record::record_file(data_dir, p);
    record::add_line(&path, now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

/// The lines about created files that `takes` puts in the range, for the audit export. The names are fixed, so they tell nothing private.
pub(crate) fn lines(log: &Log, takes: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
    let words = |e: &Event| {
        let c = Created::deserialize(&e.data).ok()?;
        let by = crate::pull_view::plain_text(&c.by);
        Some((
            e.at.clone(),
            format!("{by} created {}", c.created.join(", ")),
        ))
    };
    let mine = log.events.iter().filter(|e| e.kind == KIND && takes(&e.at));
    mine.filter_map(words).collect()
}

#[cfg(test)]
#[path = "project_draft_tests.rs"]
mod tests;
