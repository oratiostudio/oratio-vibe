//! The starter lead prompt: a generic, tool-neutral operating prompt a project can adopt when it has
//! none. It is shown in the app and written into a project only when the owner asks, and never over
//! an existing file.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// The prompt text (the same file the UI shows).
pub const STARTER_LEAD: &str = include_str!("starter_lead.md");

/// Where it is written, relative to the project. `find_lead_prompt` recognises this name.
pub const STARTER_LEAD_PATH: &str = "prompts/dev-lead.md";

/// Write the starter prompt to `prompts/dev-lead.md` inside `dir` and return the relative path.
/// Refuses to overwrite anything and refuses a `prompts` folder that resolves outside the project.
pub fn write_starter(dir: &Path) -> Result<String, String> {
    let folder = dir.join("prompts");
    if folder.exists() {
        let real = std::fs::canonicalize(&folder).map_err(|e| format!("prompts: {e}"))?;
        if !real.is_dir() || !real.starts_with(dir) {
            return Err("prompts is not a folder inside the project".into());
        }
    } else {
        std::fs::create_dir_all(&folder).map_err(|e| format!("prompts: {e}"))?;
    }
    let target = folder.join("dev-lead.md");
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                format!("{STARTER_LEAD_PATH} already exists: it was left as it is")
            } else {
                format!("{STARTER_LEAD_PATH}: {e}")
            }
        })?;
    f.write_all(STARTER_LEAD.as_bytes())
        .map_err(|e| format!("{STARTER_LEAD_PATH}: {e}"))?;
    Ok(STARTER_LEAD_PATH.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::find_lead_prompt;

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("pe-starter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(&p).unwrap()
    }

    #[test]
    fn writes_once_and_is_found_as_the_lead_prompt() {
        let d = tmp("ok");
        assert_eq!(write_starter(&d).unwrap(), "prompts/dev-lead.md");
        assert_eq!(
            std::fs::read_to_string(d.join("prompts/dev-lead.md")).unwrap(),
            STARTER_LEAD
        );
        assert_eq!(find_lead_prompt(&d).as_deref(), Some("prompts/dev-lead.md"));
        std::fs::write(d.join("prompts/dev-lead.md"), "mine").unwrap();
        assert!(write_starter(&d).unwrap_err().contains("already exists"));
        assert_eq!(
            std::fs::read_to_string(d.join("prompts/dev-lead.md")).unwrap(),
            "mine",
            "never overwritten"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_prompts_file_is_not_replaced() {
        let d = tmp("file");
        std::fs::write(d.join("prompts"), "x").unwrap();
        assert!(write_starter(&d).is_err());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_text_is_tool_neutral() {
        // Names of instruction files (`AGENTS.md`, `CLAUDE.md`) are read by several tools and are fine.
        let t = STARTER_LEAD.to_lowercase().replace("claude.md", "");
        for w in [
            "opus",
            "sonnet",
            "haiku",
            "/code-review",
            "/security-review",
            "oratio",
            "claude",
            "codex",
            "copilot",
            "gemini",
            "grok",
            "cursor",
            "chatgpt",
            "openai",
            "anthropic",
        ] {
            assert!(!t.contains(w), "{w}");
        }
    }
}
