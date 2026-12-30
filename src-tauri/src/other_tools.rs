//! Whether a coding agent other than Claude Code is running in a project's folders, asked when the Hand to agent view
//! asks. It uses the detector that guards cleanup (`worktree_core::proc`), which reads this user's process list and
//! working folders. Only the tool's name and process id leave here: no command line, and nothing about other programs.

use serde::Serialize;
use worktree_core::proc::Proc;

#[derive(Debug, PartialEq, Serialize)]
pub struct Running {
    pub tool: String,
    pub pid: u32,
}

/// Agents that the detector does not know and lists as "other". Only a program with one of these names counts, not one that holds the word.
fn known_here(command: &str) -> Option<&'static str> {
    let name = command.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    // its npm package installs `grok-native` and `grok-1.0.116`, and macOS names a process after the file a link leads to
    let versioned = |n: &str| {
        n.contains('.')
            && n.starts_with(|c: char| c.is_ascii_digit())
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    };
    match name {
        "grok" | "grok-native" => Some("Grok Build"),
        n if n.strip_prefix("grok-").is_some_and(versioned) => Some("Grok Build"),
        "agy" => Some("Antigravity CLI"),
        _ => None,
    }
}

/// Claude Code is left out: its sessions are already listed, with their state.
fn agents(found: Vec<Proc>) -> Vec<Running> {
    found
        .into_iter()
        .filter_map(|p| {
            // by its own name first: the detector also goes by words of the command line, which holds the prompt
            let tool = match (p.kind.as_str(), known_here(&p.command)) {
                ("agent" | "other", Some(name)) => name.into(),
                ("agent", None) if p.label != "Claude Code" => p.label,
                _ => return None,
            };
            Some(Running { tool, pid: p.pid })
        })
        .collect()
}

/// Whether this process is a coding agent. `claude_too`: when Claude Code's own list of sessions cannot be asked.
pub fn is_agent(p: &Proc, claude_too: bool) -> bool {
    match (p.kind.as_str(), known_here(&p.command)) {
        ("agent" | "other", Some(_)) => true,
        ("agent", None) => claude_too || p.label != "Claude Code",
        _ => false,
    }
}

/// `folders`: the project's folder and its worktrees. An error means "could not look", never "nothing is running".
pub fn running(folders: &[String]) -> Result<Vec<Running>, String> {
    worktree_core::proc::active(folders).map(agents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, kind: &str, label: &str) -> Proc {
        Proc {
            pid,
            command: "x".into(),
            cwd: "/r".into(),
            kind: kind.into(),
            label: label.into(),
        }
    }

    #[test]
    fn only_other_agents_are_kept() {
        let found = vec![
            proc(1, "agent", "Claude Code"),
            proc(2, "agent", "Codex"),
            proc(3, "shell", "zsh"),
            proc(4, "editor", "vim"),
        ];
        assert_eq!(
            agents(found),
            [Running {
                tool: "Codex".into(),
                pid: 2
            }]
        );
    }

    #[test]
    fn grok_and_antigravity_are_named_and_no_other_program_is() {
        let of = |command: &str, kind: &str| {
            let mut p = proc(7, kind, "secret-label");
            p.command = command.into();
            agents(vec![p]).pop().map(|r| r.tool)
        };
        for name in [
            "grok",
            "Grok.exe",
            "/opt/x/grok",
            r"C:\x\GROK.EXE",
            "grok-native",
            "/x/grok-1.0.116",
        ] {
            assert_eq!(of(name, "other").as_deref(), Some("Grok Build"), "{name}");
        }
        for name in ["agy", "agy.exe"] {
            assert_eq!(of(name, "other").as_deref(), Some("Antigravity CLI"));
        }
        for name in [
            "",
            "grokker",
            "ngrok",
            "grok-2",
            "grok-notes.sh",
            "grok-1.0 x",
            "grok notes",
            "grok/x",
            "agy.sh",
            "antigravity",
            "node",
            "grok.exe.exe",
        ] {
            assert_eq!(of(name, "other"), None, "{name}");
        }
        // a prompt that names another agent does not turn it into that one
        assert_eq!(of("grok", "agent").as_deref(), Some("Grok Build"));
        assert_eq!(of("grok", "shell"), None);
        assert_eq!(of("grok", "editor"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_running_tool_is_seen_in_its_folder() {
        if !worktree_core::proc::available() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        // a stand-in: a script of that name, run by the shell
        std::fs::write(d.path().join("codex"), "read line\n").unwrap();
        let mut child = std::process::Command::new("sh")
            .arg("codex")
            .current_dir(d.path())
            // the script waits on this pipe, so no second process is left behind
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let folder = d.path().to_string_lossy().into_owned();
        let mut seen = vec![];
        for _ in 0..20 {
            seen = running(std::slice::from_ref(&folder)).unwrap_or_default();
            if !seen.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            seen.iter()
                .any(|r| r.tool == "Codex" && r.pid == child.id()),
            "{seen:?}"
        );
    }
}
