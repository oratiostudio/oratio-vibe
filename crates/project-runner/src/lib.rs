//! The lead runner's state: settings, job state machine, SQLite store, run lock and audit log
//! (`docs/specs/lead-runner.md`, phase C1).
//!
//! **Nothing here launches an agent, opens a network connection or writes to a repository.** The only
//! writes are to the runner's own database in the app's data folder, and only when the owner has turned
//! the runner on in its settings file. A missing or malformed settings file means off.

pub mod settings;
pub mod state;
pub mod store;
