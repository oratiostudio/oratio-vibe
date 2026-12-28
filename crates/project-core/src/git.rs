use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A GUI app on macOS starts with a minimal PATH, so also look in the usual install dirs.
pub fn find_bin(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        dirs.push(PathBuf::from(d));
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join(".local/bin"));
        // where Grok Build installs itself; often on the PATH of an interactive shell only
        dirs.push(Path::new(&home).join(".grok/bin"));
    }
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ""]
    } else {
        &[""]
    };
    for d in dirs {
        for e in exts {
            let c = d.join(format!("{name}{e}"));
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

fn git_bin() -> PathBuf {
    find_bin("git").unwrap_or_else(|| PathBuf::from("git"))
}

/// Long enough for a search of a very large repository, and an end for a git that hangs.
const RUN_SECS: u64 = 120;

/// Run a read-only git query in `dir`.
pub fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = capture(query_command(dir, args), RUN_SECS, u64::MAX - 1)
        .map_err(|e| format!("git: {e}"))?;
    if out.success {
        Ok(out.stdout)
    } else {
        Err(out.stderr.trim().to_string())
    }
}

/// As [`run`], with its own time limit and keeping at most `max_bytes` of standard output, for queries whose answer is as
/// large as what people wrote into the repository.
pub(crate) fn run_limited(
    dir: &Path,
    args: &[&str],
    secs: u64,
    max_bytes: u64,
) -> Result<Captured, String> {
    capture(query_command(dir, args), secs, max_bytes)
}

fn query_command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(git_bin());
    c.arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        // a partial clone would otherwise fetch a missing object and write it into the repository (git 2.45+)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    c
}

/// What a time-limited run printed, whether or not it succeeded.
pub(crate) struct Captured {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    /// Standard output went over the cap; `stdout` holds only its start.
    pub truncated: bool,
}

/// Run a program with a hard time limit (used for `gh`, which touches the network).
pub fn run_timeout(bin: &Path, dir: &Path, args: &[&str], secs: u64) -> Result<String, String> {
    let out = run_capture(bin, dir, args, secs, u64::MAX - 1)?;
    if out.success {
        Ok(out.stdout)
    } else {
        Err(out
            .stderr
            .trim()
            .lines()
            .next()
            .unwrap_or("failed")
            .to_string())
    }
}

/// Write a program for a test to run. Another process writes it: a file that this one has open for writing is also open, for a moment, in
/// every program that another test starts meanwhile, and Linux does not run a file that is open for writing ("Text file busy").
#[cfg(all(test, unix))]
pub(crate) fn write_program(path: &Path, script: &str) {
    let mut sh = Command::new("/bin/sh")
        .args(["-c", r#"cat > "$0" && chmod 755 "$0""#])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = sh.stdin.take().unwrap();
    to.write_all(script.as_bytes()).unwrap();
    drop(to);
    assert!(sh.wait().unwrap().success());
}

/// As [`run_timeout`], keeping standard output even when the program fails and keeping at most `max_bytes` of it.
pub(crate) fn run_capture(
    bin: &Path,
    dir: &Path,
    args: &[&str],
    secs: u64,
    max_bytes: u64,
) -> Result<Captured, String> {
    let mut command = Command::new(bin);
    command
        .current_dir(dir)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1");
    capture(command, secs, max_bytes)
}

fn capture(command: Command, secs: u64, max_bytes: u64) -> Result<Captured, String> {
    capture_with(command, None, secs, max_bytes)
}

/// As [`run_capture`] for a command that is made elsewhere, with `input` on its standard input.
pub(crate) fn capture_with(
    mut command: Command,
    input: Option<String>,
    secs: u64,
    max_bytes: u64,
) -> Result<Captured, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the app looks every few seconds, and each program would flash a console window
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .stdin(match input {
            Some(_) => Stdio::piped(),
            None => Stdio::null(),
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let (Some(text), Some(mut to)) = (input, child.stdin.take()) {
        // a program that does not read all of it must not hold this up
        std::thread::spawn(move || {
            let _ = to.write_all(text.as_bytes());
        });
    }
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.by_ref().take(max_bytes + 1).read_to_end(&mut b);
        // drain the rest so the program is not blocked on a full pipe
        let _ = std::io::copy(&mut so, &mut std::io::sink());
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    // most git queries end within a few milliseconds
    let mut pause = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("timed out".into());
            }
            Ok(None) => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(40));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let mut out = t_out.join().unwrap_or_default();
    let truncated = out.len() as u64 > max_bytes;
    if truncated {
        out.truncate(max_bytes as usize);
    }
    Ok(Captured {
        success: status.success(),
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: t_err.join().unwrap_or_default(),
        truncated,
    })
}
