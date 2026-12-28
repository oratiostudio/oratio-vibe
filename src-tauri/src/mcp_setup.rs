//! The command that adds this app's MCP server (`project-cli mcp <folder>`) to a coding tool, for the owner to copy and
//! run. It is quoted by the launcher's rules and only shown: the app runs nothing here and never writes into the settings
//! of another program.
//!
//! All five tools take `mcp add <name> -- <command> [args...]`: Claude Code, Copilot 1.0.129 and Grok Build 1.0.116 by
//! their `--help`, Codex and Antigravity (antigravity.google/docs/mcp) by their documentation.

use crate::launch::{is_batch, posix_line, powershell_line, strip_verbatim, Tool};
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

/// What the server is started with.
#[derive(Clone, Copy)]
pub struct Server<'a> {
    /// `project-cli`, when it was found.
    pub cli: Option<&'a Path>,
    pub folder: &'a Path,
    /// Whether it may ask GitHub: the owner's "GitHub PRs" switch.
    pub use_gh: bool,
}

/// `program` is where `tool` is, as the launcher finds it.
pub fn setup(tool: Tool, program: &str, project: &Path, server: Server) -> Result<Setup, String> {
    command(tool, program, project, server, cfg!(windows))
}

/// Whether `cmd.exe` would read more in this argument than a name: a variable, also inside quotes, or, where PowerShell
/// leaves out the quotes because there is no space, the end of the command.
fn misread_by_cmd(arg: &str) -> bool {
    arg.contains('%')
        || !arg.contains(char::is_whitespace) && arg.contains(['&', '|', '<', '>', '^'])
}

fn command(
    tool: Tool,
    program: &str,
    project: &Path,
    server: Server,
    powershell: bool,
) -> Result<Setup, String> {
    // a relative path from PATH would be looked up in whatever folder the tool runs in
    let cli = server.cli.filter(|p| p.is_absolute());
    let plain = |p: &Path| strip_verbatim(&p.to_string_lossy());
    let cli_path = cli.map(plain).unwrap_or_else(|| {
        if powershell {
            r"C:\path\to\project-cli.exe".into()
        } else {
            "/path/to/project-cli".into()
        }
    });
    let folder = plain(server.folder);
    let mut args = vec!["mcp", "add", SERVER, "--", &cli_path, "mcp", &folder];
    if !server.use_gh {
        args.push("--no-gh");
    }
    if powershell && is_batch(program) {
        if let Some(bad) = args.iter().find(|a| misread_by_cmd(a)) {
            return Err(format!(
                "No command can be made: Windows would misread a sign in {bad}. Rename that folder, or add the server to the tool's settings yourself."
            ));
        }
    }
    // Claude Code adds a server for the folder it is run in; the others add it for the user.
    let dir = matches!(tool, Tool::Claude | Tool::ClaudeDesktop).then_some(project);
    let line = if powershell {
        powershell_line
    } else {
        posix_line
    };
    Ok(Setup {
        command: line(dir, program, &args),
        cli_found: cli.is_some(),
    })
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

    fn server<'a>(cli: Option<&'a Path>, folder: &'a Path) -> Server<'a> {
        Server {
            cli,
            folder,
            use_gh: true,
        }
    }

    #[test]
    fn each_tool_gets_its_command_quoted_for_both_shells() {
        let project = Path::new("/a b/it's/app");
        let cli = cli();
        let to = server(Some(&cli), Path::new("/a b/it's \"x\" $(id)"));
        let bin = cli.to_string_lossy();
        for (tool, name) in PROGRAMS {
            let claude = tool == Tool::Claude;
            let sh = command(tool, name, project, to, false).unwrap();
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
            let exe = format!(r"C:\x y\{name}.exe");
            let ps = command(tool, &exe, project, to, true).unwrap();
            let cd = if claude {
                "Set-Location -LiteralPath '/a b/it''s/app'; "
            } else {
                ""
            };
            assert_eq!(
                ps.command,
                format!("{cd}& '{exe}' 'mcp' 'add' 'project-explorer' '--' '{bin}' 'mcp' '/a b/it''s \"x\" $(id)'")
            );
            assert!(sh.cli_found && ps.cli_found);
        }
        assert_eq!(
            setup(Tool::ClaudeDesktop, "claude.exe", project, to),
            setup(Tool::Claude, "claude.exe", project, to)
        );
    }

    #[test]
    fn windows_paths_lose_their_verbatim_prefix() {
        let to = server(None, Path::new(r"\\?\C:\my dir"));
        let c = command(Tool::Copilot, "copilot.cmd", Path::new("x"), to, true).unwrap();
        assert!(c.command.ends_with(r"'mcp' 'C:\my dir'"), "{}", c.command);
    }

    #[test]
    fn a_missing_project_cli_is_a_marked_placeholder() {
        for (cli, powershell, path) in [
            (None, false, "'/path/to/project-cli'"),
            (None, true, r"'C:\path\to\project-cli.exe'"),
            (Some("bin/project-cli"), false, "'/path/to/project-cli'"),
        ] {
            let to = server(cli.map(Path::new), Path::new("/f"));
            let c = command(Tool::Codex, "codex", Path::new("/p"), to, powershell).unwrap();
            assert!(!c.cli_found && c.command.contains(path), "{}", c.command);
        }
    }

    #[test]
    fn github_is_asked_only_when_the_owner_has_it_on() {
        let c = |use_gh| {
            let to = Server {
                use_gh,
                ..server(None, Path::new("/f"))
            };
            let c = command(Tool::Codex, "codex", Path::new("/p"), to, false);
            c.unwrap().command
        };
        assert!(c(true).ends_with("'mcp' '/f'"));
        assert!(c(false).ends_with("'mcp' '/f' '--no-gh'"));
    }

    #[test]
    fn a_folder_that_a_cmd_file_would_misread_gives_no_command() {
        let c = |program: &str, folder: &str, powershell| {
            let to = server(None, Path::new(folder));
            command(Tool::Codex, program, Path::new("/p"), to, powershell).is_ok()
        };
        for bad in ["C:/a&calc", "C:/%TEMP%", "C:/my %TEMP% dir", "C:/a|b"] {
            assert!(!c("codex.cmd", bad, true), "{bad}");
            assert!(!c("codex", bad, true), "{bad}");
            assert!(c("codex.exe", bad, true), "{bad}");
            assert!(c("codex", bad, false), "{bad}");
        }
        assert!(c("codex.cmd", "C:/R&D and more/it's", true));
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
            let to = server(Some(Path::new("/x y/project-cli")), &nasty);
            let c = command(tool, &bin.to_string_lossy(), &nasty, to, false).unwrap();
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &c.command])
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
