//! The Design review page (docs/specs/companion.md, section 11): the key user flows of a project, the screens of each change as image
//! files the project keeps, and the owner's approval of them.
//!
//! The project's files are only read, and no link is followed. An approval is one line in the project's permanent record
//! ([`crate::record`]), bound to the content of the screens. For the owner's own window: nothing here goes into a hand-off, a prompt, an
//! MCP answer or an export.

use crate::design_doc::{front_matter, shown};
use crate::discovery::{bytes, file, Unread};
use crate::goals::said;
use crate::landed::slug_of;
use crate::parse::{plain, row_id};
use crate::program_lead::unseen;
use crate::record::{self, Event};
use crate::survey::belongs;
use crate::{pull_view, Project};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

pub(crate) const KIND: &str = "screens";
pub const FLOWS: &str = "docs/FLOWS.md";
/// Holds one folder for each change, named by the item's id.
pub const SCREENS: &str = "docs/screens";
const MAX_FLOWS: usize = 30;
const MAX_STEPS: usize = 30;
/// The longest name, field or step, in characters.
const MAX_TEXT: usize = 300;
/// Entries of a folder. One with more is not read.
const MAX_ENTRIES: usize = 500;
/// Images of one change.
const MAX_IMAGES: usize = 10;
const MAX_IMAGE_BYTES: u64 = 3_000_000;
/// Of an image, in pixels: a small file can hold a picture that fills the memory.
const MAX_SIDE: u32 = 16_000;
const MAX_PIXELS: u64 = 40_000_000;
/// Of all images of a change: they are drawn together.
const MAX_ALL_PIXELS: u64 = 80_000_000;
const MAX_NAME: usize = 100;

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    pub name: String,
    pub who: Option<String>,
    pub goal: Option<String>,
    pub steps: Vec<String>,
    /// The file says more below this heading than is shown.
    pub more: bool,
    pub line: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Flows {
    /// Whether the project has the file.
    pub found: bool,
    pub unread: Option<Unread>,
    pub flows: Vec<Flow>,
    /// There are more flows than are shown.
    pub more: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Open,
    Approved,
    /// The screens are not the ones that were approved.
    Changed,
    /// The record could not be read.
    Unknown,
}

/// A change that has a folder of screens.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub item: String,
    pub state: State,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub flows: Flows,
    pub changes: Vec<Change>,
    /// Why the folder of the screens was not read.
    pub unread: Option<Unread>,
    /// Entries of the folder whose name is no item id.
    pub others: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Skip {
    Link,
    TooLarge,
    /// Not a PNG file, by its name or its content, or an animated one.
    NotPng,
    Name,
    TooMany,
    Unreadable,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    pub why: Skip,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub name: String,
    /// A `data:` address.
    pub src: String,
}

/// The screens of one change, as they are now.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Screens {
    pub images: Vec<Image>,
    pub skipped: Vec<Skipped>,
    /// What an approval is given for. `None`: there is nothing to approve, or not all of it can be shown.
    pub digest: Option<String>,
    pub state: State,
}

/// One line of the record.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Line {
    by: String,
    item: String,
    /// `None` takes the approval back.
    digest: Option<String>,
}

fn is_item(name: &str) -> bool {
    row_id(name).as_deref() == Some(name)
}

pub(crate) fn valid(data: &Value) -> bool {
    Line::deserialize(data).is_ok_and(|l| is_item(&l.item))
}

fn parse(md: &str) -> (Vec<Flow>, bool) {
    static R: OnceLock<[Regex; 3]> = OnceLock::new();
    let [field, step, head] = R.get_or_init(|| {
        [
            r"^(?i:(who)|goal):(.*)$",
            r"^ {0,3}\d{1,3}[.)](?:\s+(.*))?$",
            r"^ {0,3}(##?)(?:\s+(.*))?$",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    let mut lines = shown(md.trim_start_matches('\u{feff}'));
    lines.drain(..front_matter(&lines));
    let mut out: Vec<Flow> = vec![];
    let mut within = false;
    for (line, text) in lines {
        let text: String = text.chars().filter(|c| !unseen(*c)).collect();
        if let Some(c) = head.captures(&text) {
            // a title above ends the flow before it
            within = c[1].len() == 2;
            if !within {
                continue;
            }
            let name = c.get(2).map_or("", |m| m.as_str());
            if out.len() == MAX_FLOWS {
                return (out, true);
            }
            let (name, more) = short(&plain(name.trim().trim_end_matches('#')));
            out.push(Flow {
                name,
                more,
                line,
                ..Flow::default()
            });
            continue;
        }
        let Some(flow) = out.last_mut().filter(|_| within) else {
            continue;
        };
        if let Some(c) = step.captures(&text) {
            let Some(said) = c.get(1).and_then(|m| written(m.as_str())) else {
                continue;
            };
            if flow.steps.len() == MAX_STEPS {
                flow.more = true;
                continue;
            }
            let (said, cut) = short(&said);
            flow.more |= cut;
            flow.steps.push(said);
            continue;
        }
        let bare = plain(&text);
        if let Some(c) = field.captures(&bare) {
            let Some(said) = written(&c[2]) else {
                continue;
            };
            let slot = match c.get(1) {
                Some(_) => &mut flow.who,
                None => &mut flow.goal,
            };
            if slot.is_some() {
                flow.more = true;
                continue;
            }
            let (said, cut) = short(&said);
            flow.more |= cut;
            *slot = Some(said);
            continue;
        }
        flow.more |= !bare.is_empty();
    }
    (out, false)
}

/// The words, unless they only hold a place ("TBD").
fn written(s: &str) -> Option<String> {
    said(s).map(|_| plain(s))
}

fn short(s: &str) -> (String, bool) {
    let cut: String = s.chars().take(MAX_TEXT).collect();
    let more = cut.len() < s.len();
    (cut, more)
}

fn flows(root: &Path) -> Flows {
    let (text, unread) = match file(root, FLOWS) {
        Ok(text) => (text, None),
        Err(e) => (None, Some(e)),
    };
    let (flows, more) = parse(text.as_deref().unwrap_or_default());
    Flows {
        found: text.is_some() || unread.is_some(),
        unread,
        flows,
        more,
    }
}

/// The names in a folder of the project, sorted, without hidden ones such as `.DS_Store`. Empty when it is not there.
fn names(root: &Path, rel: &str) -> Result<Vec<String>, Unread> {
    let mut at = root.to_path_buf();
    for part in rel.split('/') {
        at.push(part);
        let meta = match std::fs::symlink_metadata(&at) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(Unread::Unreadable),
        };
        if meta.file_type().is_symlink() {
            return Err(Unread::Link);
        }
        if !meta.is_dir() {
            return Err(Unread::Unreadable);
        }
    }
    let mut out = vec![];
    for entry in std::fs::read_dir(&at).map_err(|_| Unread::Unreadable)? {
        let name = entry.map_err(|_| Unread::Unreadable)?.file_name();
        let name = name.to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if out.len() == MAX_ENTRIES {
            return Err(Unread::TooLong);
        }
        out.push(name);
    }
    out.sort();
    Ok(out)
}

/// Whether this is a whole PNG file, up to its end mark, of a size that can be shown, and its pixels. One that is still being written is none.
fn png(b: &[u8]) -> Result<u64, Skip> {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") || b.get(12..16) != Some(b"IHDR") {
        return Err(Skip::NotPng);
    }
    let number = |at: usize| {
        let four = b.get(at..at + 4).and_then(|s| s.try_into().ok());
        four.map(u32::from_be_bytes).ok_or(Skip::NotPng)
    };
    let (w, h) = (number(16)?, number(20)?);
    if w == 0 || h == 0 {
        return Err(Skip::NotPng);
    }
    let pixels = u64::from(w) * u64::from(h);
    if w > MAX_SIDE || h > MAX_SIDE || pixels > MAX_PIXELS {
        return Err(Skip::TooLarge);
    }
    // each part: the length of its data, its name, the data and a checksum
    let (mut at, mut data) = (8, false);
    loop {
        let end = at + 12 + number(at)? as usize;
        let name = b.get(at + 4..at + 8);
        // an animated one can show later what was not seen
        if end > b.len() || name == Some(b"acTL") {
            return Err(Skip::NotPng);
        }
        data |= name == Some(b"IDAT");
        if name == Some(b"IEND") {
            return if data { Ok(pixels) } else { Err(Skip::NotPng) };
        }
        at = end;
    }
}

fn image(root: &Path, item: &str, name: &str) -> Result<(Vec<u8>, u64), Skip> {
    let odd = |c: char| c.is_control() || unseen(c) || c == char::REPLACEMENT_CHARACTER;
    if name.chars().count() > MAX_NAME || name.chars().any(odd) {
        return Err(Skip::Name);
    }
    if !name.to_ascii_lowercase().ends_with(".png") {
        return Err(Skip::NotPng);
    }
    let found = bytes(root, &format!("{SCREENS}/{item}/{name}"), MAX_IMAGE_BYTES);
    let b = match found {
        Ok(Some(b)) => b,
        Err(Unread::Link) => return Err(Skip::Link),
        Err(Unread::TooLong) => return Err(Skip::TooLarge),
        Ok(None) | Err(Unread::Unreadable) => return Err(Skip::Unreadable),
    };
    let pixels = png(&b)?;
    Ok((b, pixels))
}

struct Found {
    images: Vec<(String, Vec<u8>)>,
    skipped: Vec<Skipped>,
    digest: Option<String>,
}

/// The screens of a change. The digest is of the same bytes that are shown: the names, their order and every content.
fn found(root: &Path, item: &str) -> Result<Found, Unread> {
    let (mut images, mut skipped, mut all) = (vec![], vec![], 0);
    for name in names(root, &format!("{SCREENS}/{item}"))? {
        let read = match images.len() {
            MAX_IMAGES => Err(Skip::TooMany),
            _ => image(root, item, &name),
        };
        match read {
            Ok((b, pixels)) if all + pixels <= MAX_ALL_PIXELS => {
                all += pixels;
                images.push((name, b));
            }
            other => skipped.push(Skipped {
                name: pull_view::shown(&name),
                why: other.err().unwrap_or(Skip::TooLarge),
            }),
        }
    }
    let digest = (!images.is_empty() && skipped.is_empty()).then(|| {
        let mut all = Sha256::new();
        for (name, b) in &images {
            // each part has a fixed length, so that no two sets run together the same way
            all.update(Sha256::digest(name.as_bytes()));
            all.update(Sha256::digest(b));
        }
        all.finalize().iter().map(|b| format!("{b:02x}")).collect()
    });
    Ok(Found {
        images,
        skipped,
        digest,
    })
}

/// What is approved, by item. The last line of an item counts.
fn approvals<'a>(
    events: impl Iterator<Item = &'a Event>,
    repo: Option<&str>,
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for e in events.filter(|e| e.kind == KIND && belongs(e, repo)) {
        let Ok(l) = Line::deserialize(&e.data) else {
            continue;
        };
        match l.digest {
            Some(d) => out.insert(l.item, d),
            None => out.remove(&l.item),
        };
    }
    out
}

fn approved(data_dir: &Path, project: &Project) -> Result<HashMap<String, String>, String> {
    let events = record::events_of(data_dir, project, KIND)?;
    if events.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(approvals(events.iter(), slug_of(project).as_deref()))
}

fn state(approved: Option<&String>, now: Option<&String>) -> State {
    match approved {
        None => State::Open,
        Some(a) if Some(a) == now => State::Approved,
        Some(_) => State::Changed,
    }
}

/// The page, without the images.
pub fn read(data_dir: &Path, project: &Project) -> Review {
    let root = Path::new(&project.path);
    let (all, unread) = match names(root, SCREENS) {
        Ok(all) => (all, None),
        Err(e) => (vec![], Some(e)),
    };
    let count = all.len();
    let mut items: Vec<String> = all.into_iter().filter(|n| is_item(n)).collect();
    let others = count - items.len();
    // CA2 before CA10
    items.sort_by_key(|i| {
        let at = i.find(|c: char| c.is_ascii_digit()).unwrap_or(i.len());
        (i[..at].to_string(), i[at..].parse::<u32>().ok())
    });
    let approved = approved(data_dir, project);
    let changes = items.into_iter().map(|item| {
        let state = match approved.as_ref().map(|a| a.get(&item)) {
            Err(_) => State::Unknown,
            Ok(None) => State::Open,
            // only here do the images have to be read
            Ok(was) => state(was, found(root, &item).ok().and_then(|f| f.digest).as_ref()),
        };
        Change { item, state }
    });
    Review {
        flows: flows(root),
        changes: changes.collect(),
        unread,
        others,
    }
}

/// The screens of one change, with their images.
pub fn screens(data_dir: &Path, project: &Project, item: &str) -> Result<Screens, String> {
    let f = screens_of(project, item)?;
    let state = match approved(data_dir, project) {
        Ok(a) => state(a.get(item), f.digest.as_ref()),
        Err(_) => State::Unknown,
    };
    let images = f.images.into_iter().map(|(name, b)| Image {
        name,
        src: format!("data:image/png;base64,{}", base64(&b)),
    });
    Ok(Screens {
        images: images.collect(),
        skipped: f.skipped,
        digest: f.digest,
        state,
    })
}

fn screens_of(project: &Project, item: &str) -> Result<Found, String> {
    if project.remote_only {
        return Err("this project is not checked out".into());
    }
    if !is_item(item) {
        return Err("this is not the id of an item".into());
    }
    found(Path::new(&project.path), item).map_err(|e| {
        match e {
            Unread::Link => "the folder is a link, or is reached through one",
            Unread::TooLong => "the folder holds too many files",
            Unread::Unreadable => "the folder could not be opened",
        }
        .into()
    })
}

/// Approve the screens of a change as they were shown. Only for the window: nothing an agent can call may reach this.
pub fn approve(
    data_dir: &Path,
    project: &Project,
    item: &str,
    digest: &str,
    now: i64,
) -> Result<(), String> {
    if screens_of(project, item)?.digest.as_deref() != Some(digest) {
        return Err("the screens changed since they were shown. Look at them again".into());
    }
    add(data_dir, project, item, Some(digest.into()), now)
}

/// Take the approval of a change back. Only for the window.
pub fn withdraw(data_dir: &Path, project: &Project, item: &str, now: i64) -> Result<(), String> {
    if !is_item(item) {
        return Err("this is not the id of an item".into());
    }
    add(data_dir, project, item, None, now)
}

fn add(
    data_dir: &Path,
    project: &Project,
    item: &str,
    digest: Option<String>,
    now: i64,
) -> Result<(), String> {
    // a withdrawal names no repository, so that it holds also when git does not answer
    let slug = digest.as_ref().and_then(|_| slug_of(project));
    record::add_line(&record::record_file(data_dir, project), now, |log| {
        if log.truncated {
            return Err("the saved record is larger than the app reads".into());
        }
        let same = match &digest {
            Some(_) => approvals(log.events.iter(), slug.as_deref()).get(item) == digest.as_ref(),
            None => {
                let mut mine = log.events.iter().rev().filter(|e| e.kind == KIND);
                let last = mine.find(|e| e.data["item"] == item);
                last.is_none_or(|e| e.data["digest"].is_null())
            }
        };
        if same {
            return Ok(None);
        }
        let mut line = json!(Line {
            by: "owner".into(),
            item: item.into(),
            digest,
        });
        // the folder can hold another repository later
        line["repo"] = json!(slug);
        Ok(Some((KIND, line)))
    })?;
    Ok(())
}

fn base64(b: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for three in b.chunks(3) {
        let n = (0..3).fold(0, |n, at| {
            n << 8 | u32::from(three.get(at).copied().unwrap_or(0))
        });
        for at in 0..4 {
            match at <= three.len() {
                true => out.push(SET[(n >> (18 - 6 * at) & 63) as usize] as char),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "design_review_tests.rs"]
mod tests;
