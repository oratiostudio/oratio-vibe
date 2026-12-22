//! The per-start secret and the proofs made with it. The secret never crosses the link: each side shows
//! it holds it, over both sides' fresh nonces, so a program that only took the socket's or pipe's name
//! learns nothing it can use.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

pub(crate) const BYTES: usize = 32;
const BLOCK: usize = 64;

pub(crate) fn random() -> io::Result<[u8; BYTES]> {
    let mut b = [0u8; BYTES];
    getrandom::fill(&mut b).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(b)
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Option<[u8; BYTES]> {
    let s = s.as_bytes();
    if s.len() != BYTES * 2 {
        return None;
    }
    let digit = |c: u8| (c as char).to_digit(16);
    let mut out = [0u8; BYTES];
    for (o, pair) in out.iter_mut().zip(s.as_chunks::<2>().0) {
        *o = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(out)
}

/// HMAC-SHA256 (RFC 2104) with a key of at most one block.
fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; BYTES] {
    let pad = |with: u8| {
        let mut block = [with; BLOCK];
        for (b, k) in block.iter_mut().zip(key) {
            *b ^= k;
        }
        block
    };
    let mut inner = Sha256::new();
    inner.update(pad(0x36));
    for p in parts {
        inner.update(p);
    }
    let mut outer = Sha256::new();
    outer.update(pad(0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// Who is speaking, so that one side's proof is never good as the other's.
#[derive(Clone, Copy)]
pub(crate) enum Speaker {
    Server,
    Client,
    Answer,
}

pub(crate) fn proof(
    secret: &[u8; BYTES],
    who: Speaker,
    client_nonce: &[u8; BYTES],
    server_nonce: &[u8; BYTES],
    body: &str,
) -> [u8; BYTES] {
    let label: &[u8] = match who {
        Speaker::Server => b"runner-link 1 server",
        Speaker::Client => b"runner-link 1 client",
        Speaker::Answer => b"runner-link 1 answer",
    };
    // The labels differ and the nonces have a fixed length, so the parts cannot be confused.
    hmac(
        secret,
        &[label, client_nonce, server_nonce, body.as_bytes()],
    )
}

/// Compares in a time that does not depend on where they differ.
pub(crate) fn same(a: &[u8; BYTES], b: &[u8; BYTES]) -> bool {
    a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// Writes a new secret, readable by its owner only. On Windows the file inherits the user-only access of
/// the app data folder.
pub(crate) fn write_secret(path: &Path) -> io::Result<[u8; BYTES]> {
    let secret = random()?;
    let new = path.with_extension("new");
    match fs::remove_file(&new) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&new)?.write_all(hex(&secret).as_bytes())?;
    fs::rename(&new, path)?;
    Ok(secret)
}

pub(crate) fn read_secret(path: &Path) -> io::Result<[u8; BYTES]> {
    let refused = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the secret file is not ours",
        )
    };
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(refused());
    }
    #[cfg(unix)]
    if !crate::sys::private(&meta) {
        return Err(refused());
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(BYTES as u64 * 2 + 1)
        .read_to_string(&mut text)?;
    unhex(&text).ok_or_else(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        assert_eq!(
            hex(&hmac(&[0x0b; 20], &[b"Hi There"])),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(&hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"])),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn a_proof_is_bound_to_its_speaker_nonces_and_body() {
        let (k, a, b) = ([1; BYTES], [2; BYTES], [3; BYTES]);
        let p = proof(&k, Speaker::Client, &a, &b, "x");
        for other in [
            proof(&k, Speaker::Server, &a, &b, "x"),
            proof(&k, Speaker::Client, &b, &a, "x"),
            proof(&k, Speaker::Client, &a, &b, "y"),
            proof(&a, Speaker::Client, &a, &b, "x"),
        ] {
            assert!(!same(&p, &other));
        }
    }

    #[test]
    fn hex_round_trips_and_refuses_other_text() {
        let b = random().unwrap();
        assert_eq!(unhex(&hex(&b)), Some(b));
        assert_eq!(unhex(""), None);
        assert_eq!(unhex(&"g".repeat(64)), None);
        assert_eq!(unhex(&"+f".repeat(32)), None);
    }
}
