use std::sync::Mutex;

use tauri::{Manager, State};
use trpn_core::{
    provider_by_id, provider_presets, Account, AppInfo, CalendarEvent, CalendarInfo, Folder,
    FolderRole, MessageBody, MessageSummary, Note, NoteInput, ProviderPreset, Wallet, WalletInput,
};
use trpn_store::Store;

struct AppState {
    store: Mutex<Store>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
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
    let store = state.store.lock().map_err(err)?;
    store.accounts().map_err(err)
}

#[tauri::command]
fn add_account(
    email: String,
    display_name: String,
    provider: String,
    state: State<'_, AppState>,
) -> Result<Account, String> {
    let preset =
        provider_by_id(&provider).ok_or_else(|| format!("unknown provider: {provider}"))?;
    let email = email.trim().to_string();
    if !email.contains('@') {
        return Err("enter a valid email address".to_string());
    }
    let store = state.store.lock().map_err(err)?;
    let account = store
        .add_account(&email, display_name.trim(), &preset.id, &preset.kind, None)
        .map_err(err)?;
    for (name, role) in [
        ("Inbox", FolderRole::Inbox),
        ("Sent", FolderRole::Sent),
        ("Drafts", FolderRole::Drafts),
        ("Trash", FolderRole::Trash),
    ] {
        store.add_folder(account.id, name, &role).map_err(err)?;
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
fn unified_messages(
    account_id: Option<i64>,
    sort: Option<String>,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<MessageSummary>, String> {
    let store = state.store.lock().map_err(err)?;
    let sort = sort.unwrap_or_else(|| "date".to_string());
    store
        .unified_messages(account_id, &sort, limit.unwrap_or(200))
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

#[tauri::command]
fn set_read(id: i64, read: bool, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.set_read(id, read).map_err(err)
}

#[tauri::command]
fn set_starred(id: i64, starred: bool, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.set_starred(id, starred).map_err(err)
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

#[tauri::command]
fn list_wallets(state: State<'_, AppState>) -> Result<Vec<Wallet>, String> {
    let store = state.store.lock().map_err(err)?;
    store.wallets().map_err(err)
}

#[tauri::command]
fn add_wallet(input: WalletInput, state: State<'_, AppState>) -> Result<Wallet, String> {
    let input = WalletInput {
        chain: input.chain.trim().to_lowercase(),
        address: input.address.trim().to_string(),
        label: input.label.trim().to_string(),
        notes: input.notes.trim().to_string(),
    };
    if input.chain.is_empty() || input.address.is_empty() {
        return Err("chain and address are required".to_string());
    }
    let store = state.store.lock().map_err(err)?;
    store.add_wallet(&input).map_err(err)
}

#[tauri::command]
fn delete_wallet(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(err)?;
    store.delete_wallet(id).map_err(err)
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = Store::open(dir.join("trpn.db"))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            app.manage(AppState {
                store: Mutex::new(store),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_providers,
            list_accounts,
            add_account,
            delete_account,
            list_folders,
            list_messages,
            unified_messages,
            get_message,
            search_messages,
            set_read,
            set_starred,
            list_notes,
            save_note,
            delete_note,
            list_calendars,
            list_events,
            list_wallets,
            add_wallet,
            delete_wallet
        ])
        .run(tauri::generate_context!())
        .expect("error while running trpn.mail");
}
