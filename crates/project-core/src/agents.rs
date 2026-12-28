//! Which coding agent worked on a pull request, commit, branch or other GitHub record, judged from a fixed table of
//! metadata signals. Pure: no network, no processes, no files, and never a guess from writing style.
//!
//! The table follows the survey in `tests/fixtures/agents/README.md`. Codex, Devin, Gemini and Aider signals and
//! Copilot authorship, none of which the survey observed, are [`Confidence::Low`]. Not every unobserved form is: a
//! check run by an agent app, a Claude model name with no address and the Claude Code footer away from a `claude/`
//! branch are [`Confidence::Medium`].
//!
//! Grok Build and Antigravity are told only by a co-author trailer of exactly that name, [`Confidence::Low`]. A user on the
//! Cursor forum reported `Co-authored-by: Grok Build <cursoragent@cursor.com>`; neither the survey nor xAI's documentation
//! has it. For Antigravity no sign is documented. No bot login, address or branch prefix is known for either.
//!
//! - An empty result means **unknown**, never "a person". Ordinary bots (Dependabot, Actions, code scanning) match
//!   nothing.
//! - Each agent is judged by its own signals. [`Role::Authored`] wins over [`Role::Involved`], and the confidence is
//!   the highest among the signals for that role: weak signals do not add up, and a strong involvement signal never
//!   raises a weak claim of authorship.
//! - Several agents are all listed. More than one claiming authorship sets [`Classification::conflict`]; none of them
//!   is picked over the others.
//! - Trailers, branch names, addresses and links can be typed by anyone. The result is for reporting only and **must
//!   never grant trust**: no security or scheduling decision may read it.

use serde::{Deserialize, Serialize};

/// What the signals were read from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    PullRequest,
    Commit,
    Branch,
    Review,
    ReviewComment,
    Event,
    CheckRun,
    Issue,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Agent {
    Aider,
    Antigravity,
    Claude,
    Codex,
    Copilot,
    Cursor,
    Devin,
    Gemini,
    /// Grok Build.
    Grok,
}

/// Ordered so that the stronger one is greater.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// Reviewed, commented, was asked to work or added a trailer.
    Involved,
    /// Made it.
    Authored,
}

/// Ordered so that the stronger one is greater.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    /// Seen once, or a form taken on trust because the survey did not observe it.
    Low,
    /// Easy to imitate by hand: a branch name or a pasted link.
    Medium,
    High,
}

/// Which row of the table matched.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Signal {
    AuthorAccount,
    CommitterAccount,
    AuthorEmail,
    CommitterEmail,
    CoAuthorTrailer,
    SessionTrailer,
    GeneratedFooter,
    SessionLink,
    CursorLink,
    App,
    CheckApp,
    WorkStartedEvent,
    BranchPrefix,
}

/// A GitHub account in the form the REST API gives it (bot logins end in `[bot]`).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Account {
    #[serde(default)]
    pub login: Option<String>,
    /// `User` or `Bot`.
    #[serde(rename = "type", default)]
    pub account_type: String,
}

/// One `Key: Name <email>` line at the end of a commit message.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Trailer {
    pub key: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

/// The metadata of one record. Leave out what was not read.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Signals {
    pub author: Option<Account>,
    pub committer: Option<Account>,
    pub author_email: Option<String>,
    pub committer_email: Option<String>,
    /// The GitHub App the record was made through.
    pub app_slug: Option<String>,
    /// The app that ran a check.
    pub check_app_slug: Option<String>,
    pub event: Option<String>,
    /// Head branch name, without `refs/heads/` or a remote name.
    pub branch: Option<String>,
    pub trailers: Vec<Trailer>,
    /// The text carries the "Generated with Claude Code" footer.
    pub has_generated_footer: bool,
    /// The text or a trailer carries a Claude session link.
    pub has_session_link: bool,
    /// The text carries a Cursor agent link.
    pub has_cursor_link: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub signal: Signal,
    pub role: Role,
    pub confidence: Confidence,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Attribution {
    pub agent: Agent,
    pub role: Role,
    pub confidence: Confidence,
    /// Everything that matched for this agent, including signals for the weaker role.
    pub signals: Vec<Match>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Classification {
    /// Authors first, then by confidence. Empty means unknown.
    pub agents: Vec<Attribution>,
    /// The signals name more than one agent as the author.
    pub conflict: bool,
}

type Found = Vec<(Agent, Match)>;

fn add(found: &mut Found, agent: Agent, signal: Signal, role: Role, confidence: Confidence) {
    let m = Match {
        signal,
        role,
        confidence,
    };
    if !found.contains(&(agent, m)) {
        found.push((agent, m));
    }
}

/// Lower case, with the full-width at sign some trailers carry turned into the plain one.
fn address(email: &str) -> String {
    email.trim().replace('\u{ff20}', "@").to_lowercase()
}

/// The agent whose own address this is.
fn vendor_address(email: &str) -> Option<Agent> {
    let email = address(email);
    match email.as_str() {
        "noreply@anthropic.com" => Some(Agent::Claude),
        "cursoragent@cursor.com" => Some(Agent::Cursor),
        // GitHub's noreply form is `<account id>+<login>`; the id differs between Copilot's apps.
        _ => email
            .strip_suffix("+copilot@users.noreply.github.com")
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
            .map(|_| Agent::Copilot),
    }
}

fn account(found: &mut Found, account: &Account, signal: Signal, kind: Kind, role: Role) {
    let Some(login) = account.login.as_deref() else {
        return;
    };
    let is_bot = account.account_type.eq_ignore_ascii_case("bot");
    // The survey saw the Copilot accounts review and comment, never make a pull request or commit.
    let copilot = if matches!(kind, Kind::PullRequest | Kind::Commit | Kind::Branch) {
        Confidence::Low
    } else {
        Confidence::High
    };
    let (agent, role, confidence) = match login.to_ascii_lowercase().as_str() {
        // These two are ordinary `User` accounts.
        "claude" => (Agent::Claude, role, Confidence::High),
        "cursoragent" => (Agent::Cursor, role, Confidence::High),
        "cursor[bot]" => (Agent::Cursor, role, Confidence::High),
        "copilot" if is_bot => (Agent::Copilot, role, copilot),
        "copilot-swe-agent[bot]" => (Agent::Copilot, role, copilot),
        "copilot-pull-request-reviewer[bot]" => (Agent::Copilot, Role::Involved, Confidence::High),
        "chatgpt-codex-connector[bot]" => (Agent::Codex, role, Confidence::Low),
        "devin-ai-integration[bot]" => (Agent::Devin, role, Confidence::Low),
        _ => return,
    };
    add(found, agent, signal, role, confidence);
}

fn trailer(found: &mut Found, t: &Trailer) {
    if t.key.eq_ignore_ascii_case("claude-session") {
        add(
            found,
            Agent::Claude,
            Signal::SessionTrailer,
            Role::Authored,
            Confidence::High,
        );
        return;
    }
    if !t.key.eq_ignore_ascii_case("co-authored-by") {
        return;
    }
    let name = t.name.as_deref().unwrap_or("").trim();
    let email = t.email.as_deref().map(str::trim).unwrap_or("");
    // The name goes first: Grok Build is reported to sign with Cursor's address.
    let (agent, confidence) = if name.eq_ignore_ascii_case("grok build") {
        (Agent::Grok, Confidence::Low)
    } else if let Some(agent) = vendor_address(email) {
        (agent, Confidence::High)
    } else if name.eq_ignore_ascii_case("copilot-swe-agent[bot]") {
        (Agent::Copilot, Confidence::High)
    } else if email.is_empty() && claude_model_name(name) {
        (Agent::Claude, Confidence::Medium)
    } else if let Some(agent) = unsurveyed_trailer(name, email) {
        (agent, Confidence::Low)
    } else {
        return;
    };
    // Copilot's trailers are added to work someone else made.
    let role = if agent == Agent::Copilot {
        Role::Involved
    } else {
        Role::Authored
    };
    add(found, agent, Signal::CoAuthorTrailer, role, confidence);
}

/// A trailer naming an agent in a form the survey did not observe. Only whole names and bot logins count: `Devin`
/// alone, or a longer name that merely contains one of these words, can be a person.
fn unsurveyed_trailer(name: &str, email: &str) -> Option<Agent> {
    let name = name.to_ascii_lowercase();
    let email = address(email);
    // `<account id>+<login>` in GitHub's noreply form.
    let login = email
        .strip_suffix("@users.noreply.github.com")
        .and_then(|local| local.split_once('+'))
        .filter(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(|(_, login)| login);
    for bot in [name.as_str(), login.unwrap_or("")] {
        match bot {
            "chatgpt-codex-connector[bot]" => return Some(Agent::Codex),
            "devin-ai-integration[bot]" => return Some(Agent::Devin),
            _ => {}
        }
    }
    match name.as_str() {
        "codex" => Some(Agent::Codex),
        "devin ai" => Some(Agent::Devin),
        "gemini" => Some(Agent::Gemini),
        "antigravity" | "google antigravity" => Some(Agent::Antigravity),
        "aider" => Some(Agent::Aider),
        // Aider puts the model in brackets after its name.
        n if n.starts_with("aider (") && n.ends_with(')') => Some(Agent::Aider),
        // With an address these two are matched by the address alone.
        "copilot" if email.is_empty() => Some(Agent::Copilot),
        "cursor agent" if email.is_empty() => Some(Agent::Cursor),
        _ => None,
    }
}

/// The models that these trailers name, each once: `Claude Opus 5.6`, or what Aider puts in brackets. Only the family and
/// the version of a Claude model are kept, and nothing that is not written as a model's name.
pub(crate) fn models(trailers: &[Trailer]) -> Vec<String> {
    let mut out = Vec::new();
    for t in trailers {
        if !t.key.eq_ignore_ascii_case("co-authored-by") {
            continue;
        }
        let name = t.name.as_deref().unwrap_or("").trim();
        let email = t.email.as_deref().map(str::trim).unwrap_or("");
        let version = |w: &&str| {
            w.len() <= 8
                && w.starts_with(|c: char| c.is_ascii_digit())
                && w.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        };
        let model = if claude_model_name(name)
            && (email.is_empty() || vendor_address(email) == Some(Agent::Claude))
        {
            let words = name.split_whitespace();
            let family = words.clone().take(2);
            let kept: Vec<&str> = family
                .chain(words.skip(2).take(1).filter(version))
                .collect();
            Some(kept.join(" "))
        } else {
            name.strip_prefix("aider (")
                .and_then(|n| n.strip_suffix(')'))
                .and_then(known_model)
                .map(String::from)
        };
        if let Some(m) = model.filter(|m| !out.contains(m)) {
            out.push(m);
        }
    }
    out
}

/// The id of a model of a known family, without the provider's path in front. A commit's text is anyone's, so every word of
/// the id has to be one that such ids are made of.
fn known_model(name: &str) -> Option<&str> {
    const FAMILIES: [&str; 18] = [
        "claude",
        "sonnet",
        "opus",
        "haiku",
        "fable",
        "gpt",
        "chatgpt",
        "o",
        "gemini",
        "gemma",
        "deepseek",
        "qwen",
        "llama",
        "mistral",
        "mixtral",
        "codestral",
        "devstral",
        "grok",
    ];
    const WORDS: [&str; 34] = [
        "us",
        "eu",
        "anthropic",
        "meta",
        "openai",
        "google",
        "mini",
        "nano",
        "micro",
        "small",
        "medium",
        "large",
        "max",
        "plus",
        "pro",
        "ultra",
        "turbo",
        "fast",
        "flash",
        "lite",
        "high",
        "low",
        "chat",
        "code",
        "codex",
        "coder",
        "instruct",
        "reasoner",
        "reasoning",
        "thinking",
        "preview",
        "latest",
        "exp",
        "free",
    ];
    let id = name.rsplit('/').next().filter(|id| id.len() <= 80)?;
    let lower = id.to_ascii_lowercase();
    let mut family = false;
    for word in lower.split(['-', '.', ':', '@', '_']) {
        if !word.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        let letters = word.trim_matches(|c: char| c.is_ascii_digit());
        let numbered = letters.len() < word.len();
        let is_family =
            FAMILIES.contains(&letters) && (letters != "o" || word.starts_with('o') && numbered);
        // a version or a size: `v2`, `r1`, `4o`, `30b`, `20241022`
        let is_number = numbered && letters.len() <= 1;
        if !(is_family || is_number || WORDS.contains(&word)) {
            return None;
        }
        family |= is_family;
    }
    family.then_some(id)
}

/// `Claude <model family> ...`. A bare `Claude` or any other second word can be a person's name.
fn claude_model_name(name: &str) -> bool {
    let mut words = name.split_whitespace();
    words.next() == Some("Claude")
        && matches!(words.next(), Some("Sonnet" | "Opus" | "Haiku" | "Fable"))
}

fn app(found: &mut Found, slug: &str, kind: Kind) {
    let (agent, role, confidence) = match slug {
        "claude" => (Agent::Claude, Role::Authored, Confidence::High),
        "cursor" => (Agent::Cursor, Role::Authored, Confidence::High),
        // On a pull request this was seen once; on the events it sends it is common.
        "copilot-swe-agent" if kind == Kind::PullRequest => {
            (Agent::Copilot, Role::Involved, Confidence::Low)
        }
        "copilot-swe-agent" | "copilot-pull-request-reviewer" => {
            (Agent::Copilot, Role::Involved, Confidence::High)
        }
        _ => return,
    };
    add(found, agent, Signal::App, role, confidence);
}

/// A check says an agent's app ran something, not that it wrote the code.
fn check_app(found: &mut Found, slug: &str) {
    let agent = match slug {
        "claude" => Agent::Claude,
        "cursor" => Agent::Cursor,
        "copilot-swe-agent" | "copilot-pull-request-reviewer" => Agent::Copilot,
        _ => return,
    };
    add(
        found,
        agent,
        Signal::CheckApp,
        Role::Involved,
        Confidence::Medium,
    );
}

/// Classify one record. See the module notes for how signals combine.
pub fn classify(kind: Kind, s: &Signals) -> Classification {
    let mut found = Found::new();
    let f = &mut found;
    if let Some(a) = &s.author {
        account(f, a, Signal::AuthorAccount, kind, Role::Authored);
    }
    // Committing someone else's commit (a rebase, say) is involvement, not authorship.
    if let Some(a) = &s.committer {
        account(f, a, Signal::CommitterAccount, kind, Role::Involved);
    }
    for (email, signal, role) in [
        (&s.author_email, Signal::AuthorEmail, Role::Authored),
        (&s.committer_email, Signal::CommitterEmail, Role::Involved),
    ] {
        if let Some(agent) = email.as_deref().and_then(vendor_address) {
            add(f, agent, signal, role, Confidence::High);
        }
    }
    for t in &s.trailers {
        trailer(f, t);
    }
    let branch = s.branch.as_deref().unwrap_or("");
    for (prefix, agent, confidence) in [
        ("claude/", Agent::Claude, Confidence::Medium),
        ("cursor/", Agent::Cursor, Confidence::Medium),
        ("codex/", Agent::Codex, Confidence::Low),
        ("copilot/", Agent::Copilot, Confidence::Low),
        ("devin/", Agent::Devin, Confidence::Low),
    ] {
        if branch.starts_with(prefix) {
            add(f, agent, Signal::BranchPrefix, Role::Authored, confidence);
        }
    }
    if s.has_generated_footer {
        // The survey saw the footer together with a `claude/` branch; alone it could be pasted.
        let confidence = if branch.starts_with("claude/") {
            Confidence::High
        } else {
            Confidence::Medium
        };
        add(
            f,
            Agent::Claude,
            Signal::GeneratedFooter,
            Role::Authored,
            confidence,
        );
    }
    for (present, agent, signal) in [
        (s.has_session_link, Agent::Claude, Signal::SessionLink),
        (s.has_cursor_link, Agent::Cursor, Signal::CursorLink),
    ] {
        if present {
            add(f, agent, signal, Role::Authored, Confidence::Medium);
        }
    }
    if let Some(slug) = &s.app_slug {
        app(f, slug, kind);
    }
    if let Some(slug) = &s.check_app_slug {
        check_app(f, slug);
    }
    if s.event.as_deref() == Some("copilot_work_started") {
        add(
            f,
            Agent::Copilot,
            Signal::WorkStartedEvent,
            Role::Involved,
            Confidence::High,
        );
    }
    // A review, comment, event, check or issue by an agent is never authorship of the code.
    if !matches!(kind, Kind::PullRequest | Kind::Commit | Kind::Branch) {
        for (_, m) in &mut found {
            m.role = Role::Involved;
        }
    }
    combine(found)
}

/// Put several records' classifications together, for example the commits of a pull request into the pull request. The rules of
/// [`classify`] hold: authorship wins over involvement and weak signals do not add up.
pub fn roll_up<'a>(parts: impl IntoIterator<Item = &'a Classification>) -> Classification {
    let mut found = Found::new();
    for a in parts.into_iter().flat_map(|c| &c.agents) {
        for m in &a.signals {
            add(&mut found, a.agent, m.signal, m.role, m.confidence);
        }
    }
    combine(found)
}

fn combine(found: Found) -> Classification {
    let mut agents: Vec<Attribution> = Vec::new();
    for (agent, m) in found {
        match agents.iter_mut().find(|a| a.agent == agent) {
            Some(a) => {
                if (m.role, m.confidence) > (a.role, a.confidence) {
                    (a.role, a.confidence) = (m.role, m.confidence);
                }
                a.signals.push(m);
            }
            None => agents.push(Attribution {
                agent,
                role: m.role,
                confidence: m.confidence,
                signals: vec![m],
            }),
        }
    }
    agents.sort_by(|a, b| {
        (b.role, b.confidence)
            .cmp(&(a.role, a.confidence))
            .then(a.agent.cmp(&b.agent))
    });
    let conflict = agents.iter().filter(|a| a.role == Role::Authored).count() > 1;
    Classification { agents, conflict }
}
