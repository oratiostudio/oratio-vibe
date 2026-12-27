//! Who works on the projects right now: Claude Code sessions, and the lead runner's jobs.

use project_core::sessions::{self, Place, Session};
use runner_link::{JobSummary, Refusal, Reply, Request};
use serde::Serialize;
use std::path::Path;

/// A session in a project.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Placed {
    pub path: String,
    pub branch: Option<String>,
    pub pid: u32,
    pub name: String,
    pub started_at_ms: i64,
    /// Ties the session to the record of the button that started it.
    pub session_id: String,
    /// As `Session::status`.
    pub status: String,
    pub waiting_for: Option<String>,
}

/// Sessions in no known project: only how many.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Elsewhere {
    pub busy: u32,
    pub waiting: u32,
    pub idle: u32,
    pub unknown: u32,
}

/// What was read last, and what went wrong since.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Read<T> {
    /// `None` when there is nothing to ask: Claude Code is not installed, or no runner is running.
    pub found: Option<T>,
    pub error: Option<String>,
    /// When it was last read, in milliseconds. `None` when it never was: then nothing is known.
    pub read_at: Option<i64>,
}

impl<T> Default for Read<T> {
    fn default() -> Self {
        Read {
            found: None,
            error: None,
            read_at: None,
        }
    }
}

impl<T: Clone> Read<T> {
    /// A failure keeps what was known, with its age.
    fn next(&self, now: Result<Option<T>, String>, at: i64) -> Self {
        match now {
            Ok(found) => Read {
                found,
                error: None,
                read_at: Some(at),
            },
            Err(why) => Read {
                error: Some(why),
                ..self.clone()
            },
        }
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sessions {
    /// Newest first.
    pub list: Vec<Placed>,
    pub elsewhere: Elsewhere,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Job {
    /// The project whose `origin` is the job's repository.
    pub path: Option<String>,
    #[serde(flatten)]
    pub job: JobSummary,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Jobs {
    /// Those that are not done.
    pub list: Vec<Job>,
    /// Older jobs were left out by the runner.
    pub truncated: bool,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub generation: u64,
    pub sessions: Read<Sessions>,
    pub runner: Read<Jobs>,
}

pub type Listed = Result<Option<Vec<Session>>, String>;
pub type Status = Result<Option<(Vec<JobSummary>, bool)>, String>;

/// The runner's status. A runner that is not running or not turned on is not a failure.
pub fn runner_status(data_dir: Option<&Path>) -> Status {
    let Some(data) = data_dir else {
        return Ok(None);
    };
    match runner_link::request(data, &Request::Status {}) {
        Ok(Reply::Status {
            jobs, truncated, ..
        }) => Ok(Some((jobs, truncated))),
        Ok(Reply::Refused {
            reason: Refusal::Off,
        })
        | Err(runner_link::Error::NotRunning) => Ok(None),
        Ok(_) => Err("the runner did not say what it is doing".into()),
        Err(e) => Err(e.to_string()),
    }
}

impl Work {
    /// The jobs are in no project until `link`.
    pub fn next(&self, listed: Listed, status: Status, places: &[Place], at: i64) -> Self {
        let jobs = |(jobs, truncated): (Vec<JobSummary>, bool)| Jobs {
            list: jobs
                .into_iter()
                .filter(|j| j.state != "done")
                .map(|job| Job { path: None, job })
                .collect(),
            truncated,
        };
        Work {
            generation: self.generation,
            sessions: self
                .sessions
                .next(listed.map(|l| l.map(|l| placed(l, places))), at),
            runner: self.runner.next(status.map(|s| s.map(jobs)), at),
        }
    }

    /// Give each job to its project. `repositories` are the projects with their `owner/name` on GitHub; of several clones
    /// of one repository, the first gets the job.
    pub fn link(&mut self, repositories: &[(String, String)]) {
        for j in self.runner.found.iter_mut().flat_map(|j| &mut j.list) {
            j.path = repositories
                .iter()
                .find(|(_, r)| r.eq_ignore_ascii_case(&j.job.repository))
                .map(|(path, _)| path.clone());
        }
    }

    /// Whether anything but the time it was read differs.
    pub fn differs(&self, from: &Work) -> bool {
        let still = |w: &Work| {
            let mut w = w.clone();
            // that it was read at all counts
            w.sessions.read_at = w.sessions.read_at.map(|_| 0);
            w.runner.read_at = w.runner.read_at.map(|_| 0);
            w
        };
        still(self) != still(from)
    }

    /// Whether the project has a session, or a job that goes on without the owner.
    pub fn on(&self, path: &str) -> bool {
        let sessions = self.sessions.found.iter().flat_map(|s| &s.list);
        let jobs = self.runner.found.iter().flat_map(|j| &j.list);
        sessions.into_iter().any(|s| s.path == path)
            || jobs
                .into_iter()
                .any(|j| j.path.as_deref() == Some(path) && moves(&j.job.state))
    }
}

fn moves(state: &str) -> bool {
    matches!(
        state,
        "launching" | "building" | "PR open" | "checks running" | "in review" | "merged"
    )
}

fn placed(mut all: Vec<Session>, places: &[Place]) -> Sessions {
    all.sort_by_key(|s| std::cmp::Reverse(s.started_at_ms));
    let mut out = Sessions::default();
    for s in all {
        match sessions::place(&s.cwd, places) {
            Some(p) => out.list.push(Placed {
                path: p.project.clone(),
                branch: p.branch.clone(),
                pid: s.pid,
                name: s.name,
                started_at_ms: s.started_at_ms,
                session_id: s.session_id,
                status: s.status,
                waiting_for: s.waiting_for,
            }),
            None => match s.status.as_str() {
                "busy" => out.elsewhere.busy += 1,
                "waiting" => out.elsewhere.waiting += 1,
                "idle" => out.elsewhere.idle += 1,
                _ => out.elsewhere.unknown += 1,
            },
        }
    }
    out
}
