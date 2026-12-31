//! The survey of the guided start (docs/specs/guided-start.md, section 4): what the project's files cannot say, asked of the owner with
//! multiple-choice questions, and which recommended needs the owner set aside.
//!
//! Every answer is one `survey` line in the project's permanent record ([`crate::record`]). A later answer is added and the earlier one
//! stays. Nothing is written into the project. The questions are in `survey.json`, which the window reads too.
//!
//! Answers can be private text: they leave the app only as an item's text would.

use crate::landed::slug_of;
use crate::readiness;
use crate::record::{self, Event, Log};
use crate::share::WITHHELD;
use crate::spot::clean_note;
use crate::toolchain::{optional_name, program_name, sentence};
use crate::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const KIND: &str = "survey";
/// The most characters of an own answer or a reason.
pub const MAX_TEXT: usize = 500;
/// The most programs that can be named.
const MAX_NAMES: usize = 30;

#[derive(Deserialize)]
struct Questions {
    questions: Vec<Question>,
}

#[derive(Deserialize, Debug)]
pub(crate) struct Question {
    pub id: String,
    /// The need in `readiness.json` that it is about.
    pub need: String,
    pub ask: String,
    when: Option<When>,
    choices: Vec<Choice>,
}

/// Asked only once `question` has another answer than `not`; with `early` also while it has none.
#[derive(Deserialize, Debug)]
struct When {
    question: String,
    not: String,
    #[serde(default)]
    early: bool,
}

#[derive(Deserialize, Debug)]
struct Choice {
    id: String,
    label: String,
    /// The question for the names that belong to this answer.
    names: Option<String>,
}

impl Question {
    pub(crate) fn choice_ids(&self) -> impl Iterator<Item = &str> {
        self.choices.iter().map(|c| c.id.as_str())
    }
}

pub(crate) fn questions() -> &'static [Question] {
    static ALL: OnceLock<Vec<Question>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str::<Questions>(include_str!("survey.json"))
            .expect("fixed text")
            .questions
    })
}

/// One line of the record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "what", rename_all = "camelCase")]
enum Line {
    /// The notice that such projects use more tokens.
    Accepted { by: String },
    /// Exactly one of `choice` and `text`.
    Answer {
        question: String,
        choice: Option<String>,
        text: Option<String>,
        /// Programs that belong to the choice.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        names: Vec<String>,
        /// The owner saved it as a connected AI tool had suggested it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        suggested: bool,
        by: String,
    },
    Aside {
        need: String,
        on: bool,
        why: String,
        by: String,
    },
}

const OWNER: &str = "owner";

/// Set aside like a need: that new items wait for the required needs. Older versions of the app pass over it.
pub const HOLD: &str = "newItems";

fn can_set_aside(need: &str) -> bool {
    need == HOLD || readiness::can_set_aside(need)
}

/// The answer to one question that counts now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// The id of a choice; `None` for an own answer.
    pub choice: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
    /// Saved as a connected AI tool had suggested it.
    #[serde(default)]
    pub suggested: bool,
    pub at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Aside {
    pub why: String,
    pub at: String,
}

/// What was said so far.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Survey {
    /// When the notice was accepted.
    pub accepted: Option<String>,
    /// By question id. A question or choice of another version of the app is left out.
    pub answers: BTreeMap<String, Answer>,
    /// By need id.
    pub aside: BTreeMap<String, Aside>,
}

impl Survey {
    fn applies(&self, q: &Question) -> bool {
        q.when
            .as_ref()
            .is_none_or(|w| match self.answers.get(&w.question) {
                Some(a) => a.choice.as_ref() != Some(&w.not),
                None => w.early,
            })
    }

    /// The owner said that it holds documents and nothing that runs.
    pub(crate) fn only_documents(&self) -> bool {
        let kind = self.answers.get("kind");
        kind.is_some_and(|a| a.choice.as_deref() == Some("docs"))
    }

    /// How many questions that are asked now have no answer, or a "yes" without saying which ones. Own words count as an answer.
    pub(crate) fn unanswered(&self) -> usize {
        let done = |q: &Question| {
            self.answers.get(&q.id).is_some_and(|a| {
                let names = chosen(q, a).is_some_and(|c| c.names.is_some());
                !names || !a.names.is_empty()
            })
        };
        let all = questions().iter().filter(|q| self.applies(q));
        all.filter(|q| !done(q)).count()
    }

    /// Whether this question is asked now.
    pub(crate) fn asked_now(&self, id: &str) -> bool {
        question(id).is_some_and(|q| self.applies(q))
    }

    /// The questions asked now that have no answer.
    pub(crate) fn open_now(&self) -> Vec<&'static str> {
        let all = questions().iter().filter(|q| self.applies(q));
        all.filter(|q| !self.answers.contains_key(&q.id))
            .map(|q| q.id.as_str())
            .collect()
    }

    /// Each question that counts now, its answer in words and when it was given.
    pub(crate) fn decided(&self) -> Vec<(&'static str, String, &str)> {
        let all = questions().iter().filter(|q| self.applies(q));
        all.filter_map(|q| {
            let a = self.answers.get(&q.id)?;
            Some((q.ask.as_str(), words_of(q, a), a.at.as_str()))
        })
        .collect()
    }

    /// Whether any question about this need is asked now.
    pub(crate) fn asks(&self, need: &str) -> bool {
        questions()
            .iter()
            .any(|q| q.need == need && self.applies(q))
    }

    /// The questions about one need that are still to be answered. Own words about tools and secrets are not judged, so a choice is still
    /// asked for there.
    pub(crate) fn open(&self, need: &str) -> Vec<String> {
        let settled = |q: &Question, a: &Answer| match chosen(q, a) {
            // "yes", but not which ones
            Some(c) => c.names.is_none() || !a.names.is_empty(),
            None => !matches!(need, "tools" | "secrets"),
        };
        questions()
            .iter()
            .filter(|q| q.need == need && self.applies(q))
            .filter(|q| !self.answers.get(&q.id).is_some_and(|a| settled(q, a)))
            .map(|q| q.id.clone())
            .collect()
    }

    /// The answers about one need in words, and how many of its questions have none.
    pub(crate) fn said(&self, need: &str) -> (Vec<String>, usize) {
        let mut open = 0;
        let mut words = vec![];
        for q in questions().iter().filter(|q| q.need == need) {
            if !self.applies(q) {
                continue;
            }
            match self.answers.get(&q.id) {
                Some(a) => words.push(words_of(q, a)),
                None => open += 1,
            }
        }
        (words, open)
    }

    fn of<'a>(events: impl Iterator<Item = &'a Event>, repo: Option<&str>) -> Survey {
        let mut s = Survey::default();
        for e in events.filter(|e| e.kind == KIND && belongs(e, repo)) {
            let at = e.at.clone();
            match Line::deserialize(&e.data) {
                Ok(Line::Accepted { .. }) => s.accepted = s.accepted.or(Some(at)),
                Ok(Line::Answer {
                    question,
                    choice,
                    text,
                    names,
                    suggested,
                    ..
                }) if fits(&question, choice.as_deref()) => {
                    // anyone can edit the file, and the names are used to look for programs
                    let names = names.iter().filter_map(|n| program_name(n));
                    let names = names.take(MAX_NAMES).collect();
                    s.answers.insert(
                        question,
                        Answer {
                            choice,
                            text,
                            names,
                            suggested,
                            at,
                        },
                    );
                }
                Ok(Line::Aside { need, on, why, .. }) => {
                    s.aside.remove(&need);
                    if on && can_set_aside(&need) {
                        s.aside.insert(need, Aside { why, at });
                    }
                }
                _ => {}
            }
        }
        s
    }
}

/// The record goes by folder, which can hold another repository later: its answers are not this one's. A line from before the folder had
/// a GitHub address counts, so that publishing a project does not lose its answers.
pub(crate) fn belongs(e: &Event, repo: Option<&str>) -> bool {
    match (e.data["repo"].as_str(), repo) {
        (Some(then), Some(now)) => then.eq_ignore_ascii_case(now),
        (Some(_), None) => false,
        (None, _) => true,
    }
}

/// What the card, the page and Home flag. 0 where no questions can be asked (no repository) or the record could not be read.
pub(crate) fn open_count(p: &Project, survey: Option<&Survey>) -> u32 {
    let survey = survey.filter(|_| p.git);
    survey.map_or(0, |s| s.unanswered() as u32)
}

/// Every question about a need.
pub(crate) fn questions_about(need: &str) -> Vec<String> {
    let all = questions().iter().filter(|q| q.need == need);
    all.map(|q| q.id.clone()).collect()
}

fn question(id: &str) -> Option<&'static Question> {
    questions().iter().find(|q| q.id == id)
}

fn fits(id: &str, choice: Option<&str>) -> bool {
    question(id).is_some_and(|q| choice.is_none_or(|c| q.choices.iter().any(|x| x.id == c)))
}

/// The choice, if it is one of the question's.
fn chosen<'a>(q: &'a Question, a: &Answer) -> Option<&'a Choice> {
    let id = a.choice.as_ref()?;
    q.choices.iter().find(|c| c.id == *id)
}

fn words_of(q: &Question, a: &Answer) -> String {
    match chosen(q, a) {
        Some(c) if !a.names.is_empty() => format!("{}: {}", c.label, a.names.join(", ")),
        Some(c) => c.label.clone(),
        None => a.text.clone().unwrap_or_default(),
    }
}

pub(crate) fn valid(data: &Value) -> bool {
    match Line::deserialize(data) {
        Ok(Line::Answer { choice, text, .. }) => choice.is_some() != text.is_some(),
        Ok(_) => true,
        Err(_) => false,
    }
}

/// What the record of a checked-out project says now.
pub fn read(data_dir: &Path, project: &Project) -> Result<Survey, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    if events.is_empty() {
        return Ok(Survey::default());
    }
    Ok(Survey::of(events.iter(), slug_of(project).as_deref()))
}

fn text_of(s: &str, what: &str) -> Result<String, String> {
    if s.chars().count() > MAX_TEXT {
        return Err(format!("{what} is longer than {MAX_TEXT} characters"));
    }
    let s = clean_note(s);
    if s.is_empty() {
        return Err(format!("{what} is empty"));
    }
    Ok(s)
}

/// Add the line that `make` gives for the answers as they are now.
fn add(
    data_dir: &Path,
    project: &Project,
    now: i64,
    make: impl FnOnce(&Survey) -> Result<Option<Line>, String>,
) -> Result<Survey, String> {
    if project.remote_only {
        return Err("this project is not checked out".into());
    }
    let path = record::record_file(data_dir, project);
    let slug = slug_of(project);
    let log = record::add_line(&path, now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        let line = make(&Survey::of(log.events.iter(), slug.as_deref()))?;
        Ok(line.map(|l| {
            let mut data = json!(l);
            // the folder can hold another repository later
            data["repo"] = json!(slug);
            (KIND, data)
        }))
    })?;
    Ok(Survey::of(log.events.iter(), slug.as_deref()))
}

/// Accept the notice, once per project.
pub fn accept(data_dir: &Path, project: &Project, now: i64) -> Result<Survey, String> {
    add(data_dir, project, now, |s| {
        Ok(s.accepted
            .is_none()
            .then(|| Line::Accepted { by: OWNER.into() }))
    })
}

fn names_of(names: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = vec![];
    for n in names {
        if sentence(&clean_note(n)) {
            return Err(format!(
                "\"{}\" reads as a sentence: write one program's name or command on each line",
                clean_note(n)
            ));
        }
        let name = program_name(&clean_note(n)).ok_or_else(|| {
            format!(
                "\"{}\" is not a program's name: write short text, not a path",
                clean_note(n)
            )
        })?;
        let base = |n: &str| optional_name(n).0.to_lowercase();
        if !out.iter().any(|x| base(x) == base(&name)) {
            out.push(name);
        }
    }
    Ok(out)
}

/// Whether this can be the answer to a question, and its text and names, cleaned.
pub(crate) fn checked(
    id: &str,
    choice: Option<&str>,
    text: Option<&str>,
    names: &[String],
) -> Result<(Option<String>, Vec<String>), String> {
    let q = question(id).ok_or("there is no such question")?;
    let text = match (choice, text) {
        (Some(_), None) if fits(id, choice) => None,
        (None, Some(t)) => Some(text_of(t, "the answer")?),
        _ => return Err("choose one of the answers, or write your own".into()),
    };
    let wants = q
        .choices
        .iter()
        .any(|c| Some(c.id.as_str()) == choice && c.names.is_some());
    let names = match (wants, names) {
        (true, []) => return Err("name at least one program".into()),
        (true, n) if n.len() > MAX_NAMES => {
            return Err(format!("at most {MAX_NAMES} programs can be named"))
        }
        (true, n) => names_of(n)?,
        (false, []) => vec![],
        _ => return Err("this answer takes no names".into()),
    };
    Ok((text, names))
}

/// Answer one question with one of its choices, or in own words. `names` goes with a choice that asks for them.
pub fn answer(
    data_dir: &Path,
    project: &Project,
    id: &str,
    choice: Option<&str>,
    text: Option<&str>,
    names: &[String],
    now: i64,
) -> Result<Survey, String> {
    confirm(data_dir, project, id, choice, text, names, false, now)
}

/// As [`answer`]. `suggested`: the owner saved, unchanged, what a connected AI tool had suggested, and the record says so.
#[allow(clippy::too_many_arguments)]
pub fn confirm(
    data_dir: &Path,
    project: &Project,
    id: &str,
    choice: Option<&str>,
    text: Option<&str>,
    names: &[String],
    suggested: bool,
    now: i64,
) -> Result<Survey, String> {
    let q = question(id).ok_or("there is no such question")?;
    let (text, names) = checked(id, choice, text, names)?;
    add(data_dir, project, now, |s| {
        if s.accepted.is_none() {
            return Err("the notice has to be accepted first".into());
        }
        if !s.applies(q) {
            return Err("this question is not asked for this project".into());
        }
        let same = |a: &Answer| a.choice.as_deref() == choice && a.text == text && a.names == names;
        Ok(
            (!s.answers.get(id).is_some_and(same)).then(|| Line::Answer {
                question: id.into(),
                choice: choice.map(String::from),
                text: text.clone(),
                names: names.clone(),
                suggested,
                by: OWNER.into(),
            }),
        )
    })
}

/// Set a recommended need aside with a reason, or take that back.
pub fn set_aside(
    data_dir: &Path,
    project: &Project,
    need: &str,
    on: bool,
    why: &str,
    now: i64,
) -> Result<Survey, String> {
    if !can_set_aside(need) {
        return Err("only a recommended need can be set aside".into());
    }
    if need == HOLD && on && crate::scan::task_rows(Path::new(&project.path)).is_empty() {
        return Err("this project has no work items yet, so it is not under way: a new project needs every required thing first".into());
    }
    let why = if on {
        text_of(why, "the reason")?
    } else {
        String::new()
    };
    add(data_dir, project, now, |s| {
        let same = match s.aside.get(need) {
            Some(a) => on && a.why == why,
            None => !on,
        };
        Ok((!same).then(|| Line::Aside {
            need: need.into(),
            on,
            why: why.clone(),
            by: OWNER.into(),
        }))
    })
}

/// The survey's lines that `takes` puts in the range, oldest first, for the audit export. With `redact`, or for another repository that
/// this folder held, neither the answer nor the question is given: some questions follow only from a certain answer.
pub(crate) fn lines(
    log: &Log,
    takes: &dyn Fn(&str) -> bool,
    redact: bool,
    repo: Option<&str>,
) -> Vec<(String, String)> {
    log.events
        .iter()
        .filter(|e| e.kind == KIND && takes(&e.at))
        .filter_map(|e| {
            let line = Line::deserialize(&e.data).ok()?;
            let other = !belongs(e, repo);
            let words = if redact || other {
                let what = match line {
                    Line::Accepted { by } => format!("{by} accepted the notice about tokens"),
                    Line::Answer { by, .. } => format!("{by} answered a question: {WITHHELD}"),
                    Line::Aside { by, .. } => {
                        format!("{by} set something aside or took that back: {WITHHELD}")
                    }
                };
                let why = " (for another repository in this folder)";
                what + if other { why } else { "" }
            } else {
                words_of_line(line)
            };
            Some((e.at.clone(), crate::pull_view::plain_text(&words)))
        })
        .collect()
}

fn words_of_line(line: Line) -> String {
    let one_line = |s: String| s.replace('\n', " ");
    match line {
        Line::Accepted { by } => format!("{by} accepted the notice about tokens"),
        Line::Answer {
            question: id,
            choice,
            text,
            names,
            suggested,
            by,
        } => match question(&id).filter(|_| fits(&id, choice.as_deref())) {
            Some(q) => {
                let at = String::new();
                let said = one_line(words_of(
                    q,
                    &Answer {
                        choice,
                        text,
                        names,
                        suggested,
                        at,
                    },
                ));
                let ai = if suggested {
                    " (suggested by an AI tool)"
                } else {
                    ""
                };
                format!("{by} answered \"{}\"{ai}: {said}", q.ask)
            }
            None => format!("{by} answered a question of another version"),
        },
        Line::Aside { need, on, why, by } => {
            let ask = match need.as_str() {
                HOLD => "New items wait for what is required",
                _ => readiness::ask_of(&need).unwrap_or("a need of another version"),
            };
            if on {
                format!("{by} set aside \"{ask}\": {}", one_line(why))
            } else {
                format!("{by} no longer sets aside \"{ask}\"")
            }
        }
    }
}

#[cfg(test)]
#[path = "survey_tests.rs"]
mod tests;
