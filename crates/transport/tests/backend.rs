//! Backend tests against a real IMAP and SMTP server.
//!
//! CI starts GreenMail and points `TRPN_TEST_IMAP`, `TRPN_TEST_SMTP`, `TRPN_TEST_USER` and
//! `TRPN_TEST_PASSWORD` at it. Without those variables the tests report that they were skipped, so
//! an offline `cargo test` stays green.

use std::net::TcpStream;

use trpn_core::{AccountKind, FolderRole};
use trpn_store::Store;
use trpn_transport::{
    append_on, backfill_on, build_message, check_session, delete_on, move_on, send_via,
    set_flags_on, sync_session, OutgoingMessage,
};

struct Server {
    imap: String,
    smtp: String,
    user: String,
    password: String,
}

/// The test server's coordinates, or `None` when the run has no mail server to talk to.
fn server() -> Option<Server> {
    Some(Server {
        imap: std::env::var("TRPN_TEST_IMAP").ok()?,
        smtp: std::env::var("TRPN_TEST_SMTP").ok()?,
        user: std::env::var("TRPN_TEST_USER").unwrap_or_else(|_| "trpn@localhost".to_string()),
        password: std::env::var("TRPN_TEST_PASSWORD").unwrap_or_else(|_| "secret".to_string()),
    })
}

/// Log in over a plain socket, the way the tests drive the session helpers.
///
/// Servers disagree on whether a login is the full address or the bare name, so both are tried.
fn connect(server: &Server, password: &str) -> imap::Session<TcpStream> {
    let bare = server
        .user
        .split('@')
        .next()
        .unwrap_or(&server.user)
        .to_string();
    let mut last = String::new();
    for login in [server.user.clone(), bare] {
        let stream = TcpStream::connect(&server.imap).expect("the test server is reachable");
        let mut client = imap::Client::new(stream);
        client.read_greeting().expect("the server greets");
        match client.login(login.as_str(), password) {
            Ok(session) => return session,
            Err((error, _)) => last = format!("{login}: {error}"),
        }
    }
    panic!("no login was accepted ({last})");
}

/// Print what the server itself reports, so a sync that fetches nothing says why.
fn probe(session: &mut imap::Session<TcpStream>, mailbox: &str) {
    let selected = session.select(mailbox);
    eprintln!(
        "probe {mailbox}: select={:?}",
        selected.map(|mailbox| (mailbox.exists, mailbox.uid_validity, mailbox.uid_next))
    );
    match session.search("ALL") {
        Ok(found) => eprintln!("probe {mailbox}: SEARCH ALL={found:?}"),
        Err(error) => eprintln!("probe {mailbox}: SEARCH ALL failed: {error}"),
    }
    match session.uid_search("1:*") {
        Ok(found) => eprintln!("probe {mailbox}: UID SEARCH 1:*={found:?}"),
        Err(error) => eprintln!("probe {mailbox}: UID SEARCH 1:* failed: {error}"),
    }
    match session.uid_fetch("1:*", "(UID FLAGS RFC822)") {
        Ok(fetches) => eprintln!(
            "probe {mailbox}: UID FETCH 1:* returned {} messages: {:?}",
            fetches.len(),
            fetches
                .iter()
                .map(|fetch| (
                    fetch.uid,
                    fetch.flags().len(),
                    fetch.body().map(<[u8]>::len)
                ))
                .collect::<Vec<_>>()
        ),
        Err(error) => eprintln!("probe {mailbox}: UID FETCH 1:* failed: {error}"),
    }
}

/// The account row every test syncs into.
fn account(store: &Store, server: &Server) -> trpn_core::Account {
    store
        .add_account(
            &server.user,
            "Backend test",
            "custom",
            &AccountKind::Imap,
            None,
        )
        .expect("the account is created")
}

fn folder(store: &Store, account_id: i64, role: FolderRole) -> trpn_core::Folder {
    store
        .folders(account_id)
        .expect("folders read")
        .into_iter()
        .find(|folder| folder.role == role)
        .unwrap_or_else(|| panic!("no {role:?} folder was synced"))
}

const APPENDED: &[u8] =
    b"From: sender@localhost\r\nTo: trpn@localhost\r\nSubject: backend check\r\n\
Date: Mon, 28 Dec 2026 09:30:00 +0000\r\n\r\nhello from the backend test\r\n";

#[test]
fn syncs_appends_and_writes_flags_back() {
    let Some(server) = server() else {
        eprintln!("TRPN_TEST_IMAP is unset; skipping the IMAP backend test");
        return;
    };
    let store = Store::open_in_memory().expect("the store opens");
    let account = account(&store, &server);
    let mut session = connect(&server, &server.password);

    assert!(
        check_session(&mut session).expect("the mailbox list reads") >= 1,
        "the server listed no mailboxes"
    );

    let first = sync_session(&mut session, &store, &account).expect("the first sync succeeds");
    assert!(first.folders >= 1, "no folder was synced");
    let inbox = folder(&store, account.id, FolderRole::Inbox);

    // A message the server holds must come back through sync, parsed into the store.
    append_on(&mut session, "INBOX", APPENDED).expect("the message appends");
    let second = sync_session(&mut session, &store, &account).expect("the second sync succeeds");
    if second.fetched == 0 {
        eprintln!("first sync: {first:?}; second sync: {second:?}");
        for folder in store.folders(account.id).expect("folders read") {
            eprintln!(
                "store folder {} ({:?}): {:?}",
                folder.name,
                folder.role,
                store
                    .messages(folder.id, "date")
                    .map(|messages| messages.len())
            );
        }
        probe(&mut session, "INBOX");
    }
    assert!(second.fetched >= 1, "the appended message was not fetched");

    let messages = store.messages(inbox.id, "date").expect("messages read");
    let stored = messages
        .iter()
        .find(|message| message.subject == "backend check")
        .expect("the appended message reached the store");
    let body = store
        .message(stored.id)
        .expect("the body reads")
        .expect("the body exists");
    assert!(body
        .body_text
        .unwrap_or_default()
        .contains("hello from the backend test"));

    let uid = store
        .message_uid_value(stored.id)
        .expect("the uid reads")
        .expect("the message has a uid") as u32;

    // Unread and starred must round-trip through the server and back into the store.
    set_flags_on(&mut session, "INBOX", uid, false, true).expect("the flags are stored");
    sync_session(&mut session, &store, &account).expect("the flag sync succeeds");
    let after = store
        .message_summary(stored.id)
        .expect("the summary reads")
        .expect("the summary exists");
    assert!(!after.is_read, "the message should read as unread");
    assert!(after.is_starred, "the message should read as starred");

    // Moves and deletes go to the server, not just to the local row. The mailbox is asked
    // directly, so the assertion does not depend on how a server reports empty folders.
    let _ = session.create("TrpnBackend");
    move_on(&mut session, "INBOX", uid, "TrpnBackend").expect("the message moves");
    let moved = session
        .select("TrpnBackend")
        .expect("the target mailbox opens");
    assert_eq!(
        moved.exists, 1,
        "the moved message is not in the target mailbox"
    );

    // The copy in the target mailbox carries a uid of its own, so read it back before deleting.
    let moved_uid = session
        .uid_fetch("1:*", "(UID)")
        .expect("the target mailbox fetches")
        .iter()
        .filter_map(|fetch| fetch.uid)
        .next()
        .expect("the moved message has a uid");
    delete_on(&mut session, "TrpnBackend", moved_uid).expect("the message deletes");
    let empty = session
        .select("TrpnBackend")
        .expect("the target mailbox reopens");
    assert_eq!(empty.exists, 0, "the message was not deleted on the server");

    session.logout().expect("logout succeeds");
}

/// One message of the walk test, dated so the newest is the last one written.
fn numbered_message(index: usize) -> Vec<u8> {
    let stamp = 1_798_450_200 + index as i64;
    let date = chrono::DateTime::from_timestamp(stamp, 0).expect("the stamp is in range");
    format!(
        "From: sender@localhost\r\nTo: trpn@localhost\r\nSubject: older mail {index}\r\n\
         Date: {}\r\n\r\nbody of message {index}\r\n",
        date.format("%a, %d %b %Y %H:%M:%S +0000")
    )
    .into_bytes()
}

#[test]
fn walks_back_through_older_mail() {
    let Some(server) = server() else {
        eprintln!("TRPN_TEST_IMAP is unset; skipping the older-mail backend test");
        return;
    };
    const TOTAL: usize = 205;

    let store = Store::open_in_memory().expect("the store opens");
    let account = account(&store, &server);
    let mut session = connect(&server, &server.password);

    // A folder of its own, so the walk is measured against a known mailbox.
    let _ = session.create("TrpnOlder");
    for index in 0..TOTAL {
        append_on(&mut session, "TrpnOlder", &numbered_message(index))
            .expect("the message appends");
    }

    sync_session(&mut session, &store, &account).expect("the first sync succeeds");
    let target = store
        .folders(account.id)
        .expect("folders read")
        .into_iter()
        .find(|folder| folder.name.contains("TrpnOlder"))
        .expect("the folder was synced");

    // The first pass caches only the newest batch, so the rest arrives step by step.
    let mut added = 0;
    let mut done = false;
    for _ in 0..8 {
        let report = backfill_on(&mut session, &store, &account, target.id)
            .expect("the walk towards older mail runs");
        added += report.added;
        done = report.done;
        if done {
            break;
        }
    }
    assert!(done, "the walk towards older mail never finished");
    assert!(added >= 1, "no older mail was fetched");

    let all = store.messages(target.id, "date").expect("messages read");
    assert_eq!(
        all.len(),
        TOTAL,
        "the folder should hold every message once the walk is done"
    );
    assert!(
        all.iter().any(|message| message.subject == "older mail 0"),
        "the oldest message never arrived"
    );

    session.logout().expect("logout succeeds");
}

#[test]
fn sends_through_smtp_and_sees_it_in_the_inbox() {
    let Some(server) = server() else {
        eprintln!("TRPN_TEST_SMTP is unset; skipping the SMTP backend test");
        return;
    };
    let store = Store::open_in_memory().expect("the store opens");
    let account = account(&store, &server);

    let recipients = [server.user.clone()];
    let message = build_message(
        &account,
        &OutgoingMessage {
            from_name: "Backend test",
            to: &recipients,
            cc: &[],
            subject: "smtp backend check",
            body: "sent by the backend test",
        },
    )
    .expect("the message builds");

    let (host, port) = server
        .smtp
        .rsplit_once(':')
        .expect("the SMTP address is host:port");
    let transport = lettre::transport::smtp::SmtpTransport::builder_dangerous(host)
        .port(port.parse().expect("the SMTP port is a number"))
        .build();
    send_via(&transport, &message).expect("the server accepts the message");

    // The message must arrive over IMAP, so the whole path is exercised.
    let mut session = connect(&server, &server.password);
    sync_session(&mut session, &store, &account).expect("the sync succeeds");
    let inbox = folder(&store, account.id, FolderRole::Inbox);
    let messages = store.messages(inbox.id, "date").expect("messages read");
    if !messages
        .iter()
        .any(|message| message.subject == "smtp backend check")
    {
        eprintln!(
            "stored subjects: {:?}",
            messages
                .iter()
                .map(|message| message.subject.clone())
                .collect::<Vec<_>>()
        );
        probe(&mut session, "INBOX");
    }
    assert!(
        messages
            .iter()
            .any(|message| message.subject == "smtp backend check"),
        "the sent message did not arrive in INBOX"
    );
    session.logout().expect("logout succeeds");
}
