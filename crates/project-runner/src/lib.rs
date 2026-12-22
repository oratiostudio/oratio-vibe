//! The lead runner: settings, job state machine, SQLite store, run lock and audit log, and each job's
//! worktree (`docs/specs/lead-runner.md`, phases C1 and C3).
//!
//! **Nothing here launches an agent on its own, and the `project-runner` binary launches none, opens no
//! network connection and writes to no repository.** Library writes go to the runner's own database and,
//! only in [`worktree`], to the runner's own clone and job worktrees in the app's data folder, which is also
//! the only code here that runs git over the network. The database and [`worktree`] are used only when the
//! owner has turned the runner on in its settings file. A missing or malformed settings file means off.
//! [`adapter`] can start an agent process when called (phase C2); nothing calls it yet.

pub mod adapter;
pub mod settings;
pub mod state;
pub mod store;
pub mod worktree;
