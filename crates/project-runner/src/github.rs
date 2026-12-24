//! `gh api --method GET`, with the runner's own token. Queries only: nothing here can change anything
//! on GitHub (the one call that does is in [`crate::publish`]). The token goes to `gh` in its environment, never in an argument.

use crate::credentials::Token;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Ok(String),
    /// HTTP 404. GitHub also answers 404 for what a token may not see.
    NotFound,
    /// Any other failure, a time-out or an answer too large to read.
    Unreadable,
}

pub trait GitHub {
    /// The answer as JSON.
    fn get(&self, endpoint: &str) -> Reply;
    /// A file's own bytes, from a `contents` endpoint.
    fn raw(&self, endpoint: &str) -> Reply;
}

impl<T: GitHub + ?Sized> GitHub for Box<T> {
    fn get(&self, endpoint: &str) -> Reply {
        (**self).get(endpoint)
    }
    fn raw(&self, endpoint: &str) -> Reply {
        (**self).raw(endpoint)
    }
}

pub struct Gh {
    bin: PathBuf,
    token: Token,
    deadline: Option<Instant>,
}

/// Reads a pipe on its own thread, keeping at most [`MAX_BYTES`] and one more.
fn drain(mut pipe: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let _ = (&mut pipe).take(MAX_BYTES + 1).read_to_end(&mut kept);
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        let _ = send.send(kept);
    });
    receive
}

impl Gh {
    /// `None` when `gh` is not installed.
    pub fn find(token: Token) -> Option<Gh> {
        project_core::git::find_bin("gh").map(|bin| Gh::new(bin, token))
    }

    pub fn new(bin: PathBuf, token: Token) -> Gh {
        Gh {
            bin,
            token,
            deadline: None,
        }
    }

    /// Every call from now on ends by `deadline`, for an answer someone is waiting for.
    pub fn until(mut self, deadline: Instant) -> Gh {
        self.deadline = Some(deadline);
        self
    }

    fn command(&self, endpoint: &str, accept: &str) -> Command {
        let mut command = Command::new(&self.bin);
        command
            // Not a repository, so `gh` takes nothing from one.
            .current_dir(std::env::temp_dir())
            .args(["api", "--method", "GET", "--hostname", "github.com", "-H"])
            .arg(format!("Accept: {accept}"))
            .arg(endpoint)
            .env("GH_TOKEN", self.token.expose())
            .env("GH_HOST", "github.com")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            // These make `gh` print its requests.
            .env_remove("GH_DEBUG")
            .env_remove("DEBUG")
            // These force coloured, terminal-style output into the pipe.
            .env_remove("CLICOLOR_FORCE")
            .env_remove("GH_FORCE_TTY")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn call(&self, endpoint: &str, accept: &str) -> Reply {
        let left = self.deadline.map_or(TIMEOUT, |d| {
            TIMEOUT.min(d.saturating_duration_since(Instant::now()))
        });
        if left.is_zero() {
            return Reply::Unreadable;
        }
        run(self.command(endpoint, accept), None, left)
    }
}

pub(crate) fn run(mut command: Command, input: Option<Vec<u8>>, timeout: Duration) -> Reply {
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    // Ctrl-C is for the runner, which then ends in order: it must not cut off a write that GitHub may have taken.
    crate::adapter::apart(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Reply::Unreadable;
    };
    // On its own thread: a program that does not read must not block the time limit.
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        std::thread::spawn(move || std::io::Write::write_all(&mut stdin, &input));
    }
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Reply::Unreadable;
    };
    let (out, err) = (drain(out), drain(err));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Reply::Unreadable;
            }
        }
    };
    // A grandchild can hold a pipe open after `gh` has gone.
    let wait = Duration::from_secs(2);
    let (Ok(out), Ok(err)) = (out.recv_timeout(wait), err.recv_timeout(wait)) else {
        return Reply::Unreadable;
    };
    if !status.success() {
        return if String::from_utf8_lossy(&err).contains("(HTTP 404)") {
            Reply::NotFound
        } else {
            Reply::Unreadable
        };
    }
    match String::from_utf8(out) {
        Ok(text) if text.len() as u64 <= MAX_BYTES => Reply::Ok(text),
        _ => Reply::Unreadable,
    }
}

impl GitHub for Gh {
    fn get(&self, endpoint: &str) -> Reply {
        self.call(endpoint, "application/vnd.github+json")
    }

    fn raw(&self, endpoint: &str) -> Reply {
        self.call(endpoint, "application/vnd.github.raw+json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "test_token_0000000000000000";

    #[test]
    fn a_get_with_the_token_in_the_environment_only() {
        let gh = Gh::new("gh".into(), Token::parse(FAKE).unwrap());
        let command = gh.command("repos/o/a", "application/json");
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_str().unwrap().to_string())
            .collect();
        assert_eq!(
            args,
            [
                "api",
                "--method",
                "GET",
                "--hostname",
                "github.com",
                "-H",
                "Accept: application/json",
                "repos/o/a"
            ]
        );
        assert!(command
            .get_envs()
            .any(|(k, v)| k == "GH_TOKEN" && v.is_some_and(|v| v == FAKE)));
        for name in ["GH_DEBUG", "DEBUG", "CLICOLOR_FORCE", "GH_FORCE_TTY"] {
            assert!(
                command.get_envs().any(|(k, v)| k == name && v.is_none()),
                "{name}"
            );
        }
    }

    #[test]
    fn nothing_is_started_after_the_deadline() {
        let gh = Gh::new("/nonexistent".into(), Token::parse(FAKE).unwrap()).until(Instant::now());
        assert_eq!(gh.get("repos/o/a"), Reply::Unreadable);
    }

    /// `sh` stands in for `gh`, so no test executes a file it has just written.
    #[cfg(unix)]
    fn sh(script: &str, timeout: Duration) -> Reply {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        run(command, None, timeout)
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_c_does_not_reach_a_call() {
        // It goes to the group of the terminal's foreground program, which a call is not in.
        let Reply::Ok(group) = sh("ps -o pgid= -p $$", Duration::from_secs(20)) else {
            panic!("not read");
        };
        // SAFETY: takes nothing and cannot fail.
        let ours = unsafe { libc::getpgrp() };
        assert_ne!(group.trim().parse(), Ok(ours));
    }

    #[cfg(unix)]
    #[test]
    fn only_a_404_is_not_found() {
        let long = Duration::from_secs(20);
        assert_eq!(sh("echo ok", long), Reply::Ok("ok\n".into()));
        assert_eq!(
            sh("echo 'gh: Not Found (HTTP 404)' >&2; exit 1", long),
            Reply::NotFound
        );
        assert_eq!(
            sh("echo 'gh: Forbidden (HTTP 403)' >&2; exit 1", long),
            Reply::Unreadable
        );
        assert_eq!(
            sh("exec sleep 5", Duration::from_millis(50)),
            Reply::Unreadable
        );
    }
}
