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

/// Claude Code is left out: its sessions are already listed, with their state.
fn agents(found: Vec<Proc>) -> Vec<Running> {
    found
        .into_iter()
        .filter(|p| p.kind == "agent" && p.label != "Claude Code")
        .map(|p| Running {
            tool: p.label,
            pid: p.pid,
        })
        .collect()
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
