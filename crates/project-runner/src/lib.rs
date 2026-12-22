//! The lead runner: settings, job state machine, SQLite store, run lock and audit log, and each job's
//! worktree (`docs/specs/lead-runner.md`, phases C1 and C3).
//!
//! **Nothing here launches an agent.** Writes go to the runner's own database and, only in [`worktree`], to
//! the runner's own clone and job worktrees in the app's data folder, which is also the only code here that
//! uses the network. All of it happens only when the owner has turned the runner on in its settings file.
//! A missing or malformed settings file means off.

pub mod settings;
pub mod state;
pub mod store;
pub mod worktree;
