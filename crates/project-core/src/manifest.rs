//! The committed project manifest, `.agentic/project.toml` (spec: docs/specs/org-view.md, section 4).
//!
//! The file is untrusted text from a repository: size-capped, parsed strictly, every path must stay inside the
//! repository, and `to` must look like `owner/name`. Unknown keys are ignored. A file that does not parse is
//! reported as invalid and treated as absent; nothing is guessed.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path};

pub const MANIFEST_PATH: &str = ".agentic/project.toml";
const MAX_BYTES: u64 = 64 * 1024;
const MAX_TRACKERS: usize = 40;
const MAX_LINKS: usize = 100;
const MAX_DOCS: usize = 20;
const MAX_LABEL: usize = 120;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TrackerKind {
    Roadmap,
    Owner,
    Decisions,
    /// Known risks, in the shape of decisions. They ask nothing of the owner by themselves.
    Risks,
    /// What the work is for. Not work itself.
    Goals,
    InFlight,
    Procedure,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LinkType {
    DependsOn,
    Informs,
    Shares,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Code,
    Decisions,
    Docs,
    Infra,
    Other,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Visibility {
    Public,
    Private,
    /// Visible to a whole organisation or enterprise, not to everyone. Treated as private.
    Internal,
    #[default]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestTracker {
    pub path: String,
    pub kind: TrackerKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestLink {
    /// `owner/name`
    pub to: String,
    #[serde(rename = "type")]
    pub kind: LinkType,
    #[serde(default)]
    pub what: String,
    /// Files in this repository behind the link. Not read here; the link rules check them later.
    #[serde(default)]
    pub docs: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    #[serde(default)]
    pub org: Option<String>,
    #[serde(default)]
    pub role: Option<Role>,
    #[serde(default)]
    pub visibility: Visibility,
    #[serde(default)]
    pub trackers: Vec<ManifestTracker>,
    #[serde(default)]
    pub links: Vec<ManifestLink>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "state", content = "value", rename_all = "camelCase")]
pub enum ManifestState {
    #[default]
    Absent,
    Valid(Manifest),
    /// Why the file was not used. Short, and never includes file contents beyond the parser's own message.
    Invalid(String),
}

/// A path that names a file inside the repository: relative, no `..`, no backslash, no drive or root.
pub fn safe_rel_path(p: &str) -> bool {
    if p.is_empty() || p.len() > 300 || p.contains('\\') || p.contains('\0') {
        return false;
    }
    Path::new(p)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !p.starts_with('/')
}

/// `owner/name` with the characters GitHub allows.
pub fn valid_repo_ref(s: &str) -> bool {
    let ok = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match s.split_once('/') {
        Some((o, n)) => ok(o) && ok(n) && !n.contains('/'),
        None => false,
    }
}

fn short(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 160 {
        format!("{}…", one.chars().take(159).collect::<String>())
    } else {
        one
    }
}

/// Parse and validate manifest text.
pub fn parse(text: &str) -> ManifestState {
    let m: Manifest = match toml::from_str(text) {
        Ok(m) => m,
        Err(e) => return ManifestState::Invalid(short(e.message())),
    };
    match validate(&m) {
        Ok(()) => ManifestState::Valid(m),
        Err(e) => ManifestState::Invalid(e),
    }
}

fn validate(m: &Manifest) -> Result<(), String> {
    if m.schema != 1 {
        return Err(format!(
            "unsupported schema {} (this app reads schema 1)",
            m.schema
        ));
    }
    if let Some(o) = &m.org {
        let ok = !o.is_empty()
            && o.len() <= 100
            && o.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !ok {
            return Err("org must be letters, digits, '-', '_' or '.'".into());
        }
    }
    if m.trackers.len() > MAX_TRACKERS {
        return Err(format!("more than {MAX_TRACKERS} trackers"));
    }
    for t in &m.trackers {
        if !safe_rel_path(&t.path) || !t.path.to_lowercase().ends_with(".md") {
            return Err(format!(
                "tracker path must be a relative .md path inside the repository: {}",
                short(&t.path)
            ));
        }
    }
    if m.links.len() > MAX_LINKS {
        return Err(format!("more than {MAX_LINKS} links"));
    }
    for l in &m.links {
        if !valid_repo_ref(&l.to) {
            return Err(format!(
                "link target must look like owner/name: {}",
                short(&l.to)
            ));
        }
        if l.what.chars().count() > MAX_LABEL || l.what.chars().any(|c| c.is_control()) {
            return Err("a link label is too long or has control characters".into());
        }
        if l.docs.len() > MAX_DOCS {
            return Err(format!("more than {MAX_DOCS} docs on one link"));
        }
    }
    Ok(())
}

/// Read `.agentic/project.toml` under `root`. A symlink, a folder, an oversized file, unreadable text or a path that
/// cannot be looked at is `Invalid`: it might have said private.
pub fn read(root: &Path) -> ManifestState {
    match read_text(root) {
        Ok(Some(t)) => parse(&t),
        Ok(None) => ManifestState::Absent,
        Err(e) => ManifestState::Invalid(e),
    }
}

/// The manifest's text under the guards of [`read`]; `None` when there is no file.
pub(crate) fn read_text(root: &Path) -> Result<Option<String>, String> {
    let file = root.join(MANIFEST_PATH);
    let meta = match fs::symlink_metadata(&file) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("the manifest could not be looked at".into()),
    };
    if meta.file_type().is_symlink() {
        return Err("the manifest is a symlink; it must be a regular file".into());
    }
    if !meta.is_file() {
        return Err("the manifest is not a regular file".into());
    }
    // the folder must not be a link out of the repository either
    if fs::symlink_metadata(root.join(".agentic"))
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err("the .agentic folder is a symlink".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "the manifest is larger than {} KiB",
            MAX_BYTES / 1024
        ));
    }
    fs::read_to_string(&file)
        .map(Some)
        .map_err(|_| "the manifest could not be read as UTF-8 text".into())
}

/// Resolve a tracker path to a readable file that stays inside `root` after symlinks are followed.
pub fn resolve_inside(root: &Path, rel: &str) -> Option<std::path::PathBuf> {
    if !safe_rel_path(rel) {
        return None;
    }
    let full = fs::canonicalize(root.join(rel)).ok()?;
    let base = fs::canonicalize(root).ok()?;
    (full.starts_with(&base) && full.is_file()).then_some(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"
schema = 1
org = "acme"
role = "decisions"
visibility = "private"
future_key = "ignored"

[[trackers]]
path = "OWNER_ACTIONS.md"
kind = "owner"
[[trackers]]
path = "docs/RELEASE_CHECKLIST.md"
kind = "procedure"

[[links]]
to = "acme/api"
type = "informs"
what = "decisions and owner tasks"
docs = ["DECISION_LOG.md"]
"#;

    #[test]
    fn reads_a_full_manifest_and_ignores_unknown_keys() {
        let ManifestState::Valid(m) = parse(FULL) else {
            panic!("expected valid")
        };
        assert_eq!(m.org.as_deref(), Some("acme"));
        assert_eq!(m.role, Some(Role::Decisions));
        assert_eq!(m.visibility, Visibility::Private);
        assert_eq!(m.trackers[1].kind, TrackerKind::Procedure);
        assert_eq!(m.links[0].kind, LinkType::Informs);
        assert_eq!(m.links[0].docs, vec!["DECISION_LOG.md"]);
    }

    #[test]
    fn minimal_manifest_defaults_visibility_to_unknown() {
        let ManifestState::Valid(m) = parse("schema = 1\n") else {
            panic!()
        };
        assert_eq!(m.visibility, Visibility::Unknown);
        assert!(m.trackers.is_empty() && m.links.is_empty() && m.org.is_none());
    }

    #[test]
    fn bad_input_is_invalid_never_guessed() {
        for bad in [
            "not toml [[[",
            "schema = 2\n",
            "org = \"acme\"\n", // no schema
            "schema = 1\nrole = \"wizard\"\n",
            "schema = 1\nvisibility = \"secret\"\n",
            "schema = 1\n[[trackers]]\npath = \"x.md\"\nkind = \"nonsense\"\n",
            "schema = 1\n[[trackers]]\npath = \"../x.md\"\nkind = \"owner\"\n",
            "schema = 1\n[[trackers]]\npath = \"/etc/passwd.md\"\nkind = \"owner\"\n",
            "schema = 1\n[[trackers]]\npath = \"a\\\\b.md\"\nkind = \"owner\"\n",
            "schema = 1\n[[trackers]]\npath = \"notes.txt\"\nkind = \"owner\"\n",
            "schema = 1\n[[links]]\nto = \"not-a-repo\"\ntype = \"informs\"\n",
            "schema = 1\n[[links]]\nto = \"a/b/c\"\ntype = \"informs\"\n",
            "schema = 1\n[[links]]\nto = \"a/b\"\ntype = \"rules\"\n",
            "schema = 1\norg = \"a b\"\n",
        ] {
            assert!(
                matches!(parse(bad), ManifestState::Invalid(_)),
                "should be invalid: {bad}"
            );
        }
    }

    #[test]
    fn path_rules() {
        assert!(safe_rel_path("a/b.md") && safe_rel_path("./a.md"));
        assert!(
            !safe_rel_path("../a.md")
                && !safe_rel_path("a/../../b.md")
                && !safe_rel_path("/a.md")
                && !safe_rel_path("")
                && !safe_rel_path("a\\b")
        );
        assert!(valid_repo_ref("acme/api") && valid_repo_ref("a.b/c_d-e"));
        assert!(
            !valid_repo_ref("acme")
                && !valid_repo_ref("/api")
                && !valid_repo_ref("a/b/c")
                && !valid_repo_ref("a b/c")
        );
    }

    #[test]
    fn read_handles_absent_oversize_and_symlinks() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        assert_eq!(read(r), ManifestState::Absent);
        fs::create_dir_all(r.join(".agentic")).unwrap();
        fs::write(r.join(MANIFEST_PATH), "schema = 1\n").unwrap();
        assert!(matches!(read(r), ManifestState::Valid(_)));
        fs::write(
            r.join(MANIFEST_PATH),
            format!("schema = 1\n# {}\n", "x".repeat(70_000)),
        )
        .unwrap();
        assert!(matches!(read(r), ManifestState::Invalid(m) if m.contains("larger")));
        #[cfg(unix)]
        {
            fs::remove_file(r.join(MANIFEST_PATH)).unwrap();
            let outside = tempfile::tempdir().unwrap();
            fs::write(outside.path().join("p.toml"), "schema = 1\n").unwrap();
            std::os::unix::fs::symlink(outside.path().join("p.toml"), r.join(MANIFEST_PATH))
                .unwrap();
            assert!(matches!(read(r), ManifestState::Invalid(m) if m.contains("symlink")));
        }
    }

    #[test]
    fn resolve_inside_refuses_escapes() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("repo");
        fs::create_dir_all(&r).unwrap();
        fs::write(r.join("A.md"), "x").unwrap();
        fs::write(t.path().join("secret.md"), "x").unwrap();
        assert!(resolve_inside(&r, "A.md").is_some());
        assert!(resolve_inside(&r, "../secret.md").is_none());
        assert!(resolve_inside(&r, "missing.md").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(t.path().join("secret.md"), r.join("link.md")).unwrap();
            assert!(resolve_inside(&r, "link.md").is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_cannot_be_looked_at_is_not_the_same_as_no_manifest() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(read(t.path()), ManifestState::Absent);
        std::fs::write(
            t.path().join(".agentic"),
            "a file, so nothing can be under it",
        )
        .unwrap();
        assert!(matches!(read(t.path()), ManifestState::Invalid(_)));
    }
}
