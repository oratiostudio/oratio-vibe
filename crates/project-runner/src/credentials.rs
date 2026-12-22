//! The runner's GitHub token, kept in the OS keychain (`docs/specs/lead-runner.md`, phase C6).
//!
//! The owner creates the token; this crate never does. It is read from standard input, never from an
//! argument or the environment, and is never written to a file, the database, a log or an error
//! message. The only place it goes besides the keychain is the environment of the runner's own `gh`
//! queries ([`crate::github::Gh`]). It must never reach an agent's arguments or environment.

use std::io::Read;

const SERVICE: &str = "project-explorer-runner";
const ACCOUNT: &str = "github-token";

/// Longest token accepted. The Windows credential store holds 2560 bytes.
const MAX_TOKEN: usize = 1024;
const MIN_TOKEN: usize = 20;

/// A GitHub token. It has no `Display` and its `Debug` shows nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// One line of token characters. Anything else is refused, so a pasted command, two tokens or an
    /// empty pipe is never stored.
    pub fn parse(text: &str) -> Option<Token> {
        let text = text.trim_end_matches(['\n', '\r']);
        let ok = (MIN_TOKEN..=MAX_TOKEN).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
        ok.then(|| Token(text.to_string()))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

/// Reads a token from `input` (standard input in the binary).
pub fn read_token(input: impl Read) -> Result<Token, &'static str> {
    const BAD: &str = "standard input is not a GitHub token (one line, nothing else)";
    let mut text = String::new();
    input
        .take(MAX_TOKEN as u64 + 3)
        .read_to_string(&mut text)
        .map_err(|_| BAD)?;
    Token::parse(&text).ok_or(BAD)
}

/// Why the keychain could not be used. It never carries what the platform returned, which can
/// include the stored bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// No keychain service, or it is locked or refused access.
    Unavailable,
    /// What is stored is not a token.
    NotAToken,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            StoreError::Unavailable => "the OS keychain cannot be used",
            StoreError::NotAToken => "the OS keychain entry is not a token",
        })
    }
}

impl std::error::Error for StoreError {}

pub trait CredentialStore {
    /// `None` when nothing is stored.
    fn get(&self) -> Result<Option<Token>, StoreError>;
    fn set(&self, token: &Token) -> Result<(), StoreError>;
    /// `false` when there was nothing to delete.
    fn delete(&self) -> Result<bool, StoreError>;
}

/// The macOS Keychain, the Windows Credential Manager or the Secret Service. Without one (a headless
/// Linux box) every call fails, so no job can start.
#[derive(Debug, Default)]
pub struct Keychain;

impl Keychain {
    fn entry(&self) -> Result<keyring_core::Entry, StoreError> {
        use keyring_core::api::CredentialStoreApi;
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new();
        #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
        let store = zbus_secret_service_keyring_store::Store::new();
        // Keep it on this machine: Windows would otherwise roam it with a domain profile.
        #[cfg(windows)]
        let modifiers = Some(std::collections::HashMap::from([("persistence", "Local")]));
        #[cfg(not(windows))]
        let modifiers: Option<std::collections::HashMap<&str, &str>> = None;
        store
            .and_then(|s| s.build(SERVICE, ACCOUNT, modifiers.as_ref()))
            .map_err(|_| StoreError::Unavailable)
    }
}

impl CredentialStore for Keychain {
    fn get(&self) -> Result<Option<Token>, StoreError> {
        match self.entry()?.get_password() {
            Ok(s) => Token::parse(&s).map(Some).ok_or(StoreError::NotAToken),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(keyring_core::Error::BadEncoding(_)) => Err(StoreError::NotAToken),
            Err(_) => Err(StoreError::Unavailable),
        }
    }

    fn set(&self, token: &Token) -> Result<(), StoreError> {
        self.entry()?
            .set_password(token.expose())
            .map_err(|_| StoreError::Unavailable)
    }

    fn delete(&self) -> Result<bool, StoreError> {
        match self.entry()?.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring_core::Error::NoEntry) => Ok(false),
            Err(_) => Err(StoreError::Unavailable),
        }
    }
}

/// A keychain in memory, so no test touches the real one.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeStore {
    pub value: std::cell::RefCell<Option<Token>>,
    pub broken: bool,
}

#[cfg(test)]
impl CredentialStore for FakeStore {
    fn get(&self) -> Result<Option<Token>, StoreError> {
        if self.broken {
            return Err(StoreError::Unavailable);
        }
        Ok(self.value.borrow().clone())
    }
    fn set(&self, token: &Token) -> Result<(), StoreError> {
        if self.broken {
            return Err(StoreError::Unavailable);
        }
        *self.value.borrow_mut() = Some(token.clone());
        Ok(())
    }
    fn delete(&self) -> Result<bool, StoreError> {
        Ok(self.value.borrow_mut().take().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "test_token_0000000000000000";

    #[test]
    fn reads_one_token_line() {
        for text in [FAKE.to_string(), format!("{FAKE}\n"), format!("{FAKE}\r\n")] {
            assert_eq!(read_token(text.as_bytes()).unwrap().expose(), FAKE);
        }
    }

    #[test]
    fn refuses_anything_else() {
        let long = "a".repeat(MAX_TOKEN + 1);
        for text in [
            "",
            "\n",
            "short",
            &long,
            &format!("{FAKE}\n{FAKE}\n"),
            &format!(" {FAKE}"),
            &format!("token: {FAKE}"),
        ] {
            assert!(read_token(text.as_bytes()).is_err(), "{text}");
        }
        assert!(read_token(&[0xff; 30][..]).is_err());
    }

    #[test]
    fn the_token_is_never_printed() {
        let t = Token::parse(FAKE).unwrap();
        assert_eq!(format!("{t:?}"), "Token(hidden)");
    }
}
