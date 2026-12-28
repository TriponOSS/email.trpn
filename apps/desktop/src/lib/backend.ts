import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  Account,
  AppInfo,
  CalendarEvent,
  CalendarInfo,
  DraftInput,
  Folder,
  FolderRole,
  MessageBody,
  MessageSummary,
  Note,
  NoteInput,
  MailSort,
  ProviderPreset
} from './types';
import { createBrowserBackend } from './browserBackend';

export interface AddAccountInput {
  email: string;
  displayName: string;
  provider: string;
  imapHost?: string | null;
  imapPort?: number | null;
  smtpHost?: string | null;
  smtpPort?: number | null;
  username?: string | null;
  password?: string | null;
}

export interface SyncReport {
  folders: number;
  fetched: number;
  skipped: number;
}

export interface SyncEvent {
  accountId: number;
  report: SyncReport | null;
  error: string | null;
}

export interface SendInput {
  accountId: number;
  draftId: number | null;
  to: string[];
  cc: string[];
  subject: string;
  body: string;
}

export interface SendResultEvent {
  draftId: number | null;
  error: string | null;
}

export interface CheckInput {
  host: string;
  port: number;
  username: string;
  password: string;
}

export interface CheckResultEvent {
  mailboxes: number | null;
  error: string | null;
}

const SYNC_EVENT = 'trpn://sync';
const SEND_EVENT = 'trpn://send';
const CHECK_EVENT = 'trpn://check';

export interface Backend {
  appInfo(): Promise<AppInfo>;
  listProviders(): Promise<ProviderPreset[]>;
  listAccounts(): Promise<Account[]>;
  addAccount(input: AddAccountInput): Promise<Account>;
  deleteAccount(id: number): Promise<void>;
  setAccountPassword(accountId: number, password: string): Promise<void>;
  clearAccountPassword(accountId: number): Promise<void>;
  accountPasswordState(accountId: number): Promise<boolean>;
  /** Fetch mail on a worker thread; progress arrives through `onSyncEvent`. */
  startSync(accountId: number | null): Promise<number[]>;
  /** Send a message on a worker thread; the outcome arrives through `onSendEvent`. */
  startSend(input: SendInput): Promise<void>;
  /** Verify IMAP credentials on a worker thread; the result arrives through `onCheckEvent`. */
  startCheck(input: CheckInput): Promise<void>;
  listFolders(accountId: number): Promise<Folder[]>;
  /** Folders from every account collapsed by role. */
  unifiedFolders(): Promise<Folder[]>;
  listMessages(folderId: number, sort: MailSort): Promise<MessageSummary[]>;
  /** Combined stream, optionally limited to one account and a set of folder roles. */
  unifiedMessages(
    accountId: number | null,
    roles: FolderRole[] | null,
    sort: MailSort
  ): Promise<MessageSummary[]>;
  getMessage(id: number): Promise<MessageBody | null>;
  /** Create or update a draft in the account's Drafts folder. */
  saveDraft(input: DraftInput): Promise<MessageSummary>;
  deleteMessage(id: number): Promise<void>;
  /** Move a message into the account folder with the given role. */
  moveMessage(id: number, role: FolderRole): Promise<void>;
  searchMessages(query: string, sort: MailSort): Promise<MessageSummary[]>;
  setRead(id: number, read: boolean): Promise<void>;
  setStarred(id: number, starred: boolean): Promise<void>;
  listNotes(): Promise<Note[]>;
  saveNote(note: NoteInput): Promise<Note>;
  deleteNote(id: number): Promise<void>;
  listCalendars(): Promise<CalendarInfo[]>;
  listEvents(): Promise<CalendarEvent[]>;
}

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** True when the UI runs in a plain browser without the Rust store behind it. */
export const browserPreview = !isTauri;

const tauriBackend: Backend = {
  appInfo: () => invoke<AppInfo>('app_info'),
  listProviders: () => invoke<ProviderPreset[]>('list_providers'),
  listAccounts: () => invoke<Account[]>('list_accounts'),
  addAccount: (input) => invoke<Account>('add_account', { ...input }),
  deleteAccount: (id) => invoke<void>('delete_account', { id }),
  setAccountPassword: (accountId, password) =>
    invoke<void>('set_account_password', { accountId, password }),
  clearAccountPassword: (accountId) => invoke<void>('clear_account_password', { accountId }),
  accountPasswordState: (accountId) => invoke<boolean>('account_password_state', { accountId }),
  startSync: (accountId) => invoke<number[]>('start_sync', { accountId }),
  startSend: (input) => invoke<void>('start_send', { input }),
  startCheck: (input) => invoke<void>('start_check', { input }),
  listFolders: (accountId) => invoke<Folder[]>('list_folders', { accountId }),
  unifiedFolders: () => invoke<Folder[]>('unified_folders'),
  listMessages: (folderId, sort) => invoke<MessageSummary[]>('list_messages', { folderId, sort }),
  unifiedMessages: (accountId, roles, sort) =>
    invoke<MessageSummary[]>('unified_messages', { accountId, roles, sort }),
  getMessage: (id) => invoke<MessageBody | null>('get_message', { id }),
  saveDraft: (input) => invoke<MessageSummary>('save_draft', { input }),
  deleteMessage: (id) => invoke<void>('delete_message', { id }),
  moveMessage: (id, role) => invoke<void>('move_message', { id, role }),
  searchMessages: (query, sort) => invoke<MessageSummary[]>('search_messages', { query, sort }),
  setRead: (id, read) => invoke<void>('set_read', { id, read }),
  setStarred: (id, starred) => invoke<void>('set_starred', { id, starred }),
  listNotes: () => invoke<Note[]>('list_notes'),
  saveNote: (note) => invoke<Note>('save_note', { note }),
  deleteNote: (id) => invoke<void>('delete_note', { id }),
  listCalendars: () => invoke<CalendarInfo[]>('list_calendars'),
  listEvents: () => invoke<CalendarEvent[]>('list_events')
};

export const backend: Backend = isTauri ? tauriBackend : createBrowserBackend();

/** Subscribe to sync progress. Resolves to an unsubscribe function; a no-op outside Tauri. */
export async function onSyncEvent(handler: (event: SyncEvent) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<SyncEvent>(SYNC_EVENT, (event) => handler(event.payload));
}

/** Subscribe to credential-check results. A no-op outside Tauri. */
export async function onCheckEvent(
  handler: (event: CheckResultEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<CheckResultEvent>(CHECK_EVENT, (event) => handler(event.payload));
}

/** Subscribe to send results. Resolves to an unsubscribe function; a no-op outside Tauri. */
export async function onSendEvent(
  handler: (event: SendResultEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<SendResultEvent>(SEND_EVENT, (event) => handler(event.payload));
}
