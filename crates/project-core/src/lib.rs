//! Read-only project scanner. Nothing in this crate writes to a repository:
//! it only runs `git` and `gh` query commands and reads files, plus the one fixed `claude agents --json`
//! query in `sessions`. The only writes are the click-gated, guarded starter-prompt and adopter-snippet
//! files in `starter` and `adopter`. `export`, `record` (with the answers of `survey`), `saved` and `settings` write only into the app's own data folder.

pub mod activity;
pub mod adopter;
pub mod agents;
pub mod ai_drafts;
pub mod audit;
pub mod branch_rules;
pub mod briefing;
pub mod changes;
pub mod cleanup;
pub mod compare;
pub mod decisions;
pub mod discover;
pub mod edit_items;
pub mod events;
pub mod export;
pub mod exposure;
pub mod git;
pub mod github_watch;
pub mod goals;
pub mod graph;
pub mod guardrails;
pub mod handoff;
pub mod keep_up;
pub mod landed;
pub mod launches;
pub mod ledger;
pub mod links;
pub mod manifest;
pub mod memo;
pub mod model;
pub mod org;
pub mod parse;
pub mod prices;
pub mod program_lead;
pub mod programme;
pub mod project_draft;
pub mod project_needs;
pub mod pull_view;
pub mod queue;
pub mod readiness;
pub mod record;
pub mod remote;
pub mod runcost;
pub mod runner_ledger;
pub mod saved;
pub mod scan;
pub mod sessions;
pub mod settings;
pub mod share;
pub mod spot;
pub mod starter;
pub mod status_report;
pub mod staying;
pub mod survey;
pub mod timeline;
pub mod toolchain;
pub mod usage;
pub mod visibility;
pub mod worktrees;

pub use discover::{discover, Found};
pub use model::*;
pub use queue::{build_queue, Queue};
pub use scan::{scan_project, ScanOptions};
