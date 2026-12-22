use super::*;
use std::sync::Mutex;

/// A short folder: a socket's path is limited to about 100 bytes.
fn folder() -> tempfile::TempDir {
    #[cfg(unix)]
    return tempfile::Builder::new()
        .prefix("rl")
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(not(unix))]
    tempfile::tempdir().unwrap()
}

fn status() -> Reply {
    Reply::Status {
        jobs: Vec::new(),
        running: 0,
        truncated: false,
    }
}

/// A server on its own thread, and every request its handler was given.
fn served(data_dir: &Path) -> Arc<Mutex<Vec<Request>>> {
    let server = Server::bind(data_dir).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        server.serve(move |r| {
            log.lock().unwrap().push(r);
            status()
        })
    });
    seen
}

/// Connects as a client would, and speaks the handshake with whatever secret and body are given.
fn raw(data_dir: &Path, secret: &[u8; BYTES], body: &str) -> io::Result<Reply> {
    let mut s = sys::connect(data_dir, &control_dir(data_dir), TIME)?;
    ask(&mut s, secret, body.to_string())
}

fn secret(data_dir: &Path) -> [u8; BYTES] {
    auth::read_secret(&secret_file(data_dir)).unwrap()
}

#[test]
fn a_request_is_answered() {
    let d = folder();
    let seen = served(d.path());
    for _ in 0..3 {
        assert_eq!(request(d.path(), &Request::Status {}).unwrap(), status());
    }
    assert_eq!(seen.lock().unwrap().len(), 3);
}

#[test]
fn nothing_is_running_without_a_server() {
    let d = folder();
    assert!(matches!(
        request(d.path(), &Request::Status {}),
        Err(Error::NotRunning)
    ));
    drop(Server::bind(d.path()).unwrap());
    assert!(!secret_file(d.path()).exists());
    assert!(matches!(
        request(d.path(), &Request::Status {}),
        Err(Error::NotRunning)
    ));
}

#[test]
fn a_wrong_secret_is_refused_by_both_ends() {
    let d = folder();
    let seen = served(d.path());
    // The client stops before it sends a request.
    let wrong = raw(d.path(), &[7; BYTES], r#"{"type":"status"}"#);
    assert_eq!(wrong.unwrap_err().kind(), io::ErrorKind::PermissionDenied);

    // A client that skips that check is not answered either.
    let mut s = sys::connect(d.path(), &control_dir(d.path()), TIME).unwrap();
    let nonce = auth::hex(&[1; BYTES]);
    send(
        &mut s,
        &Hello {
            version: VERSION,
            nonce,
        },
        SMALL,
    )
    .unwrap();
    let _: Challenge = receive(&mut s, SMALL).unwrap();
    let forged = Signed {
        proof: auth::hex(&[0; BYTES]),
        body: r#"{"type":"status"}"#.into(),
    };
    send(&mut s, &forged, wrapped(MAX_REQUEST)).unwrap();
    assert!(receive::<Signed>(&mut s, wrapped(MAX_REPLY)).is_err());
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_bad_request_never_reaches_the_handler() {
    let d = folder();
    let seen = served(d.path());
    let refused = Reply::Refused {
        reason: Refusal::Invalid,
    };
    let long = format!(r#"{{"type":"status"}}{}"#, " ".repeat(MAX_REQUEST));
    for body in [
        "",
        "{}",
        r#"{"type":"merge"}"#,
        r#"["status"]"#,
        r#"["stop",1]"#,
        r#"{"type":"status","x":1}"#,
        &long,
    ] {
        assert_eq!(raw(d.path(), &secret(d.path()), body).unwrap(), refused);
    }
    assert!(seen.lock().unwrap().is_empty());
    let huge = Request::Pause {
        repository: "a".repeat(MAX_REQUEST),
    };
    assert!(matches!(request(d.path(), &huge), Err(Error::TooLong)));
}

#[test]
fn a_length_over_the_limit_closes_the_connection() {
    let d = folder();
    let seen = served(d.path());
    let mut s = sys::connect(d.path(), &control_dir(d.path()), TIME).unwrap();
    s.write_all(&u32::MAX.to_le_bytes()).unwrap();
    let mut rest = Vec::new();
    let read = s.read_to_end(&mut rest);
    assert!(rest.is_empty(), "{read:?}");
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_silent_client_does_not_block_others() {
    let d = folder();
    served(d.path());
    let _silent = sys::connect(d.path(), &control_dir(d.path()), TIME).unwrap();
    assert_eq!(request(d.path(), &Request::Status {}).unwrap(), status());
}

#[test]
fn one_server_per_folder_and_a_new_secret_per_start() {
    let d = folder();
    let first = Server::bind(d.path()).unwrap();
    let old = secret(d.path());
    let second = Server::bind(d.path()).map(|_| ()).unwrap_err();
    assert_eq!(second.kind(), io::ErrorKind::AddrInUse);
    // The refused one left the first one's secret alone.
    assert_eq!(secret(d.path()), old);
    drop(first);
    let _again = Server::bind(d.path()).unwrap();
    assert_ne!(secret(d.path()), old);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_reach_the_link() {
    use std::os::unix::fs::PermissionsExt;
    let d = folder();
    served(d.path());
    let control = control_dir(d.path());
    let mode = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&control), 0o700);
    assert_eq!(mode(&control.join("sock")), 0o600);
    assert_eq!(mode(&secret_file(d.path())), 0o600);

    // A client trusts neither a folder nor a secret that others can reach.
    for (path, open, closed) in [
        (control.clone(), 0o755, 0o700),
        (secret_file(d.path()), 0o644, 0o600),
    ] {
        fs::set_permissions(&path, fs::Permissions::from_mode(open)).unwrap();
        assert!(matches!(
            request(d.path(), &Request::Status {}),
            Err(Error::Untrusted)
        ));
        fs::set_permissions(&path, fs::Permissions::from_mode(closed)).unwrap();
    }
    assert!(request(d.path(), &Request::Status {}).is_ok());
}

#[cfg(unix)]
#[test]
fn a_left_over_socket_is_replaced_and_anything_else_is_kept() {
    let d = folder();
    drop(Server::bind(d.path()).unwrap());
    let sock = control_dir(d.path()).join("sock");
    drop(std::os::unix::net::UnixListener::bind(&sock).unwrap());
    drop(Server::bind(d.path()).unwrap());

    fs::write(&sock, "mine").unwrap();
    assert!(Server::bind(d.path()).is_err());
    assert_eq!(fs::read_to_string(&sock).unwrap(), "mine");
}

#[cfg(unix)]
#[test]
fn a_linked_control_folder_is_refused() {
    let d = folder();
    let other = folder();
    std::os::unix::fs::symlink(other.path(), control_dir(d.path())).unwrap();
    assert!(Server::bind(d.path()).is_err());
    assert!(!other.path().join("secret").exists());
}

#[test]
fn a_handshake_written_as_an_array_is_refused() {
    let d = folder();
    served(d.path());
    let mut s = sys::connect(d.path(), &control_dir(d.path()), TIME).unwrap();
    send(&mut s, &(VERSION, auth::hex(&[1; BYTES])), SMALL).unwrap();
    assert!(receive::<Challenge>(&mut s, SMALL).is_err());
}

#[test]
fn a_caller_stops_waiting_for_an_exchange_that_is_stuck() {
    let (release, held) = std::sync::mpsc::channel::<()>();
    let stuck = within(Duration::from_millis(50), move || {
        let _ = held.recv();
        Ok(())
    });
    assert!(matches!(stuck, Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut));
    drop(release);
}
