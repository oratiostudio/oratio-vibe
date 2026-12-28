//! The command that adds this app's MCP server (`project-cli mcp <folder>`) to a coding tool, for the owner to copy and
//! run. It is quoted by the launcher's rules and only shown: the app runs nothing here and never writes into the settings
//! of another program.
//!
//! All five tools take `mcp add <name> -- <command> [args...]`: Claude Code, Copilot 1.0.129 and Grok Build 1.0.116 by
//! their `--help`, Codex and Antigravity (antigravity.google/docs/mcp) by their documentation.

use crate::launch::{posix_line, powershell_line, strip_verbatim, Tool};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The name of the server, as in the README.
const SERVER: &str = "project-explorer";

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub command: String,
    /// False: `project-cli` was not found, and the command holds a made-up path in its place.
    pub cli_found: bool,
}

/// The folder the server is started with: the one the app scans when the project is in it, else the one that holds the
/// project.
pub fn folder(project: &Path, scanned: Option<&str>) -> PathBuf {
    scanned
        .and_then(|root| std::fs::canonicalize(root).ok())
        .filter(|root| project.starts_with(root))
        .or_else(|| project.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| project.to_path_buf())
}

pub fn setup(tool: Tool, project: &Path, cli: Option<&Path>, folder: &Path) -> Setup {
    command(tool, project, cli, folder, cfg!(windows))
}

fn command(
    tool: Tool,
    project: &Path,
    cli: Option<&Path>,
    folder: &Path,
    powershell: bool,
) -> Setup {
    // a relative path from PATH would be looked up in whatever folder the tool runs in
    let cli = cli.filter(|p| p.is_absolute());
    let plain = |p: &Path| strip_verbatim(&p.to_string_lossy());
    let program = cli.map(plain).unwrap_or_else(|| {
        if powershell {
            r"C:\path\to\project-cli.exe".into()
        } else {
            "/path/to/project-cli".into()
        }
    });
    let folder = plain(folder);
    let args = ["mcp", "add", SERVER, "--", &program, "mcp", &folder];
    // Claude Code adds a server for the folder it is run in; the others add it for the user.
    let dir = matches!(tool, Tool::Claude | Tool::ClaudeDesktop).then_some(project);
    let line = if powershell {
        powershell_line
    } else {
        posix_line
    };
    Setup {
        command: line(dir, tool.program(), &args),
        cli_found: cli.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAMS: [(Tool, &str); 5] = [
        (Tool::Claude, "claude"),
        (Tool::Codex, "codex"),
        (Tool::Copilot, "copilot"),
        (Tool::GrokBuild, "grok"),
        (Tool::Antigravity, "agy"),
    ];

    /// An absolute path on the system the test runs on.
    fn cli() -> PathBuf {
        std::env::temp_dir().join("my tools").join("project-cli")
    }

    #[test]
    fn each_tool_gets_its_command_quoted_for_both_shells() {
        let (project, folder) = (
            Path::new("/a b/it's/app"),
            Path::new("/a b/it's \"x\" $(id)"),
        );
        let bin = cli().to_string_lossy().into_owned();
        for (tool, name) in PROGRAMS {
            let claude = tool == Tool::Claude;
            let sh = command(tool, project, Some(&cli()), folder, false);
            let cd = if claude {
                r"cd '/a b/it'\''s/app' && "
            } else {
                ""
            };
            assert_eq!(
                sh.command,
                format!(
                    r#"{cd}'{name}' 'mcp' 'add' 'project-explorer' '--' '{bin}' 'mcp' '/a b/it'\''s "x" $(id)'"#
                )
            );
            let ps = command(tool, project, Some(&cli()), folder, true);
            let cd = if claude {
                "Set-Location -LiteralPath '/a b/it''s/app'; "
            } else {
                ""
            };
            assert_eq!(
                ps.command,
                format!("{cd}& '{name}' 'mcp' 'add' 'project-explorer' '--' '{bin}' 'mcp' '/a b/it''s \"x\" $(id)'")
            );
            assert!(sh.cli_found && ps.cli_found);
        }
        let desktop = setup(Tool::ClaudeDesktop, project, Some(&cli()), folder);
        assert_eq!(desktop, setup(Tool::Claude, project, Some(&cli()), folder));
    }

    #[test]
    fn windows_paths_lose_their_verbatim_prefix() {
        let c = command(
            Tool::Copilot,
            Path::new("x"),
            Some(&cli()),
            Path::new(r"\\?\C:\my dir"),
            true,
        );
        assert!(c.command.ends_with(r"'mcp' 'C:\my dir'"), "{}", c.command);
    }

    #[test]
    fn a_missing_project_cli_is_a_marked_placeholder() {
        for (cli, powershell, path) in [
            (None, false, "'/path/to/project-cli'"),
            (None, true, r"'C:\path\to\project-cli.exe'"),
            (
                Some(Path::new("bin/project-cli")),
                false,
                "'/path/to/project-cli'",
            ),
        ] {
            let c = command(
                Tool::Codex,
                Path::new("/p"),
                cli,
                Path::new("/f"),
                powershell,
            );
            assert!(!c.cli_found && c.command.contains(path), "{}", c.command);
        }
    }

    #[test]
    fn the_folder_is_the_scanned_one_when_the_project_is_in_it() {
        let t = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(t.path()).unwrap();
        let project = root.join("group").join("app");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir(root.join("other")).unwrap();
        let of = |scanned: Option<&Path>| {
            let scanned = scanned.map(|p| p.to_string_lossy().into_owned());
            folder(&project, scanned.as_deref())
        };
        assert_eq!(of(Some(&root)), root);
        for scanned in [None, Some(root.join("other")), Some(root.join("gone"))] {
            assert_eq!(of(scanned.as_deref()), root.join("group"));
        }
    }

    /// The owner's shell hands the tool exactly these arguments.
    #[cfg(unix)]
    #[test]
    fn a_real_shell_passes_the_arguments_through_untouched() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let nasty = t.path().join("it's \"a\" $(touch pwned) dir");
        std::fs::create_dir(&nasty).unwrap();
        for (tool, name) in PROGRAMS {
            let bin = t.path().join(name);
            std::fs::write(&bin, "#!/bin/sh\nfor a do printf '%s\\n' \"$a\"; done\n").unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            let c = command(
                tool,
                &nasty,
                Some(Path::new("/x y/project-cli")),
                &nasty,
                false,
            );
            let path = format!("{}:/usr/bin:/bin", t.path().display());
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &c.command])
                .env("PATH", path)
                .current_dir(&nasty)
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                format!(
                    "mcp\nadd\nproject-explorer\n--\n/x y/project-cli\nmcp\n{}\n",
                    nasty.display()
                ),
                "{tool:?}"
            );
        }
        assert!(!nasty.join("pwned").exists());
    }
}
