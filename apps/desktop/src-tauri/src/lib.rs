use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use trpn_core::{
    provider_by_id, provider_presets, Account, AppInfo, CalendarEvent, CalendarInfo, DraftInput,
    Folder, FolderRole, MessageBody, MessageSummary, Note, NoteInput, ProviderPreset,
};
use trpn_store::Store;

const KEYRING_SERVICE: &str = "mail.trpn.desktop";

const SYNC_EVENT: &str = "trpn://sync";
const SEND_EVENT: &str = "trpn://send";
const CHECK_EVENT: &str = "trpn://check";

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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckEvent {
    mailboxes: Option<usize>,
    error: Option<String>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn keyring_entry(account_id: i64) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("account-{account_id}")).map_err(err)
}

fn stored_password(account_id: i64) -> Result<Option<String>, String> {
    match keyring_entry(account_id)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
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
        account.has_password = stored_password(account.id)?.is_some();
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
        .map_err(err)
}

#[tauri::command]
fn clear_account_password(account_id: i64) -> Result<(), String> {
    match keyring_entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err.to_string()),
    }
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
    account.has_password = stored_password(account.id)?.is_some();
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

/// Best-effort push of a flag change to the server that owns the message.
fn push_flags(state: &AppState, message_id: i64, seen: bool, flagged: bool) {
    let target = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        let resolved = (|| -> Result<Option<(Account, String, u32)>, String> {
            let Some(summary) = store.message_summary(message_id).map_err(err)? else {
                return Ok(None);
            };
            let Some(account) = store.account(summary.account_id).map_err(err)? else {
                return Ok(None);
            };
            if account.imap_host.is_none() {
                return Ok(None);
            }
            let Some(mailbox) = store.folder_imap_name(summary.folder_id).map_err(err)? else {
                return Ok(None);
            };
            let Some(uid) = store.message_uid_value(message_id).map_err(err)? else {
                return Ok(None);
            };
            if uid <= 0 {
                return Ok(None);
            }
            Ok(Some((account, mailbox, uid as u32)))
        })();
        match resolved {
            Ok(target) => target,
            Err(_) => None,
        }
    };

    let Some((account, mailbox, uid)) = target else {
        return;
    };
    std::thread::spawn(move || {
        let Ok(Some(password)) = stored_password(account.id) else {
            return;
        };
        let _ = trpn_transport::set_flags(&account, &password, &mailbox, uid, seen, flagged);
    });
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
    let store = state.store.lock().map_err(err)?;
    store.delete_message(id).map_err(err)
}

#[tauri::command]
fn move_message(id: i64, role: String, state: State<'_, AppState>) -> Result<(), String> {
    let role = FolderRole::from_db(&role);
    let store = state.store.lock().map_err(err)?;
    store.move_message(id, &role).map_err(err)
}

/// Fetch mail for one account (or every account when `account_id` is `None`) on a worker thread.
/// Progress arrives as `trpn://sync` events so the UI never blocks.
#[tauri::command]
fn start_sync(
    account_id: Option<i64>,
    app: AppHandle,
    state: State<'_, AppState>,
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
        let store = Arc::clone(&state.store);
        let app = app.clone();
        std::thread::spawn(move || {
            let outcome = (|| -> Result<trpn_transport::SyncReport, String> {
                let password = stored_password(account.id)?
                    .ok_or_else(|| format!("no password stored for {}", account.email))?;
                let store = store.lock().map_err(err)?;
                trpn_transport::sync_account(&store, &account, &password).map_err(err)
            })();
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
    Ok(queued)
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
        let outcome = (|| -> Result<(), String> {
            let password = stored_password(account.id)?
                .ok_or_else(|| format!("no password stored for {}", account.email))?;
            let outgoing = trpn_transport::OutgoingMessage {
                from_name: &account.display_name,
                to: &input.to,
                cc: &input.cc,
                subject: &input.subject,
                body: &input.body,
            };
            trpn_transport::send_message(&account, &password, &outgoing).map_err(err)?;

            let store = store.lock().map_err(err)?;
            let copy = store
                .save_draft(&DraftInput {
                    id: input.draft_id,
                    account_id: account.id,
                    to: input.to.clone(),
                    cc: input.cc.clone(),
                    subject: input.subject.clone(),
                    body: input.body.clone(),
                })
                .map_err(err)?;
            store
                .move_message(copy.id, &FolderRole::Sent)
                .map_err(err)?;
            Ok(())
        })();

        let payload = SendEvent {
            draft_id: input.draft_id,
            error: outcome.err(),
        };
        let _ = app.emit(SEND_EVENT, payload);
    });

    Ok(())
}

/// Verify IMAP credentials on a worker thread; the result arrives as `trpn://check`.
#[tauri::command]
fn start_check(input: CheckInput, app: AppHandle) -> Result<(), String> {
    std::thread::spawn(move || {
        let outcome =
            trpn_transport::check_login(&input.host, input.port, &input.username, &input.password);
        let payload = match outcome {
            Ok(count) => CheckEvent {
                mailboxes: Some(count),
                error: None,
            },
            Err(error) => CheckEvent {
                mailboxes: None,
                error: Some(error.to_string()),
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

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("trpn.db"))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            app.manage(AppState {
                store: Arc::new(Mutex::new(store)),
            });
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
            list_events
        ])
        .run(tauri::generate_context!())
        .expect("error while running trpn.mail");
}
