//! The lead runner: settings, job state machine, SQLite store, run lock and audit log, and each job's
//! worktree and the merge loop (`docs/specs/lead-runner.md`, phases C1, C3 and C4).
//!
//! **Only `project-runner run` launches an agent or writes to a repository** ([`run`]): it runs [`merge_loop`] until the owner stops
//! it, for items the owner approved. The network use of every other command is `gh` GET queries: in the check before a job ([`preflight`], phase
//! C6) and to read the item and prompt the owner approves ([`approve`]). Library writes go to the runner's own database in the app's data folder, to the OS keychain when the
//! owner stores the token, to the runner's own clones and job worktrees in that folder ([`worktree`], which
//! also runs git over the network) and, from [`merge_loop`], two writes to GitHub: the push of a job's
//! `queue/` branch and the opening of its pull request ([`publish`]). Nothing merges. `serve` also keeps its
//! socket, secret and lock in that folder, and answers the app over that socket ([`control`], phase D1); the
//! app's controls also change jobs and pause files, and start no agent. [`feed`] keeps each job's live
//! telemetry beside them, and [`ledger_export`] writes the ledger files the app reads. All of it happens only
//! when the owner has turned the runner on in its settings file. A missing or malformed settings file means
//! off. [`adapter`] starts an agent process when [`merge_loop`] calls it, always through [`supervise`], which
//! holds the turn to the job's [`limits`] and the owner's global [`stop`] (phase C5).

pub mod adapter;
pub mod approve;
pub mod auto_merge;
mod check_log;
pub mod control;
pub mod credentials;
pub mod feed;
pub mod github;
pub mod ledger_export;
pub mod limits;
pub mod merge_loop;
pub mod preflight;
pub mod publish;
pub mod run;
pub mod settings;
pub mod state;
pub mod stop;
pub mod store;
pub mod supervise;
pub mod workflows;
pub mod worktree;
