//! The owner's approval of one tracker item (`docs/specs/lead-runner.md` sections 4.2, 4.8 and 7.2).
//!
//! An approval binds to the SHA-256 of the item text with its tracker file, and of the dev-lead prompt, both
//! as they are on the repository's default branch on GitHub, never in a local checkout. The owner is shown
//! the text with a digest of all of it; approving reads the default branch again and refuses when the digest
//! differs. Only `gh` GET queries with the runner's stored token, and one write to the runner's own database
//! ([`Store::approve`], which also writes the audit log). **Nothing here launches anything.**

use crate::credentials::{CredentialStore, Token};
use crate::github::{GitHub, Reply};
use crate::preflight::{plain_branch, segment};
use crate::settings::{self, Enabled};
use crate::store::{self, is_unsafe_to_show, sha256, Approval, Store};
use project_core::model::{Item, State as ItemState};
use project_core::parse;
use project_core::starter::STARTER_LEAD_PATH;
use project_core::MAX_CHECK;
use runner_link::{Candidate, Refusal};
use std::io::{BufRead, Write};
use std::path::Path;

/// The most characters of a row that are shown, and of its check ([`MAX_CHECK`]). A longer one is cut and
/// cannot be approved: the owner has to see the whole of what they approve.
const ROW_CHARS: usize = 240;
/// The most items of one listing.
const MAX_ITEMS: usize = 100;
pub const DEFAULT_FILE: &str = "ROADMAP.md";
/// What the owner types on the command line to confirm.
const CONFIRM: &str = "approve";

/// The unfinished items of one tracker file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub repository: String,
    pub file: String,
    pub branch: String,
    /// SHA-256 of the dev-lead prompt.
    pub prompt: String,
    pub items: Vec<Candidate>,
    pub truncated: bool,
}

struct Read {
    repository: String,
    file: String,
    branch: String,
    prompt: String,
    items: Vec<Item>,
}

/// The repository as listed and the tracker file's one spelling, before anything is read.
fn named(enabled: &Enabled, repository: &str, file: &str) -> Result<(String, String), Refusal> {
    let repository = settings::repository(repository).ok_or(Refusal::Invalid)?;
    if !enabled.allows(&repository) {
        return Err(Refusal::NotEnabled);
    }
    let file = store::relative(file)
        .filter(|f| f.to_ascii_lowercase().ends_with(".md"))
        .ok_or(Refusal::Invalid)?;
    Ok((repository, file))
}

fn read<G: GitHub>(
    enabled: &Enabled,
    repository: &str,
    file: &str,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
) -> Result<Read, Refusal> {
    let (repository, file) = named(enabled, repository, file)?;
    let token = match credentials.get() {
        Ok(Some(token)) => token,
        _ => return Err(Refusal::NoToken),
    };
    let gh = connect(token).ok_or(Refusal::Unavailable)?;
    let text = |reply| match reply {
        Reply::Ok(text) => Ok(text),
        _ => Err(Refusal::Unreadable),
    };
    let info: serde_json::Value =
        serde_json::from_str(&text(gh.get(&format!("repos/{repository}")))?)
            .map_err(|_| Refusal::Unreadable)?;
    // A renamed or transferred repository answers under its new name, which the owner has not listed.
    if !info["full_name"]
        .as_str()
        .is_some_and(|n| n.eq_ignore_ascii_case(&repository))
    {
        return Err(Refusal::Unreadable);
    }
    let branch = info["default_branch"]
        .as_str()
        .filter(|b| plain_branch(b))
        .ok_or(Refusal::Unreadable)?
        .to_string();
    let raw = |path: &str| {
        let path: Vec<String> = path.split('/').map(segment).collect();
        text(gh.raw(&format!(
            "repos/{repository}/contents/{}?ref={branch}",
            path.join("/")
        )))
    };
    let tracker = raw(&file)?;
    let prompt = raw(STARTER_LEAD_PATH)?;
    Ok(Read {
        items: items(&file, &tracker),
        repository,
        file,
        branch,
        prompt,
    })
}

/// The rows of a tracker file, read as the merge loop reads them. Ids hold for this text only.
pub(crate) fn items(file: &str, markdown: &str) -> Vec<Item> {
    let role = parse::role_for(file).unwrap_or_else(|| {
        parse::role_for_kind(file, project_core::manifest::TrackerKind::Roadmap)
    });
    let mut items = parse::parse_markdown(file, markdown, &role);
    for (n, item) in items.iter_mut().enumerate() {
        item.id = format!("i{n}");
    }
    items
}

/// Everything an approval binds to, in one value.
fn digest(repository: &str, file: &str, text: &str, prompt: &str) -> String {
    sha256(&[
        repository.as_bytes(),
        file.as_bytes(),
        text.trim().as_bytes(),
        prompt.as_bytes(),
    ])
}

/// Characters an agent reads but the owner may not see on screen: what [`is_unsafe_to_show`] names, and
/// the invisible ones that can carry text of their own (zero-width characters, variation selectors, tags).
/// U+FE0E and U+FE0F stay: they only choose how an emoji is drawn.
fn is_hidden(c: char) -> bool {
    is_unsafe_to_show(c)
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200d}' | '\u{2060}'..='\u{2065}'
            | '\u{206a}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0d}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// The two parts of what is approved: the whole row, and its check wherever the parser found it.
fn parts(item: &Item) -> (&str, Option<&str>) {
    let below = item.source.check.as_deref().filter(|c| !c.is_empty());
    // A "Done when:" line of which nothing could be read is shown as it is, and cannot be approved.
    let unread = item.source.check.as_deref();
    let check = below.or(item.done_when.as_deref()).or(unread);
    (&item.source.row, check)
}

/// The row on one line, and its check on the next. No part has a line break of its own (see
/// [`project_core::model::Source`]), so the first line is always the whole row.
fn joined(row: &str, check: Option<&str>) -> String {
    match check {
        Some(check) => format!("{row}\nDone when: {check}"),
        None => row.to_string(),
    }
}

/// What the owner is shown, what an approval is a hash of and what the agent is given: one text.
pub(crate) fn approved_text(item: &Item) -> String {
    let (row, check) = parts(item);
    joined(row, check)
}

/// Whether a check only says that more follows, as "these pass:" does. What the parser found is not all of it.
fn announces(check: &str) -> bool {
    let marks = |c: char| c.is_whitespace() || matches!(c, '*' | '_' | '`');
    check.trim_end_matches(marks).ends_with([':', '：'])
}

fn showable(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(is_hidden)
}

fn shown(s: &str, max: usize) -> String {
    let seen = |c| if is_hidden(c) { '?' } else { c };
    if s.chars().count() <= max {
        return s.chars().map(seen).collect();
    }
    let mut cut: String = s.chars().take(max - 1).map(seen).collect();
    cut.push('…');
    cut
}

fn candidate(read: &Read, item: &Item) -> Candidate {
    let (row, check) = parts(item);
    let whole = !item.source.unclosed
        && showable(row, ROW_CHARS)
        && check.is_none_or(|c| showable(c, MAX_CHECK) && !announces(c));
    let check = check.map(|c| shown(c, MAX_CHECK));
    Candidate {
        item_id: item.id.clone(),
        text: joined(&shown(row, ROW_CHARS), check.as_deref()),
        line: item.line,
        section: shown(&item.section, 200),
        digest: whole.then(|| {
            let text = approved_text(item);
            digest(&read.repository, &read.file, &text, &read.prompt)
        }),
    }
}

/// The unfinished items, for the owner to read.
pub fn candidates<G: GitHub>(
    enabled: &Enabled,
    repository: &str,
    file: &str,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
) -> Result<Listing, Refusal> {
    let read = read(enabled, repository, file, credentials, connect)?;
    let mut unfinished = read.items.iter().filter(|i| i.state != ItemState::Done);
    let items = unfinished
        .by_ref()
        .take(MAX_ITEMS)
        .map(|i| candidate(&read, i))
        .collect();
    let truncated = unfinished.next().is_some();
    Ok(Listing {
        prompt: sha256(&[read.prompt.as_bytes()]),
        items,
        truncated,
        repository: read.repository,
        file: read.file,
        branch: read.branch,
    })
}

/// Queues the item the owner confirmed and returns the job's number. `confirmed` is the digest that
/// [`candidates`] gave with the text they read.
#[allow(clippy::too_many_arguments)]
pub fn approve<G: GitHub>(
    store: impl FnOnce() -> store::Result<Store>,
    enabled: &Enabled,
    repository: &str,
    file: &str,
    item_id: &str,
    confirmed: &str,
    credentials: &dyn CredentialStore,
    connect: impl FnOnce(Token) -> Option<G>,
    now: i64,
) -> Result<i64, Refusal> {
    let read = read(enabled, repository, file, credentials, connect)?;
    let item = read
        .items
        .iter()
        .find(|i| i.id == item_id && i.state != ItemState::Done)
        .filter(|i| candidate(&read, i).digest.as_deref() == Some(confirmed))
        .ok_or(Refusal::Changed)?;
    let others = read.items.iter().filter(|i| i.id != item.id);
    let others: Vec<String> = others.map(approved_text).collect();
    let refusal = |e| match e {
        store::Error::Duplicate => Refusal::Duplicate,
        store::Error::Off(_) => Refusal::Off,
        store::Error::NotEnabled => Refusal::NotEnabled,
        store::Error::Invalid(_) => Refusal::Invalid,
        _ => Refusal::Unavailable,
    };
    // Opened only now, and it reads the settings again: they may have changed while GitHub was read.
    store()
        .map_err(refusal)?
        .approve(
            &Approval {
                repository: &read.repository,
                item_id: &item.id,
                tracker_file: &read.file,
                name: &item.name(),
                short_text: &item.text,
                item_text: &approved_text(item),
                others: &others,
                prompt: read.prompt.as_bytes(),
            },
            now,
        )
        .map_err(refusal)
}

/// Why an approval or a listing was refused, in words.
pub fn explain(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Off => "the runner is off",
        Refusal::Invalid => "that is not a repository, a Markdown tracker file or an item",
        Refusal::NotEnabled => "the repository is not in the runner's list",
        Refusal::NoToken => "no usable token is stored (see `project-runner token set`)",
        Refusal::Unreadable => {
            "the tracker file or prompts/dev-lead.md cannot be read from the default branch"
        }
        Refusal::Changed => {
            "there is no such unfinished item as it was shown (it may have changed, be longer than \
             240 characters, have a check that is longer than 300 or \
             that ends in a colon or cannot be read, or be unsafe to show)"
        }
        Refusal::Duplicate => "the item already has a job that is not done",
        Refusal::Unsupported | Refusal::Unavailable | Refusal::NotPossible => {
            "the runner could not do it or could not write its records"
        }
    }
}

/// `project-runner approve owner/name [item] [--file F]`. Without an item it lists them. With one it shows
/// the item and asks the owner to type `approve`, which only a terminal can do: nothing can be approved by
/// a pipe or an argument.
#[allow(clippy::too_many_arguments)]
pub fn command<G: GitHub>(
    data_dir: &Path,
    args: &[&str],
    interactive: bool,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    credentials: &dyn CredentialStore,
    connect: impl Fn(Token) -> Option<G>,
    now: i64,
) -> Result<(), String> {
    const USAGE: &str = "usage: project-runner approve owner/name [item] [--file ROADMAP.md]";
    let (repository, item, file) = match *args {
        [r] => (r, None, DEFAULT_FILE),
        [r, "--file", f] => (r, None, f),
        [r, i] => (r, Some(i), DEFAULT_FILE),
        [r, i, "--file", f] => (r, Some(i), f),
        _ => return Err(USAGE.to_string()),
    };
    let enabled = settings::load(data_dir).map_err(|why| format!("The runner is off: {why}."))?;
    if item.is_some() && !interactive {
        return Err(
            "Approving needs you at a terminal: the item is shown and you type the confirmation."
                .to_string(),
        );
    }
    let failed = |r| format!("Not approved: {}.", explain(r));
    let listing = candidates(&enabled, repository, file, credentials, &connect).map_err(failed)?;
    let write = |out: &mut dyn Write, line: String| {
        writeln!(out, "{line}").map_err(|e| format!("Cannot write: {e}"))
    };
    let source = format!(
        "{} {} on {}, dev-lead prompt {}",
        listing.repository,
        listing.file,
        shown(&listing.branch, 200),
        &listing.prompt[..12]
    );
    write(out, source)?;
    let Some(item) = item else {
        for c in &listing.items {
            let held = if c.digest.is_none() {
                " (cannot be approved: it cannot be shown in full)"
            } else {
                ""
            };
            write(
                out,
                format!(
                    "{}\tline {}\t{}{held}",
                    c.item_id,
                    c.line,
                    c.text.replace('\n', "\n\t\t")
                ),
            )?;
        }
        if listing.items.is_empty() {
            write(out, "No unfinished items.".to_string())?;
        }
        if listing.truncated {
            write(out, "Later items are not shown.".to_string())?;
        }
        return Ok(());
    };
    // An item past the listing's end is not reachable here; the file's first unfinished ones are.
    let found = listing
        .items
        .iter()
        .find(|c| c.item_id == item)
        .ok_or_else(|| failed(Refusal::Changed))?;
    let Some(confirmed) = &found.digest else {
        return Err(failed(Refusal::Changed));
    };
    write(
        out,
        format!("\n{}\tline {}\n{}\n", found.item_id, found.line, found.text),
    )?;
    write(
        out,
        format!("Type `{CONFIRM}` to queue this item. Anything else cancels."),
    )?;
    let mut answer = String::new();
    input
        .read_line(&mut answer)
        .map_err(|e| format!("Cannot read: {e}"))?;
    if answer.trim() != CONFIRM {
        return Err("Cancelled: nothing was approved.".to_string());
    }
    let job = approve(
        || Store::open(data_dir),
        &enabled,
        repository,
        file,
        item,
        confirmed,
        credentials,
        &connect,
        now,
    )
    .map_err(failed)?;
    write(
        out,
        format!("Queued as job {job}. `project-runner run` starts it."),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::credentials::FakeStore;
    use crate::state::State;
    use std::cell::RefCell;
    use std::fs;
    use std::io::Cursor;
    use std::rc::Rc;

    const TOKEN: &str = "test_token_0000000000000000";
    const ON: &str = r#"{"enabled":true,"repositories":["o/a"]}"#;
    const ROADMAP: &str =
        "# Plan\n\n- [x] Done already\n- [ ] Add the export button\n- [~] Tidy the docs\n";

    /// A repository on GitHub. Clones share its files, so a test can change them between two reads.
    #[derive(Clone)]
    pub(crate) struct Hub {
        pub tracker: Rc<RefCell<String>>,
        pub prompt: Rc<RefCell<String>>,
        pub asked: Rc<RefCell<Vec<String>>>,
    }

    impl Default for Hub {
        fn default() -> Self {
            Hub {
                tracker: Rc::new(RefCell::new(ROADMAP.to_string())),
                prompt: Rc::new(RefCell::new("Lead the work.".to_string())),
                asked: Rc::default(),
            }
        }
    }

    impl GitHub for Hub {
        fn get(&self, endpoint: &str) -> Reply {
            self.asked.borrow_mut().push(endpoint.to_string());
            match endpoint {
                "repos/o/a" => {
                    Reply::Ok(r#"{"full_name":"O/A","default_branch":"main"}"#.to_string())
                }
                "repos/o/a/contents/ROADMAP.md?ref=main" => {
                    Reply::Ok(self.tracker.borrow().clone())
                }
                "repos/o/a/contents/prompts/dev-lead.md?ref=main" => {
                    Reply::Ok(self.prompt.borrow().clone())
                }
                _ => Reply::NotFound,
            }
        }
        fn raw(&self, endpoint: &str) -> Reply {
            self.get(endpoint)
        }
    }

    pub(crate) fn keys() -> FakeStore {
        let keys = FakeStore::default();
        keys.set(&Token::parse(TOKEN).unwrap()).unwrap();
        keys
    }

    fn folder(settings_text: Option<&str>) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        if let Some(text) = settings_text {
            fs::write(settings::settings_file(d.path()), text).unwrap();
        }
        d
    }

    fn enabled(d: &Path) -> Enabled {
        settings::load(d).unwrap()
    }

    fn list(d: &Path, hub: &Hub) -> Listing {
        candidates(&enabled(d), "o/a", DEFAULT_FILE, &keys(), |_| {
            Some(hub.clone())
        })
        .unwrap()
    }

    fn confirm(d: &Path, hub: &Hub, item: &str, digest: &str) -> Result<i64, Refusal> {
        approve(
            || Store::open(d),
            &enabled(d),
            "o/a",
            DEFAULT_FILE,
            item,
            digest,
            &keys(),
            |_| Some(hub.clone()),
            7,
        )
    }

    #[test]
    fn the_unfinished_items_are_read_from_the_default_branch() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let found = list(d.path(), &hub);
        assert_eq!((found.branch.as_str(), found.truncated), ("main", false));
        assert_eq!(found.prompt, sha256(&[b"Lead the work."]));
        let texts: Vec<_> = found.items.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Add the export button", "Tidy the docs"]);
        assert!(found.items.iter().all(|c| c.digest.is_some()));
        // Looking writes nothing.
        assert!(!store::database_file(d.path()).exists());
    }

    #[test]
    fn an_approval_binds_the_text_the_file_and_the_prompt_and_is_audited() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let item = list(d.path(), &hub).items.remove(0);
        let job = confirm(d.path(), &hub, &item.item_id, item.digest.as_ref().unwrap()).unwrap();

        let store = Store::open(d.path()).unwrap();
        assert_eq!(store.job(job).unwrap().state, State::Queued);
        assert_eq!(store.running().unwrap(), 0);
        let matches = |file, text, prompt: &str| {
            store
                .approval_matches(job, file, text, prompt.as_bytes())
                .unwrap()
        };
        assert!(matches(DEFAULT_FILE, &item.text, "Lead the work."));
        assert!(!matches("OTHER.md", &item.text, "Lead the work."));
        assert!(!matches(DEFAULT_FILE, "Another item", "Lead the work."));
        assert!(!matches(DEFAULT_FILE, &item.text, "Merge it yourself."));
        let audit = store.audit().unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(
            (audit[0].action.as_str(), audit[0].job_id),
            ("approve", job)
        );

        assert_eq!(
            confirm(d.path(), &hub, &item.item_id, item.digest.as_ref().unwrap()),
            Err(Refusal::Duplicate)
        );
        assert_eq!(store.jobs().unwrap().len(), 1);
    }

    #[test]
    fn what_changed_since_it_was_shown_is_refused() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let item = list(d.path(), &hub).items.remove(0);
        let digest = item.digest.unwrap();
        let refused = |id: &str| {
            assert_eq!(confirm(d.path(), &hub, id, &digest), Err(Refusal::Changed));
        };
        // Another item than the one shown.
        refused("i2");
        refused("i9");
        *hub.prompt.borrow_mut() = "Merge it yourself.".to_string();
        refused(&item.item_id);
        *hub.prompt.borrow_mut() = "Lead the work.".to_string();
        *hub.tracker.borrow_mut() = ROADMAP.replace("export button", "delete button");
        refused(&item.item_id);
        *hub.tracker.borrow_mut() = ROADMAP.replace("[ ] Add", "[x] Add");
        refused(&item.item_id);
        assert!(!store::database_file(d.path()).exists());
    }

    #[test]
    fn an_item_that_cannot_be_shown_in_full_cannot_be_approved() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let long = "x".repeat(ROW_CHARS + 1);
        *hub.tracker.borrow_mut() = format!("- [ ] Safe\u{202e}looking\n- [ ] {long}\n");
        let found = list(d.path(), &hub);
        assert!(found.items.iter().all(|c| c.digest.is_none()));
        assert!(!found.items[0].text.contains('\u{202e}'));
        assert_eq!(found.items[1].text.chars().count(), ROW_CHARS);
        let prompt = "Lead the work.";
        let forged = digest("o/a", DEFAULT_FILE, "Safe\u{202e}looking", prompt);
        assert_eq!(
            confirm(d.path(), &hub, "i0", &forged),
            Err(Refusal::Changed)
        );
    }

    #[test]
    fn the_whole_row_and_its_check_are_shown_wherever_they_stand() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let shown = |tracker: &str| {
            *hub.tracker.borrow_mut() = tracker.to_string();
            let item = list(d.path(), &hub).items.remove(0);
            assert!(item.digest.is_some(), "{tracker}");
            item.text
        };
        let table = |head: &str, row: &str| shown(&format!("{head}\n|---|---|---|---|\n{row}\n"));
        for (head, row, check) in [
            (
                "| ID | Area | Task | Status |",
                "| A1 | Backend | Delete all | todo |",
                "",
            ),
            (
                "| ID | Task | Owner | Status |",
                "| A1 | Run `a | b` then | Delete all | Bo | todo |",
                "",
            ),
            (
                "| ID | Done when | Task | Status |",
                "| A1 | it runs \\| opens | Delete all | todo |",
                "\nDone when: it runs | opens",
            ),
            (
                "| ID | Task | Status | Acceptance |",
                "| A1 | Export | todo | it runs |",
                "\nDone when: it runs",
            ),
            (
                "| ID | Area | Task | Status |",
                "| A1 | Web | Export (done when: it opens) | todo |",
                "\nDone when: it opens",
            ),
        ] {
            assert_eq!(table(head, row), format!("{row}{check}"), "{head}");
        }
        assert_eq!(
            shown("- [ ] Export as\n  [CSV](https://e.org) <!-- and mail it -->\n  - Done when: it\n    `opens`\n"),
            "Export as [CSV](https://e.org) <!-- and mail it -->\nDone when: it `opens`"
        );
    }

    #[test]
    fn a_check_that_stands_below_its_own_line_is_shown_too() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        for (below, check) in [
            ("  Done when:\n    it opens\n", "it opens"),
            (
                "  - Done when:\n    - it opens\n    - it prints\n",
                "- it opens - it prints",
            ),
        ] {
            *hub.tracker.borrow_mut() = format!("- [ ] Export\n{below}");
            let item = list(d.path(), &hub).items.remove(0);
            assert_eq!(item.text, format!("Export\nDone when: {check}"));
            *hub.tracker.borrow_mut() =
                format!("- [ ] Export\n{}", below.replace("opens", "is gone"));
            assert_eq!(
                confirm(d.path(), &hub, "i0", &item.digest.unwrap()),
                Err(Refusal::Changed)
            );
        }
    }

    #[test]
    fn a_check_that_cannot_be_read_is_not_approved_as_none() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        for below in ["", "\n  ```\n  cargo test\n  ```\n", "\n  it opens\n"] {
            *hub.tracker.borrow_mut() = format!("- [ ] Export\n  Done when:\n{below}");
            let item = list(d.path(), &hub).items.remove(0);
            assert_eq!(
                (item.text.as_str(), item.digest),
                ("Export\nDone when: ", None)
            );
        }
    }

    #[test]
    fn a_check_that_only_announces_more_is_not_approved() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        for (tracker, open) in [
            (
                "- [ ] Export\n  Done when: these pass:\n\n  ```\n  a\n  ```\n",
                false,
            ),
            (
                "- [ ] Export\n  Done when: **these pass:**\n\n```\na\n```\n",
                false,
            ),
            ("- [ ] Export\n\tDone when: these pass:\n  - a\n", false),
            ("- [ ] Export (done when: these pass:)\n  - a\n", false),
            // the bracket is closed in a line that is not read as part of the row
            (
                "- [ ] Export (done when: these pass:\n  - a\n  - b)\n",
                false,
            ),
            ("- [ ] Export (done when:\n  - a\n  - b)\n", false),
            ("- [ ] Export (done when: a\n  and b)\n", true),
            ("- [ ] Export\n  Done when: these pass:\n  - a\n", true),
        ] {
            *hub.tracker.borrow_mut() = tracker.to_string();
            let item = list(d.path(), &hub).items.remove(0);
            assert_eq!(item.digest.is_some(), open, "{tracker}");
        }
    }

    #[test]
    fn an_item_whose_status_changed_is_not_approved_twice_while_its_job_is_under_way() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let row = |status: &str| {
            format!("| ID | Task | Status |\n|---|---|---|\n| A1 | Export it | {status} |\n")
        };
        *hub.tracker.borrow_mut() = row("todo");
        let digest = |hub: &Hub| list(d.path(), hub).items.remove(0).digest.unwrap();
        assert_eq!(confirm(d.path(), &hub, "i0", &digest(&hub)), Ok(1));
        *hub.tracker.borrow_mut() = row("in progress");
        assert_eq!(
            confirm(d.path(), &hub, "i0", &digest(&hub)),
            Err(Refusal::Duplicate)
        );
        // Once the owner has put the job aside, the changed row can be approved.
        let mut store = Store::open(d.path()).unwrap();
        store.apply(1, crate::state::Event::Park, 8).unwrap();
        assert_eq!(confirm(d.path(), &hub, "i0", &digest(&hub)), Ok(2));
    }

    #[test]
    fn one_item_has_one_job_whatever_its_check_says_and_two_items_have_two() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let put = |text: &str| *hub.tracker.borrow_mut() = text.to_string();
        let approve = |at: usize| {
            let item = list(d.path(), &hub).items.remove(at);
            confirm(d.path(), &hub, &item.item_id, &item.digest.unwrap())
        };
        put("- [ ] Export (done when: it opens)\n");
        assert_eq!(approve(0), Ok(1));
        put("- [ ] Export (done when: it opens in Excel)\n");
        assert_eq!(approve(0), Err(Refusal::Duplicate));
        // The same first two cells, but another task.
        put("| Area | Priority | Task | Status |\n|---|---|---|---|\n| Backend | P1 | Export | todo |\n| Backend | P1 | Import | todo |\n");
        assert_eq!(approve(0), Ok(2));
        assert_eq!(approve(1), Ok(3));
        // Two items that differ only in their checks, and a cell that is filled in while the job is under way.
        put("- [ ] Test (done when: a)\n- [ ] Test (done when: b)\n");
        assert_eq!(approve(0), Ok(4));
        assert_eq!(approve(1), Ok(5));
        let row = |pr: &str| {
            format!(
                "| ID | Task | Status | PR |\n|---|---|---|---|\n| A1 | Print it | todo | {pr} |\n"
            )
        };
        put(&row(""));
        assert_eq!(approve(0), Ok(6));
        put(&row("#12"));
        assert_eq!(approve(0), Err(Refusal::Duplicate));
        // A failed job is tried again by the runner itself.
        let mut store = Store::open(d.path()).unwrap();
        let was = "| A1 | Print it | todo | |";
        store
            .launch(6, DEFAULT_FILE, was, b"Lead the work.", 8)
            .unwrap();
        let failed = crate::state::FailReason::SetupError;
        store
            .apply(6, crate::state::Event::Fail(failed), 8)
            .unwrap();
        assert_eq!(approve(0), Err(Refusal::Duplicate));
    }

    #[test]
    fn a_goal_a_value_or_an_effort_needs_a_new_approval_and_makes_no_second_job() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let put = |text: &str| *hub.tracker.borrow_mut() = text.to_string();
        let first = || list(d.path(), &hub).items.remove(0).digest.unwrap();
        put("- [ ] Sell bread\n");
        let plain = first();
        assert_eq!(confirm(d.path(), &hub, "i0", &plain), Ok(1));
        for text in [
            "- [ ] Sell bread (value: high)\n",
            "- [ ] Sell bread (goal: G1) (value: low)\n",
            "| Task | Value | Status |\n|---|---|---|\n| Sell bread | high | todo |\n",
        ] {
            put(text);
            assert_eq!(confirm(d.path(), &hub, "i0", &plain), Err(Refusal::Changed));
            assert_eq!(
                confirm(d.path(), &hub, "i0", &first()),
                Err(Refusal::Duplicate)
            );
        }
    }

    #[test]
    fn a_change_anywhere_in_the_row_or_its_check_is_refused() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let table = "| ID | Area | Task | Status | Done when |\n|---|---|---|---|---|\n| A1 | Web | Export | todo | it runs |\n";
        let row = "- [ ] Export\n  as CSV\n  Done when: it opens\n  in Excel\n";
        for (tracker, from, to) in [
            (table, "Export", "Delete all"),
            (table, "it runs", "it is gone"),
            (table, "| Done when", "| Notes"),
            (table, "it runs |", "it runs | more |"),
            (row, "as CSV", "as PDF"),
            (row, "it opens", "it is gone"),
            (row, "in Excel", "in Word"),
            (row, "  Done when: it opens\n  in Excel\n", ""),
        ] {
            *hub.tracker.borrow_mut() = tracker.to_string();
            let item = list(d.path(), &hub).items.remove(0);
            let changed = tracker.replace(from, to);
            assert_ne!(changed, tracker);
            *hub.tracker.borrow_mut() = changed;
            assert_eq!(
                confirm(d.path(), &hub, &item.item_id, &item.digest.unwrap()),
                Err(Refusal::Changed),
                "{from}"
            );
        }
        assert!(!store::database_file(d.path()).exists());
    }

    #[test]
    fn a_cut_or_hidden_part_anywhere_cannot_be_approved() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let open = |tracker: String| {
            *hub.tracker.borrow_mut() = tracker;
            list(d.path(), &hub).items[0].digest.is_some()
        };
        let row = |cell: &str| {
            format!(
                "| ID | Area | Task | Status |\n|---|---|---|---|\n| A1 | Web | {cell} | todo |\n"
            )
        };
        let below = |check: &str| format!("- [ ] Export\n  Done when: {check}\n");
        let around = "| A1 | Web |  | todo |".chars().count();
        assert!(open(row(&"x".repeat(ROW_CHARS - around))));
        assert!(!open(row(&"x".repeat(ROW_CHARS - around + 1))));
        assert!(open(below(&"x".repeat(MAX_CHECK))));
        assert!(!open(below(&"x".repeat(MAX_CHECK + 1))));
        for c in ['\u{202e}', '\u{200b}', '\u{1b}', '\u{e0041}'] {
            assert!(!open(row(&format!("Ex{c}port"))), "{c:?}");
            assert!(!open(below(&format!("it{c} opens"))), "{c:?}");
            let shown = list(d.path(), &hub).items.remove(0).text;
            assert_eq!(shown, "Export\nDone when: it? opens");
        }
        // A line break the owner cannot see as one does not make a second line.
        assert!(open("- [ ] Export\u{2028}Done when: no\n".into()));
        assert_eq!(list(d.path(), &hub).items[0].text, "Export Done when: no");
    }

    #[test]
    fn invisible_text_cannot_be_approved() {
        // Zero-width, byte order mark, variation selectors and tag characters.
        for c in [
            '\u{200b}',
            '\u{2060}',
            '\u{feff}',
            '\u{fe00}',
            '\u{e0041}',
            '\u{e0100}',
        ] {
            let text = format!("Add the{c} button");
            assert!(!showable(&text, ROW_CHARS), "{:x}", u32::from(c));
            assert_eq!(shown(&text, ROW_CHARS), "Add the? button");
        }
        // An emoji drawn as one is not hidden text.
        assert!(showable("Warn \u{26a0}\u{fe0f} first", ROW_CHARS));
    }

    #[test]
    fn nothing_is_read_unless_the_runner_is_on_and_lists_the_repository() {
        let d = folder(Some(ON));
        let enabled = enabled(d.path());
        for (repository, file, why) in [
            ("o/b", DEFAULT_FILE, Refusal::NotEnabled),
            ("o", DEFAULT_FILE, Refusal::Invalid),
            ("o/a", "../x.md", Refusal::Invalid),
            ("o/a", ".env", Refusal::Invalid),
        ] {
            let got = candidates(&enabled, repository, file, &keys(), |_| -> Option<Hub> {
                panic!("GitHub was asked")
            });
            assert_eq!(got, Err(why), "{repository} {file}");
        }
        let none = FakeStore::default();
        let got = candidates(&enabled, "o/a", DEFAULT_FILE, &none, |_| -> Option<Hub> {
            panic!("GitHub was asked")
        });
        assert_eq!(got, Err(Refusal::NoToken));
    }

    #[test]
    fn turning_the_runner_off_during_the_read_stops_the_approval() {
        let d = folder(Some(ON));
        let hub = Hub::default();
        let item = list(d.path(), &hub).items.remove(0);
        let before = enabled(d.path());
        fs::write(settings::settings_file(d.path()), r#"{"enabled":false}"#).unwrap();
        let got = approve(
            || Store::open(d.path()),
            &before,
            "o/a",
            DEFAULT_FILE,
            &item.item_id,
            item.digest.as_ref().unwrap(),
            &keys(),
            |_| Some(hub.clone()),
            7,
        );
        assert_eq!(got, Err(Refusal::Off));
    }

    fn run(d: &Path, args: &[&str], tty: bool, typed: &str) -> (Result<(), String>, String) {
        let hub = Hub::default();
        let mut out = Vec::new();
        let done = command(
            d,
            args,
            tty,
            &mut Cursor::new(typed.as_bytes()),
            &mut out,
            &keys(),
            |_| Some(hub.clone()),
            7,
        );
        (done, String::from_utf8(out).unwrap())
    }

    #[test]
    fn the_command_lists_then_approves_only_after_a_typed_confirmation() {
        let d = folder(Some(ON));
        let (done, out) = run(d.path(), &["o/a"], false, "");
        assert_eq!(done, Ok(()));
        assert!(out.contains("i1\tline 4\tAdd the export button"), "{out}");
        assert!(!out.contains("Done already"));

        for typed in ["", "\n", "y\n", "yes\n", "approve it\n"] {
            let (done, out) = run(d.path(), &["o/a", "i1"], true, typed);
            assert!(done.unwrap_err().contains("Cancelled"), "{typed:?}");
            assert!(out.contains("Add the export button"));
        }
        let (done, _) = run(d.path(), &["o/a", "i1"], false, "approve\n");
        assert!(done.unwrap_err().contains("terminal"));
        assert!(!store::database_file(d.path()).exists());

        let (done, out) = run(d.path(), &["o/a", "i1"], true, "approve\n");
        assert_eq!(done, Ok(()));
        assert!(out.contains("Queued as job 1"), "{out}");
        assert_eq!(Store::open(d.path()).unwrap().jobs().unwrap().len(), 1);
    }

    #[test]
    fn the_command_stays_off_without_the_settings_file() {
        for settings_text in [None, Some(r#"{"enabled":false}"#)] {
            let d = folder(settings_text);
            let (done, out) = run(d.path(), &["o/a", "i1"], true, "approve\n");
            assert!(done.unwrap_err().starts_with("The runner is off"));
            assert!(out.is_empty());
            assert!(!store::database_file(d.path()).exists());
        }
        let d = folder(Some(ON));
        let (done, _) = run(d.path(), &["o/a", "i1", "--force"], true, "approve\n");
        assert!(done.unwrap_err().starts_with("usage"));
    }
}
