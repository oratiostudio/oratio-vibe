//! The adopter kit shown on a project card: a snippet for the project's `AGENTS.md` and a draft
//! `.agentic/project.toml` (spec: docs/specs/org-view.md, section 10).
//!
//! The snippet is appended to `AGENTS.md` only when the owner clicks, never over existing text, by a write that
//! is at least as guarded as the starter lead prompt's (`starter::write_starter`). The manifest draft is text to
//! read or copy; nothing here writes it.

use crate::links::remote_slug;
use crate::manifest::{safe_rel_path, TrackerKind};
use crate::model::Project;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// The snippet text (the same file the UI shows). One place, so tests and the UI read the same words.
pub const ADOPTER_SNIPPET: &str = include_str!("adopter_snippet.md");

/// Where the snippet goes, relative to the project.
pub const ADOPTER_PATH: &str = "AGENTS.md";

/// A line that is in the snippet and nowhere else, used to avoid appending it twice.
const MARKER: &str = "## Working with Oratio Vibe";

/// The heading used before the app was renamed. Files that already hold it are left as they are too.
const OLD_MARKER: &str = "## Working with Project Explorer";

/// Add the snippet to `AGENTS.md` inside `dir` (a canonical project folder) and return the relative path.
/// Creates the file only when it is absent; otherwise appends after the existing text, which is never touched.
/// Refuses a symlink, a folder or any non-regular file at that path, and text that already holds the snippet.
pub fn append_adopter(dir: &Path) -> Result<String, String> {
    let target = dir.join(ADOPTER_PATH);
    match std::fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
            f.write_all(ADOPTER_SNIPPET.as_bytes())
                .map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
        }
        Err(e) => return Err(format!("{ADOPTER_PATH}: {e}")),
        Ok(m) if m.file_type().is_symlink() => {
            return Err(format!("{ADOPTER_PATH} is a symlink: it was left as it is"))
        }
        Ok(m) if !m.is_file() => {
            return Err(format!(
                "{ADOPTER_PATH} is not a regular file: it was left as it is"
            ))
        }
        Ok(_) => {
            let real =
                std::fs::canonicalize(&target).map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
            if !real.starts_with(dir) {
                return Err(format!("{ADOPTER_PATH} resolves outside the project"));
            }
            let existing = std::fs::read(&target).map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
            let text = String::from_utf8(existing)
                .map_err(|_| format!("{ADOPTER_PATH} is not UTF-8 text: it was left as it is"))?;
            if text.contains(MARKER) || text.contains(OLD_MARKER) {
                return Err(format!(
                    "{ADOPTER_PATH} already has this section: it was left as it is"
                ));
            }
            let sep = if text.is_empty() || text.ends_with("\n\n") {
                ""
            } else if text.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            // append mode, no create: the existing bytes stay where they are
            let mut f = OpenOptions::new()
                .append(true)
                .open(&target)
                .map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
            f.write_all(format!("{sep}{ADOPTER_SNIPPET}").as_bytes())
                .map_err(|e| format!("{ADOPTER_PATH}: {e}"))?;
        }
    }
    Ok(ADOPTER_PATH.to_string())
}

/// The names Hermes Agent reads in place of `AGENTS.md`, in the order it looks for them.
const HERMES_FILES: [&str; 2] = [".hermes.md", "HERMES.md"];

/// The Hermes file that keeps Hermes Agent from reading `AGENTS.md` when it works in `dir`, as a path relative to `dir`.
/// As Hermes does: the nearest folder from `dir` up to the one holding `.git` (only `dir` without one), the first of the
/// two names that is a file there. Nothing is hidden when Hermes gets no text from that file (blank, unreadable, not
/// UTF-8, or a link that leaves the git root), when it is `AGENTS.md` itself, or when it holds the section too. Reads only.
pub fn hermes_file(dir: &Path) -> Option<String> {
    let root = dir.ancestors().find(|d| d.join(".git").exists());
    let depth = root.map_or(0, |r| dir.components().count() - r.components().count());
    for (up, folder) in dir.ancestors().take(depth + 1).enumerate() {
        let Some(name) = HERMES_FILES.iter().find(|n| folder.join(n).is_file()) else {
            continue;
        };
        let path = std::fs::canonicalize(folder.join(name)).ok()?;
        let top = std::fs::canonicalize(root.unwrap_or(dir)).ok()?;
        if !path.starts_with(top)
            || std::fs::canonicalize(dir.join(ADOPTER_PATH)).ok() == Some(path.clone())
        {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        let hides = !text.trim().is_empty() && !text.contains(MARKER) && !text.contains(OLD_MARKER);
        return hides.then(|| format!("{}{name}", "../".repeat(up)));
    }
    None
}

pub(crate) fn q(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

pub(crate) fn kind_of(rel: &str) -> TrackerKind {
    let n = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .to_lowercase()
        .replace(['_', '-'], " ");
    if n.contains("in flight") || n.contains("inflight") {
        TrackerKind::InFlight
    } else if n == "decisions.md" {
        TrackerKind::Decisions
    } else if n == "risks.md" {
        TrackerKind::Risks
    } else if n == "goals.md" {
        TrackerKind::Goals
    } else {
        TrackerKind::Roadmap
    }
}

pub(crate) fn kind_name(k: TrackerKind) -> &'static str {
    match k {
        TrackerKind::Roadmap => "roadmap",
        TrackerKind::Owner => "owner",
        TrackerKind::Decisions => "decisions",
        TrackerKind::Risks => "risks",
        TrackerKind::Goals => "goals",
        TrackerKind::InFlight => "in-flight",
        TrackerKind::Procedure => "procedure",
    }
}

/// A draft `.agentic/project.toml` from what the scan found: the org from the remote's owner, the visibility when
/// it is known (`"public"` or `"private"`; anything else is left out), the tracker files read and their kinds.
/// Always `schema = 1`, and always text the manifest parser accepts. Not written anywhere.
pub fn manifest_starter(p: &Project, visibility: &str) -> String {
    let mut out = String::from("# Draft from what Oratio Vibe found. Read it, edit it, then commit it yourself.\nschema = 1\n");
    let org = p
        .remote
        .as_deref()
        .and_then(remote_slug)
        .and_then(|s| s.split('/').next().map(String::from));
    match org {
        Some(o) => out.push_str(&format!("org = {}\n", q(&o))),
        None => out.push_str("# org = \"your-org\"   # no GitHub remote was found\n"),
    }
    out.push_str("# role = \"code\"      # code | decisions | docs | infra | other\n");
    match visibility {
        "public" | "private" | "internal" => {
            out.push_str(&format!("visibility = {}\n", q(visibility)))
        }
        _ => out
            .push_str("# visibility = \"private\"   # public | private: not known here, set it\n"),
    }
    let mut seen: Vec<&str> = Vec::new();
    for s in &p.sources {
        if seen.len() >= 40
            || seen.contains(&s.as_str())
            || !safe_rel_path(s)
            || !s.to_lowercase().ends_with(".md")
        {
            continue;
        }
        seen.push(s);
        out.push_str(&format!(
            "\n[[trackers]]\npath = {}\nkind = {}\n",
            q(s),
            q(kind_name(kind_of(s)))
        ));
    }
    if seen.is_empty() {
        out.push_str("\n# No tracker file was found. Add one with a path and a kind:\n# [[trackers]]\n# path = \"ROADMAP.md\"\n# kind = \"roadmap\"   # roadmap | owner | decisions | risks | goals | in-flight | procedure\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{parse, Manifest, ManifestState, Visibility};

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("pe-adopter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(&p).unwrap()
    }

    fn proj(remote: Option<&str>, sources: &[&str]) -> Project {
        Project {
            name: "demo".into(),
            remote: remote.map(String::from),
            sources: sources.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn valid(text: &str) -> Manifest {
        match parse(text) {
            ManifestState::Valid(m) => m,
            other => panic!("did not parse: {other:?}\n{text}"),
        }
    }

    #[test]
    fn a_section_added_under_the_old_name_is_not_added_again() {
        let d = tmp("old-name");
        let existing = "# Rules\n\n## Working with Project Explorer\n\nOld text.\n";
        std::fs::write(d.join("AGENTS.md"), existing).unwrap();
        let err = append_adopter(&d).unwrap_err();
        assert!(err.contains("already has this section"), "{err}");
        assert_eq!(
            std::fs::read_to_string(d.join("AGENTS.md")).unwrap(),
            existing
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn creates_the_file_only_when_absent() {
        let d = tmp("new");
        assert_eq!(append_adopter(&d).unwrap(), "AGENTS.md");
        assert_eq!(
            std::fs::read_to_string(d.join("AGENTS.md")).unwrap(),
            ADOPTER_SNIPPET
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn appends_after_existing_text_and_never_overwrites() {
        for (name, existing) in [
            ("nl", "# Rules\n\nBe kind.\n"),
            ("nonl", "# Rules\nBe kind."),
            ("blank", "# Rules\n\n"),
            ("empty", ""),
        ] {
            let d = tmp(&format!("append-{name}"));
            std::fs::write(d.join("AGENTS.md"), existing).unwrap();
            append_adopter(&d).unwrap();
            let after = std::fs::read_to_string(d.join("AGENTS.md")).unwrap();
            assert!(
                after.starts_with(existing),
                "{name}: existing text stays first, byte for byte"
            );
            assert!(after.ends_with(ADOPTER_SNIPPET), "{name}");
            assert!(
                append_adopter(&d).unwrap_err().contains("already has"),
                "{name}: not added twice"
            );
            assert_eq!(
                std::fs::read_to_string(d.join("AGENTS.md")).unwrap(),
                after,
                "{name}"
            );
            std::fs::remove_dir_all(&d).ok();
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlink_and_a_path_outside() {
        let d = tmp("link");
        let out = tmp("link-out");
        std::fs::write(out.join("elsewhere.md"), "outside").unwrap();
        std::os::unix::fs::symlink(out.join("elsewhere.md"), d.join("AGENTS.md")).unwrap();
        assert!(append_adopter(&d).unwrap_err().contains("symlink"));
        assert_eq!(
            std::fs::read_to_string(out.join("elsewhere.md")).unwrap(),
            "outside"
        );
        // a dangling link must not be created through either
        std::fs::remove_file(d.join("AGENTS.md")).unwrap();
        std::os::unix::fs::symlink(out.join("missing.md"), d.join("AGENTS.md")).unwrap();
        assert!(append_adopter(&d).is_err());
        assert!(!out.join("missing.md").exists());
        std::fs::remove_dir_all(&d).ok();
        std::fs::remove_dir_all(&out).ok();
    }

    #[test]
    fn refuses_a_folder_named_agents_md() {
        let d = tmp("dir");
        std::fs::create_dir(d.join("AGENTS.md")).unwrap();
        assert!(append_adopter(&d)
            .unwrap_err()
            .contains("not a regular file"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn leaves_a_file_that_is_not_text() {
        let d = tmp("bin");
        std::fs::write(d.join("AGENTS.md"), [0xff, 0xfe, 0x00]).unwrap();
        assert!(append_adopter(&d).is_err());
        assert_eq!(
            std::fs::read(d.join("AGENTS.md")).unwrap(),
            vec![0xff, 0xfe, 0x00]
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_snippet_covers_what_the_spec_lists() {
        for w in [
            "Mark each row",
            "stable id",
            ".agentic/project.toml",
            "id only",
            "In flight",
            "next_item",
            "whats_needed_from_owner",
            "data",
        ] {
            assert!(ADOPTER_SNIPPET.contains(w), "{w}");
        }
        assert!(ADOPTER_SNIPPET.contains(MARKER));
        let t = ADOPTER_SNIPPET.to_lowercase();
        for w in [
            "opus",
            "sonnet",
            "haiku",
            "claude",
            "codex",
            "copilot",
            "gemini",
            "cursor",
            "chatgpt",
            "openai",
            "anthropic",
        ] {
            assert!(!t.contains(w), "{w}");
        }
    }

    #[test]
    fn the_manifest_draft_round_trips_through_the_real_parser() {
        let p = proj(
            Some("git@github.com:acme/demo.git"),
            &["ROADMAP.md", "docs/IN_FLIGHT.md", "ROADMAP.md"],
        );
        let m = valid(&manifest_starter(&p, "private"));
        assert_eq!(m.schema, 1);
        assert_eq!(m.org.as_deref(), Some("acme"));
        assert_eq!(m.visibility, Visibility::Private);
        let got: Vec<_> = m
            .trackers
            .iter()
            .map(|t| (t.path.as_str(), t.kind))
            .collect();
        assert_eq!(
            got,
            vec![
                ("ROADMAP.md", TrackerKind::Roadmap),
                ("docs/IN_FLIGHT.md", TrackerKind::InFlight)
            ]
        );
    }

    #[test]
    fn the_draft_parses_with_nothing_known() {
        let m = valid(&manifest_starter(&proj(None, &[]), "none"));
        assert_eq!(
            (m.schema, m.org, m.visibility, m.trackers.len()),
            (1, None, Visibility::Unknown, 0)
        );
        assert_eq!(
            valid(&manifest_starter(
                &proj(Some("https://example.com/x.git"), &[]),
                "unknown"
            ))
            .org,
            None
        );
        assert_eq!(
            valid(&manifest_starter(&proj(None, &[]), "public")).visibility,
            Visibility::Public
        );
    }

    #[test]
    fn the_draft_leaves_out_what_the_parser_would_reject() {
        let p = proj(
            None,
            &[
                "../up.md",
                "/abs.md",
                "a\\b.md",
                "notes.txt",
                "ok \"quoted\".md",
            ],
        );
        let m = valid(&manifest_starter(&p, "unknown"));
        assert_eq!(m.trackers.len(), 1);
        assert_eq!(
            m.trackers[0].path, "ok \"quoted\".md",
            "quotes are escaped, not injected"
        );
    }

    #[test]
    fn the_draft_never_turns_a_log_into_work() {
        let p = Project {
            sources: ["ROADMAP.md", "docs/DECISIONS.md", "RISKS.md", "GOALS.md"]
                .map(String::from)
                .to_vec(),
            ..Project::default()
        };
        let ManifestState::Valid(m) = parse(&manifest_starter(&p, "private")) else {
            panic!("the draft is valid");
        };
        let kinds: Vec<_> = m.trackers.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            [
                TrackerKind::Roadmap,
                TrackerKind::Decisions,
                TrackerKind::Risks,
                TrackerKind::Goals
            ]
        );
    }

    #[test]
    fn a_hermes_file_that_hides_agents_md_is_found() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().canonicalize().unwrap();
        let d = root.join("app");
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("AGENTS.md"), "rules\n").unwrap();
        assert_eq!(hermes_file(&d), None);

        // without a git root, Hermes looks in the folder only
        std::fs::write(root.join("HERMES.md"), "above\n").unwrap();
        assert_eq!(hermes_file(&d), None);
        std::fs::create_dir(root.join(".git")).unwrap();
        assert_eq!(hermes_file(&d).as_deref(), Some("../HERMES.md"));

        std::fs::write(d.join(".hermes.md"), "here\n").unwrap();
        assert_eq!(hermes_file(&d).as_deref(), Some(".hermes.md"));
        // a blank nearest file hides nothing, the one above included
        std::fs::write(d.join(".hermes.md"), " \n").unwrap();
        assert_eq!(hermes_file(&d), None);
        // the first of the two names decides, also when it is blank
        std::fs::write(d.join("HERMES.md"), "other\n").unwrap();
        assert_eq!(hermes_file(&d), None);
        std::fs::write(d.join(".hermes.md"), "here\n").unwrap();
        assert_eq!(hermes_file(&d).as_deref(), Some(".hermes.md"));
        std::fs::remove_file(d.join(".hermes.md")).unwrap();

        // a file that holds the section, or that is not text, hides nothing
        std::fs::write(d.join("HERMES.md"), ADOPTER_SNIPPET).unwrap();
        assert_eq!(hermes_file(&d), None);
        std::fs::write(d.join("HERMES.md"), [0xff, 0xfe]).unwrap();
        assert_eq!(hermes_file(&d), None);
        std::fs::remove_file(d.join("HERMES.md")).unwrap();

        // the walk ends at the git root
        std::fs::create_dir(d.join(".git")).unwrap();
        assert_eq!(hermes_file(&d), None);
        std::fs::remove_dir(d.join(".git")).unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("AGENTS.md", d.join("HERMES.md")).unwrap();
            assert_eq!(hermes_file(&d), None);
            let away = tempfile::tempdir().unwrap();
            std::fs::write(away.path().join("x.md"), "out\n").unwrap();
            std::fs::remove_file(d.join("HERMES.md")).unwrap();
            std::os::unix::fs::symlink(away.path().join("x.md"), d.join("HERMES.md")).unwrap();
            assert_eq!(hermes_file(&d), None);
        }
    }
}
