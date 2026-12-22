//! The lead runner's state: settings, job state machine, SQLite store, run lock and audit log
//! (`docs/specs/lead-runner.md`, phase C1).
//!
//! **The `project-runner` binary launches no agent, opens no network connection and writes to no
//! repository.** It writes only to the runner's own database in the app's data folder, and only when the
//! owner has turned the runner on in its settings file. A missing or malformed settings file means off.
//! [`adapter`] can start an agent process when called (phase C2); nothing calls it yet.

pub mod adapter;
pub mod settings;
pub mod state;
pub mod store;
