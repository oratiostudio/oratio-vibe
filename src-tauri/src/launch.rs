//! Starting the owner's AI tool in a terminal, on macOS, Windows and Linux. Everything that reaches
//! a shell is quoted for that shell here, and each quoting rule has a test.

use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Launched {
    pub launched: bool,
    /// The command to paste in a terminal, in the syntax of this OS's shell.
    pub command: String,
    /// Which terminal was started, when one was.
    pub terminal: Option<String>,
    /// True when the tool cannot be given a prompt from outside: the owner pastes it in themselves.
    pub paste_prompt: bool,
    /// The prompt as given to the tool, for the owner to paste.
    pub prompt: String,
    /// Why this start was not saved to the permanent record. The start itself stands.
    pub record_warning: Option<String>,
}

/// The id a Claude Code session is started with: only ever one the app made, in the one form that is taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionId(String, Option<String>);

impl SessionId {
    #[allow(clippy::new_without_default)] // each one is different
    pub fn new() -> SessionId {
        SessionId::parse(&project_core::launches::new_session_id()).expect("a UUID")
    }

    pub fn parse(id: &str) -> Option<SessionId> {
        let form = id.len() == 36
            && id.bytes().enumerate().all(|(n, b)| match n {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
            });
        form.then(|| SessionId(id.to_string(), None))
    }

    /// Start the session with this settings file as well (the session guard). Claude Code only.
    pub fn with_settings(mut self, file: &Path) -> SessionId {
        self.1 = Some(file.to_string_lossy().into_owned());
        self
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One line without control characters, which a terminal would take as keys, at most 4000 characters, and never something a CLI would read as a flag.
pub fn clean_prompt(prompt: &str) -> String {
    let mut p: String = prompt
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    p = p.chars().take(4000).collect();
    if p.starts_with('-') {
        p = format!("Task: {p}");
    }
    p
}

/// The AI tools a launch may start. A fixed list, never a program or flags typed into a setting: the
/// name from the setting is looked up here, and anything else is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
    /// Claude Code's desktop app, opened on the project folder with `claude --desktop`. It cannot be
    /// started with a prompt from outside, so the prompt is copied for the owner to paste.
    ClaudeDesktop,
}

impl Tool {
    pub fn parse(id: &str) -> Result<Tool, String> {
        match id {
            "claude" => Ok(Tool::Claude),
            "codex" => Ok(Tool::Codex),
            "claude-desktop" => Ok(Tool::ClaudeDesktop),
            other => Err(format!(
                "Unknown AI tool: {}",
                other.chars().take(40).collect::<String>()
            )),
        }
    }

    /// The program looked up on PATH.
    pub fn program(self) -> &'static str {
        match self {
            Tool::Claude | Tool::ClaudeDesktop => "claude",
            Tool::Codex => "codex",
        }
    }

    /// The name used in settings and in the record.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::ClaudeDesktop => "claude-desktop",
        }
    }

    /// Arguments that come before the prompt. The terminal tools take the prompt as one positional argument, and only
    /// Claude Code takes a session id.
    pub fn args(self, session: Option<&SessionId>) -> Vec<&str> {
        match (self, session) {
            (Tool::Claude, Some(s)) => {
                let mut args = vec!["--session-id", s.as_str()];
                if let Some(file) = &s.1 {
                    args.extend(["--settings", file]);
                }
                args
            }
            _ => vec![],
        }
    }
}

/// For sh, bash, zsh and fish. In fish `\'` within single quotes is a quote and does not end them, so a backslash stands in double quotes.
pub fn sh_quote(s: &str) -> String {
    let parts: Vec<String> = s.split('\\').map(|p| p.replace('\'', r"'\''")).collect();
    format!("'{}'", parts.join(r#"'"\\"'"#))
}

/// PowerShell treats the curly single quotes as quote characters too, so every one is doubled.
pub fn ps_quote(s: &str) -> String {
    let mut o = String::from("'");
    for c in s.chars() {
        o.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            o.push(c);
        }
    }
    o.push('\'');
    o
}

/// `\\?\C:\x` (what `canonicalize` returns on Windows) to `C:\x`, which shells and tools understand.
pub fn strip_verbatim(p: &str) -> String {
    if let Some(r) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{r}")
    } else if let Some(r) = p.strip_prefix(r"\\?\") {
        r.to_string()
    } else {
        p.to_string()
    }
}

pub fn posix_command(
    dir: &Path,
    tool: Tool,
    program: &str,
    session: Option<&SessionId>,
    prompt: &str,
) -> String {
    let mut c = format!(
        "cd {} && {}",
        sh_quote(&dir.to_string_lossy()),
        sh_quote(program)
    );
    for a in tool.args(session) {
        c.push(' ');
        c.push_str(&sh_quote(a));
    }
    c.push(' ');
    c.push_str(&sh_quote(&clean_prompt(prompt)));
    c
}

pub fn powershell_command(
    dir: &Path,
    tool: Tool,
    program: &str,
    session: Option<&SessionId>,
    prompt: &str,
) -> String {
    let mut c = format!(
        "Set-Location -LiteralPath {}; & {}",
        ps_quote(&strip_verbatim(&dir.to_string_lossy())),
        ps_quote(program)
    );
    for a in tool.args(session) {
        c.push(' ');
        c.push_str(&ps_quote(a));
    }
    c.push(' ');
    c.push_str(&ps_quote(&clean_prompt(prompt)));
    c
}

/// `-EncodedCommand` takes base64 of UTF-16LE, which avoids every layer of command-line quoting.
pub fn encoded_command(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let mut o = String::new();
    for ch in bytes.chunks(3) {
        let n = (ch[0] as u32) << 16
            | (*ch.get(1).unwrap_or(&0) as u32) << 8
            | *ch.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if ch.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        o.push(if ch.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    o
}

pub fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Terminals to try on Linux, with the arguments that come before the command to run.
pub const LINUX_TERMINALS: &[(&str, &[&str])] = &[
    ("x-terminal-emulator", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("xterm", &["-e"]),
];

/// Arguments for a Linux terminal: `bash -c <script>` is one argument, so nothing is re-parsed by a
/// shell on the way. The script leaves a shell open after the tool exits.
pub fn linux_args(prefix: &[&str], script: &str) -> Vec<String> {
    let mut v: Vec<String> = prefix.iter().map(|s| s.to_string()).collect();
    v.extend([
        "bash".to_string(),
        "-c".to_string(),
        format!("{script}; exec \"${{SHELL:-bash}}\""),
    ]);
    v
}

/// `claude --desktop` in the project folder: fixed arguments, no shell and no prompt, so nothing to quote.
pub fn desktop_process(dir: &Path, program: &str) -> Command {
    let mut c = Command::new(program);
    c.arg("--desktop").current_dir(dir);
    c
}

/// The same thing as a line to paste, for the owner to see.
pub fn desktop_display(dir: &Path, program: &str) -> String {
    if cfg!(windows) {
        format!(
            "Set-Location -LiteralPath {}; & {} '--desktop'",
            ps_quote(&strip_verbatim(&dir.to_string_lossy())),
            ps_quote(program)
        )
    } else {
        format!(
            "cd {} && {} '--desktop'",
            sh_quote(&dir.to_string_lossy()),
            sh_quote(program)
        )
    }
}

/// The longest line that Terminal on macOS surely takes: `do script` types it, and until the shell reads for itself the system drops
/// what goes past 1024 bytes, with the closing quote.
const MAX_TYPED: usize = 1000;

/// Long enough for the owner to answer when macOS asks whether the app may open Terminal.
fn old_file(changed: std::time::SystemTime) -> bool {
    changed
        .elapsed()
        .is_ok_and(|age| age > Duration::from_secs(3600))
}

/// What to type into a new terminal for `command`: itself, or, where it is too long, a line that runs it from a new file in `temp` that
/// only the owner can read and that deletes itself first. Also the file, for a caller that could not open the terminal.
fn typed_command(
    command: &str,
    temp: &Path,
) -> Result<(String, Option<std::path::PathBuf>), String> {
    use std::io::Write;
    if command.len() <= MAX_TYPED {
        return Ok((command.to_string(), None));
    }
    // one whose terminal never opened, for example because the owner did not allow it, is still there
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let ours = name.starts_with("oratio-start-") && name.ends_with(".sh");
        let old = |m: std::fs::Metadata| m.is_file() && m.modified().is_ok_and(old_file);
        if ours && e.metadata().is_ok_and(old) {
            std::fs::remove_file(e.path()).ok();
        }
    }
    let id = project_core::launches::new_session_id();
    let file = temp.join(format!("oratio-start-{id}.sh"));
    let name = sh_quote(&file.to_string_lossy());
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(&file)
        .and_then(|mut f| f.write_all(format!("/bin/rm -f {name}\n{command}\n").as_bytes()))
        .map_err(|e| {
            std::fs::remove_file(&file).ok();
            format!("The start could not be prepared: {e}")
        })?;
    // read by the shell of the window, so that it stays in the project's folder afterwards
    Ok((format!("source {name}"), Some(file)))
}

fn spawn_quiet(c: &mut Command) -> Result<(), String> {
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Run a helper that opens a window and then ends. An error when it says it failed; one that is still busy at `limit`,
/// for example while the system asks the owner for permission, counts as started.
fn run_helper(c: &mut Command, limit: Duration, failed: &str) -> Result<(), String> {
    let mut child = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => return Err(failed.to_string()),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => break,
        }
    }
    // leave it running, and collect it when it ends
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// An error when a path holds a control character: a terminal would take it as a key, whatever the quotes around it.
fn typeable(dir: &Path, program: &str, args: &[&str]) -> Result<(), String> {
    let bad = |s: &str| s.chars().any(char::is_control);
    if bad(&dir.to_string_lossy()) || bad(program) || args.iter().any(|a| bad(a)) {
        return Err(
            "A folder name has a control character in it, so nothing was started. Rename that folder."
                .into(),
        );
    }
    Ok(())
}

/// Start `tool` (at `program`, its resolved path) with `prompt` in `dir`, in a new terminal window.
/// When no terminal can be started, `launched` is false and `command` is what to paste.
pub fn launch(
    dir: &Path,
    tool: Tool,
    program: &str,
    session: Option<&SessionId>,
    prompt: &str,
    find: &dyn Fn(&str) -> Option<std::path::PathBuf>,
) -> Result<Launched, String> {
    typeable(dir, program, &tool.args(session))?;
    if tool == Tool::ClaudeDesktop {
        run_helper(
            &mut desktop_process(dir, program),
            Duration::from_secs(5),
            "Claude Code could not open its desktop app. Is the app installed, and is Claude Code up to date?",
        )?;
        return Ok(Launched {
            launched: true,
            command: desktop_display(dir, program),
            terminal: Some("Claude Code desktop".into()),
            paste_prompt: true,
            ..Launched::default()
        });
    }
    if cfg!(target_os = "macos") {
        let command = posix_command(dir, tool, program, session, prompt);
        let (typed, file) = typed_command(&command, &std::env::temp_dir())?;
        let script = format!(
            "tell application \"Terminal\"\nactivate\ndo script {}\nend tell",
            applescript_str(&typed)
        );
        run_helper(
            Command::new("osascript").arg("-e").arg(script),
            Duration::from_secs(15),
            "Terminal could not be opened. Allow Oratio Vibe to control Terminal in System Settings, Privacy & Security, Automation.",
        )
        .inspect_err(|_| {
            if let Some(f) = &file {
                std::fs::remove_file(f).ok();
            }
        })?;
        return Ok(Launched {
            launched: true,
            command,
            terminal: Some("Terminal".into()),
            paste_prompt: false,
            ..Launched::default()
        });
    }
    if cfg!(windows) {
        let command = powershell_command(dir, tool, program, session, prompt);
        let shell = find("pwsh").unwrap_or_else(|| "powershell.exe".into());
        let mut c = Command::new(&shell);
        c.args([
            "-NoLogo",
            "-NoExit",
            "-EncodedCommand",
            &encoded_command(&command),
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
        }
        spawn_quiet(&mut c)?;
        let name = shell.file_stem().map(|s| s.to_string_lossy().into_owned());
        return Ok(Launched {
            launched: true,
            command,
            terminal: name,
            paste_prompt: false,
            ..Launched::default()
        });
    }
    let command = posix_command(dir, tool, program, session, prompt);
    for (bin, prefix) in LINUX_TERMINALS {
        if let Some(path) = find(bin) {
            let mut c = Command::new(path);
            c.args(linux_args(prefix, &command));
            if spawn_quiet(&mut c).is_ok() {
                return Ok(Launched {
                    launched: true,
                    command,
                    terminal: Some((*bin).into()),
                    paste_prompt: false,
                    ..Launched::default()
                });
            }
        }
    }
    Ok(Launched {
        launched: false,
        command,
        terminal: None,
        paste_prompt: false,
        ..Launched::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_command_too_long_to_type_runs_from_a_file_of_the_owner_that_deletes_itself() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let temp = t.path().join("it's a \"dir\"");
        std::fs::create_dir(&temp).unwrap();
        let line = |p: &str| posix_command(&temp, Tool::Codex, "echo", None, p);
        let short = line("go");
        assert_eq!(typed_command(&short, &temp), Ok((short, None)));
        let nasty = format!("it's $(touch pwned) `id` \"x\" {}end", "é ".repeat(600));
        let (typed, file) = typed_command(&line(&nasty), &temp).unwrap();
        let file = file.unwrap();
        assert!(typed.len() < 300 && typed.starts_with("source '"));
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let out = Command::new("bash")
            .arg("-c")
            .arg(format!("{typed}; pwd"))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("{}\n{}\n", clean_prompt(&nasty), temp.display())
        );
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
        // one that was never run goes at a later start, a new one and any other file stay
        for (name, age) in [
            ("oratio-start-a.sh", 7200),
            ("oratio-start-b.sh", 60),
            ("other.sh", 7200),
        ] {
            let f = std::fs::File::create(temp.join(name)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        let (_, file) = typed_command(&line(&nasty), &temp).unwrap();
        std::fs::remove_file(file.unwrap()).unwrap();
        assert!(!temp.join("oratio-start-a.sh").exists());
        assert!(temp.join("oratio-start-b.sh").exists() && temp.join("other.sh").exists());
    }

    #[test]
    fn a_backslash_never_stands_before_a_quote_and_no_control_character_is_typed() {
        let nasty = r"a\'; touch pwned # \\ \n";
        assert_eq!(
            sh_quote(nasty),
            r##"'a'"\\"''\''; touch pwned # '"\\"''"\\"' '"\\"'n'"##
        );
        #[cfg(unix)]
        for shell in ["sh", "bash", "zsh", "fish"] {
            // those that this computer has
            let script = format!("printf %s {}", sh_quote(nasty));
            if let Ok(out) = Command::new(shell).arg("-c").arg(script).output() {
                assert_eq!(String::from_utf8_lossy(&out.stdout), nasty, "{shell}");
            }
        }
        assert_eq!(clean_prompt("a\u{15}curl\u{1b}[A b\n"), "a curl [A b");
        let none = |_: &str| None;
        let start = |dir: &str, program: &str| {
            launch(Path::new(dir), Tool::Codex, program, None, "go", &none).map(|_| ())
        };
        assert!(start("/a\u{3}; touch pwned\n", "x").is_err());
        assert!(start("/a", "x\u{15}").is_err());
        assert!(typeable(Path::new("/a b/it's"), "x", &["--y"]).is_ok());
    }

    #[test]
    fn quotes_prompts_for_the_posix_shell() {
        let c = posix_command(
            Path::new("/a b/it's"),
            Tool::Claude,
            "claude",
            None,
            "do 'x' && rm -rf /\nnow",
        );
        assert_eq!(
            c,
            r#"cd '/a b/it'\''s' && 'claude' 'do '\''x'\'' && rm -rf / now'"#
        );
    }

    #[test]
    fn the_guard_file_is_quoted_and_only_claude_gets_it() {
        let plain = SessionId::new();
        let guarded = plain.clone().with_settings(Path::new("/d a/it's.json"));
        let posix = |t, s| posix_command(Path::new("/p"), t, "x", Some(s), "go");
        assert!(posix(Tool::Claude, &guarded).contains(r#"'--settings' '/d a/it'\''s.json' 'go'"#));
        assert!(!posix(Tool::Claude, &plain).contains("--settings"));
        assert!(!posix(Tool::Codex, &guarded).contains("--settings"));
        assert!(
            powershell_command(Path::new("/p"), Tool::Claude, "x", Some(&guarded), "go")
                .contains("'--settings' '/d a/it''s.json' 'go'")
        );
    }

    #[test]
    fn a_prompt_cannot_start_a_flag() {
        assert!(posix_command(
            Path::new("/p"),
            Tool::Claude,
            "claude",
            None,
            "--dangerously-skip-permissions"
        )
        .ends_with("'Task: --dangerously-skip-permissions'"));
        assert!(
            powershell_command(Path::new("C:/p"), Tool::Claude, "claude", None, "-x")
                .ends_with("'Task: -x'")
        );
    }

    #[test]
    fn powershell_quotes_every_kind_of_single_quote() {
        assert_eq!(
            ps_quote("it's \u{2018}x\u{2019}"),
            "'it''s \u{2018}\u{2018}x\u{2019}\u{2019}'"
        );
        assert_eq!(
            ps_quote("$(calc) `n \"q\""),
            "'$(calc) `n \"q\"'",
            "inside single quotes only the quote itself is special"
        );
        let c = powershell_command(
            Path::new(r"\\?\C:\my dir\it's"),
            Tool::Claude,
            r"C:\bin\claude.cmd",
            None,
            "a; Remove-Item x",
        );
        assert_eq!(
            c,
            r"Set-Location -LiteralPath 'C:\my dir\it''s'; & 'C:\bin\claude.cmd' 'a; Remove-Item x'"
        );
    }

    #[test]
    fn verbatim_prefixes_are_removed() {
        assert_eq!(strip_verbatim(r"\\?\C:\x"), r"C:\x");
        assert_eq!(strip_verbatim(r"\\?\UNC\srv\share"), r"\\srv\share");
        assert_eq!(strip_verbatim("/usr/x"), "/usr/x");
    }

    #[test]
    fn encoded_command_matches_powershells_own_format() {
        assert_eq!(encoded_command("ls"), "bABzAA==");
        assert_eq!(
            encoded_command("Write-Host hi"),
            "VwByAGkAdABlAC0ASABvAHMAdAAgAGgAaQA="
        );
        // non-ASCII goes through UTF-16, not UTF-8
        assert_eq!(encoded_command("é"), "6QA=");
    }

    #[test]
    fn linux_command_is_one_argument_and_keeps_a_shell_open() {
        let cmd = posix_command(
            Path::new("/p q"),
            Tool::Claude,
            "claude",
            None,
            "hi; rm -rf ~",
        );
        let a = linux_args(&["--"], &cmd);
        assert_eq!(a.len(), 4);
        assert_eq!(&a[..3], ["--", "bash", "-c"]);
        assert!(a[3].starts_with("cd '/p q' && 'claude' 'hi; rm -rf ~'; exec "));
    }

    /// Run the generated command in a real shell, with `printf` standing in for the AI tool, and check
    /// the tool receives the prompt as one untouched argument.
    #[cfg(unix)]
    #[test]
    fn a_real_shell_passes_the_prompt_through_untouched() {
        let nasty = "it's \"quoted\" $(touch /tmp/pe-pwned) `id` ; rm -rf ~ && echo \\n #x";
        let dir = std::env::temp_dir().join(format!("pe-argv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("argv.sh");
        std::fs::write(&tool, "#!/bin/sh\nprintf '%s' \"$1\"\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tool = tool.to_string_lossy().into_owned();
        for script in [
            posix_command(&dir, Tool::Codex, &tool, None, nasty),
            linux_args(&[], &posix_command(&dir, Tool::Codex, &tool, None, nasty))[2].clone(),
        ] {
            let out = Command::new("bash")
                .arg("-c")
                .arg(script.replace("; exec \"${SHELL:-bash}\"", ""))
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), clean_prompt(nasty));
        }
        assert!(!Path::new("/tmp/pe-pwned").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn applescript_escapes() {
        assert_eq!(applescript_str(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn no_terminal_means_a_command_to_paste() {
        if cfg!(not(any(target_os = "macos", windows))) {
            let l = launch(Path::new("/p"), Tool::Claude, "claude", None, "hi", &|_| {
                None
            })
            .unwrap();
            assert!(!l.launched && l.terminal.is_none());
            assert_eq!(l.command, "cd '/p' && 'claude' 'hi'");
        }
    }

    #[test]
    fn only_known_tools_are_accepted() {
        assert_eq!(Tool::parse("claude"), Ok(Tool::Claude));
        assert_eq!(Tool::parse("codex"), Ok(Tool::Codex));
        for bad in [
            "",
            "Claude",
            "claude --x",
            "rm -rf ~",
            "sh -c 'id'",
            "/bin/sh",
            "claude; id",
            "$(id)",
        ] {
            assert!(Tool::parse(bad).is_err(), "{bad:?} must be refused");
        }
        assert!(
            Tool::parse(&"x".repeat(500)).unwrap_err().len() < 80,
            "a long name is cut in the message"
        );
    }

    #[test]
    fn each_tool_gets_its_own_program_and_the_prompt_as_one_argument() {
        let c = posix_command(Path::new("/p"), Tool::Codex, "codex", None, "do it");
        assert_eq!(c, "cd '/p' && 'codex' 'do it'");
        assert_eq!(Tool::Claude.program(), "claude");
        assert_eq!(Tool::Codex.program(), "codex");
        let w = powershell_command(
            Path::new("C:/p"),
            Tool::Codex,
            r"C:\bin\codex.cmd",
            None,
            "a'b",
        );
        assert!(w.ends_with("& 'C:\\bin\\codex.cmd' 'a''b'"), "{w}");
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_fails_is_a_failed_start_and_a_busy_one_is_not() {
        let run = |script: &str| {
            let started = Instant::now();
            let out = run_helper(
                Command::new("/bin/sh").args(["-c", script]),
                Duration::from_millis(400),
                "no window",
            );
            (out, started.elapsed())
        };
        assert_eq!(run("exit 0").0, Ok(()));
        assert_eq!(run("exit 1").0, Err("no window".into()));
        let (busy, took) = run("sleep 3; exit 1");
        assert!(busy.is_ok() && took < Duration::from_secs(2), "{took:?}");
        let none = run_helper(
            &mut Command::new("/no/such/helper"),
            Duration::from_secs(1),
            "no window",
        );
        assert!(none.is_err());
    }

    #[test]
    fn only_claude_code_gets_a_session_id_and_only_in_one_form() {
        let made = SessionId::new();
        assert!(made != SessionId::new());
        assert!(made.as_str().len() == 36 && &made.as_str()[14..15] == "4");
        // the rest uses a fixed id, so that no real one is ever printed
        let text = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let id = SessionId::parse(text).unwrap();
        for bad in [
            "",
            "x",
            "'; id #",
            "--dangerously-skip-permissions",
            &text.to_uppercase().replace('-', "A"),
            &format!("{text} "),
            &text.replace('-', "'"),
        ] {
            assert_eq!(SessionId::parse(bad), None, "{bad:?}");
        }
        let c = |t: Tool| posix_command(Path::new("/p"), t, "x", Some(&id), "do it");
        assert_eq!(
            c(Tool::Claude),
            format!("cd '/p' && 'x' '--session-id' '{text}' 'do it'")
        );
        assert_eq!(c(Tool::Codex), "cd '/p' && 'x' 'do it'");
        let w = powershell_command(Path::new("C:/p"), Tool::Claude, "x", Some(&id), "a'b");
        assert!(w.ends_with(&format!("& 'x' '--session-id' '{text}' 'a''b'")));
        for t in [Tool::Claude, Tool::Codex, Tool::ClaudeDesktop] {
            assert_eq!(Tool::parse(t.id()), Ok(t));
        }
    }

    #[test]
    fn desktop_opens_the_folder_with_fixed_arguments_and_no_prompt() {
        assert_eq!(Tool::parse("claude-desktop"), Ok(Tool::ClaudeDesktop));
        assert_eq!(Tool::ClaudeDesktop.program(), "claude");
        let c = desktop_process(Path::new("/p q/it's"), "claude");
        assert_eq!(
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["--desktop"],
            "the prompt is never an argument"
        );
        assert_eq!(c.get_current_dir(), Some(Path::new("/p q/it's")));
        if cfg!(not(windows)) {
            assert_eq!(
                desktop_display(Path::new("/p q/it's"), "claude"),
                r#"cd '/p q/it'\''s' && 'claude' '--desktop'"#
            );
        }
    }
}
