//! Generic markdown tracker parsing: checkboxes, status tables and backlog bullets.
//! No project-specific rules: anything unusual is skipped, never guessed.

use crate::done_when;
use crate::model::{Item, Kind, Source, State};
use crate::planning;
use regex::Regex;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

/// Lowercase, non-alphanumerics to single spaces, padded so `has("in flight")` matches whole words.
pub(crate) fn norm(s: &str) -> String {
    let mut out = String::from(" ");
    let mut last_space = true;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_alphanumeric() {
            out.push(c);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    if !last_space {
        out.push(' ');
    }
    out
}

pub(crate) fn has(n: &str, phrase: &str) -> bool {
    n.contains(&format!(" {phrase} "))
}

pub(crate) fn any(n: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| has(n, p))
}

/// File-name stem tells us whether a markdown file is a tracker, and what its bare bullets mean.
pub struct FileRole {
    pub default_state: Option<State>,
    pub all_in_flight: bool,
    /// A file in a specs or plans folder: its Status line, its phasing section and its open questions count.
    pub spec: bool,
    /// A table row with no Status column counts as in flight only under an "Active" heading (tracker kind `in-flight`).
    pub active_only: bool,
}

const SPEC_DIRS: &[&str] = &["specs", "spec", "plans", "plan"];

/// True when a project-relative path sits inside a folder named specs, spec, plans or plan.
pub fn in_spec_dir(rel: &str) -> bool {
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    parts
        .iter()
        .any(|d| SPEC_DIRS.contains(&d.to_lowercase().as_str()))
}

/// The role of a markdown file: by its name, and as a spec when it lives in a specs or plans folder.
pub fn role_for(rel: &str) -> Option<FileRole> {
    let fname = rel.rsplit('/').next().unwrap_or(rel);
    let by_name = file_role(fname);
    if !in_spec_dir(rel) {
        return by_name;
    }
    Some(match by_name {
        Some(r) => FileRole { spec: true, ..r },
        None => FileRole {
            default_state: None,
            all_in_flight: false,
            spec: true,
            active_only: false,
        },
    })
}

/// How to read a file the manifest lists with a tracker kind. A roadmap file keeps the name-based role when it has one.
pub fn role_for_kind(rel: &str, kind: crate::manifest::TrackerKind) -> FileRole {
    use crate::manifest::TrackerKind as K;
    let base = FileRole {
        default_state: None,
        all_in_flight: false,
        spec: false,
        active_only: false,
    };
    match kind {
        K::Roadmap => role_for(rel).unwrap_or(base),
        // open rows are things a person must do or decide: a bare bullet is open
        K::Owner | K::Decisions | K::Risks => FileRole {
            default_state: Some(State::Todo),
            ..base
        },
        K::InFlight => FileRole {
            active_only: true,
            ..base
        },
        K::Procedure | K::Goals => base,
    }
}

pub fn file_role(file_name: &str) -> Option<FileRole> {
    let stem = file_name.rsplit_once('.').map(|x| x.0).unwrap_or(file_name);
    let n = norm(stem);
    if any(&n, &["in flight", "inflight"]) {
        return Some(FileRole {
            default_state: Some(State::Partial),
            all_in_flight: true,
            spec: false,
            active_only: false,
        });
    }
    if any(&n, &["backlog", "todo", "tasks", "task list"]) {
        return Some(FileRole {
            default_state: Some(State::Todo),
            all_in_flight: false,
            spec: false,
            active_only: false,
        });
    }
    if any(
        &n,
        &[
            "roadmap",
            "state",
            "plan",
            "progress",
            "milestones",
            "checklist",
            "kanban",
        ],
    ) {
        return Some(FileRole {
            default_state: None,
            all_in_flight: false,
            spec: false,
            active_only: false,
        });
    }
    None
}

/// Ticket fields ("Tests: ...", "Review: ...") describe a task above them; they are not tasks themselves.
fn is_field_label(body: &str) -> bool {
    const LABELS: &[&str] = &[
        "acceptance",
        "acceptance criteria",
        "tests",
        "test",
        "review",
        "reviews",
        "note",
        "notes",
        "owner",
        "files",
        "depends on",
        "effort",
        "priority",
        "phase",
        "requirements",
        "exit",
        "evidence",
        "risk",
        "risks",
        "scope",
        "out of scope",
        "why",
        "how",
    ];
    let t =
        body.trim_start_matches(|c: char| c == '*' || c == '_' || c == '`' || c.is_whitespace());
    let Some((label, _)) = t.split_once(':') else {
        return false;
    };
    let label = label
        .trim_matches(|c: char| c == '*' || c == '_' || c == '`' || c.is_whitespace())
        .to_lowercase();
    LABELS.contains(&label.as_str())
}

/// "Later (not scheduled)" is long but plain: a heading whose first words, after an optional ID such as
/// "PX-10." or "3.", name a deferral is a label whatever follows it. The word elsewhere in a sentence is not.
fn leads_with_deferral(n: &str) -> bool {
    let mut t: Vec<&str> = n.split_whitespace().collect();
    let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
    if t.first().is_some_and(|w| digits(w)) {
        t.remove(0);
    } else if t.len() > 1
        && digits(t[1])
        && t[0].chars().all(|c| c.is_ascii_alphabetic())
        && t[0].len() <= 3
    {
        t.drain(..2);
    }
    matches!(
        t.as_slice(),
        ["later", ..] | ["future", "work", ..] | ["someday", ..]
    )
}

/// A heading only sets a meaning when it is short and plain ("Backlog", "In progress"), so a prose
/// heading such as "How the gates work now" does not turn its bullets into tasks.
fn heading_state(title: &str) -> Option<State> {
    let n = norm(title);
    let words = n.split_whitespace().count();
    if words > 4 && !(words <= 10 && leads_with_deferral(&n)) {
        return None;
    }
    if any(&n, &["blocked", "waiting", "on hold", "parked"]) {
        Some(State::Blocked)
    } else if any(
        &n,
        &["in progress", "doing", "wip", "in flight", "underway"],
    ) {
        Some(State::Partial)
    } else if any(
        &n,
        &["done", "completed", "shipped", "finished", "released"],
    ) {
        Some(State::Done)
    } else if any(
        &n,
        &[
            "backlog", "todo", "to do", "next", "up next", "planned", "later", "ideas", "someday",
            "upcoming",
        ],
    ) {
        Some(State::Todo)
    } else {
        None
    }
}

/// Headings that only mean something in a spec: its phases are work to do, its open questions need a decision.
fn spec_heading_state(title: &str, spec_done: bool) -> Option<State> {
    let n = norm(title);
    if n.split_whitespace().count() > 5 {
        return None;
    }
    if any(
        &n,
        &[
            "open questions",
            "open decisions",
            "decisions needed",
            "unresolved",
        ],
    ) {
        Some(State::Blocked)
    } else if any(
        &n,
        &[
            "phasing",
            "phases",
            "phase plan",
            "rollout",
            "milestones",
            "implementation plan",
            "build order",
        ],
    ) {
        Some(if spec_done { State::Done } else { State::Todo })
    } else {
        None
    }
}

/// Map a table status cell to a state. A blank cell in a status column means not started.
///
/// A cell that starts with a withdrawal word (dropped, withdrawn, cancelled, abandoned, retired) is skipped
/// like a `[-]` checkbox, even when its note later says "done" or "merged" about something else.
/// A "done" cell that also says it is not wired, untested or needs a re-check counts as partial.
const LEADS_DONE: [&str; 9] = [
    "done",
    "merged",
    "complete",
    "completed",
    "shipped",
    "built",
    "released",
    "landed",
    "finished",
];
const WITHDRAWN: [&str; 12] = [
    "dropped",
    "withdrawn",
    "cancelled",
    "canceled",
    "abandoned",
    "retired",
    "wontfix",
    "won t do",
    "won t fix",
    "superseded",
    "obsolete",
    "n a",
];

fn is_withdrawn(s: &str) -> bool {
    let n = norm(s);
    WITHDRAWN.iter().any(|w| n.starts_with(&format!(" {w} ")))
}

pub fn status_state(s: &str) -> Option<State> {
    classify_status(s, true)
}

/// `strict` applies the withdrawal and caveat rules. A spec's own Status line is classified without them,
/// so "shipped, untested" still marks the spec's phasing done.
fn classify_status(s: &str, strict: bool) -> Option<State> {
    let n = norm(s);
    let raw = s.trim();
    if raw.is_empty() || raw == "-" || raw == "—" {
        return Some(State::Todo);
    }
    if strict && is_withdrawn(s) {
        return None;
    }
    if any(&n, &["blocked", "waiting", "on hold", "parked", "stalled"]) || raw.contains('⛔') {
        return Some(State::Blocked);
    }
    // a cell that leads with a done word but admits it is not wired, untested or still open is partial work;
    // this runs before the todo words below, which would otherwise read "open" or "not yet" as not started
    if strict && LEADS_DONE.iter().any(|w| n.starts_with(&format!(" {w} "))) && any(&n, &CAVEATS) {
        return Some(State::Partial);
    }
    if any(
        &n,
        &[
            "not started",
            "not executed",
            "not built",
            "nothing built",
            "proposal",
            "not done",
            "not yet",
            "todo",
            "to do",
            "planned",
            "backlog",
            "next",
            "pending",
            "proposed",
            "open",
        ],
    ) && !any(&n, &["in progress"])
    {
        return Some(State::Todo);
    }
    if any(
        &n,
        &[
            "partial",
            "partly",
            "partially",
            "in progress",
            "wip",
            "started",
            "building",
            "review",
            "in review",
            "draft",
            "active",
            "claimed",
            "working",
            "not merged",
        ],
    ) || raw.contains('🚧')
    {
        return Some(State::Partial);
    }
    if any(
        &n,
        &[
            "done",
            "merged",
            "complete",
            "completed",
            "shipped",
            "built",
            "released",
            "closed",
            "landed",
            "finished",
            "yes",
        ],
    ) || raw.contains('✅')
    {
        return Some(State::Done);
    }
    None
}

/// What a "done" text says when work is left.
const CAVEATS: [&str; 7] = [
    "not wired",
    "not yet",
    "untested",
    "not tested",
    "re check",
    "recheck",
    "still open",
];

/// The state a plain list line gives itself by starting with a done mark: "Done (#26): the parser", "Merged #12 - x",
/// "Done (#26) the parser", "✅ Login". The mark is set apart from the text or names a pull request or a date, so
/// "Merged view of branches" stays work, and so does "Complete PR #12: …", which asks for something. A caveat in the
/// mark or at the start of a later clause ("Done (#5): sync, not yet wired") makes it partial.
fn leading_done(body: &str) -> Option<State> {
    static R: OnceLock<Regex> = OnceLock::new();
    static CLAUSE: OnceLock<Regex> = OnceLock::new();
    const REF: &str = r"(?:(?:in|via|by|on)\s+)?(?:PRs?\s*)?(?:#\d+|\d{4}-\d{2}-\d{2})\b";
    let r = R.get_or_init(|| {
        let word = "done|merged|completed|shipped|built|released|landed|finished";
        let end = r"\s*(?::|\s[-–—]\s|[.]?$)";
        Regex::new(&format!(
            r"(?i)^(?:✅|((?:{word})(?:\s*\(\s*{REF}[^)]*\)|,?\s+{REF})+|(?:{word}|complete)(?:\s*\([^)]*\))?{end}))"
        ))
        .unwrap()
    });
    let text = clean(body);
    let c = r.captures(&text)?;
    let clause = re(&CLAUSE, r"[,;:(.–—]|\s-\s|\bbut\b");
    let left = clause.split(&text[c[0].len()..]).any(|t| {
        CAVEATS
            .iter()
            .any(|w| norm(t).starts_with(&format!(" {w} ")))
    });
    let done = c
        .get(1)
        .is_none_or(|m| status_state(m.as_str()) == Some(State::Done));
    Some(if done && !left {
        State::Done
    } else {
        State::Partial
    })
}

pub(crate) fn block_words(n: &str) -> bool {
    any(
        n,
        &[
            "blocked",
            "blocked by",
            "waiting on",
            "waiting for",
            "on hold",
        ],
    )
}

/// Whether a text says that what it is about is blocked.
pub(crate) fn says_blocked(text: &str) -> bool {
    block_words(&norm(text))
}

/// The longest `Item::full_text`, in characters, before it is cut.
pub const MAX_FULL_TEXT: usize = 8000;

pub fn clean(s: &str) -> String {
    clean_with_full(s).0
}

/// Links reduced to their label.
pub(crate) fn labels(s: &str) -> std::borrow::Cow<'_, str> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    re(&LINK, r"\[([^\]]*)\]\([^)]*\)").replace_all(s, "$1")
}

/// One line, with its white space collapsed.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One line without Markdown's marks, however long it is.
pub(crate) fn plain(s: &str) -> String {
    let bare = labels(s)
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    squash(&bare)
}

/// `clean`, and the whole text when the short one had to be shortened. The long form keeps `**` and backticks so the app can
/// show them as bold and code; links are reduced to their label and white space is collapsed, as in the short form.
pub(crate) fn clean_with_full(s: &str) -> (String, Option<String>) {
    let linked = labels(s);
    let cut = |t: String, keep: usize| {
        let mut head: String = t.chars().take(keep).collect();
        head.push('…');
        head
    };
    let t = plain(s);
    if t.chars().count() <= 240 {
        return (t, None);
    }
    let full = squash(&linked);
    let full = if full.chars().count() > MAX_FULL_TEXT {
        cut(full, MAX_FULL_TEXT)
    } else {
        full
    };
    (cut(t, 239), Some(full))
}

pub fn pr_refs(s: &str) -> Vec<u32> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"(?i)(?:\bPRs?\s*#?|\bpull request\s*#?|#)(\d{1,6})\b");
    let mut v: Vec<u32> = r
        .captures_iter(s)
        .filter_map(|c| c[1].parse().ok())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

pub(crate) fn split_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

pub(crate) fn is_separator(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            c.len() >= 2 && c.chars().all(|ch| ch == '-' || ch == ':')
        })
}

/// Whether a line, without its indentation, is a row of a list.
pub(crate) fn is_list_row(t: &str) -> bool {
    let number = t.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = match t.starts_with(['-', '*', '+']) {
        true => &t[1..],
        false if number.len() < t.len() => match number.strip_prefix(['.', ')']) {
            Some(r) => r,
            None => return false,
        },
        false => return false,
    };
    rest.starts_with(char::is_whitespace)
}

/// Whether a line below a list row or its text can be more of that text, as Markdown has it whatever its indentation is.
pub(crate) fn is_more_text(line: &str) -> bool {
    static NEW: OnceLock<Regex> = OnceLock::new();
    let new = re(
        &NEW,
        r"^\s*(?:[-*+]\s|\d+[.)]\s|#{1,6}\s|\||```|~~~|<!--|>)",
    );
    !line.trim().is_empty() && !new.is_match(line) && done_when::line_below(line).is_none()
}

/// How far a line is indented, in columns: a tab goes to the next multiple of four.
fn indentation(line: &str) -> usize {
    let space = line.chars().take_while(|c| c.is_whitespace());
    space.fold(0, |at, c| if c == '\t' { at + 4 - at % 4 } else { at + 1 })
}

/// A stable id at the start of a row: `Q54`, `HD-131`, `OQ-3`. Priorities (`P0` to `P3`) are not ids.
pub fn row_id(text: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"^(?:[A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})\b");
    let m = r
        .find(text.trim_start_matches(|c: char| c == '[' || c.is_whitespace()))?
        .as_str();
    let is_priority = m.len() == 2 && m.starts_with('P') && matches!(m.as_bytes()[1], b'0'..=b'3');
    if is_priority {
        None
    } else {
        Some(m.to_string())
    }
}

/// A column that says when a row will be done, not whether it is.
fn is_target(name: &str) -> bool {
    any(
        name,
        &[
            "done when",
            "done if",
            "done means",
            "done criteria",
            "done looks like",
            "definition of done",
        ],
    )
}

/// The first column named after a status. A "Done when" column is not one.
fn status_named(header: &[String]) -> Option<usize> {
    header.iter().map(|c| norm(c)).position(|n| {
        any(&n, &["status", "state", "progress"]) || (has(&n, "done") && !is_target(&n))
    })
}

/// A table that gives the meaning of each status, right after it. It explains words; its rows are not work.
fn is_legend(header: &[String]) -> bool {
    status_named(header)
        .and_then(|ix| header.get(ix + 1))
        .map(|c| norm(c))
        .is_some_and(|n| any(&n, &["meaning", "means"]) && !is_target(&n))
}

/// The column of a table that says how far a row is.
pub(crate) fn status_col(header: &[String]) -> Option<usize> {
    status_named(header).filter(|_| !is_legend(header))
}

/// Where the Status cell of a row is. An unescaped `|` in a cell adds cells: read a last-column Status from the end, else look for the
/// shifted cell.
pub(crate) fn status_cell(cells: &[String], ix: usize, width: usize) -> usize {
    let extra = cells.len().saturating_sub(width);
    if extra > 0 && ix + 1 == width {
        cells.len() - 1
    } else {
        // a stray pipe before the Status column shifts it right by up to `extra` cells
        (ix..=ix + extra)
            .find(|&j| cells.get(j).is_some_and(|c| status_state(c).is_some()))
            .unwrap_or(ix)
    }
}

/// Whether a line is the cut line for the first release: `<!-- cut line: first release -->`, or a table row that says only
/// `Cut line: first release`. It is no item. A table is read as if it were not there, and a list as if the line were empty.
pub fn is_cut_line(line: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(
        &R,
        r"(?i)^\s*(?:<!--\s*cut line:\s*first release\s*-->|\|[\s|—–-]*[*_]*cut line:\s*first release[*_]*\s*\|[\s|—–-]*)\s*$",
    );
    r.is_match(line)
}

/// Whether a table's header stands here, with the line under it: below a comment, a table can be written anew.
pub(crate) fn starts_table(lines: &[&str], at: usize) -> bool {
    let divides = |i: usize| {
        let row = lines.get(i).filter(|l| l.trim_start().starts_with('|'));
        row.map(|l| planning::divider(&split_row(l)))
    };
    divides(at) == Some(false) && divides(at + 1) == Some(true)
}

/// Whether the line under a table's header follows line `at`, a cut line between them left out.
pub(crate) fn divided(lines: &[&str], at: usize) -> bool {
    let mut next = lines.iter().skip(at + 1).filter(|l| !is_cut_line(l));
    next.next()
        .is_some_and(|l| l.trim_start().starts_with('|') && planning::divider(&split_row(l)))
}

/// The number of the first cut line, from 1. One in a code block is only quoted.
pub(crate) fn cut_line(text: &str) -> Option<u32> {
    let mut in_code = false;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if (t.starts_with("```") || t.starts_with("~~~")) && !is_code_in_text(line) {
            in_code = !in_code;
        } else if !in_code && is_cut_line(line) {
            return Some(n as u32 + 1);
        }
    }
    None
}

/// The columns of a table that hold an acceptance check, the one that names the task, and how many it has.
#[derive(Default)]
struct Checks {
    cols: Vec<usize>,
    /// Those that hold a goal, a value or an effort.
    marks: Vec<Option<&'static str>>,
    names: Vec<String>,
    width: usize,
}

impl Checks {
    fn of(header: &str) -> Checks {
        let cells = done_when::cells(header);
        let is = |c: &usize| done_when::is_header(&cells[*c].0);
        let cols = (0..cells.len()).filter(is).collect();
        let names: Vec<String> = cells.into_iter().map(|(c, _)| c).collect();
        Checks {
            cols,
            marks: planning::mark_columns(&names),
            width: names.len(),
            names,
        }
    }

    /// Which of these cells of a row, as [`split_row`] makes them, are marks. None where the row has more or fewer cells than the table.
    fn marks_in(
        &self,
        line: &str,
        filled: &[(usize, &str)],
    ) -> (Vec<usize>, Vec<Option<&'static str>>) {
        if self.marks.iter().all(Option::is_none) {
            return Default::default();
        }
        let cells = done_when::cells(line);
        if cells.len() != self.width {
            return Default::default();
        }
        // a cell with a `\|` is several of them
        let each = self.marks.iter().zip(&cells);
        let columns: Vec<_> = each
            .flat_map(|(mark, (_, n))| std::iter::repeat_n(*mark, *n))
            .collect();
        (planning::marks(&columns, filled), columns)
    }
}

/// Whether a table column says what a row is: each word of its name is one of these, as in "Task description". What another column holds is
/// not known.
pub(crate) fn is_task(header: &str) -> bool {
    const WORDS: &[&str] = &[
        "task",
        "tasks",
        "item",
        "items",
        "feature",
        "features",
        "story",
        "stories",
        "ticket",
        "tickets",
        "requirement",
        "requirements",
        "deliverable",
        "deliverables",
        "work",
        "action",
        "title",
        "name",
        "description",
        "summary",
        "what",
    ];
    let name = norm(header);
    let name = name.trim().trim_start_matches("user ");
    let story = |w: &str| w.starts_with("stor");
    let user = name.len() < norm(header).trim().len();
    let mut words = name.split_whitespace().peekable();
    // a "User name" is about a person
    words.peek().is_some_and(|w| !user || story(w)) && words.all(|w| WORDS.contains(&w))
}

/// Whether a table cell holds only an id, a number or a priority: `US-1.2`, `[A1]`, `T1a (P1)`, `3)`. Not a word with a digit in it, as `2FA`.
pub(crate) fn is_only_an_id(cell: &str) -> bool {
    static P: OnceLock<Regex> = OnceLock::new();
    static R: OnceLock<Regex> = OnceLock::new();
    let priority = re(&P, r"(?:^|\W)P[0-3]\W*$");
    let r = re(
        &R,
        r"^\W*(?:[A-Za-z]{1,5}-|[A-Z]{6,}-|[A-Z]{1,3}|[a-z])?\d+(?:[./-][A-Z]?\d+)*[a-d]?\W*$",
    );
    let cell = clean(cell);
    let id = priority.replace(&cell, "");
    !id.chars().any(char::is_alphabetic) || r.is_match(&id)
}

/// The column that says what a row is, where its first two cells hold an acceptance check: `own` are those that are left of them, `others`
/// the further cells that say something. Without one of a known name (see [`is_task`]) the row keeps only `own`.
pub(crate) fn stand_in(
    header: &[String],
    own: &[(usize, &str)],
    others: &[(usize, &str)],
) -> Option<usize> {
    let names = |(n, _): &&(usize, &str)| is_task(&header[*n]);
    if own.iter().filter(names).any(|(_, c)| !is_only_an_id(c)) {
        return None;
    }
    let known: Vec<_> = others.iter().filter(names).collect();
    let words = known.iter().find(|(_, c)| !is_only_an_id(c));
    words.or(known.first()).map(|(n, _)| *n)
}

/// Whether a table cell says nothing.
pub(crate) fn is_blank(cell: &str) -> bool {
    matches!(cell.trim(), "" | "—" | "-")
}

/// Stands for the title of a row that says nothing but its acceptance check.
const NO_TITLE: &str = "(a row with only an acceptance check)";

/// The most places in a row where a check is looked at for having been cut.
const MAX_CUTS: usize = 16;

/// What a row says, as the file has it.
struct Body {
    /// All of it. The item's text and hash come from this.
    whole: String,
    /// Without its acceptance check: the row's own words, and all that says what state it is in.
    own: String,
    check: Option<String>,
    /// See [`crate::model::Source`].
    source: Source,
}

impl Body {
    fn of(whole: &str) -> Body {
        let (own, check) = done_when::split(whole);
        Body {
            whole: whole.to_string(),
            own,
            check,
            source: Source {
                row: squash(whole),
                ..Default::default()
            },
        }
    }

    /// Of a table row. `whole` is its text; `text` are the cells of [`split_row`] that say what it is, each with its place in `line`;
    /// `status` is the place of the one that says its state.
    fn of_cells(
        whole: String,
        text: &[(usize, &str)],
        status: Option<usize>,
        line: &str,
        table: &Checks,
    ) -> Body {
        let cells = done_when::cells(line);
        // `split_row` makes several cells of one that has a `\|`
        let each = cells.iter().enumerate();
        let of: Vec<usize> = each
            .flat_map(|(at, (_, n))| std::iter::repeat_n(at, *n))
            .collect();
        let mut at: Vec<usize> = text
            .iter()
            .filter_map(|(n, _)| of.get(*n))
            .copied()
            .collect();
        at.dedup();
        // with cells too many, a cell can be that much further on than its column
        let extra = cells.len().saturating_sub(table.width);
        let near = |c: usize, at: usize| (c..=c + extra).contains(&at);
        // a check with a plain `|` in it goes on in the next cells
        let (mut col, mut open) = (None, None);
        let of_check: Vec<bool> = cells
            .iter()
            .enumerate()
            .map(|(at, (cell, _))| {
                let after = |c: Option<usize>| c.is_some_and(|c| near(c, at));
                if table.cols.binary_search(&at).is_ok() {
                    col = Some(at);
                }
                let is = after(col) || after(open);
                if done_when::is_open(cell) {
                    open = Some(at);
                }
                is
            })
            .collect();
        // and so it does in a row that lacks a cell, however many others it has too many
        let texts: Vec<_> = cells.iter().map(|(c, _)| c.as_str()).collect();
        let starts = table.cols.iter().flat_map(|c| *c..=*c + extra);
        let tails: Vec<_> = starts
            .take(MAX_CUTS)
            .map(|c| c + 1..=c + done_when::cut_into(&texts, c))
            .filter(|tail| !tail.is_empty())
            .collect();
        let is_check = |at: usize| of_check[at] || tails.iter().any(|t| t.contains(&at));
        let split: Vec<_> = cells.iter().map(|(c, _)| done_when::split(c)).collect();
        // a check among the first cells does not take the place of the task
        let instead = at.iter().any(|c| is_check(*c));
        let status = status.and_then(|n| of.get(n));
        let filled = (0..cells.len())
            .filter(|n| Some(n) != status && !is_check(*n) && !is_blank(&cells[*n].0))
            // a check in the cell says nothing of the row
            .map(|n| (n, split[n].0.trim()));
        let (shown, others): (Vec<_>, Vec<_>) = filled.partition(|(n, _)| at.contains(n));
        let task = |n: usize| extra == 0 && table.names.get(n).is_some_and(|h| is_task(h));
        // of one cell with a `\|` both parts were taken, and so not the cell after it
        let short = at.len() < text.len();
        let task_elsewhere = !shown.iter().any(|(n, c)| task(*n) && !is_only_an_id(c))
            && (instead && !tails.is_empty()
                || (instead || short) && others.iter().any(|(n, _)| extra > 0 || task(*n))
                || !others.is_empty() && shown.iter().all(|(_, c)| is_only_an_id(c)));
        if instead && extra == 0 {
            // where a cell is missing, nothing says in which column those after the cut are
            let sure = |n: &usize| tails.iter().all(|t| n < t.start());
            let others: Vec<_> = others.into_iter().filter(|(n, _)| sure(n)).collect();
            at.extend(stand_in(&table.names, &shown, &others));
        }
        let own = match at
            .iter()
            .any(|c| is_check(*c) || split[*c].0 != cells[*c].0)
        {
            true => {
                let own = at.iter().filter(|c| !is_check(**c));
                let own = own.map(|c| (split[*c].0.trim(), split[*c].0 != cells[*c].0));
                let own: Vec<_> = own.filter(|(c, _)| !c.is_empty()).collect();
                let mut out = String::new();
                for (ix, (cell, cut)) in own.iter().enumerate() {
                    out.push_str(cell);
                    if let Some((next, _)) = own.get(ix + 1) {
                        out.push_str(if *cut {
                            crate::depends::stop(cell, next)
                        } else {
                            ""
                        });
                        out.push_str(" — ");
                    }
                }
                out
            }
            false => join(text.iter().map(|(_, c)| *c)),
        };
        let cols = table.cols.iter().filter(|_| extra == 0);
        let column = cols
            .filter_map(|c| cells.get(*c))
            .find_map(|(c, _)| done_when::said(c));
        // where cells are too many or a check was cut, the task can be in one that is taken for the check
        let unsure = extra > 0 || !tails.is_empty();
        let named = (0..cells.len()).filter(|n| Some(n) != status && (unsure || !is_check(*n)));
        let named = named.map(|n| (n, split[n].0.trim()));
        let mut named: Vec<_> = named.filter(|(_, c)| !is_blank(c)).collect();
        let all = join_plain(&named);
        if extra == 0 {
            let marks = planning::marks(&table.marks, &named);
            named.retain(|(n, _)| !marks.contains(n));
        }
        let name = join_plain(&named);
        let source = Source {
            row: squash(line),
            task_elsewhere,
            all: (all != name).then_some(all),
            name,
            ..Default::default()
        };
        Body {
            whole,
            own,
            check: column.or_else(|| split.into_iter().find_map(|(_, check)| check)),
            source,
        }
    }

    fn says_blocked(&self) -> bool {
        says_blocked(&self.own)
    }
}

fn join_plain(cells: &[(usize, &str)]) -> String {
    let cells: Vec<_> = cells.iter().map(|(_, c)| *c).collect();
    plain(&cells.join("; "))
}

fn join<'a>(cells: impl IntoIterator<Item = &'a str>) -> String {
    cells.into_iter().collect::<Vec<_>>().join(" — ")
}

fn make(
    file: &str,
    line: usize,
    section: &str,
    body: Body,
    state: State,
    kind: Kind,
) -> Option<Item> {
    let (text, _) = clean_with_full(&body.whole);
    // a parenthetical fragment is a wrapped continuation line, not a task; a mark before the text is none
    let fragment = || {
        let own = planning::without_marks(&text);
        own.is_empty() || own.starts_with('(')
    };
    if text.chars().count() < 3 || text.starts_with('(') && fragment() {
        return None;
    }
    let (mut title, full_text) = clean_with_full(&body.own);
    if !title.chars().any(char::is_alphanumeric) && title != text {
        title = NO_TITLE.into();
    }
    let refs = pr_refs(&title);
    let hash = crate::queue::item_hash(&text);
    let row_id = row_id(&title);
    Some(Item {
        id: String::new(),
        bare: (title != text).then_some(title),
        text,
        state,
        kind,
        file: file.to_string(),
        line: line as u32,
        section: section.to_string(),
        refs,
        tag: None,
        hash,
        row_id,
        full_text,
        depends: None,
        done_when: body.check,
        source: body.source,
    })
}

/// Puts a further line of a text at its end.
fn go_on(text: &mut String, line: &str) {
    let line = squash(line);
    if !text.is_empty() && !line.is_empty() {
        text.push(' ');
    }
    text.push_str(&line);
}

/// Whether a line ends the text before it, though [`is_more_text`] takes it for more: a rule, or no more than a closing tag.
fn ends_text(line: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let rule = r"^\s*(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,}|</[A-Za-z][A-Za-z0-9-]*\s*>\s*)$";
    re(&R, rule).is_match(line)
}

/// Whether a line begins with code between three backticks or more, which opens no block: the marks close in the line itself.
pub(crate) fn is_code_in_text(line: &str) -> bool {
    let text = line.trim_start();
    text.starts_with("```") && text.trim_start_matches('`').contains('`')
}

/// The column where the text of a list row begins, a checkbox included.
fn text_column(row: &str) -> usize {
    let text = row.trim_start();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let mark = indentation(row) + digits + 1;
    let after = text.get(digits + 1..).unwrap_or_default();
    // a tab goes on from where the mark ends
    let from = after.chars().take_while(|c| c.is_whitespace());
    let begins = from.fold(
        mark,
        |at, c| if c == '\t' { at + 4 - at % 4 } else { at + 1 },
    );
    // from five spaces on, all but the first are part of the text
    match begins - mark {
        1..=4 => begins,
        _ => mark + 1,
    }
}

/// Whether a line right below the text of the list row `row` is more of it, though [`is_more_text`] takes it for something else: only a
/// list from 1 on can begin in it, and a line with a "|" is no table without the line of dashes below it.
fn is_still_text(line: &str, next: Option<&&str>, row: &str) -> bool {
    let text = line.trim_start();
    if text.starts_with('|') {
        // one dash in a cell is enough
        let dashes = |c: &String| {
            let c = c.trim().trim_start_matches(':').trim_end_matches(':');
            !c.is_empty() && c.bytes().all(|b| b == b'-')
        };
        return !next.is_some_and(|n| n.contains('|') && split_row(n).iter().all(dashes));
    }
    if is_code_in_text(text) {
        return true;
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    // before the column where the text of the row begins, it is a list beside the row
    let inside = indentation(line) >= text_column(row);
    inside && digits > 0 && &text[..digits] != "1" && is_list_row(text)
}

/// A "Done when:" line below a row, while the lines after it are more of the check: its text goes on, or they are nested in it.
struct Below {
    /// The item that the check is of.
    item: usize,
    indent: usize,
    /// It is no list row, so a list right below it, as far in as it is, is what it means.
    list: bool,
    /// That list has begun, or has to come: the line says nothing itself, or announces it. Then an empty line does not part them.
    begun: bool,
    /// The rows of that list can have checkboxes, though those are items too: the line announces them.
    boxes: bool,
    /// Whether the line before was text that can go on.
    open: bool,
    /// The mark that a code block of it was opened with, while it is open. Its lines are more of it, however they are indented.
    fence: Option<String>,
}

impl Below {
    fn takes(&mut self, line: &str, indent: usize) -> bool {
        if let Some(mark) = &self.fence {
            // only as long a mark of the same kind ends it, with nothing after it
            let end = line.trim();
            if end.starts_with(mark.as_str()) && end.chars().all(|c| mark.starts_with(c)) {
                self.fence = None;
            }
            self.open = false;
            return true;
        }
        let text = line.trim_start();
        let mark: String = match text.chars().next() {
            Some(c @ ('`' | '~')) => text.chars().take_while(|x| *x == c).collect(),
            _ => String::new(),
        };
        let code = mark.len() >= 3;
        let fence = code && !is_code_in_text(line);
        if line.trim().is_empty() {
            self.open = false;
            self.list &= self.begun;
            return true;
        }
        let row = is_list_row(line.trim_start());
        let more = is_more_text(line) && !ends_text(line);
        let same = indent == self.indent && row && !ends_text(line);
        static BOX: OnceLock<Regex> = OnceLock::new();
        let boxed = re(&BOX, r"^\s*(?:[-*+]|\d+[.)])\s+\[[ xX~/\-]\]\s").is_match(line);
        let listed =
            self.list && same && (self.boxes || !boxed) && done_when::line_below(line).is_none();
        self.begun |= listed;
        // a code block, a table or a quote right below is what the text before it speaks of
        let block = code || line.trim_start().starts_with(['|', '>']);
        let takes = indent > self.indent || listed || self.open && (more || block);
        self.open = row || more || block;
        self.fence = (takes && fence).then_some(mark);
        takes
    }
}

pub fn parse_markdown(rel_path: &str, text: &str, role: &FileRole) -> Vec<Item> {
    static CB: OnceLock<Regex> = OnceLock::new();
    static BUL: OnceLock<Regex> = OnceLock::new();
    static HEAD: OnceLock<Regex> = OnceLock::new();
    let cb = re(&CB, r"^(\s*)[-*+]\s+\[([ xX~/\-])\]\s+(.*\S.*)$");
    let bul = re(&BUL, r"^(\s*)(?:[-*+]|\d+[.)])\s+(.*\S.*)$");
    let head = re(&HEAD, r"^(#{1,6})\s+(.*?)\s*#*\s*$");

    static STATUS: OnceLock<Regex> = OnceLock::new();
    let status_re = re(
        &STATUS,
        r"(?i)^\s*(?:[-*+]\s+)?[*_]*status[*_]*\s*[:：]\s*[*_]*\s*(.*\S)\s*$",
    );
    let mut spec_done = false;
    let mut spec_status_seen = false;
    let mut items: Vec<Item> = Vec::new();
    let mut heads: Vec<(usize, String)> = Vec::new();
    let mut in_code = false;
    // (status column, header line, header cell count, header names a task column)
    let mut table: Option<(Option<usize>, usize, usize, bool)> = None;
    let mut waits_col = None;
    let mut checks = Checks::default();
    // the list rows that the line is nested in: their indentation and line
    let mut above: Vec<(usize, usize)> = Vec::new();
    // whether the line before is the text of a list row
    let mut in_text = false;
    // the list item whose text the next line can go on with
    let mut goes_on: Option<usize> = None;
    let mut below: Vec<Below> = Vec::new();
    let mut legend = false;

    let lines: Vec<&str> = text.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        let line = *raw;
        let ln = i + 1;
        let line = match !in_code && is_cut_line(line) {
            // a table goes on after it, and a list as after an empty line
            true if table.is_some() && !starts_table(&lines, i + 1) => continue,
            true if line.trim_start().starts_with('|') => continue,
            true => "",
            false => line,
        };
        let indent = indentation(line);
        goes_on = goes_on.filter(|at| {
            let row = lines[items[*at].line as usize - 1];
            let text = is_more_text(line) && !ends_text(line);
            text || is_still_text(line, lines.get(i + 1), row)
        });
        if let Some(item) = goes_on {
            go_on(&mut items[item].source.row, line);
        }
        below.retain_mut(|b| b.takes(line, indent));
        if !below.is_empty() {
            // a check that is too long to be approved needs no more: a file can have many that each go on to its end
            let more: String = squash(line)
                .chars()
                .take(done_when::MAX_CHECK + 1)
                .collect();
            below.retain(|b| {
                let check = items[b.item].source.check.get_or_insert_default();
                go_on(check, &more);
                check.chars().count() <= done_when::MAX_CHECK
            });
        }
        let more = in_text && is_more_text(line) || goes_on.is_some();
        in_text = more || is_list_row(line.trim_start());
        let stays = more || line.trim().is_empty();
        while !stays && above.last().is_some_and(|(at, _)| *at >= indent) {
            above.pop();
        }
        let mark = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        // in a block, such a line is code as any other
        if mark && !is_code_in_text(line) {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let section = || {
            heads
                .iter()
                .rev()
                .take(2)
                .map(|h| h.1.as_str())
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" › ")
        };
        let cur_heading_state = heads.last().and_then(|h| heading_state(&h.1)).or_else(|| {
            if role.spec {
                heads
                    .iter()
                    .rev()
                    .find_map(|h| spec_heading_state(&h.1, spec_done))
            } else {
                None
            }
        });

        if role.spec && !spec_status_seen {
            if let Some(c) = status_re.captures(line) {
                spec_status_seen = true;
                let status = clean(&c[1]);
                if let Some(st) = classify_status(&status, false) {
                    spec_done = st == State::Done;
                    let title = heads
                        .iter()
                        .find(|h| h.0 == 1)
                        .map(|h| h.1.clone())
                        .unwrap_or_else(|| {
                            rel_path
                                .rsplit('/')
                                .next()
                                .unwrap_or(rel_path)
                                .trim_end_matches(".md")
                                .to_string()
                        });
                    if let Some(it) = make(
                        rel_path,
                        ln,
                        &section(),
                        Body::of(&format!("{title}: {status}")),
                        st,
                        Kind::Spec,
                    ) {
                        items.push(it);
                    }
                }
                continue;
            }
        }

        if let Some(c) = head.captures(line) {
            let lvl = c[1].len();
            heads.retain(|h| h.0 < lvl);
            heads.push((lvl, clean(&c[2])));
            table = None;
            continue;
        }

        if line.trim_start().starts_with('|') {
            let cells = split_row(line);
            match table {
                None => {
                    // header row: look for a status-like column
                    let status_col = status_col(&cells);
                    legend = is_legend(&cells);
                    checks = Checks::of(line);
                    waits_col = crate::depends::column(&cells).filter(|c| Some(*c) != status_col);
                    // with a "Done when" column and no Status, nothing says whether a row is still to do
                    let unsaid = status_col.is_none() && cells.iter().any(|c| is_target(&norm(c)));
                    let taskish = !unsaid
                        && cells.iter().any(|c| {
                            any(
                                &norm(c),
                                &[
                                    "id", "task", "tasks", "item", "feature", "story", "ticket",
                                    "work",
                                ],
                            )
                        });
                    if !divided(&lines, i) {
                        // `planning` reads no marks there, so they stay words of the row
                        checks.marks.clear();
                    }
                    table = Some((status_col, ln, cells.len(), taskish));
                }
                Some(_) if legend => {}
                Some((status_col, hdr, width, taskish)) => {
                    if ln == hdr + 1 && is_separator(&cells) {
                        continue;
                    }
                    if is_separator(&cells) {
                        continue;
                    }
                    // a short row has lost cells, so its Status cell cannot be found
                    if status_col.is_some() && cells.len() < width {
                        continue;
                    }
                    let ix = status_col.map(|ix| status_cell(&cells, ix, width));
                    let state = match ix {
                        Some(ix) => cells.get(ix).and_then(|c| status_state(c)),
                        None if role.all_in_flight => Some(State::Partial),
                        None if role.active_only => heads
                            .last()
                            .filter(|h| has(&norm(&h.1), "active"))
                            .map(|_| State::Partial),
                        // a task table (an ID, Task or Item column) with no Status column under a backlog-style heading lists work not yet started
                        None if taskish => cur_heading_state.filter(|s| *s == State::Todo),
                        None => None,
                    };
                    let ix_status = ix;
                    // a withdrawn row stays skipped even in an in-flight file
                    let withdrawn = ix
                        .and_then(|i| cells.get(i))
                        .is_some_and(|c| is_withdrawn(c));
                    let state = if role.all_in_flight && !withdrawn {
                        state.or(Some(State::Partial))
                    } else {
                        state
                    };
                    if let Some(mut st) = state {
                        let filled: Vec<(usize, &str)> = cells
                            .iter()
                            .enumerate()
                            .filter(|(ix, c)| Some(*ix) != ix_status && !is_blank(c))
                            .map(|(ix, c)| (ix, c.as_str()))
                            .collect();
                        // the title is of the first two cells beside the marks, so that a mark takes the place of no words of the row
                        let (marks, columns) = checks.marks_in(line, &filled);
                        let own = filled.iter().filter(|(n, _)| !marks.contains(n));
                        let mut own: Vec<_> = own.copied().collect();
                        own.truncate(planning::title_len(&columns, &own));
                        // the text and the hash stay of the first two, unless those are only marks: many rows can have the same
                        let first = filled.get(..2).unwrap_or(&filled);
                        let marked = first.iter().filter(|(n, _)| marks.contains(n)).count();
                        let aside = first.iter().any(|(n, _)| planning::is_aside(&columns, *n));
                        let words = own
                            .iter()
                            .filter(|(n, _)| !planning::is_aside(&columns, *n));
                        let own_text = join(words.map(|(_, c)| *c));
                        let own_text = clean_with_full(&own_text).0;
                        let first = match marked < first.len() || own_text.chars().count() < 3 {
                            true => first,
                            false => &own,
                        };
                        let whole = join(first.iter().map(|(_, c)| *c));
                        let mut body = Body::of_cells(whole, &own, ix_status, line, &checks);
                        if (marked > 0 || aside)
                            && !own_text.is_empty()
                            && own_text != clean_with_full(&body.whole).0
                        {
                            body.source.unmarked = Some(own_text);
                        }
                        if st != State::Done && body.says_blocked() {
                            st = State::Blocked;
                        }
                        if let Some(mut it) = make(rel_path, ln, &section(), body, st, Kind::Table)
                        {
                            // with cells too many, nothing says which one this is
                            let cell = waits_col.filter(|_| cells.len() == width);
                            if let Some(c) = waits_col.filter(|_| cell.is_none()) {
                                let first = c.saturating_sub(width.saturating_sub(cells.len()));
                                let last = c + cells.len().saturating_sub(width);
                                let can_be = cells.iter().enumerate().filter(|(n, _)| {
                                    (first..=last).contains(n) && Some(*n) != ix_status
                                });
                                let can_be: Vec<_> = can_be.map(|(_, c)| clean(c)).collect();
                                it.source.waits =
                                    it.source.task_elsewhere.then(|| can_be.join(", "));
                            }
                            it.depends = cell
                                .and_then(|c| cells.get(c))
                                .map(|c| clean(c))
                                .filter(|c| c.chars().any(char::is_alphanumeric));
                            items.push(it);
                        }
                    }
                }
            }
            continue;
        }
        table = None;

        // the acceptance check of the row it is nested in, and no item of its own; one that is under no item is read as any line
        if let (Some(said), Some((_, row))) = (done_when::line_below(line), above.last()) {
            let withdrawn = |l: &str| cb.captures(l).is_some_and(|c| &c[2] == "-");
            if let Some(at) = items.iter().rposition(|i| i.line == *row as u32) {
                let it = &mut items[at];
                if it.done_when.is_none() {
                    it.done_when = done_when::said(said);
                    let gone = said.is_empty() && line.contains("[-]");
                    // one that is nested in another of the same row was read with it
                    if !gone && below.iter().all(|b| b.item != at) {
                        go_on(it.source.check.get_or_insert_default(), said);
                        let boxes = said.is_empty() || said.trim_end().ends_with(':');
                        below.push(Below {
                            item: at,
                            indent,
                            list: !is_list_row(line.trim_start()),
                            begun: boxes,
                            boxes,
                            open: true,
                            fence: None,
                        });
                    }
                }
                continue;
            } else if withdrawn(lines[row - 1]) {
                continue;
            }
        }
        // a line that is the text of a row has nothing nested in it
        if goes_on.is_none() && is_list_row(line.trim_start()) {
            above.push((indent, ln));
        }

        if let Some(c) = cb.captures(line) {
            let mark = &c[2];
            let mut st = match mark {
                "x" | "X" => State::Done,
                "~" | "/" => State::Partial,
                "-" => continue, // withdrawn
                _ => State::Todo,
            };
            let body = Body::of(&c[3]);
            if st != State::Done
                && (body.says_blocked() || cur_heading_state == Some(State::Blocked))
            {
                st = State::Blocked;
            }
            if let Some(it) = make(rel_path, ln, &section(), body, st, Kind::Checkbox) {
                goes_on = Some(items.len());
                items.push(it);
            }
            continue;
        }

        // bare bullets only count in tracker files, at the top level, with a meaning from the file or heading
        if let Some(c) = bul.captures(line).filter(|_| goes_on.is_none()) {
            if c[1].len() > 1 {
                continue;
            }
            let st = cur_heading_state.or(role.default_state);
            if let Some(mut st) = st {
                let body = Body::of(&c[2]);
                // a long bullet is prose, not a task; a ticket field belongs to the ticket above it
                let most = if role.spec { 240 } else { 160 };
                if planning::without_marks(&body.own).chars().count() > most
                    || is_field_label(&body.own)
                {
                    continue;
                }
                let own = leading_done(&body.own).filter(|_| st != State::Done);
                if let Some(own) = own {
                    st = own;
                } else if st != State::Done && body.says_blocked() {
                    st = State::Blocked;
                }
                if let Some(it) = make(rel_path, ln, &section(), body, st, Kind::Bullet) {
                    goes_on = Some(items.len());
                    items.push(it);
                }
            }
        }
    }
    for it in items.iter_mut().filter(|i| i.kind != Kind::Table) {
        let (own, check) = done_when::split(&it.source.row);
        it.source.name = plain(&own);
        it.source.unclosed = done_when::is_open(&it.source.row);
        // one in the row that goes on in a further line of it
        if it.source.check.is_none() && check != it.done_when {
            it.source.check = check;
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role() -> FileRole {
        FileRole {
            default_state: None,
            all_in_flight: false,
            spec: false,
            active_only: false,
        }
    }

    #[test]
    fn keeps_what_the_depends_on_column_says() {
        let role = role_for("ROADMAP.md").unwrap();
        let of = |text: &str| -> Vec<Option<String>> {
            let rows = parse_markdown("ROADMAP.md", text, &role).into_iter();
            rows.map(|i| i.depends).collect()
        };
        let text = "| ID | Task | Depends on | Status |\n|---|---|---|---|\n| A1 | Shed | — | todo |\n| A2 | Door | **A1**, A3 | todo |\n| A3 | Roof | A1 | A2 | todo |\n";
        // the last row has a cell too many
        assert_eq!(of(text), [None, Some("A1, A3".into()), None]);
        assert_eq!(of(&text.replace("Depends on", "Notes")), [None, None, None]);
        assert_eq!(of("- [ ] X, depends on A1\n"), [None]);
    }

    #[test]
    fn a_shortened_row_also_carries_its_whole_text() {
        let tail = format!("{} `run()` **now** [the end](http://x)", "word ".repeat(60));
        let md = format!("# Roadmap\n- [ ] Q7 short **row** `x`\n- [ ] Q8 long {tail}\n");
        let it = parse_markdown("ROADMAP.md", &md, &role());
        assert_eq!(
            (it[0].text.as_str(), &it[0].full_text),
            ("Q7 short row x", &None)
        );
        let full = it[1].full_text.as_deref().unwrap();
        assert_eq!(it[1].text.chars().count(), 240);
        assert!(it[1].text.ends_with('…') && !it[1].text.contains('`'));
        assert!(
            full.starts_with("Q8 long word") && full.ends_with("`run()` **now** the end"),
            "{full}"
        );
        assert_eq!(
            it[1].hash,
            crate::queue::item_hash(&it[1].text),
            "the digest is of the short text"
        );
        assert_eq!(clean(&tail).chars().count(), 240);
    }

    #[test]
    fn the_whole_text_has_an_upper_bound() {
        let at = "é".repeat(MAX_FULL_TEXT);
        assert_eq!(clean_with_full(&at).1.unwrap(), at);
        let over = clean_with_full(&"é".repeat(MAX_FULL_TEXT + 50)).1.unwrap();
        assert_eq!(over.chars().count(), MAX_FULL_TEXT + 1);
        assert!(over.ends_with('…'));
    }

    #[test]
    fn a_list_line_that_starts_with_a_done_mark_is_done() {
        let spec = role_for("docs/specs/a.md").unwrap();
        let md = "# Compare\n\n## 13. Phasing\n\n1. Done (#26): core `file_versions`, with tests.\n2. **Done (#29):** open-in-editor actions.\n3. Merged #12 - blocked by nothing now\n4. Shipped in PR #30, 2026-12-01: suggestions\n5. \u{2705} Login\n6. Done (#5, not wired yet): sync\n7. Merged view of branches\n8. Complete the move: all files\n9. Done when the tests pass: export\n10. Built-in editor\n11. Released files are listed\n12. Done (#26) core parser\n13. Complete PR #12: answer the review\n14. Complete (#12): the review\n15. Done (#5): sync, not yet wired\n16. Done (#9): list branches not yet merged\n17. Built (v2) editor\n";
        let states = |md: &str, role: &FileRole| -> Vec<State> {
            let rows = parse_markdown("docs/specs/a.md", md, role).into_iter();
            rows.map(|i| i.state).collect()
        };
        use State::*;
        assert_eq!(
            states(md, &spec),
            [
                Done, Done, Done, Done, Done, Partial, Todo, Todo, Todo, Todo, Todo, Done, Todo,
                Done, Partial, Done, Todo
            ]
        );
        let next = "## Next\n- Done (#1): a thing\n- Another thing\n- [ ] Done (#2): the box says it is open\n## Notes\n- Done (#3): prose\n";
        assert_eq!(states(next, &role()), [Done, Todo, Todo]);
        let done = "## Done\n- Done (#5, not wired yet): sync\n";
        assert_eq!(states(done, &role()), [Done], "the heading already said so");
    }

    #[test]
    fn checkboxes_and_sections() {
        let md = "# Roadmap\n## Phase 1\n- [x] Login page\n- [~] Sync engine PR #12\n- [ ] Export\n- [ ] Billing blocked by legal\n- [-] dropped idea\n";
        let it = parse_markdown("ROADMAP.md", md, &role());
        assert_eq!(it.len(), 4);
        assert_eq!(it[0].state, State::Done);
        assert_eq!(it[1].state, State::Partial);
        assert_eq!(it[1].refs, vec![12]);
        assert_eq!(it[2].state, State::Todo);
        assert_eq!(it[3].state, State::Blocked);
        assert_eq!(it[0].section, "Roadmap › Phase 1");
        assert_eq!(it[0].line, 3);
    }

    #[test]
    fn specs_use_their_status_line_phasing_and_open_questions() {
        let md = "# Core split\n\nStatus: proposal, nothing built.\n\n## Phasing\n\n1. Extract the crate\n2. Publish the mod\n- not a long one but fine\n\n## Notes\n\n- prose bullet\n\n## Open questions\n\n- Which license?\n";
        let spec = FileRole {
            default_state: None,
            all_in_flight: false,
            spec: true,
            active_only: false,
        };
        let it = parse_markdown("docs/specs/a.md", md, &spec);
        let got: Vec<(Kind, State, &str)> = it
            .iter()
            .map(|i| (i.kind, i.state, i.text.as_str()))
            .collect();
        assert_eq!(
            got[0],
            (
                Kind::Spec,
                State::Todo,
                "Core split: proposal, nothing built."
            )
        );
        assert_eq!(got[1], (Kind::Bullet, State::Todo, "Extract the crate"));
        assert_eq!(got[2].2, "Publish the mod");
        assert_eq!(
            *got.last().unwrap(),
            (Kind::Bullet, State::Blocked, "Which license?")
        );
        assert!(!got.iter().any(|g| g.2 == "prose bullet"));
        // the same text in an ordinary file is not a spec
        assert!(parse_markdown("NOTES.md", md, &role()).is_empty());
        // a finished spec marks its phases done
        let done = parse_markdown(
            "s.md",
            "# S\nStatus: implemented and shipped\n## Phases\n1. One\n",
            &spec,
        );
        assert_eq!(done[1].state, State::Done);
    }

    #[test]
    fn roles_by_folder() {
        assert!(role_for("docs/specs/x.md").unwrap().spec);
        assert!(role_for("plans/x.md").unwrap().spec);
        assert!(role_for("docs/other/x.md").is_none());
        assert!(role_for("ROADMAP.md").is_some_and(|r| !r.spec));
        let r = role_for("specs/BACKLOG.md").unwrap();
        assert!(r.spec && r.default_state == Some(State::Todo));
        assert!(in_spec_dir("a/Specs/b.md") && !in_spec_dir("specs.md") && !in_spec_dir("a/b.md"));
    }

    #[test]
    fn status_tables() {
        let md = "| Phase | Name | Status |\n|---|---|---|\n| 1 | Core | Merged (PR 5) |\n| 2 | UI | Partly |\n| 3 | Docs | |\n| 4 | Sync | Blocked on keys |\n| 5 | Odd | whatever |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(
            st,
            vec![State::Done, State::Partial, State::Todo, State::Blocked]
        );
        assert_eq!(it[0].text, "1 — Core");
        assert_eq!(it[0].refs, Vec::<u32>::new());
    }

    #[test]
    fn an_indented_done_when_line_is_no_item() {
        let md = "# Roadmap\n## Next\n- [ ] Shed\n  - [ ] Done when: it stands\n - DONE WHEN: it stands\n  * [x] **Done when:** painted\n  1. done when : dry\n- Door\n done when: it shuts\n- [ ] Done when the roof holds: paint\n- Done when: at the top level\n";
        let got: Vec<String> = parse_markdown("ROADMAP.md", md, &role())
            .into_iter()
            .map(|i| i.text)
            .collect();
        assert_eq!(
            got,
            [
                "Shed",
                "Door",
                "Done when the roof holds: paint",
                "Done when: at the top level"
            ]
        );
    }

    #[test]
    fn the_words_of_a_check_block_nothing() {
        let md = "# Roadmap\n## Next\n- [ ] A (done when: a blocked row says why)\n- B (done when: nothing is waiting on (anyone))\n- [ ] C is blocked (done when: it runs)\n\n| Task | Status |\n|---|---|\n| D (done when: the on hold mark shows) | todo |\n";
        let got: Vec<State> = parse_markdown("ROADMAP.md", md, &role())
            .iter()
            .map(|i| i.state)
            .collect();
        use State::*;
        assert_eq!(got, [Todo, Todo, Blocked, Todo]);
    }

    #[test]
    fn a_check_does_not_make_a_bullet_too_long_to_be_a_task() {
        let check = "it opens ".repeat(30);
        let md = format!("## Backlog\n- Export the report (done when: {check})\n");
        assert_eq!(parse_markdown("ROADMAP.md", &md, &role()).len(), 1);
    }

    #[test]
    fn a_done_when_column_is_not_a_status() {
        for head in [
            "Done when",
            "**Done when** (all of it)",
            "Done means",
            "Definition of done",
            "Done criteria",
        ] {
            let md = format!("## Steps\n\n| Step | What | {head} |\n|---|---|---|\n| AR8 | A reviewer | No review is open |\n| AR9 | A loop | |\n");
            assert!(
                parse_markdown("docs/specs/a.md", &md, &role()).is_empty(),
                "{head}"
            );
            // the real Status column is still found beside it
            let md = format!(
                "| Step | {head} | Status |\n|---|---|---|\n| AR8 | No review is open | merged |\n"
            );
            let it = parse_markdown("PLAN.md", &md, &role());
            assert_eq!((it.len(), it[0].state), (1, State::Done), "{head}");
        }
        let it = parse_markdown(
            "PLAN.md",
            "| Task | Done |\n|---|---|\n| Shed | yes |\n| Door | |\n",
            &role(),
        );
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(st, [State::Done, State::Todo]);
    }

    #[test]
    fn a_done_when_table_does_not_say_what_is_left_to_do() {
        // phases that may long be built: the spec only says how to tell
        let md = "## 9. Phases\n\n| Phase | Work | Done when |\n|---|---|---|\n| 1 | The workspace | the tests pass |\n| 2 | The command line | |\n";
        let spec = role_for("docs/specs/a.md").unwrap();
        assert!(parse_markdown("docs/specs/a.md", md, &spec).is_empty());
        let md = md.replace("Done when", "Size");
        assert_eq!(parse_markdown("docs/specs/a.md", &md, &spec).len(), 2);
    }

    #[test]
    fn a_table_that_explains_its_statuses_is_not_a_task_list() {
        for head in [
            "| State | Meaning | Next |",
            "| Code | Status | What it means |",
        ] {
            let md = format!("{head}\n|---|---|---|\n| building | in progress | merged |\n| done | done | final |\n");
            assert!(parse_markdown("PLAN.md", &md, &role()).is_empty(), "{head}");
        }
        // nor where a heading, or the file, would give its rows a meaning
        let md = "## Next\n\n| Ticket state | Meaning |\n|---|---|\n| queued | Approved, waits |\n\n| Ticket | Size |\n|---|---|\n| 7 | S |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        assert_eq!((it.len(), it[0].text.as_str()), (1, "7 — S"));
        let md = "| State | Meaning |\n|---|---|\n| building | the agent works |\n";
        let r = role_for("IN_FLIGHT.md").unwrap();
        assert!(parse_markdown("IN_FLIGHT.md", md, &r).is_empty());
        // work on words: the meaning is what is written, the status is how far it is
        let md = "| Term | Meaning | Status |\n|---|---|---|\n| shed | a hut | todo |\n";
        assert_eq!(parse_markdown("PLAN.md", md, &role()).len(), 1);
        let md = "| Status | Item | Meaning |\n|---|---|---|\n| todo | shed | a hut |\n";
        assert_eq!(parse_markdown("PLAN.md", md, &role()).len(), 1);
    }

    #[test]
    fn withdrawn_status_cells_are_skipped_even_when_the_note_says_done() {
        assert_eq!(status_state("dropped (HD-078)"), None);
        assert_eq!(
            status_state("Dropped for now (2026-11-24): replaced by the done PX-38"),
            None
        );
        assert_eq!(status_state("withdrawn, merged elsewhere"), None);
        // a leading "done" followed by a note that mentions dropping something is still done
        assert_eq!(
            status_state("done (#88). Presenter cues dropped (HD-078)"),
            Some(State::Done)
        );
    }

    #[test]
    fn tables_without_status_under_a_later_heading_are_todo() {
        let md = "## PX-10. Later (not part of this delivery)\n\n| ID | Task |\n|---|---|\n| PX-47 | AMD encoders |\n| PX-48 | AV1 output |\n\n## Notes\n\n| Name | Notes |\n|---|---|\n| a | b |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(st, vec![State::Todo, State::Todo]);
    }

    #[test]
    fn caveats_beat_the_todo_words_in_a_done_cell() {
        assert_eq!(
            status_state("done (#5), still open on Windows"),
            Some(State::Partial)
        );
        assert_eq!(
            status_state("done (#81; not yet wired)"),
            Some(State::Partial)
        );
        // a cell that does not lead with a done word keeps its plain meaning
        assert_eq!(status_state("not yet done"), Some(State::Todo));
        assert_eq!(status_state("open"), Some(State::Todo));
    }

    #[test]
    fn withdrawn_rows_stay_skipped_in_in_flight_files() {
        let r = FileRole {
            default_state: Some(State::Partial),
            all_in_flight: true,
            spec: false,
            active_only: false,
        };
        let md = "| ID | Task | Status |\n|---|---|---|\n| 1 | kept | doing |\n| 2 | gone | dropped (superseded) |\n| 3 | odd | whatever |\n";
        let it = parse_markdown("IN_FLIGHT.md", md, &r);
        let t: Vec<&str> = it.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(t, vec!["1 — kept", "3 — odd"]);
    }

    #[test]
    fn a_reference_table_under_a_next_heading_is_not_a_task_list() {
        let md = "## Next\n\n| Command | Description |\n|---|---|\n| run | starts it |\n\n| ID | Task |\n|---|---|\n| 7 | real work |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        assert_eq!(it.len(), 1);
        assert_eq!(it[0].text, "7 — real work");
    }

    #[test]
    fn later_only_labels_a_heading_when_it_leads() {
        assert_eq!(
            heading_state("PX-10. Later (not part of this delivery)"),
            Some(State::Todo)
        );
        assert_eq!(
            heading_state("3. Later, platform and institution (not scheduled)"),
            Some(State::Todo)
        );
        assert_eq!(
            heading_state("Future work and ideas for the importer"),
            Some(State::Todo)
        );
        assert_eq!(
            heading_state("How the importer handles later schema versions"),
            None
        );
    }

    #[test]
    fn a_stray_pipe_before_a_middle_status_column_is_recovered() {
        let md = "| ID | Status | Notes |\n|---|---|---|\n| PX | 1 | done | a |\n| PX-2 | todo | b |\n| PX-3 | lost |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(st, vec![State::Done, State::Todo]);
    }

    #[test]
    fn more_withdrawal_words_are_skipped() {
        for c in [
            "won't do: out of scope",
            "Won't fix",
            "superseded by PX-4, done",
            "obsolete",
            "n/a",
        ] {
            assert_eq!(status_state(c), None, "{c}");
        }
    }

    #[test]
    fn a_caveated_spec_status_still_marks_phasing_done() {
        let md = "# Spec\n\nStatus: shipped in phases 1 to 5 (not wired yet)\n\n## 9. Phasing\n\n- [x] Phase 1\n";
        let r = FileRole {
            default_state: None,
            all_in_flight: false,
            spec: true,
            active_only: false,
        };
        let it = parse_markdown("docs/specs/x.md", md, &r);
        assert_eq!(it[0].state, State::Done);
    }

    #[test]
    fn a_decision_not_yet_executed_is_todo() {
        assert_eq!(
            status_state("decided 2026-11-24: retire. Not executed: the old app stays read-only"),
            Some(State::Todo)
        );
    }

    #[test]
    fn caveated_done_cells_count_as_partial() {
        assert_eq!(
            status_state("done (#81, 2026-11-24; not wired yet)"),
            Some(State::Partial)
        );
        assert_eq!(
            status_state(
                "done (#75) (status set against the earlier wording of this row, so re-check it)"
            ),
            Some(State::Partial)
        );
        assert_eq!(status_state("done (#97)"), Some(State::Done));
    }

    #[test]
    fn a_stray_pipe_does_not_shift_the_status_column() {
        let md = "| ID | Task | Status |\n|---|---|---|\n| PX-1 | uses a | b pipe | done (#1) |\n| PX-2 | plain | todo |\n";
        let it = parse_markdown("PLAN.md", md, &role());
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(st, vec![State::Done, State::Todo]);
    }

    #[test]
    fn tables_without_status_are_skipped_unless_in_flight() {
        let md = "| Name | Notes |\n|---|---|\n| a | b |\n";
        assert!(parse_markdown("README.md", md, &role()).is_empty());
        let r = FileRole {
            default_state: Some(State::Partial),
            all_in_flight: true,
            spec: false,
            active_only: false,
        };
        let it = parse_markdown("IN_FLIGHT.md", md, &r);
        assert_eq!(it.len(), 1);
        assert_eq!(it[0].state, State::Partial);
    }

    #[test]
    fn bullets_need_a_meaning() {
        let md = "# Notes\n- loose bullet\n## Backlog\n- add dark mode\n## Blocked\n- waiting for keys\n## Done\n- shipped thing\n";
        let it = parse_markdown("NOTES.md", md, &role());
        let st: Vec<State> = it.iter().map(|i| i.state).collect();
        assert_eq!(st, vec![State::Todo, State::Blocked, State::Done]);
        let r = FileRole {
            default_state: Some(State::Todo),
            all_in_flight: false,
            spec: false,
            active_only: false,
        };
        assert_eq!(parse_markdown("TODO.md", "- one thing\n", &r).len(), 1);
    }

    #[test]
    fn prose_headings_and_long_bullets_are_not_tasks() {
        let md = "## How the gates work now\n- a bullet under a prose heading\n## Backlog\n- short task\n- ".to_string() + &"long ".repeat(40) + "\n";
        let it = parse_markdown("NOTES.md", &md, &role());
        assert_eq!(it.len(), 1);
        assert_eq!(it[0].text, "short task");
    }

    #[test]
    fn ticket_fields_are_not_tasks() {
        let md = "## Backlog\n### B0-00 Doc check\n- **Acceptance:** lints all files\n- **Tests:** run it\n- Review: RV-DOC.\n- Fix: the login bug\n- add dark mode\n";
        let it = parse_markdown(
            "BACKLOG.md",
            md,
            &FileRole {
                default_state: Some(State::Todo),
                all_in_flight: false,
                spec: false,
                active_only: false,
            },
        );
        let t: Vec<&str> = it.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(t, vec!["Fix: the login bug", "add dark mode"]);
    }

    #[test]
    fn code_fences_are_ignored() {
        let md = "```\n- [ ] not real\n```\n- [ ] real\n";
        assert_eq!(parse_markdown("ROADMAP.md", md, &role()).len(), 1);
    }

    #[test]
    fn file_roles() {
        assert!(file_role("ROADMAP.md").is_some());
        assert!(file_role("BUILD_PLAN.md").is_some());
        assert!(file_role("STUDIO_PART_TASKS.md").is_some());
        assert!(file_role("IN_FLIGHT.md").unwrap().all_in_flight);
        assert!(file_role("README.md").is_none());
        assert!(file_role("explanation.md").is_none());
        assert!(file_role("STATE.md").is_some());
    }

    #[test]
    fn refs_and_clean() {
        assert_eq!(
            pr_refs("see PR 265 and demo-app PR #46, issue #7"),
            vec![7, 46, 265]
        );
        assert_eq!(
            clean("**Do** [the thing](http://x) `now`"),
            "Do the thing now"
        );
    }

    #[test]
    fn row_ids_are_kept_and_priorities_are_not_ids() {
        assert_eq!(row_id("Q54 Decide pricing").as_deref(), Some("Q54"));
        assert_eq!(row_id("HD-131 — Pick a licence").as_deref(), Some("HD-131"));
        assert_eq!(row_id("OQ-3: which store?").as_deref(), Some("OQ-3"));
        assert_eq!(row_id("P1 fix the crash"), None);
        assert_eq!(row_id("Phase 2 launch"), None);
        assert_eq!(row_id("Add export Q54"), None);
        let md = "| ID | Question | Status |\n|---|---|---|\n| Q54 | Pricing | Open |\n| HD-9 | Licence | Done |\n";
        let it = parse_markdown("OWNER_ACTIONS.md", md, &role());
        assert_eq!(it[0].row_id.as_deref(), Some("Q54"));
        assert_eq!(it[1].row_id.as_deref(), Some("HD-9"));
        let cb = parse_markdown(
            "ROADMAP.md",
            "- [ ] OQ-3 Choose a name\n- [ ] No id here\n",
            &role(),
        );
        assert_eq!(cb[0].row_id.as_deref(), Some("OQ-3"));
        assert_eq!(cb[1].row_id, None);
    }

    #[test]
    fn in_flight_kind_reads_tables_under_active_only() {
        let md = "# Claims\n\n## Active\n\n| Branch | Surface |\n|---|---|\n| queue/a | parse.rs |\n\n## Released\n\n| Branch | Surface |\n|---|---|\n| queue/old | scan.rs |\n";
        let r = role_for_kind("CLAIMS.md", crate::manifest::TrackerKind::InFlight);
        let it = parse_markdown("CLAIMS.md", md, &r);
        assert_eq!(it.len(), 1);
        assert_eq!(it[0].state, State::Partial);
        assert!(it[0].text.contains("queue/a"));
        // with a Status column the cell decides, under any heading
        let md2 = "## Active\n| Branch | Status |\n|---|---|\n| branch-1 | Building |\n";
        assert_eq!(parse_markdown("C.md", md2, &r)[0].state, State::Partial);
    }

    #[test]
    fn planning_fields_change_no_rows() {
        let table = |head: &str, row: &str| {
            let text = format!("# Roadmap\n\n| Task | Status |{head}\n| --- | --- |{row}\n");
            text
        };
        let plain = table("", "") + "| One | todo |\n";
        let more = table(" Owner | Due | Milestone |", " --- | --- | --- |")
            + "| One | todo | Ann | 2027-01-01 | v1 |\n";
        let rows = |t: &str| {
            parse_markdown("ROADMAP.md", t, &role_for("ROADMAP.md").unwrap())
                .iter()
                // an "Owner" cell was already part of a row's words
                .map(|i| (i.text.starts_with("One"), i.state))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&plain), rows(&more));
    }

    fn roadmap(md: &str) -> Vec<Item> {
        let mut all = parse_markdown("ROADMAP.md", md, &role_for("ROADMAP.md").unwrap());
        for (n, i) in all.iter_mut().enumerate() {
            i.id = format!("i{n}");
        }
        all
    }

    /// What the queue, the holds and the claims go by.
    #[allow(clippy::type_complexity)]
    fn judged(all: &[Item]) -> Vec<(String, State, Vec<u32>, Option<String>, Vec<String>, String)> {
        let named = crate::depends::Named::new(all);
        let one = |i: &Item| {
            let waits = named.waits_for(i).into_iter().map(|o| o.title().into());
            let title = planning::without_marks(i.title());
            let refs = i.by_all_cells().refs;
            (
                title,
                i.state,
                refs,
                i.row_id.clone(),
                waits.collect(),
                i.source.name.clone(),
            )
        };
        all.iter().map(one).collect()
    }

    #[test]
    fn a_goal_value_or_effort_column_hides_nothing_of_a_row() {
        let rows = [
            ["ID", "Task", "Notes", "Status"],
            ["---", "---", "---", "---"],
            ["A1", "Shed", "needs PR #7", "todo"],
            ["", "Door", "blocked by the vendor", "todo"],
            ["", "Roof P1", "depends on Shed", "todo"],
            ["", "Lamp", "needs a lawyer", ""],
            ["", "Gate", "open question", "todo"],
        ];
        let table = |mark: Option<(usize, &str, &str)>| {
            let mut out = String::from("# Roadmap\n");
            for (n, row) in rows.iter().enumerate() {
                let mut row = row.map(String::from).to_vec();
                if let Some((at, head, cell)) = mark {
                    row.insert(at, [head, "---", cell][n.min(2)].into());
                }
                out.push_str(&format!("| {} |\n", row.join(" | ")));
            }
            roadmap(&out)
        };
        let plain = table(None);
        assert_eq!(plain[1].state, State::Blocked);
        assert_eq!(judged(&plain)[2].4, ["A1 — Shed"]);
        for (head, cell) in [
            ("Goal", "G1"),
            ("Goals", "G1, G2 and GOAL-3"),
            ("Value", "**High**"),
            ("Effort", "xs"),
        ] {
            for at in 0..=4 {
                let marked = table(Some((at, head, cell)));
                let texts: std::collections::BTreeSet<_> = marked.iter().map(|i| &i.hash).collect();
                assert_eq!(texts.len(), marked.len(), "{head} at {at}");
                assert_eq!(judged(&marked), judged(&plain), "{head} at {at}");
                for (m, p) in marked.iter().zip(&plain) {
                    // an approval goes by the hash of the text: either both stay, or neither does
                    assert_eq!(m.hash == p.hash, m.text == p.text);
                    // and the lead runner's by the whole row
                    assert_ne!(m.source.row, p.source.row);
                }
            }
        }
    }

    #[test]
    fn only_a_mark_is_left_out_of_a_title() {
        let one = |head: &str, row: &str| {
            let line = "|---".repeat(head.matches('|').count() - 1);
            roadmap(&format!("# Roadmap\n{head}\n{line}|\n{row}\n")).remove(0)
        };
        for (head, row, title) in [
            // here the goal is what names the row
            ("| Goal | Owner | Status |", "| M1 | Bo | todo |", "M1 — Bo"),
            ("| # | Goal | Status |", "| 1 | G1 | todo |", "1 — G1"),
            (
                "| Value | Effort | Status |",
                "| high | low | todo |",
                "high — low",
            ),
            // words that can matter stay
            (
                "| Task | Value | Status |",
                "| Shed | blocked by legal | todo |",
                "Shed — blocked by legal",
            ),
            (
                "| Task | Goal | Status |",
                "| Shed | OQ-3 | todo |",
                "Shed — OQ-3",
            ),
            (
                "| Task | Goal | Status |",
                "| Shed | P1 | todo |",
                "Shed — P1",
            ),
            (
                "| Task | Effort | Status |",
                "| Shed | 2 days | todo |",
                "Shed — 2 days",
            ),
            (
                "| Epic | Goal | Notes | Status |",
                "| Shed | G1 | dry | todo |",
                "Shed — dry",
            ),
        ] {
            assert_eq!(one(head, row).title(), title, "{head}");
        }
        assert_eq!(
            one(
                "| Task | Value | Status |",
                "| Shed | blocked by legal | todo |"
            )
            .state,
            State::Blocked
        );
        // where cells were shifted, nothing says which is the goal; one with an escaped pipe shifts none
        assert_eq!(
            one("| Task | Goal | Status |", "| Merge A1 | A2 | G1 | todo |").title(),
            "Merge A1 — A2"
        );
        assert_eq!(
            one(
                "| ID | Value | Task | Status |",
                "| A1 | high | a \\| b blocked by Bo | todo |"
            )
            .state,
            State::Todo
        );
        assert_eq!(
            one(
                "| ID | Value | Task | Status |",
                "| A1 | high | blocked by a \\| b | todo |"
            )
            .state,
            State::Blocked
        );
        // rows with the same marks in front are told apart
        let it = one(
            "| Value | Effort | Task | Status |",
            "| high | small | Shed | todo |",
        );
        assert_eq!(
            (it.text.as_str(), it.title(), it.source.unmarked.is_some()),
            ("Shed", "Shed", false)
        );
        // what cannot be read as a value stays, and hides nothing
        for cell in ["5", "TBD", "–", "2 days"] {
            for head in ["Value", "Effort"] {
                let row = format!("| A1 | {cell} | Shed blocked by Bo | todo |");
                let it = one(&format!("| ID | {head} | Task | Status |"), &row);
                assert_eq!(it.state, State::Blocked, "{row}");
                assert_eq!(it.title(), format!("A1 — {cell} — Shed blocked by Bo"));
            }
        }
        let it = one(
            "| ID | Goal | Task | Status |",
            "| A1 | Open fast | Shed blocked by Bo | todo |",
        );
        assert_eq!(it.state, State::Blocked);
        // a name that is too short for an item alone hides none
        let it = one(
            "| Value | Effort | Task | Status |",
            "| high | small | UI | todo |",
        );
        assert_eq!((it.text.as_str(), it.title()), ("high — small", "UI"));
        // the text and the hash of a file that had such a column are what they were
        let it = one("| Task | Effort | Status |", "| Shed | S | todo |");
        assert_eq!((it.text.as_str(), it.title()), ("Shed — S", "Shed"));
        assert_eq!(it.hash, crate::queue::item_hash("Shed — S"));
    }

    #[test]
    fn marks_in_the_text_change_neither_what_blocks_a_row_nor_whether_it_is_one() {
        let long = "word ".repeat(31);
        let rows = [
            "A1 Shed".to_string(),
            "Door, depends on Shed".into(),
            "Roof, depends on A1, and after Lamp".into(),
            "Lamp PR #7".into(),
            "Gate blocked by legal P1".into(),
            long.trim().into(),
        ];
        let marks = "(goal: G1) (Value: high) (effort: S)";
        for bullet in ["- [ ]", "-"] {
            let of = |f: &dyn Fn(&String) -> String| {
                let all: Vec<_> = rows
                    .iter()
                    .map(|r| format!("{bullet} {}\n", f(r)))
                    .collect();
                roadmap(&format!("## Next\n{}", all.concat()))
            };
            let strip = |all: Vec<Item>| -> Vec<_> {
                let all = judged(&all).into_iter();
                all.map(|(t, s, r, id, w, _)| {
                    let w: Vec<_> = w.iter().map(|w| planning::without_marks(w)).collect();
                    (t, s, r, id, w)
                })
                .collect()
            };
            let plain = of(&|r| r.clone());
            let marked = of(&|r| format!("{r} {marks}"));
            assert_eq!(plain.len(), rows.len());
            assert!(plain.iter().zip(&marked).all(|(p, m)| p.hash != m.hash));
            assert_eq!(strip(marked), strip(plain));
            // before the text it is still an item, and a mark alone is none
            assert_eq!(of(&|r| format!("{marks} {r}")).len(), rows.len());
            assert!(of(&|_| "(goal: G1)".into()).is_empty());
        }
    }

    #[test]
    fn a_cut_line_is_no_item_and_the_rows_around_it_are_read_as_without_it() {
        let list = "# Roadmap\n- [ ] One and\nmore\nCUT- [ ] Two\nCUT  Done when: it runs\nCUT  - [ ] Three, depends on One\n\n## Next\nCUT- Four\n";
        let table = "# Roadmap\n| Task | Done when | Status |\nCUT|---|---|---|\n| One | a | todo |\nCUT| Two | b | |\n";
        let read = |md: &str| -> Vec<_> {
            let all = roadmap(md).into_iter();
            all.map(|i| (i.text, i.hash, i.state, i.section, i.done_when, i.source))
                .collect()
        };
        for (md, cuts) in [
            (
                list,
                &[
                    "<!-- cut line: first release -->",
                    "  <!--Cut Line: First release-->  ",
                ][..],
            ),
            (
                table,
                &[
                    "<!-- cut line: first release -->",
                    "| **Cut line: first release** | | |",
                    "| - | Cut line: first release | — |",
                    "| Cut line: first release |",
                ],
            ),
        ] {
            for cut in cuts {
                let with = md.replace("CUT", &format!("{cut}\n"));
                assert_eq!(read(&with), read(&md.replace("CUT", "")), "{cut}");
            }
        }
        // a table that is written anew below it has its own header
        let md = "# Roadmap\n| Task | Status |\n|---|---|\n| One | todo |\n<!-- cut line: first release -->\n| Status | Task |\n|---|---|\n| done | Two |\n";
        let got: Vec<_> = roadmap(md).into_iter().map(|i| (i.text, i.state)).collect();
        assert_eq!(
            got,
            [
                ("One".to_string(), State::Todo),
                ("Two".to_string(), State::Done)
            ]
        );
        // where no line under the header says that it is a table, no cell is taken for a mark
        let md = "# Roadmap\n| Task | Goal | Status |\n| Shed | G1 | todo |\n";
        assert_eq!(roadmap(md)[0].title(), "Shed — G1");
        // what is written right below it belongs to no row
        let md = "# Roadmap\n- [ ] One\n  Done when: it runs\n<!-- cut line: first release -->\nAll this is blocked by legal.\n";
        let it = roadmap(md).remove(0);
        assert_eq!(
            (it.source.row.as_str(), it.source.check.as_deref()),
            ("One", Some("it runs"))
        );
        assert_eq!(cut_line("a\n```\n<!-- cut line: first release -->\n```\n| Cut line: first release | |\n<!-- cut line: first release -->\n"), Some(5));
        for no in [
            "- [ ] Cut line: first release",
            "| Cut line: first release | todo |",
            "| Cut line | |",
            "`<!-- cut line: first release -->`",
            "<!-- cut line: second release -->",
        ] {
            assert!(!is_cut_line(no), "{no}");
        }
        assert_eq!(
            roadmap("| Task | Status |\n|---|---|\n| Cut line: first release | todo |\n").len(),
            1
        );
    }

    #[test]
    fn an_item_keeps_its_row_and_the_check_below_it_as_the_file_has_them() {
        let role = role_for("ROADMAP.md").unwrap();
        let read = |md: &str| -> Vec<(String, Option<String>)> {
            let items = parse_markdown("ROADMAP.md", md, &role);
            let all = items.into_iter().map(|i| (i.source.row, i.source.check));
            all.collect()
        };
        let row = |r: &str| (r.to_string(), None);
        let with = |r: &str, c: &str| (r.to_string(), Some(c.to_string()));
        let md = "# Roadmap\n| ID | Area | Task | Status | Done when |\n|---|---|---|---|---|\n|  A1 | Web | `a \\| b` **x** | todo | it runs | more |\n";
        assert_eq!(
            read(md),
            [row(
                "| A1 | Web | `a \\| b` **x** | todo | it runs | more |"
            )]
        );
        for (md, want) in [
            // the text of a row goes on, however it is indented, up to what starts something else
            (
                "- [ ] One\ntwo\n    [x](y)\n\n  not this\n",
                vec![row("One two [x](y)")],
            ),
            ("- [ ] One\n  - a note\n    of its own\n", vec![row("One")]),
            ("- [ ] One\n```\ncode\n```\nafter\n", vec![row("One")]),
            ("- [-] Gone\n  more\n- [ ] One\n", vec![row("One")]),
            // and so does the text of the check
            (
                "- [ ] One\n  two\n  Done when: `a`\n  and b\n\n  not this\n- [ ] Two\n",
                vec![with("One two", "`a` and b"), row("Two")],
            ),
            (
                "- [ ] One\n  - Done when: a\n    b\n",
                vec![with("One", "a b")],
            ),
            // one that is not read is neither
            (
                "- [ ] One\n  Done when: a\n  Done when: b\n  c\n",
                vec![with("One", "a")],
            ),
            (
                "- [ ] One (done when: a)\n  Done when: b\n  c\n",
                vec![row("One (done when: a)")],
            ),
            // what a check says in the lines below it, also where it says nothing itself
            ("- [ ] One\n  Done when:\n    a\n", vec![with("One", "a")]),
            (
                "- [ ] One\n  Done when: TBD\n  c\n",
                vec![with("One", "TBD c")],
            ),
            (
                "- [ ] One\n  Done when:\n  - a\n    b\n\n  - c\n\n  no\n",
                vec![with("One", "- a b - c")],
            ),
            (
                "- [ ] One\n  - Done when:\n    - a\n      ```\n      b\n      ```\n  - no\n",
                vec![with("One", "- a ``` b ```")],
            ),
            (
                "- [ ] One\n  Done when: all:\n  - a\n\n  - b\n",
                vec![with("One", "all: - a - b")],
            ),
            (
                "- [ ] One\n  Done when: a\n    - b\n\n  - no\n",
                vec![with("One", "a - b")],
            ),
            (
                "- [ ] One\n  Done when: all of\n  - [x](y) a\n  - b\n",
                vec![with("One", "all of - [x](y) a - b")],
            ),
            // a code block goes on up to its end
            (
                "- [ ] One\n  - Done when: run\n    ```sh\na\n\nb\n    ```\nno\n",
                vec![with("One", "run ```sh a b ```")],
            ),
            (
                "- [ ] One\n  Done when: a\n  ````sh\n  x\n  ~~~\n  ```\n  y\n  ````\n  no\n",
                vec![with("One", "a ````sh x ~~~ ``` y ````")],
            ),
            // code in the text opens no block
            (
                "- [ ] One\n  Done when: a\n  ```b``` c\n- [ ] Two\n",
                vec![with("One", "a ```b``` c"), row("Two")],
            ),
            (
                "- [ ] One\n  ```b``` c\n  Done when: a\n- [ ] Two\n",
                vec![with("One ```b``` c", "a"), row("Two")],
            ),
            // and a number that a wrapped line begins with no list
            (
                "- [ ] One in\n  2027. Then two\n    Done when: a\n",
                vec![with("One in 2027. Then two", "a")],
            ),
            ("- [ ] One\n  ```b``` c\n", vec![row("One ```b``` c")]),
            // a check below text with a "|" is still that of the row
            (
                "- [ ] One\n| b\n  Done when: a\n",
                vec![with("One | b", "a")],
            ),
            (
                "## Todo\n-\t[ ] One in\n\t2027. Then two\n\tthree\n",
                vec![row("One in 2027. Then two three")],
            ),
            (
                "## Todo\n1.\tOne in\n\t2027. Then two\n",
                vec![row("One in 2027. Then two")],
            ),
            (
                "## Todo\n- [ ] One in\n\t2027. Then two\nthree\n",
                vec![row("One in 2027. Then two three")],
            ),
            // nor is a table, however short its line of dashes is
            (
                "- [ ] One\n| ID | Task | Status |\n|-|:-|-|\n| A1 | Two | todo |\n",
                vec![row("One"), row("| A1 | Two | todo |")],
            ),
            // a list beside the row is not in it
            (
                "## Todo\n1. One\n 2. Two\n    3. of it\n",
                vec![row("One"), row("Two 3. of it")],
            ),
            // so do a block right below, and a check in the row
            (
                "- [ ] One\n  Done when: a\n  ```\n  b\n  ```\n\n  no\n",
                vec![with("One", "a ``` b ```")],
            ),
            (
                "- [ ] One\n  Done when: a\n  | b |\n  |---|\n  | c |\n",
                vec![with("One", "a | b | |---| | c |")],
            ),
            (
                "- [ ] One (done when: a\n  b)\n",
                vec![with("One (done when: a b)", "a b")],
            ),
            // what only looks like a list or a table
            (
                "- [ ] One in\n  2027. Then two\n  | three\n",
                vec![row("One in 2027. Then two | three")],
            ),
            ("- [ ] One\n  1. a\n", vec![row("One")]),
            ("- [ ] One\n2. Two\n", vec![row("One")]),
            (
                "## Todo\n1. One in\n   2027. Then two\n2. Two\n",
                vec![row("One in 2027. Then two"), row("Two")],
            ),
            ("- [ ] One\n| a |\n|---|\n| b |\n", vec![row("One")]),
            // a subtask is no part of a check that does not announce it
            (
                "- [ ] One\n  Done when: a\n  - [ ] Two\n",
                vec![with("One", "a"), row("Two")],
            ),
            (
                "- [ ] One\n  Done when: all:\n  - [ ] Two\n",
                vec![with("One", "all: - [ ] Two"), row("Two")],
            ),
            // a rule or a closing tag ends the text
            ("- [ ] One\n---\nno\n", vec![row("One")]),
            ("- [ ] One\n* * *\nno\n", vec![row("One")]),
            ("- [ ] One\n</details>\nno\n", vec![row("One")]),
            (
                "- [ ] One\n***two*** </b>\n",
                vec![row("One ***two*** </b>")],
            ),
            (
                "- [ ] One\n  Done when:\n  Done when: a\n",
                vec![with("One", "a")],
            ),
            (
                "- [ ] One\n  - [-] Done when: a\n    b\n  - Done when: c\n",
                vec![with("One", "c")],
            ),
            (
                "- [ ] One\n  Done when:\n  - [ ] Two\n    Done when: a\n  - [ ] Three\n",
                vec![
                    with("One", "- [ ] Two Done when: a - [ ] Three"),
                    with("Two", "a"),
                    row("Three"),
                ],
            ),
        ] {
            assert_eq!(read(&format!("# Roadmap\n{md}")), want, "{md}");
        }
    }

    #[test]
    fn a_check_that_goes_on_and_on_is_cut_but_stays_too_long() {
        let one = "- [ ] One\n  Done when: a\n  ````s\n~~~\n";
        let items = parse_markdown("ROADMAP.md", &one.repeat(500), &role());
        assert!(items.len() > 200, "{}", items.len());
        for it in &items[..items.len() / 2] {
            let long = it.source.check.as_ref().unwrap().chars().count();
            let max = done_when::MAX_CHECK;
            assert!((max + 1..=2 * max + 2).contains(&long), "{long}");
        }
    }

    #[test]
    fn a_row_that_names_its_task_later_is_read_by_all_its_cells() {
        let role = role_for("ROADMAP.md").unwrap();
        let read = |head: &str, row: &str| {
            let md = format!("# Roadmap\n{head}\n|---|---|---|---|\n{row}\n");
            let it = parse_markdown("ROADMAP.md", &md, &role).remove(0);
            let all = it.by_all_cells();
            (it.source.task_elsewhere, all.state, all.refs)
        };
        let goal = "| ID | Priority | Goal | Status |";
        let notes = "| ID | Task | Notes | Status |";
        for (head, row, want) in [
            (
                goal,
                "| A1 | P1 | Export (PR #12) | todo |",
                (true, State::Todo, vec![12]),
            ),
            (
                goal,
                "| A1 | P1 | Export, blocked by legal | todo |",
                (true, State::Blocked, vec![]),
            ),
            (
                goal,
                "| A1 | P1 | Export, blocked by legal | done |",
                (true, State::Done, vec![]),
            ),
            (
                notes,
                "| A1 | Export | was blocked, see #12 | todo |",
                (false, State::Todo, vec![]),
            ),
        ] {
            assert_eq!(read(head, row), want, "{row}");
        }
    }

    #[test]
    fn the_name_of_a_row_is_without_its_status_and_check() {
        let role = role_for("ROADMAP.md").unwrap();
        let name = |md: &str| {
            let md = format!("# Roadmap\n{md}");
            parse_markdown("ROADMAP.md", &md, &role)
                .remove(0)
                .source
                .name
        };
        for (md, want) in [
            (
                "| ID | Pri | Task | Status | Done when |\n|---|---|---|---|---|\n| A1 | P1 | Export (done when: a) | todo | b |\n",
                "A1; P1; Export",
            ),
            ("- [ ] [One](https://e.org) (done when: a)\n  two\n  Done when: b\n", "One two"),
        ] {
            assert_eq!(name(md), want, "{md}");
        }
    }
}
