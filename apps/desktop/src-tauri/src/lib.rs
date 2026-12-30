use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use trpn_core::{
    provider_by_id, provider_presets, Account, AddressBookInfo, AppInfo, CalendarEvent,
    CalendarEventInput, CalendarInfo, CalendarSource, Contact, ContactInput, DraftInput, Folder,
    FolderRole, MessageBody, MessageSummary, Note, NoteInput, ProviderPreset, Rule, RuleInput,
    Signature, SignatureInput, Tag, TagInput, TaggedMessage,
};
use trpn_store::Store;

const KEYRING_SERVICE: &str = "mail.trpn.desktop";

const SYNC_EVENT: &str = "trpn://sync";
const BACKFILL_EVENT: &str = "trpn://backfill";
const SEND_EVENT: &str = "trpn://send";
const CHECK_EVENT: &str = "trpn://check";
const ATTACHMENT_EVENT: &str = "trpn://attachment";
const OUTBOX_EVENT: &str = "trpn://outbox";
const CALENDAR_EVENT: &str = "trpn://calendar";
const CONTACTS_EVENT: &str = "trpn://contacts";
const OAUTH_EVENT: &str = "trpn://oauth";

/// Setting holding a provider's OAuth client ID, e.g. `oauth.google.clientId`.
fn oauth_client_setting(provider: &str) -> String {
    format!("oauth.{provider}.clientId")
}

/// Setting that turns IDLE push off when set to `0`.
const SETTING_IDLE_PUSH: &str = "sync.idlePush";
/// Minutes between automatic sync passes; `0` turns them off.
const SETTING_SYNC_INTERVAL: &str = "sync.intervalMinutes";
const SETTING_SYNC_INTERVAL_DEFAULT_MINUTES: i64 = 10;
/// When the last automatic sync pass started; kept as the fallback stamp for older installs.
const SETTING_LAST_SYNC: &str = "sync.lastRun";
/// Prefix for a command to run when an event happens, followed by the event name.
const SETTING_HOOK_PREFIX: &str = "hooks.";
/// Prefix for one account's own sync interval, followed by its id.
const SETTING_SYNC_INTERVAL_ACCOUNT: &str = "sync.intervalMinutes.";
/// Prefix for when one account was last synced automatically, followed by its id.
const SETTING_LAST_SYNC_ACCOUNT: &str = "sync.lastRun.";
/// Setting that turns desktop notifications off when set to `0`.
const SETTING_NOTIFICATIONS: &str = "ui.notifications";
/// How often due event reminders are checked.
const REMINDER_TICK_SECONDS: u64 = 60;
/// How often the background worker looks for queued mail and due sync passes.
const WORKER_TICK_SECONDS: u64 = 45;
/// Longest a single IDLE wait holds a connection before re-issuing it (RFC 2177 asks for under
/// 30 minutes).
const IDLE_WAIT_SECONDS: u64 = 15 * 60;
/// How often the supervisor checks for accounts that need a watcher.
const IDLE_TICK_SECONDS: u64 = 30;
/// Queued messages one flush pass attempts.
const OUTBOX_BATCH: i64 = 5;

struct AppState {
    store: Arc<Mutex<Store>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncEvent {
    account_id: i64,
    report: Option<trpn_transport::SyncReport>,
    error: Option<String>,
}

/// Proton's human-verification check, as the wizard needs it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChallengePayload {
    token: String,
    url: String,
    #[serde(default)]
    methods: Vec<String>,
}

/// Outcome of one step towards older mail.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BackfillEvent {
    folder_id: i64,
    added: usize,
    done: bool,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendInput {
    account_id: i64,
    draft_id: Option<i64>,
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    body: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SendEvent {
    draft_id: Option<i64>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckInput {
    host: String,
    port: u16,
    username: String,
    password: String,
    /// Set for JMAP accounts, where the address is the session URL rather than a host.
    jmap_url: Option<String>,
    /// The provider preset id, so the check knows which transport to use.
    provider: Option<String>,
    /// Proton only: the password that unlocks the keys, when it differs from the login one.
    mailbox_password: Option<String>,
    /// Proton only: the answer to a check Proton asked for, so the sign-in can be retried.
    human_verification: Option<ChallengePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckEvent {
    mailboxes: Option<usize>,
    error: Option<String>,
    /// Set when Proton answered the sign-in with a check the person has to pass.
    challenge: Option<ChallengePayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentEvent {
    id: i64,
    path: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentInput {
    id: i64,
    /// Folder to write into; the app data directory is used when omitted.
    directory: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutboxEvent {
    id: i64,
    error: Option<String>,
    pending: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CalendarSyncEvent {
    account_id: Option<i64>,
    calendars: usize,
    events: usize,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectCalendarInput {
    account_id: i64,
    url: String,
    username: Option<String>,
    password: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ContactSyncEvent {
    account_id: Option<i64>,
    address_books: usize,
    contacts: usize,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectContactsInput {
    account_id: i64,
    url: String,
    username: Option<String>,
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportInviteInput {
    message_id: i64,
    calendar_id: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OAuthEvent {
    account_id: Option<i64>,
    provider: String,
    email: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthStartInput {
    /// Existing account to sign in for; a new account is created when this is absent.
    account_id: Option<i64>,
    provider: String,
    email: String,
    display_name: Option<String>,
}

/// Credential material for an account: an OAuth2 token when it has one, else a password.
enum AccountSecret {
    Password(String),
    Token(String),
}

impl AccountSecret {
    fn credential(&self) -> trpn_transport::Credential<'_> {
        match self {
            AccountSecret::Password(value) => trpn_transport::Credential::Password(value),
            AccountSecret::Token(value) => trpn_transport::Credential::OAuthToken(value),
        }
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// A separate database connection for work that waits on the network, so the shared one stays
/// free for the UI.
fn background_store(store: &Mutex<Store>) -> Result<Store, String> {
    store.lock().map_err(err)?.reopen().map_err(err)
}

/// Serialises sync passes for one account, so two of them cannot store the same item twice.
fn account_lock(account_id: i64) -> Result<Arc<Mutex<()>>, String> {
    static LOCKS: std::sync::LazyLock<Mutex<std::collections::HashMap<i64, Arc<Mutex<()>>>>> =
        std::sync::LazyLock::new(Mutex::default);
    let mut locks = LOCKS.lock().map_err(err)?;
    Ok(Arc::clone(locks.entry(account_id).or_default()))
}

fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Wait between delivery attempts: 1 minute doubling to an hour.
fn outbox_backoff(attempts: i64) -> i64 {
    60 * (1 << attempts.clamp(0, 6))
}

fn role_label(role: &FolderRole) -> &'static str {
    match role {
        FolderRole::Inbox => "Inbox",
        FolderRole::Sent => "Sent",
        FolderRole::Drafts => "Drafts",
        FolderRole::Archive => "Archive",
        FolderRole::Trash => "Trash",
        FolderRole::Spam => "Spam",
        FolderRole::Custom => "Other",
    }
}

fn keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("account-{account_id}")).map_err(err)
}

fn calendar_keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("calendar-{account_id}")).map_err(err)
}

fn stored_calendar_password(account_id: i64) -> Result<Option<String>, String> {
    match calendar_keyring_entry(account_id)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn contacts_keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("contacts-{account_id}")).map_err(err)
}

fn stored_contacts_password(account_id: i64) -> Result<Option<String>, String> {
    match contacts_keyring_entry(account_id)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn oauth_keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("oauth-{account_id}")).map_err(err)
}

/// OAuth tokens stored for an account, when it was signed in with a provider.
fn stored_tokens(account_id: i64) -> Result<Option<trpn_transport::oauth::OAuthTokens>, String> {
    match oauth_keyring_entry(account_id)?.get_password() {
        Ok(raw) => serde_json::from_str(&raw).map(Some).map_err(|_| {
            "the stored sign-in for this account is unreadable; sign in again".to_string()
        }),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn store_tokens(
    account_id: i64,
    tokens: &trpn_transport::oauth::OAuthTokens,
) -> Result<(), String> {
    let raw = serde_json::to_string(tokens).map_err(err)?;
    oauth_keyring_entry(account_id)?
        .set_password(&raw)
        .map_err(err)
}

fn clear_tokens(account_id: i64) -> Result<(), String> {
    match oauth_keyring_entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// A usable secret for an account, refreshing an expiring OAuth token first.
fn account_secret(state: &AppState, account: &Account) -> Result<Option<AccountSecret>, String> {
    let Some(tokens) = stored_tokens(account.id)? else {
        return Ok(stored_password(account.id)?.map(AccountSecret::Password));
    };
    if !tokens.needs_refresh(now_ts()) {
        return Ok(Some(AccountSecret::Token(tokens.access_token)));
    }
    let Some(refresh_token) = tokens.refresh_token.as_deref() else {
        return Err(format!(
            "the sign-in for {} has expired; sign in again",
            account.email
        ));
    };
    let provider = trpn_transport::oauth::provider(&account.provider)
        .ok_or_else(|| format!("{} does not use OAuth2 sign-in", account.provider))?;
    let client_id = oauth_client_id(state, &account.provider)?;
    let fresh = trpn_transport::oauth::refresh(provider, &client_id, refresh_token).map_err(err)?;
    store_tokens(account.id, &fresh)?;
    Ok(Some(AccountSecret::Token(fresh.access_token)))
}

/// A provider's OAuth client ID, from the settings the user saved.
fn oauth_client_id(state: &AppState, provider: &str) -> Result<String, String> {
    let store = state.store.lock().map_err(err)?;
    store
        .setting(&oauth_client_setting(provider))
        .map_err(err)?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("add a {provider} OAuth client ID in Settings first"))
}

/// Create an account from a provider preset, with its servers and default folders.
fn register_account(
    store: &Store,
    email: &str,
    display_name: &str,
    provider_id: &str,
) -> Result<Account, String> {
    let preset =
        provider_by_id(provider_id).ok_or_else(|| format!("unknown provider: {provider_id}"))?;
    let account = store
        .add_account(email, display_name, &preset.id, &preset.kind, None)
        .map_err(err)?;
    store
        .set_account_servers(
            account.id,
            preset.imap_host.as_deref(),
            preset.imap_port.map(i64::from),
            preset.smtp_host.as_deref(),
            preset.smtp_port.map(i64::from),
            None,
        )
        .map_err(err)?;
    for (name, role) in [
        ("Inbox", FolderRole::Inbox),
        ("Sent", FolderRole::Sent),
        ("Drafts", FolderRole::Drafts),
        ("Trash", FolderRole::Trash),
    ] {
        store.add_folder(account.id, name, &role).map_err(err)?;
    }
    store
        .account(account.id)
        .map_err(err)?
        .ok_or_else(|| "the account could not be read back".to_string())
}

/// The account an OAuth sign-in belongs to: an existing one, or a new one for the address.
fn ensure_oauth_account(
    state: &AppState,
    provider_id: &str,
    email: &str,
    display_name: Option<&str>,
    account_id: Option<i64>,
) -> Result<Account, String> {
    let store = state.store.lock().map_err(err)?;
    if let Some(id) = account_id {
        return store
            .account(id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {id}"));
    }
    if let Some(existing) = store
        .accounts()
        .map_err(err)?
        .into_iter()
        .find(|account| account.email.eq_ignore_ascii_case(email))
    {
        return Ok(existing);
    }
    let name = display_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| email.split('@').next().unwrap_or(email));
    register_account(&store, email, name, provider_id)
}

/// Hand a URL to the desktop's default browser.
fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return Err("opening a browser is not supported on this platform".to_string());

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    command
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("could not open a browser: {error}"))
}

/// Wait for the provider's redirect on the loopback listener and return the authorization code.
fn await_redirect(
    listener: &std::net::TcpListener,
    expected_state: &str,
) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(err)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err("the sign-in was not finished in time; try again".to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(error) => return Err(err(error)),
        }
    };
    stream.set_nonblocking(false).map_err(err)?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(30)))
        .map_err(err)?;
    let mut buffer = [0u8; 4096];
    let read = stream.read(&mut buffer).map_err(err)?;
    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let redirect = trpn_transport::oauth::parse_redirect(&target);

    let body = "<!doctype html><meta charset=\"utf-8\"><title>trpn.mail</title>\
                <p style=\"font:14px system-ui;padding:2rem\">Sign-in finished. You can close this tab and return to trpn.mail.";
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();

    if let Some(error) = redirect.error {
        return Err(format!("the provider refused the sign-in: {error}"));
    }
    if redirect.state.as_deref() != Some(expected_state) {
        return Err("the sign-in redirect did not match this request".to_string());
    }
    redirect
        .code
        .ok_or_else(|| "the sign-in redirect carried no authorization code".to_string())
}

fn stored_password(account_id: i64) -> Result<Option<String>, String> {
    match keyring_entry(account_id)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// Keyring entry for the password that unlocks an account's keys when it is not the login one.
fn mailbox_keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("account-{account_id}-mailbox")).map_err(err)
}

fn stored_mailbox_password(account_id: i64) -> Result<Option<String>, String> {
    match mailbox_keyring_entry(account_id)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

fn store_mailbox_password(account_id: i64, password: &str) -> Result<(), String> {
    mailbox_keyring_entry(account_id)?
        .set_password(password)
        .map_err(err)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddAccountInput {
    email: String,
    display_name: String,
    provider: String,
    imap_host: Option<String>,
    imap_port: Option<i64>,
    smtp_host: Option<String>,
    smtp_port: Option<i64>,
    username: Option<String>,
    password: Option<String>,
    /// JMAP session address for accounts whose provider speaks JMAP.
    jmap_url: Option<String>,
    /// Proton only: the password that unlocks the keys, when it differs from the login one.
    mailbox_password: Option<String>,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: "trpn.mail".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[tauri::command]
fn list_providers() -> Vec<ProviderPreset> {
    provider_presets()
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>, String> {
    let mut accounts = {
        let store = state.store.lock().map_err(err)?;
        store.accounts().map_err(err)?
    };
    for account in &mut accounts {
        account.has_password =
            stored_password(account.id)?.is_some() || stored_tokens(account.id)?.is_some();
    }
    Ok(accounts)
}

#[tauri::command]
fn set_account_password(
    account_id: i64,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let store = state.store.lock().map_err(err)?;
        store
            .account(account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {account_id}"))?;
    }
    keyring_entry(account_id)?
        .set_password(&password)
        .map_err(err)?;
    // A password replaces any earlier OAuth sign-in for this account.
    clear_tokens(account_id)
}

#[tauri::command]
fn clear_account_password(account_id: i64) -> Result<(), String> {
    match keyring_entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(err) => return Err(err.to_string()),
    }
    clear_tokens(account_id)
}

#[tauri::command]
fn account_password_state(account_id: i64) -> Result<bool, String> {
    Ok(stored_password(account_id)?.is_some())
}

#[tauri::command]
fn add_account(input: AddAccountInput, state: State<'_, AppState>) -> Result<Account, String> {
    let preset = provider_by_id(&input.provider)
        .ok_or_else(|| format!("unknown provider: {}", input.provider))?;
    let email = input.email.trim().to_string();
    if !email.contains('@') {
        return Err("enter a valid email address".to_string());
    }

    let imap_host = input.imap_host.clone().or_else(|| preset.imap_host.clone());
    let imap_port = input.imap_port.or(preset.imap_port.map(i64::from));
    let smtp_host = input.smtp_host.clone().or_else(|| preset.smtp_host.clone());
    let smtp_port = input.smtp_port.or(preset.smtp_port.map(i64::from));
    let username = input.username.clone();
    let jmap_url = input
        .jmap_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let mut account = {
        let store = state.store.lock().map_err(err)?;
        let account = store
            .add_account(
                &email,
                input.display_name.trim(),
                &preset.id,
                &preset.kind,
                None,
            )
            .map_err(err)?;
        if preset.kind == trpn_core::AccountKind::Jmap {
            store
                .set_account_jmap_url(account.id, jmap_url.as_deref())
                .map_err(err)?;
        }
        store
            .set_account_servers(
                account.id,
                imap_host.as_deref(),
                imap_port,
                smtp_host.as_deref(),
                smtp_port,
                username.as_deref(),
            )
            .map_err(err)?;
        for (name, role) in [
            ("Inbox", FolderRole::Inbox),
            ("Sent", FolderRole::Sent),
            ("Drafts", FolderRole::Drafts),
            ("Trash", FolderRole::Trash),
        ] {
            store.add_folder(account.id, name, &role).map_err(err)?;
        }
        account
    };

    if let Some(password) = input.password.as_deref().filter(|value| !value.is_empty()) {
        keyring_entry(account.id)?
            .set_password(password)
            .map_err(err)?;
    }

    account.imap_host = imap_host;
    account.imap_port = imap_port;
    account.smtp_host = smtp_host;
    account.smtp_port = smtp_port;
    account.username = username;
    account.jmap_url = jmap_url;
    account.has_password = stored_password(account.id)?.is_some();
    if let Some(mailbox_password) = input
        .mailbox_password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        store_mailbox_password(account.id, mailbox_password)?;
    }
    Ok(account)
}

#[tauri::command]
fn list_folders(account_id: i64, state: State<'_, AppState>) -> Result<Vec<Folder>, String> {
    let store = state.store.lock().map_err(err)?;
    store.folders(account_id).map_err(err)
}

#[tauri::command]
fn list_messages(
    folder_id: i64,
    sort: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    let sort = sort.unwrap_or_else(|| "date".to_string());
    store.messages(folder_id, &sort).map_err(err)
}

#[tauri::command]
fn unified_folders(state: State<'_, AppState>) -> Result<Vec<Folder>, String> {
    let store = state.store.lock().map_err(err)?;
    store.unified_folders().map_err(err)
}

#[tauri::command]
fn unified_messages(
    account_id: Option<i64>,
    roles: Option<Vec<String>>,
    sort: Option<String>,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    let sort = sort.unwrap_or_else(|| "date".to_string());
    store
        .unified_messages(account_id, roles, &sort, limit.unwrap_or(200))
        .map_err(err)
}

#[tauri::command]
fn get_message(id: i64, state: State<'_, AppState>) -> Result<Option<MessageBody>, String> {
    let store = state.store.lock().map_err(err)?;
    store.message(id).map_err(err)
}

#[tauri::command]
fn search_messages(
    query: String,
    sort: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    let sort = sort.unwrap_or_else(|| "date".to_string());
    store.search_messages(&query, &sort).map_err(err)
}

/// Account, server mailbox and UID needed to change a message on its server.
fn server_target(state: &AppState, message_id: i64) -> Option<(Account, String, u32)> {
    let store = state.store.lock().ok()?;
    server_target_locked(&store, message_id)
}

fn server_target_locked(store: &Store, message_id: i64) -> Option<(Account, String, u32)> {
    let summary = store.message_summary(message_id).ok()??;
    let account = store.account(summary.account_id).ok()??;
    account.imap_host.as_ref()?;
    let mailbox = store.folder_imap_name(summary.folder_id).ok()??;
    let uid = store.message_uid_value(message_id).ok()??;
    if uid <= 0 {
        return None;
    }
    Some((account, mailbox, uid as u32))
}

/// Event telling the UI that the Proton sign-in window reached a signed-in page.
const PROTON_EVENT: &str = "trpn://proton";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProtonEvent {
    ready: bool,
    /// Set when the window carried the answer to a Proton check rather than a finished sign-in.
    verification: Option<ChallengePayload>,
}

/// Open Proton's own sign-in page in a small window.
///
/// Proton challenges third-party API logins with a CAPTCHA from unfamiliar addresses. Signing in
/// through Proton's web client from the same address is what clears that, so the window exists to
/// let the user do it without leaving the app; the app then retries its own sign-in.
#[tauri::command]
fn open_proton_signin(app: AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("proton-signin") {
        let _ = existing.set_focus();
        return Ok(());
    }
    let url = "https://account.proton.me/login"
        .parse::<tauri::Url>()
        .map_err(err)?;
    let handle = app.clone();
    tauri::WebviewWindowBuilder::new(&app, "proton-signin", tauri::WebviewUrl::External(url))
        .title("Sign in to Proton")
        .inner_size(520.0, 720.0)
        .on_navigation(move |url| {
            let on_proton = url
                .domain()
                .map(|domain| domain.ends_with("proton.me"))
                .unwrap_or(false);
            let path = url.path();
            let signed_in = on_proton
                && (path.starts_with("/mail")
                    || path.starts_with("/u/")
                    || path.starts_with("/dashboard"));
            if signed_in {
                let _ = handle.emit(
                    PROTON_EVENT,
                    ProtonEvent {
                        ready: true,
                        verification: None,
                    },
                );
                if let Some(window) = handle.get_webview_window("proton-signin") {
                    let _ = window.close();
                }
            }
            true
        })
        .build()
        .map_err(err)?;
    Ok(())
}

/// Where the Proton helper and its session file are, derived from the database's own directory.
fn proton_paths_for(state: &AppState) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let program = trpn_transport::proton_sidecar::locate().ok_or_else(|| {
        format!(
            "the Proton helper ({}) is not installed next to the app; set {} to its path",
            trpn_transport::proton_sidecar::SIDECAR_NAME,
            trpn_transport::proton_sidecar::SIDECAR_ENV
        )
    })?;
    let session = {
        let store = state.store.lock().map_err(err)?;
        let database = store
            .path()
            .ok_or_else(|| "the database is not on disk".to_string())?;
        std::path::PathBuf::from(database).with_file_name("proton.json")
    };
    Ok((program, session))
}

/// The server id of a cached message, for accounts that address mail by id rather than UID.
fn server_id_target(state: &AppState, message_id: i64) -> Option<(Account, String)> {
    let store = state.store.lock().ok()?;
    server_id_target_locked(&store, message_id)
}

fn server_id_target_locked(store: &Store, message_id: i64) -> Option<(Account, String)> {
    let summary = store.message_summary(message_id).ok()??;
    let account = store.account(summary.account_id).ok()??;
    if !matches!(
        account.kind,
        trpn_core::AccountKind::Jmap | trpn_core::AccountKind::ProtonApi
    ) {
        return None;
    }
    let server_id = store.message_server_id(message_id).ok()??;
    Some((account, server_id))
}

/// Best-effort push of a flag change to the server that owns the message.
fn push_flags(state: &AppState, message_id: i64, seen: bool, flagged: bool) {
    if let Some((account, server_id)) = server_id_target(state, message_id) {
        let proton = if account.kind == trpn_core::AccountKind::ProtonApi {
            match proton_paths_for(state) {
                Ok((program, session)) => Some((program, session)),
                Err(_) => return,
            }
        } else {
            None
        };
        let state = AppState {
            store: Arc::clone(&state.store),
        };
        std::thread::spawn(move || match proton {
            Some((program, session)) => {
                let Ok(password) = stored_password(account.id) else {
                    return;
                };
                let Ok(mailbox) = stored_mailbox_password(account.id) else {
                    return;
                };
                let connection = trpn_transport::ProtonConnection {
                    program: &program,
                    state: &session,
                    password: password.as_deref(),
                    mailbox_password: mailbox.as_deref(),
                };
                let _ = trpn_transport::proton_set_flags(
                    &connection,
                    &account,
                    &server_id,
                    Some(seen),
                    Some(flagged),
                );
            }
            None => {
                let Ok(Some(secret)) = account_secret(&state, &account) else {
                    return;
                };
                let _ = trpn_transport::jmap_set_flags(
                    &account,
                    secret.credential(),
                    &server_id,
                    Some(seen),
                    Some(flagged),
                );
            }
        });
        return;
    }
    let Some((account, mailbox, uid)) = server_target(state, message_id) else {
        return;
    };
    let state = AppState {
        store: Arc::clone(&state.store),
    };
    std::thread::spawn(move || {
        let Ok(Some(secret)) = account_secret(&state, &account) else {
            return;
        };
        let _ =
            trpn_transport::set_flags(&account, secret.credential(), &mailbox, uid, seen, flagged);
    });
}

/// Best-effort push of a deletion to the server that owns the message.
fn push_delete(state: &AppState, message_id: i64) {
    if let Some((account, server_id)) = server_id_target(state, message_id) {
        let proton = if account.kind == trpn_core::AccountKind::ProtonApi {
            match proton_paths_for(state) {
                Ok((program, session)) => Some((program, session)),
                Err(_) => return,
            }
        } else {
            None
        };
        let state = AppState {
            store: Arc::clone(&state.store),
        };
        std::thread::spawn(move || match proton {
            Some((program, session)) => {
                let Ok(password) = stored_password(account.id) else {
                    return;
                };
                let Ok(mailbox) = stored_mailbox_password(account.id) else {
                    return;
                };
                let connection = trpn_transport::ProtonConnection {
                    program: &program,
                    state: &session,
                    password: password.as_deref(),
                    mailbox_password: mailbox.as_deref(),
                };
                let _ = trpn_transport::proton_delete(&connection, &account, &server_id);
            }
            None => {
                let Ok(Some(secret)) = account_secret(&state, &account) else {
                    return;
                };
                let _ = trpn_transport::jmap_delete(&account, secret.credential(), &server_id);
            }
        });
        return;
    }
    let Some((account, mailbox, uid)) = server_target(state, message_id) else {
        return;
    };
    let state = AppState {
        store: Arc::clone(&state.store),
    };
    std::thread::spawn(move || {
        let Ok(Some(secret)) = account_secret(&state, &account) else {
            return;
        };
        let _ = trpn_transport::delete_message(&account, secret.credential(), &mailbox, uid);
    });
}

/// Best-effort push of a Proton move: relabel into the target mailbox and leave the source.
fn push_proton_move(
    state: &AppState,
    account: Account,
    server_id: String,
    from: String,
    to: String,
) {
    let Ok((program, session)) = proton_paths_for(state) else {
        return;
    };
    std::thread::spawn(move || {
        let Ok(password) = stored_password(account.id) else {
            return;
        };
        let Ok(mailbox) = stored_mailbox_password(account.id) else {
            return;
        };
        let connection = trpn_transport::ProtonConnection {
            program: &program,
            state: &session,
            password: password.as_deref(),
            mailbox_password: mailbox.as_deref(),
        };
        let _ = trpn_transport::proton_move(&connection, &account, &server_id, &from, &to);
    });
}

/// Best-effort push of a JMAP move to the server that owns the message.
fn push_jmap_move(state: &AppState, account: Account, email_id: String, role: FolderRole) {
    let state = AppState {
        store: Arc::clone(&state.store),
    };
    std::thread::spawn(move || {
        let Ok(Some(secret)) = account_secret(&state, &account) else {
            return;
        };
        let _ = trpn_transport::jmap_move(&account, secret.credential(), &email_id, &role);
    });
}

/// Best-effort push of a move to the server that owns the message.
fn push_move_from(state: &AppState, origin: (Account, String, u32), target_mailbox: String) {
    let (account, source, uid) = origin;
    let state = AppState {
        store: Arc::clone(&state.store),
    };
    std::thread::spawn(move || {
        let Ok(Some(secret)) = account_secret(&state, &account) else {
            return;
        };
        let _ = trpn_transport::move_message(
            &account,
            secret.credential(),
            &source,
            uid,
            &target_mailbox,
        );
    });
}

/// Server mailbox behind an account's Sent folder, when the account has one.
fn sent_mailbox(store: &Store, account_id: i64) -> Result<Option<String>, String> {
    let Some(folder) = store
        .folder_by_role(account_id, &FolderRole::Sent)
        .map_err(err)?
    else {
        return Ok(None);
    };
    store.folder_imap_name(folder.id).map_err(err)
}

/// Send one message, keep the local Sent copy, and mirror it into the server's Sent mailbox.
///
/// A failed send is queued instead of lost; the background worker retries with backoff.
fn deliver_message(
    store: &Arc<Mutex<Store>>,
    account: &Account,
    app: &AppHandle,
    draft_id: Option<i64>,
    message: &trpn_transport::OutgoingMessage<'_>,
) -> Result<(), String> {
    let state = AppState {
        store: Arc::clone(store),
    };
    let secret = account_secret(&state, account)?
        .ok_or_else(|| format!("no sign-in stored for {}", account.email))?;
    let credential = secret.credential();
    let built = trpn_transport::build_message(account, message).map_err(err)?;

    let delivered = match account.kind {
        trpn_core::AccountKind::Jmap => trpn_transport::jmap_send(account, credential, message),
        trpn_core::AccountKind::ProtonApi => {
            let (program, session) = proton_paths(app)?;
            let password = stored_password(account.id)?;
            let mailbox = stored_mailbox_password(account.id)?;
            let connection = trpn_transport::ProtonConnection {
                program: &program,
                state: &session,
                password: password.as_deref(),
                mailbox_password: mailbox.as_deref(),
            };
            trpn_transport::proton_send(account, &connection, message)
        }
        _ => trpn_transport::send_message(account, credential, &built),
    };
    if let Err(error) = delivered {
        let raw = trpn_transport::message_bytes(&built);
        let retry_at = now_ts() + outbox_backoff(0);
        let store = store.lock().map_err(err)?;
        store
            .queue_outbox(account.id, &raw, retry_at)
            .map_err(err)?;
        return Err(format!("{error}; queued for another attempt"));
    }

    {
        let store = store.lock().map_err(err)?;
        let copy = store
            .save_draft(&DraftInput {
                id: draft_id,
                account_id: account.id,
                to: message.to.to_vec(),
                cc: message.cc.to_vec(),
                subject: message.subject.to_string(),
                body: message.body.to_string(),
            })
            .map_err(err)?;
        store
            .move_message(copy.id, &FolderRole::Sent)
            .map_err(err)?;
    }

    if account.imap_host.is_some() {
        let mailbox = {
            let store = store.lock().map_err(err)?;
            sent_mailbox(&store, account.id)?
        };
        if let Some(mailbox) = mailbox {
            let raw = trpn_transport::message_bytes(&built);
            let _ = trpn_transport::append_message(account, credential, &mailbox, &raw);
        }
    }
    Ok(())
}

#[tauri::command]
fn set_read(id: i64, read: bool, state: State<'_, AppState>) -> Result<(), String> {
    let flagged = {
        let store = state.store.lock().map_err(err)?;
        store.set_read(id, read).map_err(err)?;
        store
            .message_summary(id)
            .map_err(err)?
            .map(|summary| summary.is_starred)
            .unwrap_or(false)
    };
    push_flags(state.inner(), id, read, flagged);
    Ok(())
}

#[tauri::command]
fn set_starred(id: i64, starred: bool, state: State<'_, AppState>) -> Result<(), String> {
    let seen = {
        let store = state.store.lock().map_err(err)?;
        store.set_starred(id, starred).map_err(err)?;
        store
            .message_summary(id)
            .map_err(err)?
            .map(|summary| summary.is_read)
            .unwrap_or(false)
    };
    push_flags(state.inner(), id, seen, starred);
    Ok(())
}

#[tauri::command]
fn save_draft(input: DraftInput, state: State<'_, AppState>) -> Result<MessageSummary, String> {
    let store = state.store.lock().map_err(err)?;
    store.save_draft(&input).map_err(err)
}

#[tauri::command]
fn delete_message(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    {
        let store = state.store.lock().map_err(err)?;
        store.delete_message(id).map_err(err)?;
    }
    push_delete(&state, id);
    Ok(())
}

#[tauri::command]
fn move_message(id: i64, role: String, state: State<'_, AppState>) -> Result<(), String> {
    let role = FolderRole::from_db(&role);
    let (origin, target_mailbox, by_id, source_name) = {
        let store = state.store.lock().map_err(err)?;
        let summary = store
            .message_summary(id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown message {id}"))?;
        let folder = match store
            .folder_by_role(summary.account_id, &role)
            .map_err(err)?
        {
            Some(folder) => folder,
            None => store
                .add_folder(summary.account_id, role_label(&role), &role)
                .map_err(err)?,
        };
        let target_mailbox = store.folder_imap_name(folder.id).map_err(err)?;
        let source_name = store.folder_imap_name(summary.folder_id).map_err(err)?;
        // Resolve the server location before the local row moves out from under us.
        let origin = server_target_locked(&store, id);
        let by_id = server_id_target_locked(&store, id);
        store.move_message(id, &role).map_err(err)?;
        (origin, target_mailbox, by_id, source_name)
    };
    if let Some((account, server_id)) = by_id {
        if account.kind == trpn_core::AccountKind::ProtonApi {
            push_proton_move(
                &state,
                account,
                server_id,
                source_name.unwrap_or_default(),
                target_mailbox.unwrap_or_default(),
            );
        } else {
            push_jmap_move(&state, account, server_id, role);
        }
        return Ok(());
    }
    if let (Some(origin), Some(target_mailbox)) = (origin, target_mailbox) {
        if origin.1 != target_mailbox {
            push_move_from(&state, origin, target_mailbox);
        }
    }
    Ok(())
}

/// Fetch mail for one account (or every account when `account_id` is `None`) on a worker thread.
/// Progress arrives as `trpn://sync` events so the UI never blocks.
#[tauri::command]
fn start_sync(
    account_id: Option<i64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<i64>, String> {
    start_sync_for(state.inner(), &app, account_id)
}

fn start_sync_for(
    state: &AppState,
    app: &AppHandle,
    account_id: Option<i64>,
) -> Result<Vec<i64>, String> {
    let accounts = {
        let store = state.store.lock().map_err(err)?;
        match account_id {
            Some(id) => vec![store
                .account(id)
                .map_err(err)?
                .ok_or_else(|| format!("unknown account {id}"))?],
            None => store.accounts().map_err(err)?,
        }
    };

    let queued: Vec<i64> = accounts.iter().map(|account| account.id).collect();
    for account in accounts {
        spawn_account_sync(state, app, account);
    }
    Ok(queued)
}

/// Fetch one more batch of older mail for a folder; the outcome arrives as `trpn://backfill`.
#[tauri::command]
fn start_backfill(
    folder_id: i64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let account = {
        let store = state.store.lock().map_err(err)?;
        let folder = store
            .folder_by_id(folder_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown folder {folder_id}"))?;
        store
            .account(folder.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", folder.account_id))?
    };
    let store = Arc::clone(&state.store);
    let app = app.clone();
    std::thread::spawn(move || {
        let state = AppState { store };
        let payload = match backfill_once(&state, &account, folder_id) {
            Ok(report) => BackfillEvent {
                folder_id,
                added: report.added,
                done: report.done,
                error: None,
            },
            Err(error) => BackfillEvent {
                folder_id,
                added: 0,
                done: false,
                error: Some(error),
            },
        };
        let _ = app.emit(BACKFILL_EVENT, payload);
    });
    Ok(())
}

/// One step towards older mail for a folder, on the store's second connection.
fn backfill_once(
    state: &AppState,
    account: &Account,
    folder_id: i64,
) -> Result<trpn_transport::BackfillReport, String> {
    let secret = account_secret(state, account)?
        .ok_or_else(|| format!("no sign-in stored for {}", account.email))?;
    let store = background_store(&state.store)?;
    match account.kind {
        trpn_core::AccountKind::Jmap => {
            trpn_transport::backfill_jmap_folder(&store, account, secret.credential(), folder_id)
                .map_err(err)
        }
        trpn_core::AccountKind::ProtonApi => {
            let (program, session) = proton_paths_for(state)?;
            let password = stored_password(account.id)?;
            let mailbox = stored_mailbox_password(account.id)?;
            let connection = trpn_transport::ProtonConnection {
                program: &program,
                state: &session,
                password: password.as_deref(),
                mailbox_password: mailbox.as_deref(),
            };
            trpn_transport::backfill_proton_folder(&store, account, &connection, folder_id)
                .map_err(err)
        }
        _ => trpn_transport::backfill_folder(&store, account, secret.credential(), folder_id)
            .map_err(err),
    }
}

/// Sync one account on its own thread and report the outcome as `trpn://sync`.
fn spawn_account_sync(state: &AppState, app: &AppHandle, account: Account) {
    let store = Arc::clone(&state.store);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = sync_now(&AppState { store }, &account);
        let payload = match outcome {
            Ok(report) => SyncEvent {
                account_id: account.id,
                report: Some(report),
                error: None,
            },
            Err(error) => SyncEvent {
                account_id: account.id,
                report: None,
                error: Some(error),
            },
        };
        let _ = app.emit(SYNC_EVENT, payload);
    });
}

/// Hand one message to SMTP on a worker thread, then keep a copy in the Sent folder.
#[tauri::command]
fn start_send(input: SendInput, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let account = {
        let store = state.store.lock().map_err(err)?;
        store
            .account(input.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", input.account_id))?
    };
    let store = Arc::clone(&state.store);

    std::thread::spawn(move || {
        let outgoing = trpn_transport::OutgoingMessage {
            from_name: &account.display_name,
            to: &input.to,
            cc: &input.cc,
            subject: &input.subject,
            body: &input.body,
        };
        let outcome = deliver_message(&store, &account, &app, input.draft_id, &outgoing);
        let payload = SendEvent {
            draft_id: input.draft_id,
            error: outcome.err(),
        };
        let _ = app.emit(SEND_EVENT, payload);
    });

    Ok(())
}

/// Show Proton's human-verification page in its own window.
///
/// The page posts its answer to its parent window; a listener installed before the page loads
/// turns that into a navigation the app can read, which is how the token comes back.
#[tauri::command]
fn open_proton_challenge(url: String, app: AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("proton-challenge") {
        let _ = existing.close();
    }
    let target = url.parse::<tauri::Url>().map_err(err)?;
    let listener = r#"
        window.addEventListener('message', function (event) {
            var data = event.data;
            var text = typeof data === 'string' ? data : JSON.stringify(data);
            window.location.href = 'https://trpn.local/proton-check#' + encodeURIComponent(text);
        });
    "#;
    let handle = app.clone();
    tauri::WebviewWindowBuilder::new(
        &app,
        "proton-challenge",
        tauri::WebviewUrl::External(target),
    )
    .title("Proton check")
    .inner_size(560.0, 640.0)
    .initialization_script(listener)
    .on_navigation(move |url| {
        if url.host_str() != Some("trpn.local") {
            return true;
        }
        let payload = url.fragment().unwrap_or_default();
        let decoded = percent_decode(payload);
        if let Some(challenge) = parse_challenge(&decoded) {
            let _ = handle.emit(PROTON_EVENT, challenge);
        }
        if let Some(window) = handle.get_webview_window("proton-challenge") {
            let _ = window.close();
        }
        false
    })
    .build()
    .map_err(err)?;
    Ok(())
}

/// Decode the payload the page handed back, which is percent-encoded JSON.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Read Proton's verification answer, which names the method it used and the token it produced.
fn parse_challenge(payload: &str) -> Option<ProtonEvent> {
    let value: serde_json::Value = serde_json::from_str(payload).ok()?;
    let token = value
        .get("token")
        .or_else(|| value.get("Token"))
        .and_then(serde_json::Value::as_str)?
        .to_string();
    if token.is_empty() {
        return None;
    }
    let method = value
        .get("type")
        .or_else(|| value.get("Type"))
        .or_else(|| value.get("humanVerificationType"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("captcha")
        .to_string();
    Some(ProtonEvent {
        ready: false,
        verification: Some(ChallengePayload {
            token,
            url: String::new(),
            methods: vec![method],
        }),
    })
}

/// Verify IMAP credentials on a worker thread; the result arrives as `trpn://check`.
#[tauri::command]
fn start_check(input: CheckInput, app: AppHandle) -> Result<(), String> {
    std::thread::spawn(move || {
        let verification = input
            .human_verification
            .as_ref()
            .map(|challenge| trpn_transport::proton_sidecar::Challenge {
                token: challenge.token.clone(),
                url: challenge.url.clone(),
                methods: challenge.methods.clone(),
            });
        let outcome = match input.provider.as_deref() {
            Some("proton") => {
                let (program, session) = match proton_paths(&app) {
                    Ok(paths) => paths,
                    Err(error) => {
                        let _ = app.emit(
                            CHECK_EVENT,
                            CheckEvent {
                                mailboxes: None,
                                error: Some(error),
                                challenge: None,
                            },
                        );
                        return;
                    }
                };
                trpn_transport::check_proton_login(
                    &program,
                    &session,
                    &input.username,
                    &input.password,
                    input.mailbox_password.as_deref(),
                    verification.as_ref(),
                )
            }
            _ => match input.jmap_url.as_deref() {
                Some(url) => trpn_transport::check_jmap_login(
                    &Account {
                        id: 0,
                        email: input.username.clone(),
                        display_name: String::new(),
                        kind: trpn_core::AccountKind::Jmap,
                        provider: "jmap".to_string(),
                        color: None,
                        imap_host: None,
                        imap_port: None,
                        smtp_host: None,
                        smtp_port: None,
                        username: Some(input.username.clone()),
                        jmap_url: Some(url.to_string()),
                        has_password: false,
                    },
                    trpn_transport::Credential::Password(&input.password),
                ),
                None => trpn_transport::check_login(
                    &input.host,
                    input.port,
                    &input.username,
                    trpn_transport::Credential::Password(&input.password),
                ),
            },
        };
        let payload = match outcome {
            Ok(count) => CheckEvent {
                mailboxes: Some(count),
                error: None,
                challenge: None,
            },
            Err(trpn_transport::MailError::HumanVerification {
                token,
                url,
                methods,
            }) => CheckEvent {
                mailboxes: None,
                error: None,
                challenge: Some(ChallengePayload {
                    token,
                    url,
                    methods,
                }),
            },
            Err(error) => CheckEvent {
                mailboxes: None,
                error: Some(error.to_string()),
                challenge: None,
            },
        };
        let _ = app.emit(CHECK_EVENT, payload);
    });
    Ok(())
}

#[tauri::command]
fn delete_account(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_account(id).map_err(err)
}

#[tauri::command]
fn list_notes(state: State<'_, AppState>) -> Result<Vec<Note>, String> {
    let store = state.store.lock().map_err(err)?;
    store.notes().map_err(err)
}

#[tauri::command]
fn save_note(note: NoteInput, state: State<'_, AppState>) -> Result<Note, String> {
    let store = state.store.lock().map_err(err)?;
    store.save_note(&note).map_err(err)
}

#[tauri::command]
fn delete_note(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_note(id).map_err(err)
}

#[tauri::command]
fn list_calendars(state: State<'_, AppState>) -> Result<Vec<CalendarInfo>, String> {
    let store = state.store.lock().map_err(err)?;
    store.calendars().map_err(err)
}

#[tauri::command]
fn list_events(state: State<'_, AppState>) -> Result<Vec<CalendarEvent>, String> {
    let store = state.store.lock().map_err(err)?;
    store.events().map_err(err)
}

/// Account, collection URL and login for one CalDAV connection.
fn calendar_connection(
    store: &Store,
    account_id: i64,
) -> Result<(Account, String, String), String> {
    let account = store
        .account(account_id)
        .map_err(err)?
        .ok_or_else(|| format!("unknown account {account_id}"))?;
    let calendar = store
        .calendar_sources()
        .map_err(err)?
        .into_iter()
        .find(|calendar| calendar.account_id == Some(account_id) && calendar.url.is_some())
        .ok_or_else(|| format!("no calendar is connected for {}", account.email))?;
    let url = calendar
        .url
        .clone()
        .ok_or_else(|| "this calendar has no server address".to_string())?;
    let username = calendar
        .username
        .clone()
        .filter(|username| !username.is_empty())
        .unwrap_or_else(|| account.email.clone());
    Ok((account, url, username))
}

/// Pull one account's CalDAV collections into the store.
fn sync_calendars_for(
    state: &AppState,
    account_id: i64,
) -> Result<trpn_transport::CalendarSyncReport, String> {
    let (account, url, username) = {
        let store = state.store.lock().map_err(err)?;
        calendar_connection(&store, account_id)?
    };
    let password = stored_calendar_password(account_id)?
        .ok_or_else(|| format!("no calendar password stored for {}", account.email))?;
    let lock = account_lock(account_id)?;
    let _syncing = lock.lock().map_err(err)?;
    let store = background_store(&state.store)?;
    trpn_transport::sync_calendars(&store, &account, &url, &username, &password).map_err(err)
}

/// A change to mirror to the calendar server.
enum CalendarWrite {
    Push(i64),
    /// Carries the server address, because the local row is already gone.
    Delete {
        href: String,
        etag: Option<String>,
    },
}

/// Upload or remove one event on its CalDAV collection, off the UI thread.
fn spawn_calendar_write(state: &AppState, app: &AppHandle, calendar_id: i64, write: CalendarWrite) {
    let store = Arc::clone(&state.store);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(), String> {
            let source = {
                let store = store.lock().map_err(err)?;
                store
                    .calendar_source(calendar_id)
                    .map_err(err)?
                    .ok_or_else(|| format!("unknown calendar {calendar_id}"))?
            };
            let Some(account_id) = source.account_id else {
                return Ok(());
            };
            if source.url.is_none() {
                return Ok(());
            }
            let password = stored_calendar_password(account_id)?
                .ok_or_else(|| "no calendar password stored".to_string())?;
            let username = source.username.clone().unwrap_or_default();
            match write {
                CalendarWrite::Delete { href, etag } => trpn_transport::delete_calendar_event(
                    &href,
                    etag.as_deref(),
                    &username,
                    &password,
                )
                .map_err(err),
                CalendarWrite::Push(event_id) => {
                    let store = background_store(&store)?;
                    trpn_transport::push_calendar_event(
                        &store, &source, &username, &password, event_id,
                    )
                    .map_err(err)
                }
            }
        })();
        if let Err(error) = outcome {
            let _ = app.emit(
                CALENDAR_EVENT,
                CalendarSyncEvent {
                    account_id: None,
                    calendars: 0,
                    events: 0,
                    error: Some(error),
                },
            );
        }
    });
}

#[tauri::command]
fn list_calendar_sources(state: State<'_, AppState>) -> Result<Vec<CalendarSource>, String> {
    let store = state.store.lock().map_err(err)?;
    store.calendar_sources().map_err(err)
}

#[tauri::command]
fn remove_calendar(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.remove_calendar(id).map_err(err)
}

/// Connect an account to a CalDAV server and remember the credential in the OS keyring.
#[tauri::command]
fn connect_calendar(
    input: ConnectCalendarInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let url = input.url.trim().to_string();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("a calendar address must start with http:// or https://".to_string());
    }
    let account = {
        let store = state.store.lock().map_err(err)?;
        store
            .account(input.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", input.account_id))?
    };
    let username = input
        .username
        .as_deref()
        .map(str::trim)
        .filter(|username| !username.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| account.email.clone());
    calendar_keyring_entry(account.id)?
        .set_password(&input.password)
        .map_err(err)?;

    let account_id = account.id;
    let store = Arc::clone(&state.store);
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = AppState { store };
        let outcome = (|| -> Result<trpn_transport::CalendarSyncReport, String> {
            let lock = account_lock(account_id)?;
            let _syncing = lock.lock().map_err(err)?;
            let store = background_store(&state.store)?;
            trpn_transport::sync_calendars(&store, &account, &url, &username, &input.password)
                .map_err(err)
        })();
        let payload = match outcome {
            Ok(report) => CalendarSyncEvent {
                account_id: Some(account_id),
                calendars: report.calendars,
                events: report.events,
                error: None,
            },
            Err(error) => CalendarSyncEvent {
                account_id: Some(account_id),
                calendars: 0,
                events: 0,
                error: Some(error),
            },
        };
        let _ = handle.emit(CALENDAR_EVENT, payload);
    });
    Ok(())
}

/// Forget an account's calendar credential and drop its collections.
#[tauri::command]
fn disconnect_calendar(account_id: i64, state: State<'_, AppState>) -> Result<(), String> {
    match calendar_keyring_entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(error.to_string()),
    }
    let store = state.store.lock().map_err(err)?;
    for calendar in store.calendar_sources().map_err(err)? {
        if calendar.account_id == Some(account_id) {
            store.remove_calendar(calendar.id).map_err(err)?;
        }
    }
    Ok(())
}

/// Refresh every connected calendar on a worker thread; progress arrives as `trpn://calendar`.
#[tauri::command]
fn start_calendar_sync(
    account_id: Option<i64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<i64>, String> {
    let account_ids: Vec<i64> = {
        let store = state.store.lock().map_err(err)?;
        match account_id {
            Some(id) => vec![id],
            None => store
                .calendar_sources()
                .map_err(err)?
                .into_iter()
                .filter_map(|calendar| calendar.account_id)
                .collect(),
        }
    };
    let mut queued: Vec<i64> = account_ids.clone();
    queued.sort_unstable();
    queued.dedup();

    for id in queued.iter().copied() {
        let store = Arc::clone(&state.store);
        let handle = app.clone();
        std::thread::spawn(move || {
            let state = AppState { store };
            let payload = match sync_calendars_for(&state, id) {
                Ok(report) => CalendarSyncEvent {
                    account_id: Some(id),
                    calendars: report.calendars,
                    events: report.events,
                    error: None,
                },
                Err(error) => CalendarSyncEvent {
                    account_id: Some(id),
                    calendars: 0,
                    events: 0,
                    error: Some(error),
                },
            };
            let _ = handle.emit(CALENDAR_EVENT, payload);
        });
    }
    Ok(queued)
}

#[tauri::command]
fn events_between(
    start: i64,
    end: i64,
    state: State<'_, AppState>,
) -> Result<Vec<CalendarEvent>, String> {
    let store = state.store.lock().map_err(err)?;
    store.events_between(start, end).map_err(err)
}

/// Save an event locally, then mirror it into its collection when that collection is on a server.
#[tauri::command]
fn save_event(
    input: CalendarEventInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CalendarEvent, String> {
    let event = {
        let store = state.store.lock().map_err(err)?;
        store.save_event(&input).map_err(err)?
    };
    spawn_calendar_write(
        state.inner(),
        &app,
        event.calendar_id,
        CalendarWrite::Push(event.id),
    );
    Ok(event)
}

#[tauri::command]
fn delete_event(id: i64, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let stored = {
        let store = state.store.lock().map_err(err)?;
        let stored = store.stored_event(id).map_err(err)?;
        store.delete_event(id).map_err(err)?;
        stored
    };
    if let Some(event) = stored {
        if let Some(href) = event.href {
            spawn_calendar_write(
                state.inner(),
                &app,
                event.calendar_id,
                CalendarWrite::Delete {
                    href,
                    etag: event.etag,
                },
            );
        }
    }
    Ok(())
}

/// The invitation a message carries, so the reader can offer to add it to a calendar.
#[tauri::command]
fn message_invite(id: i64, state: State<'_, AppState>) -> Result<Option<String>, String> {
    let store = state.store.lock().map_err(err)?;
    store.message_invite(id).map_err(err)
}

/// Add a message's invitation to a calendar, creating or updating the matching event.
#[tauri::command]
fn import_invite(
    input: ImportInviteInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CalendarEvent, String> {
    let event = {
        let store = state.store.lock().map_err(err)?;
        let ics = store
            .message_invite(input.message_id)
            .map_err(err)?
            .ok_or_else(|| "this message has no calendar invitation".to_string())?;
        let invite = trpn_transport::ics::parse_events(&ics)
            .into_iter()
            .next()
            .ok_or_else(|| "the invitation has no event in it".to_string())?;
        store
            .save_event(&CalendarEventInput {
                id: None,
                calendar_id: input.calendar_id,
                uid: Some(invite.uid),
                summary: invite.summary,
                location: invite.location,
                description: invite.description,
                starts_at: invite.starts_at,
                ends_at: invite.ends_at,
                all_day: invite.all_day,
                rrule: invite.rrule,
                reminder_minutes: invite.reminder_minutes,
            })
            .map_err(err)?
    };
    spawn_calendar_write(
        state.inner(),
        &app,
        event.calendar_id,
        CalendarWrite::Push(event.id),
    );
    Ok(event)
}

// ---- carddav contacts ----

/// Account, address book URL and login for one CardDAV connection.
fn contacts_connection(
    store: &Store,
    account_id: i64,
) -> Result<(Account, String, String), String> {
    let account = store
        .account(account_id)
        .map_err(err)?
        .ok_or_else(|| format!("unknown account {account_id}"))?;
    let book = store
        .address_book_source(account_id)
        .map_err(err)?
        .ok_or_else(|| format!("no contacts are connected for {}", account.email))?;
    let username = book
        .username
        .clone()
        .filter(|username| !username.is_empty())
        .unwrap_or_else(|| account.email.clone());
    Ok((account, book.url, username))
}

/// Pull one account's CardDAV address books into the store.
fn sync_contacts_for(
    state: &AppState,
    account_id: i64,
) -> Result<trpn_transport::ContactSyncReport, String> {
    let (account, url, username) = {
        let store = state.store.lock().map_err(err)?;
        contacts_connection(&store, account_id)?
    };
    let password = stored_contacts_password(account_id)?
        .ok_or_else(|| format!("no contacts password stored for {}", account.email))?;
    let lock = account_lock(account_id)?;
    let _syncing = lock.lock().map_err(err)?;
    let store = background_store(&state.store)?;
    trpn_transport::sync_contacts(&store, &account, &url, &username, &password).map_err(err)
}

/// A change to mirror to the contacts server.
enum ContactWrite {
    Push(i64),
    /// Carries the server address, because the local row is already gone.
    Delete {
        href: String,
        etag: Option<String>,
    },
}

/// Upload or remove one contact on its CardDAV address book, off the UI thread.
fn spawn_contacts_write(state: &AppState, app: &AppHandle, account_id: i64, write: ContactWrite) {
    let store = Arc::clone(&state.store);
    let app = app.clone();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(), String> {
            let book = {
                let store = store.lock().map_err(err)?;
                let Some(book) = store.address_book_source(account_id).map_err(err)? else {
                    return Ok(());
                };
                book
            };
            let password = stored_contacts_password(account_id)?
                .ok_or_else(|| "no contacts password stored".to_string())?;
            let username = book.username.clone().unwrap_or_default();
            match write {
                ContactWrite::Delete { href, etag } => {
                    trpn_transport::delete_dav_contact(&href, &username, &password, etag.as_deref())
                        .map_err(err)
                }
                ContactWrite::Push(contact_id) => {
                    let store = background_store(&store)?;
                    trpn_transport::push_contact(
                        &store, &book.url, account_id, &username, &password, contact_id,
                    )
                    .map_err(err)
                }
            }
        })();
        if let Err(error) = outcome {
            let _ = app.emit(
                CONTACTS_EVENT,
                ContactSyncEvent {
                    account_id: Some(account_id),
                    address_books: 0,
                    contacts: 0,
                    error: Some(error),
                },
            );
        }
    });
}

#[tauri::command]
fn list_address_books(state: State<'_, AppState>) -> Result<Vec<AddressBookInfo>, String> {
    let store = state.store.lock().map_err(err)?;
    Ok(store
        .address_book_sources()
        .map_err(err)?
        .into_iter()
        .map(|book| AddressBookInfo {
            id: book.id,
            account_id: book.account_id,
            name: book.name,
            url: book.url,
        })
        .collect())
}

/// Connect an account to a CardDAV server and remember the credential in the OS keyring.
#[tauri::command]
fn connect_contacts(
    input: ConnectContactsInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let url = input.url.trim().to_string();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("a contacts address must start with http:// or https://".to_string());
    }
    let account = {
        let store = state.store.lock().map_err(err)?;
        store
            .account(input.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", input.account_id))?
    };
    let username = input
        .username
        .as_deref()
        .map(str::trim)
        .filter(|username| !username.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| account.email.clone());
    contacts_keyring_entry(account.id)?
        .set_password(&input.password)
        .map_err(err)?;

    let account_id = account.id;
    let store = Arc::clone(&state.store);
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = AppState { store };
        let outcome = (|| -> Result<trpn_transport::ContactSyncReport, String> {
            let lock = account_lock(account_id)?;
            let _syncing = lock.lock().map_err(err)?;
            let store = background_store(&state.store)?;
            trpn_transport::sync_contacts(&store, &account, &url, &username, &input.password)
                .map_err(err)
        })();
        let payload = match outcome {
            Ok(report) => ContactSyncEvent {
                account_id: Some(account_id),
                address_books: report.address_books,
                contacts: report.contacts,
                error: None,
            },
            Err(error) => ContactSyncEvent {
                account_id: Some(account_id),
                address_books: 0,
                contacts: 0,
                error: Some(error),
            },
        };
        let _ = handle.emit(CONTACTS_EVENT, payload);
    });
    Ok(())
}

/// Forget an account's contacts credential and drop its address books.
#[tauri::command]
fn disconnect_contacts(account_id: i64, state: State<'_, AppState>) -> Result<(), String> {
    match contacts_keyring_entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(error.to_string()),
    }
    let store = state.store.lock().map_err(err)?;
    store.remove_address_books(account_id).map_err(err)
}

/// Refresh every connected address book on a worker thread; progress arrives as `trpn://contacts`.
#[tauri::command]
fn start_contacts_sync(
    account_id: Option<i64>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<i64>, String> {
    let account_ids: Vec<i64> = {
        let store = state.store.lock().map_err(err)?;
        match account_id {
            Some(id) => vec![id],
            None => store
                .address_book_sources()
                .map_err(err)?
                .into_iter()
                .filter_map(|book| book.account_id)
                .collect(),
        }
    };
    let mut queued: Vec<i64> = account_ids.clone();
    queued.sort_unstable();
    queued.dedup();

    for id in queued.iter().copied() {
        let store = Arc::clone(&state.store);
        let handle = app.clone();
        std::thread::spawn(move || {
            let state = AppState { store };
            let payload = match sync_contacts_for(&state, id) {
                Ok(report) => ContactSyncEvent {
                    account_id: Some(id),
                    address_books: report.address_books,
                    contacts: report.contacts,
                    error: None,
                },
                Err(error) => ContactSyncEvent {
                    account_id: Some(id),
                    address_books: 0,
                    contacts: 0,
                    error: Some(error),
                },
            };
            let _ = handle.emit(CONTACTS_EVENT, payload);
        });
    }
    Ok(queued)
}

/// Sign in to a provider in the user's browser, then keep the tokens in the OS keyring.
///
/// The app owns the browser step and a loopback redirect on an ephemeral port; the result
/// arrives as `trpn://oauth`.
#[tauri::command]
fn start_oauth(
    input: OAuthStartInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let provider = trpn_transport::oauth::provider(&input.provider)
        .ok_or_else(|| format!("{} does not use OAuth2 sign-in", input.provider))?;
    let email = input.email.trim().to_string();
    if !email.contains('@') {
        return Err("enter the address you are signing in with".to_string());
    }
    let client_id = oauth_client_id(state.inner(), &input.provider)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(err)?;
    let port = listener.local_addr().map_err(err)?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/");
    let pkce = trpn_transport::oauth::Pkce::generate().map_err(err)?;
    let expected_state = trpn_transport::oauth::random_state().map_err(err)?;
    let url = trpn_transport::oauth::authorization_url(
        provider,
        &client_id,
        &redirect_uri,
        &expected_state,
        &pkce.challenge,
    );
    open_in_browser(&url)?;

    let store = Arc::clone(&state.store);
    let handle = app.clone();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<(i64, String), String> {
            let code = await_redirect(&listener, &expected_state)?;
            let tokens = trpn_transport::oauth::exchange_code(
                provider,
                &client_id,
                &code,
                &pkce.verifier,
                &redirect_uri,
            )
            .map_err(err)?;
            let state = AppState { store };
            let account = ensure_oauth_account(
                &state,
                &input.provider,
                &email,
                input.display_name.as_deref(),
                input.account_id,
            )?;
            store_tokens(account.id, &tokens)?;
            Ok((account.id, account.email))
        })();
        let payload = match outcome {
            Ok((account_id, email)) => OAuthEvent {
                account_id: Some(account_id),
                provider: input.provider.clone(),
                email: Some(email),
                error: None,
            },
            Err(error) => OAuthEvent {
                account_id: None,
                provider: input.provider.clone(),
                email: None,
                error: Some(error),
            },
        };
        let _ = handle.emit(OAUTH_EVENT, payload);
    });
    Ok(())
}

/// True when an account has an OAuth sign-in stored in the keyring.
#[tauri::command]
fn oauth_status(account_id: i64) -> Result<bool, String> {
    Ok(stored_tokens(account_id)?.is_some())
}

/// Forget an account's OAuth sign-in.
#[tauri::command]
fn clear_oauth(account_id: i64) -> Result<(), String> {
    clear_tokens(account_id)
}

#[tauri::command]
fn thread_messages(
    thread_id: i64,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    store.thread_messages(thread_id, 200).map_err(err)
}

// ---- rules ----

#[tauri::command]
fn list_rules(state: State<'_, AppState>) -> Result<Vec<Rule>, String> {
    let store = state.store.lock().map_err(err)?;
    store.rules().map_err(err)
}

#[tauri::command]
fn save_rule(rule: RuleInput, state: State<'_, AppState>) -> Result<Rule, String> {
    let store = state.store.lock().map_err(err)?;
    store.save_rule(&rule).map_err(err)
}

#[tauri::command]
fn delete_rule(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_rule(id).map_err(err)
}

/// Run every enabled rule over the cached mailbox; returns how many messages matched.
#[tauri::command]
fn run_rules(state: State<'_, AppState>) -> Result<usize, String> {
    let store = state.store.lock().map_err(err)?;
    let mut matched = 0;
    for id in store.all_message_ids().map_err(err)? {
        if store.apply_rules(id).map_err(err)? {
            matched += 1;
        }
    }
    Ok(matched)
}

// ---- contacts & signatures ----

#[tauri::command]
fn list_contacts(state: State<'_, AppState>) -> Result<Vec<Contact>, String> {
    let store = state.store.lock().map_err(err)?;
    store.contacts().map_err(err)
}

#[tauri::command]
fn search_contacts(query: String, state: State<'_, AppState>) -> Result<Vec<Contact>, String> {
    let store = state.store.lock().map_err(err)?;
    store.search_contacts(&query).map_err(err)
}

/// Save a contact locally, then mirror it into its address book when it belongs to one.
#[tauri::command]
fn save_contact(
    contact: ContactInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Contact, String> {
    let (saved, account_id) = {
        let store = state.store.lock().map_err(err)?;
        let saved = store.save_contact(&contact).map_err(err)?;
        let account_id = store
            .stored_contact(saved.id)
            .map_err(err)?
            .and_then(|stored| stored.account_id);
        (saved, account_id)
    };
    if let Some(account_id) = account_id {
        spawn_contacts_write(
            state.inner(),
            &app,
            account_id,
            ContactWrite::Push(saved.id),
        );
    }
    Ok(saved)
}

#[tauri::command]
fn delete_contact(id: i64, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let stored = {
        let store = state.store.lock().map_err(err)?;
        let stored = store.stored_contact(id).map_err(err)?;
        store.delete_contact(id).map_err(err)?;
        stored
    };
    if let Some(stored) = stored {
        if let (Some(account_id), Some(href)) = (stored.account_id, stored.href) {
            spawn_contacts_write(
                state.inner(),
                &app,
                account_id,
                ContactWrite::Delete {
                    href,
                    etag: stored.etag,
                },
            );
        }
    }
    Ok(())
}

/// Addresses for the composer's autocomplete: saved contacts plus frequent correspondents.
#[tauri::command]
fn address_book(state: State<'_, AppState>) -> Result<Vec<Contact>, String> {
    let store = state.store.lock().map_err(err)?;
    store.address_book(300).map_err(err)
}

#[tauri::command]
fn list_signatures(state: State<'_, AppState>) -> Result<Vec<Signature>, String> {
    let store = state.store.lock().map_err(err)?;
    store.signatures().map_err(err)
}

#[tauri::command]
fn save_signature(
    signature: SignatureInput,
    state: State<'_, AppState>,
) -> Result<Signature, String> {
    let store = state.store.lock().map_err(err)?;
    store.save_signature(&signature).map_err(err)
}

#[tauri::command]
fn delete_signature(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_signature(id).map_err(err)
}

// ---- settings & outbox ----

#[tauri::command]
fn get_setting(key: String, state: State<'_, AppState>) -> Result<Option<String>, String> {
    let store = state.store.lock().map_err(err)?;
    store.setting(&key).map_err(err)
}

#[tauri::command]
fn set_setting(key: String, value: String, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.set_setting(&key, &value).map_err(err)
}

#[tauri::command]
fn pending_outbox(state: State<'_, AppState>) -> Result<i64, String> {
    let store = state.store.lock().map_err(err)?;
    store.pending_outbox().map_err(err)
}

/// Attempt every queued message whose backoff has elapsed, right now.
#[tauri::command]
fn flush_outbox_now(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    flush_outbox(state.inner(), &app);
    Ok(())
}

/// Download one attachment and write it to disk; the path arrives as `trpn://attachment`.
#[tauri::command]
fn save_attachment(
    input: AttachmentInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let directory = match input.directory {
        Some(directory) => std::path::PathBuf::from(directory),
        None => app.path().app_data_dir().map_err(err)?.join("attachments"),
    };
    let job = {
        let store = state.store.lock().map_err(err)?;
        let meta = store
            .attachment_meta(input.id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown attachment {}", input.id))?;
        let owner = store
            .attachment_owner(input.id)
            .map_err(err)?
            .ok_or_else(|| format!("attachment {} has no message", input.id))?;
        let summary = store
            .message_summary(owner)
            .map_err(err)?
            .ok_or_else(|| format!("unknown message {owner}"))?;
        let account = store
            .account(summary.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", summary.account_id))?;
        let mailbox = store.folder_imap_name(summary.folder_id).map_err(err)?;
        let uid = store.message_uid_value(owner).map_err(err)?;
        (input.id, meta, account, mailbox, uid)
    };
    let store = Arc::clone(&state.store);

    std::thread::spawn(move || {
        let (id, meta, account, mailbox, uid) = job;
        let outcome = (|| -> Result<String, String> {
            if let Some(existing) = {
                let store = store.lock().map_err(err)?;
                store.attachment_blob(id).map_err(err)?
            } {
                return Ok(existing);
            }
            let mailbox = mailbox.ok_or_else(|| "this message has no server folder".to_string())?;
            let uid = uid.ok_or_else(|| "this message has no server UID".to_string())?;
            let state = AppState {
                store: Arc::clone(&store),
            };
            let secret = account_secret(&state, &account)?
                .ok_or_else(|| format!("no sign-in stored for {}", account.email))?;
            let raw =
                trpn_transport::fetch_raw(&account, secret.credential(), &mailbox, uid as u32)
                    .map_err(err)?;
            let (_, bytes) =
                trpn_transport::extract_attachment(&raw, &meta.filename).ok_or_else(|| {
                    format!("{} is no longer attached to this message", meta.filename)
                })?;
            let path = attachment_path(&directory, &meta.filename)?;
            std::fs::write(&path, &bytes).map_err(err)?;
            {
                let store = store.lock().map_err(err)?;
                store
                    .set_attachment_blob(id, &path.to_string_lossy())
                    .map_err(err)?;
            }
            Ok(path.to_string_lossy().to_string())
        })();
        let payload = match outcome {
            Ok(path) => AttachmentEvent {
                id,
                path: Some(path),
                error: None,
            },
            Err(error) => AttachmentEvent {
                id,
                path: None,
                error: Some(error),
            },
        };
        let _ = app.emit(ATTACHMENT_EVENT, payload);
    });
    Ok(())
}

/// Target file for a downloaded attachment; the filename never escapes the folder.
fn attachment_path(
    directory: &std::path::Path,
    filename: &str,
) -> Result<std::path::PathBuf, String> {
    let leaf = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment")
        .trim();
    let leaf = if leaf.is_empty() || leaf == "." || leaf == ".." {
        "attachment"
    } else {
        leaf
    };
    std::fs::create_dir_all(directory).map_err(err)?;
    Ok(directory.join(leaf))
}

/// Show one desktop notification, ignoring a desktop that has none.
fn notify(summary: &str, body: &str) {
    let _ = notify_rust::Notification::new()
        .summary(summary)
        .body(body)
        .appname("trpn.mail")
        .show();
}

fn notifications_enabled(state: &AppState) -> bool {
    read_setting(state, SETTING_NOTIFICATIONS)
        .map(|value| value != "0")
        .unwrap_or(true)
}

/// System tray: show the window, sync, or quit.
fn build_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;

    let show = MenuItem::with_id(app, "show", "Show trpn.mail", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", "Sync now", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &sync, &quit])?;

    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("trpn.mail")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "sync" => {
                let state = app.state::<AppState>();
                let _ = start_sync_for(state.inner(), app, None);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    Ok(())
}

/// Fetch one account into the store with its stored credential.
fn sync_now(state: &AppState, account: &Account) -> Result<trpn_transport::SyncReport, String> {
    let secret = account_secret(state, account)?
        .ok_or_else(|| format!("no sign-in stored for {}", account.email))?;
    let lock = account_lock(account.id)?;
    let _syncing = lock.lock().map_err(err)?;
    let store = background_store(&state.store)?;
    let outcome = match account.kind {
        trpn_core::AccountKind::Jmap => {
            trpn_transport::sync_jmap_account(&store, account, secret.credential())
        }
        trpn_core::AccountKind::ProtonApi => {
            let (program, session) = proton_paths_for(state)?;
            let password = stored_password(account.id)?;
            let mailbox = stored_mailbox_password(account.id)?;
            let connection = trpn_transport::ProtonConnection {
                program: &program,
                state: &session,
                password: password.as_deref(),
                mailbox_password: mailbox.as_deref(),
            };
            trpn_transport::sync_proton_account(&store, account, &connection)
        }
        _ => trpn_transport::sync_account(&store, account, secret.credential()),
    };
    match outcome {
        Ok(report) => {
            if report.fetched > 0 {
                run_hook(
                    state,
                    "newMail",
                    &serde_json::json!({
                        "accountId": account.id,
                        "email": account.email,
                        "fetched": report.fetched,
                        "folders": report.folders,
                    }),
                );
            }
            Ok(report)
        }
        Err(error) => {
            run_hook(
                state,
                "syncError",
                &serde_json::json!({
                    "accountId": account.id,
                    "email": account.email,
                    "error": error.to_string(),
                }),
            );
            Err(err(error))
        }
    }
}

/// Announce events whose reminder is due, once each.
fn spawn_reminder_worker(store: Arc<Mutex<Store>>) {
    std::thread::spawn(move || {
        let mut announced: std::collections::HashSet<i64> = std::collections::HashSet::new();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(REMINDER_TICK_SECONDS));
            let now = now_ts();
            let state = AppState {
                store: Arc::clone(&store),
            };
            let events = match state.store.lock() {
                Ok(store) => store.events_between(now, now + 3_600).unwrap_or_default(),
                Err(_) => continue,
            };
            if !notifications_enabled(&state) {
                continue;
            }
            for event in events.iter() {
                let Some(minutes) = event.reminder_minutes.filter(|minutes| *minutes > 0) else {
                    continue;
                };
                if event.starts_at - minutes * 60 > now || announced.contains(&event.id) {
                    continue;
                }
                announced.insert(event.id);
                let body = match event.location.as_deref() {
                    Some(location) if !location.is_empty() => location.to_string(),
                    _ => format!("Starts in {minutes} minutes"),
                };
                notify(&event.summary, &body);
            }
            // Forget events that have already started so the set stays small.
            announced.retain(|id| events.iter().any(|event| event.id == *id));
        }
    });
}

/// Watch every IMAP account on IDLE and sync the moment the server reports new mail.
///
/// One watcher thread per account; the set of watched accounts is shared so a finished watcher
/// can be replaced on the next tick.
fn spawn_idle_supervisor(app: AppHandle, store: Arc<Mutex<Store>>) {
    let watching: Arc<Mutex<std::collections::HashSet<i64>>> =
        Arc::new(Mutex::new(std::collections::HashSet::new()));
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(IDLE_TICK_SECONDS));
        let state = AppState {
            store: Arc::clone(&store),
        };
        let enabled = read_setting(&state, SETTING_IDLE_PUSH)
            .map(|value| value != "0")
            .unwrap_or(true);
        if !enabled {
            continue;
        }
        let accounts = match state.store.lock() {
            Ok(store) => store.accounts().unwrap_or_default(),
            Err(_) => continue,
        };
        for account in accounts {
            if account.imap_host.is_none() || account.kind == trpn_core::AccountKind::ProtonApi {
                continue;
            }
            let already_watching = match watching.lock() {
                Ok(mut set) => !set.insert(account.id),
                Err(_) => true,
            };
            if already_watching {
                continue;
            }
            let store = Arc::clone(&store);
            let handle = app.clone();
            let watching = Arc::clone(&watching);
            std::thread::spawn(move || {
                let state = AppState {
                    store: Arc::clone(&store),
                };
                if let Ok(Some(secret)) = account_secret(&state, &account) {
                    let changed = trpn_transport::wait_for_mail(
                        &account,
                        secret.credential(),
                        "INBOX",
                        std::time::Duration::from_secs(IDLE_WAIT_SECONDS),
                    )
                    .unwrap_or(false);
                    if changed {
                        match sync_now(&state, &account) {
                            Ok(report) => {
                                if report.fetched > 0 && notifications_enabled(&state) {
                                    let plural = if report.fetched == 1 { "" } else { "s" };
                                    notify(
                                        &format!("New mail in {}", account.email),
                                        &format!("{} new message{plural}", report.fetched),
                                    );
                                }
                                let _ = handle.emit(
                                    SYNC_EVENT,
                                    SyncEvent {
                                        account_id: account.id,
                                        report: Some(report),
                                        error: None,
                                    },
                                );
                            }
                            Err(error) => {
                                let _ = handle.emit(
                                    SYNC_EVENT,
                                    SyncEvent {
                                        account_id: account.id,
                                        report: None,
                                        error: Some(error),
                                    },
                                );
                            }
                        }
                    }
                }
                if let Ok(mut set) = watching.lock() {
                    set.remove(&account.id);
                }
            });
        }
    });
}

/// Import an mbox archive or a single `.eml` message into a folder of an account.
#[tauri::command(async)]
fn import_mail(
    request: tauri::ipc::Request<'_>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    // The file travels as the raw request body, because mail is not always valid UTF-8.
    let tauri::ipc::InvokeBody::Raw(content) = request.body() else {
        return Err("the import carried no file".to_string());
    };
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| format!("the import is missing {name}"))
    };
    let account_id: i64 = header("account-id")?.parse().map_err(err)?;
    let role = FolderRole::from_db(header("folder-role")?);
    let store = background_store(&state.store)?;
    let account = store
        .account(account_id)
        .map_err(err)?
        .ok_or_else(|| format!("unknown account {account_id}"))?;
    let folder = match store.folder_by_role(account_id, &role).map_err(err)? {
        Some(folder) => folder,
        None => store
            .add_folder(account_id, role_label(&role), &role)
            .map_err(err)?,
    };
    let report =
        trpn_transport::import_messages(&store, &account, folder.id, content).map_err(err)?;
    Ok(report.imported)
}

/// Outbox retries and scheduled syncs, off the UI thread.
fn spawn_background_worker(app: AppHandle, store: Arc<Mutex<Store>>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(WORKER_TICK_SECONDS));
        let state = AppState {
            store: Arc::clone(&store),
        };
        flush_outbox(&state, &app);
        scheduled_sync(&state, &app);
    });
}

/// Deliver queued messages whose backoff has elapsed.
fn flush_outbox(state: &AppState, app: &AppHandle) {
    let due = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        store.due_outbox(now_ts(), OUTBOX_BATCH).unwrap_or_default()
    };
    for item in due {
        let outcome = (|| -> Result<(), String> {
            let account = {
                let store = state.store.lock().map_err(err)?;
                store
                    .account(item.account_id)
                    .map_err(err)?
                    .ok_or_else(|| format!("unknown account {}", item.account_id))?
            };
            let secret = account_secret(state, &account)?
                .ok_or_else(|| format!("no sign-in stored for {}", account.email))?;
            match account.kind {
                trpn_core::AccountKind::Jmap => {
                    let parsed = trpn_transport::parse_message(&item.raw_mime, &[])
                        .ok_or_else(|| "the queued message could not be read".to_string())?;
                    let outgoing = trpn_transport::OutgoingMessage {
                        from_name: &account.display_name,
                        to: &parsed.to,
                        cc: &parsed.cc,
                        subject: &parsed.subject,
                        body: &parsed.body_text,
                    };
                    trpn_transport::jmap_send(&account, secret.credential(), &outgoing)
                        .map_err(err)?;
                }
                _ => {
                    trpn_transport::send_raw_message(&account, secret.credential(), &item.raw_mime)
                        .map_err(err)?;
                }
            }
            if account.imap_host.is_some() {
                let mailbox = {
                    let store = state.store.lock().map_err(err)?;
                    sent_mailbox(&store, account.id)?
                };
                if let Some(mailbox) = mailbox {
                    let _ = trpn_transport::append_message(
                        &account,
                        secret.credential(),
                        &mailbox,
                        &item.raw_mime,
                    );
                }
            }
            Ok(())
        })();

        let pending = {
            let Ok(store) = state.store.lock() else {
                return;
            };
            match &outcome {
                Ok(()) => {
                    let _ = store.record_outbox_attempt(item.id, None, 0);
                }
                Err(error) => {
                    let retry_at = now_ts() + outbox_backoff(item.attempts + 1);
                    let _ = store.record_outbox_attempt(item.id, Some(error), retry_at);
                }
            }
            store.pending_outbox().unwrap_or(0)
        };
        let _ = app.emit(
            OUTBOX_EVENT,
            OutboxEvent {
                id: item.id,
                error: outcome.err(),
                pending,
            },
        );
    }
}

/// Start a sync pass once the configured interval has elapsed since the last one.
fn scheduled_sync(state: &AppState, app: &AppHandle) {
    let now = now_ts();
    let default_minutes = read_setting(state, SETTING_SYNC_INTERVAL)
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(SETTING_SYNC_INTERVAL_DEFAULT_MINUTES);
    let legacy_last = read_setting(state, SETTING_LAST_SYNC)
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(0);
    let accounts = match state.store.lock() {
        Ok(store) => store.accounts().unwrap_or_default(),
        Err(_) => return,
    };

    let mut started = false;
    for account in accounts {
        let minutes = match read_setting(
            state,
            &format!("{SETTING_SYNC_INTERVAL_ACCOUNT}{}", account.id),
        )
        .and_then(|raw| raw.parse::<i64>().ok())
        {
            Some(minutes) => minutes,
            None => default_minutes,
        };
        if minutes <= 0 {
            continue;
        }
        let last_run = read_setting(state, &format!("{SETTING_LAST_SYNC_ACCOUNT}{}", account.id))
            .and_then(|raw| raw.parse::<i64>().ok())
            .unwrap_or(legacy_last);
        if now - last_run < minutes * 60 {
            continue;
        }
        if let Ok(store) = state.store.lock() {
            let _ = store.set_setting(
                &format!("{SETTING_LAST_SYNC_ACCOUNT}{}", account.id),
                &now.to_string(),
            );
        }
        spawn_account_sync(state, app, account);
        started = true;
    }

    if started {
        let _ = start_calendar_sync_all(state, app);
    }
}

/// Refresh every connected calendar from the background worker.
fn start_calendar_sync_all(state: &AppState, app: &AppHandle) -> Result<Vec<i64>, String> {
    let account_ids: Vec<i64> = {
        let store = state.store.lock().map_err(err)?;
        store
            .calendar_sources()
            .map_err(err)?
            .into_iter()
            .filter_map(|calendar| calendar.account_id)
            .collect()
    };
    let mut queued = account_ids;
    queued.sort_unstable();
    queued.dedup();
    for id in queued.iter().copied() {
        let store = Arc::clone(&state.store);
        let handle = app.clone();
        std::thread::spawn(move || {
            let state = AppState { store };
            if let Ok(report) = sync_calendars_for(&state, id) {
                let _ = handle.emit(
                    CALENDAR_EVENT,
                    CalendarSyncEvent {
                        account_id: Some(id),
                        calendars: report.calendars,
                        events: report.events,
                        error: None,
                    },
                );
            }
        });
    }
    Ok(queued)
}

/// A folder change to mirror on the server.
enum FolderChange {
    Create(String),
    Rename { from: String, to: String },
    Delete { name: String },
}

/// Push a folder change in the background; the local change stands either way.
fn push_folder_change(state: &AppState, app: &AppHandle, account: Account, change: FolderChange) {
    if account.kind == trpn_core::AccountKind::ProtonApi {
        return;
    }
    let state = AppState {
        store: Arc::clone(&state.store),
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let Ok(Some(secret)) = account_secret(&state, &account) else {
            return;
        };
        let outcome = match &change {
            FolderChange::Create(name) => {
                trpn_transport::create_mailbox(&account, secret.credential(), name)
            }
            FolderChange::Rename { from, to } => {
                trpn_transport::rename_mailbox(&account, secret.credential(), from, to)
            }
            FolderChange::Delete { name } => {
                trpn_transport::delete_mailbox(&account, secret.credential(), name)
            }
        };
        if let Err(error) = outcome {
            let _ = app.emit(
                SYNC_EVENT,
                SyncEvent {
                    account_id: account.id,
                    report: None,
                    error: Some(error.to_string()),
                },
            );
        }
    });
}

#[tauri::command]
fn create_folder(
    account_id: i64,
    name: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Folder, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("a folder needs a name".to_string());
    }
    let (folder, account) = {
        let store = state.store.lock().map_err(err)?;
        let account = store
            .account(account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {account_id}"))?;
        let folder = store
            .add_folder(account_id, &name, &FolderRole::Custom)
            .map_err(err)?;
        store.set_folder_imap_name(folder.id, &name).map_err(err)?;
        (folder, account)
    };
    push_folder_change(state.inner(), &app, account, FolderChange::Create(name));
    Ok(folder)
}

#[tauri::command]
fn rename_folder(
    folder_id: i64,
    name: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("a folder needs a name".to_string());
    }
    let (account, server_name) = {
        let store = state.store.lock().map_err(err)?;
        let folder = store
            .folder(folder_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown folder {folder_id}"))?;
        let account = store
            .account(folder.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", folder.account_id))?;
        let server_name = store
            .folder_imap_name(folder_id)
            .map_err(err)?
            .unwrap_or_else(|| folder.name.clone());
        store.rename_folder(folder_id, &name).map_err(err)?;
        (account, server_name)
    };
    push_folder_change(
        state.inner(),
        &app,
        account,
        FolderChange::Rename {
            from: server_name,
            to: name,
        },
    );
    Ok(())
}

#[tauri::command]
fn delete_folder(folder_id: i64, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let (account, server_name) = {
        let store = state.store.lock().map_err(err)?;
        let folder = store
            .folder(folder_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown folder {folder_id}"))?;
        let account = store
            .account(folder.account_id)
            .map_err(err)?
            .ok_or_else(|| format!("unknown account {}", folder.account_id))?;
        let server_name = store
            .folder_imap_name(folder_id)
            .map_err(err)?
            .unwrap_or_else(|| folder.name.clone());
        store.delete_folder(folder_id).map_err(err)?;
        (account, server_name)
    };
    push_folder_change(
        state.inner(),
        &app,
        account,
        FolderChange::Delete { name: server_name },
    );
    Ok(())
}

#[tauri::command]
fn list_tags(state: State<'_, AppState>) -> Result<Vec<Tag>, String> {
    let store = state.store.lock().map_err(err)?;
    store.tags().map_err(err)
}

#[tauri::command]
fn save_tag(input: TagInput, state: State<'_, AppState>) -> Result<Tag, String> {
    let store = state.store.lock().map_err(err)?;
    store.save_tag(&input).map_err(err)
}

#[tauri::command]
fn delete_tag(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_tag(id).map_err(err)
}

#[tauri::command]
fn message_tags(id: i64, state: State<'_, AppState>) -> Result<Vec<Tag>, String> {
    let store = state.store.lock().map_err(err)?;
    store.message_tags(id).map_err(err)
}

#[tauri::command]
fn tags_for_messages(
    ids: Vec<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<TaggedMessage>, String> {
    let store = state.store.lock().map_err(err)?;
    store.tags_for_messages(&ids).map_err(err)
}

#[tauri::command]
fn messages_with_tag(
    tag_id: i64,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    store
        .messages_with_tag(tag_id, limit.unwrap_or(200))
        .map_err(err)
}

#[tauri::command]
fn set_message_tag(
    id: i64,
    tag_id: i64,
    on: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let tag = {
        let store = state.store.lock().map_err(err)?;
        store.set_message_tag(id, tag_id, on).map_err(err)?;
        store.tag(tag_id).map_err(err)?
    };
    // A JMAP account carries the tag as a custom keyword; other servers keep tags local.
    if let Some(tag) = tag {
        let jmap = server_id_target(state.inner(), id)
            .filter(|(account, _)| account.kind == trpn_core::AccountKind::Jmap);
        if let Some((account, email_id)) = jmap {
            let state = AppState {
                store: Arc::clone(&state.store),
            };
            std::thread::spawn(move || {
                let Ok(Some(secret)) = account_secret(&state, &account) else {
                    return;
                };
                let keyword = trpn_transport::tag_keyword(&tag.name);
                let _ = trpn_transport::jmap_set_tag_keyword(
                    &account,
                    secret.credential(),
                    &email_id,
                    &keyword,
                    on,
                );
            });
        }
    }
    Ok(())
}

/// The Proton sidecar binary and the file holding its session.
fn proton_paths(app: &AppHandle) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let program = trpn_transport::proton_sidecar::locate().ok_or_else(|| {
        format!(
            "the Proton helper ({}) is not installed next to the app; set {} to its path",
            trpn_transport::proton_sidecar::SIDECAR_NAME,
            trpn_transport::proton_sidecar::SIDECAR_ENV
        )
    })?;
    let dir = app.path().app_data_dir().map_err(err)?;
    std::fs::create_dir_all(&dir).map_err(err)?;
    Ok((program, dir.join("proton.json")))
}

/// Where the database lives: `TRPN_DATA_DIR` when set, `data` beside the executable when a
/// `portable.txt` marker sits there, else the platform's app-data directory.
fn data_dir(app: &tauri::App) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    if let Some(dir) = std::env::var_os("TRPN_DATA_DIR").filter(|value| !value.is_empty()) {
        return Ok(std::path::PathBuf::from(dir));
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
        .filter(|dir| dir.join("portable.txt").is_file());
    if let Some(dir) = beside_exe {
        return Ok(dir.join("data"));
    }
    Ok(app.path().app_data_dir()?)
}

fn read_setting(state: &AppState, key: &str) -> Option<String> {
    let store = state.store.lock().ok()?;
    store.setting(key).ok().flatten()
}

/// Run the command the user attached to an event, when there is one.
///
/// The payload arrives as JSON on standard input and in `TRPN_PAYLOAD`, the event name in
/// `TRPN_EVENT`. Output is discarded and a command that fails is ignored, because a hook must
/// never hold up the work that triggered it.
fn run_hook(state: &AppState, event: &str, payload: &serde_json::Value) {
    let Some(command) = read_setting(state, &format!("{SETTING_HOOK_PREFIX}{event}"))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    else {
        return;
    };
    let payload = payload.to_string();
    let event = event.to_string();
    std::thread::spawn(move || {
        let Ok(mut child) = std::process::Command::new("sh")
            .arg("-c")
            .arg(&command)
            .env("TRPN_EVENT", &event)
            .env("TRPN_PAYLOAD", &payload)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(payload.as_bytes());
        }
        let _ = child.wait();
    });
}

pub fn run() {
    tauri::Builder::default()
        // Updates are only offered when a signed release exists and the config carries a key;
        // without one the check reports that clearly instead of failing silently.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let dir = data_dir(app)?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("trpn.db"))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            let store = Arc::new(Mutex::new(store));
            app.manage(AppState {
                store: Arc::clone(&store),
            });
            build_tray(app)?;
            spawn_background_worker(app.handle().clone(), Arc::clone(&store));
            spawn_idle_supervisor(app.handle().clone(), Arc::clone(&store));
            spawn_reminder_worker(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_providers,
            list_accounts,
            add_account,
            delete_account,
            set_account_password,
            clear_account_password,
            account_password_state,
            start_sync,
            start_backfill,
            start_send,
            start_check,
            list_folders,
            list_messages,
            unified_folders,
            unified_messages,
            get_message,
            save_draft,
            delete_message,
            move_message,
            search_messages,
            set_read,
            set_starred,
            list_notes,
            save_note,
            delete_note,
            list_calendars,
            list_events,
            thread_messages,
            list_rules,
            save_rule,
            delete_rule,
            run_rules,
            list_contacts,
            search_contacts,
            save_contact,
            delete_contact,
            address_book,
            start_oauth,
            oauth_status,
            clear_oauth,
            import_mail,
            list_calendar_sources,
            remove_calendar,
            connect_calendar,
            disconnect_calendar,
            start_calendar_sync,
            open_proton_signin,
            open_proton_challenge,
            list_tags,
            save_tag,
            delete_tag,
            message_tags,
            tags_for_messages,
            messages_with_tag,
            set_message_tag,
            create_folder,
            rename_folder,
            delete_folder,
            list_address_books,
            connect_contacts,
            disconnect_contacts,
            start_contacts_sync,
            events_between,
            save_event,
            delete_event,
            message_invite,
            import_invite,
            list_signatures,
            save_signature,
            delete_signature,
            get_setting,
            set_setting,
            pending_outbox,
            flush_outbox_now,
            save_attachment
        ])
        .run(tauri::generate_context!())
        .expect("error while running trpn.mail");
}
