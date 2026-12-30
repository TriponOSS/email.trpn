import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  Account,
  AddressBookInfo,
  AppInfo,
  CalendarEvent,
  CalendarEventInput,
  CalendarInfo,
  CalendarSource,
  ConnectCalendarInput,
  ConnectContactsInput,
  Contact,
  ContactInput,
  ContactSyncEvent,
  DraftInput,
  Folder,
  FolderRole,
  MessageBody,
  MessageSummary,
  Note,
  NoteInput,
  MailSort,
  OAuthStartInput,
  ProviderPreset,
  Rule,
  RuleInput,
  Signature,
  SignatureInput,
  Tag,
  TagInput,
  TaggedMessage
} from './types';
import { createBrowserBackend } from './browserBackend';

/** Setting keys shared with the Rust side. */
export const SETTING_SYNC_INTERVAL = 'sync.intervalMinutes';
export const SETTING_SIGNATURE_ID = 'compose.signatureId';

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
  /** JMAP session address, for providers whose kind is `jmap`. */
  jmapUrl?: string | null;
  /** Proton only: the password that unlocks the keys, when it differs from the login one. */
  mailboxPassword?: string | null;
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

/** One step towards older mail in a folder. */
export interface BackfillEvent {
  folderId: number;
  added: number;
  done: boolean;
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
  /** Set for JMAP accounts, where the address is the session URL rather than a host. */
  jmapUrl?: string | null;
  /** Provider preset id, so the check knows which transport to use. */
  provider?: string | null;
  /** Proton only: the password that unlocks the keys, when it differs from the login one. */
  mailboxPassword?: string | null;
  /** Proton only: the answer to a check Proton asked for, so the sign-in can be retried. */
  humanVerification?: ProtonChallenge | null;
}

/** Proton's human-verification check, as the app shows it. */
export interface ProtonChallenge {
  token: string;
  url: string;
  methods: string[];
}

export interface CheckResultEvent {
  mailboxes: number | null;
  error: string | null;
  /** Set when Proton answered the sign-in with a check the person has to pass. */
  challenge?: ProtonChallenge | null;
}

export interface AttachmentEvent {
  id: number;
  path: string | null;
  error: string | null;
}

export interface OutboxEvent {
  id: number;
  error: string | null;
  pending: number;
}

export interface CalendarSyncEvent {
  accountId: number | null;
  calendars: number;
  events: number;
  error: string | null;
}

export interface OAuthSignInEvent {
  accountId: number | null;
  provider: string;
  email: string | null;
  error: string | null;
}

/** Setting key holding a provider's OAuth client ID, e.g. `oauth.google.clientId`. */
export function oauthClientSetting(provider: string): string {
  return `oauth.${provider}.clientId`;
}

const SYNC_EVENT = 'trpn://sync';
const BACKFILL_EVENT = 'trpn://backfill';
const SEND_EVENT = 'trpn://send';
const CHECK_EVENT = 'trpn://check';
const ATTACHMENT_EVENT = 'trpn://attachment';
const OUTBOX_EVENT = 'trpn://outbox';
const CALENDAR_EVENT = 'trpn://calendar';
const CONTACTS_EVENT = 'trpn://contacts';
const OAUTH_EVENT = 'trpn://oauth';
const PROTON_EVENT = 'trpn://proton';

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
  /** Fetch one more batch of older mail; progress arrives through `onBackfillEvent`. */
  startBackfill(folderId: number): Promise<void>;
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
  /** Every cached message of a conversation, oldest first. */
  threadMessages(threadId: number): Promise<MessageSummary[]>;
  listRules(): Promise<Rule[]>;
  saveRule(rule: RuleInput): Promise<Rule>;
  deleteRule(id: number): Promise<void>;
  /** Run every enabled rule over the cached mailbox; resolves with how many matched. */
  runRules(): Promise<number>;
  listContacts(): Promise<Contact[]>;
  searchContacts(query: string): Promise<Contact[]>;
  saveContact(contact: ContactInput): Promise<Contact>;
  deleteContact(id: number): Promise<void>;
  /** Saved contacts plus frequent correspondents, for composer autocomplete. */
  addressBook(): Promise<Contact[]>;
  listSignatures(): Promise<Signature[]>;
  saveSignature(signature: SignatureInput): Promise<Signature>;
  deleteSignature(id: number): Promise<void>;
  getSetting(key: string): Promise<string | null>;
  setSetting(key: string, value: string): Promise<void>;
  /** Messages still waiting for a delivery attempt. */
  pendingOutbox(): Promise<number>;
  /** Attempt queued sends now; the outcome arrives through `onOutboxEvent`. */
  flushOutbox(): Promise<void>;
  /** Download one attachment; the path arrives through `onAttachmentEvent`. */
  saveAttachment(id: number, directory?: string | null): Promise<void>;
  /** Calendars with their CalDAV connection details, when they have any. */
  listCalendarSources(): Promise<CalendarSource[]>;
  removeCalendar(id: number): Promise<void>;
  /** Connect an account to a CalDAV server; progress arrives through `onCalendarEvent`. */
  connectCalendar(input: ConnectCalendarInput): Promise<void>;
  disconnectCalendar(accountId: number): Promise<void>;
  /** Refresh one account's calendars, or every connected account. */
  startCalendarSync(accountId: number | null): Promise<number[]>;
  /** DAV address books connected for the accounts. */
  listAddressBooks(): Promise<AddressBookInfo[]>;
  /** Connect an account to a CardDAV server; progress arrives through `onContactsEvent`. */
  connectContacts(input: ConnectContactsInput): Promise<void>;
  disconnectContacts(accountId: number): Promise<void>;
  /** Refresh one account's contacts, or every connected account. */
  startContactsSync(accountId: number | null): Promise<number[]>;
  /** Events overlapping a window. */
  eventsBetween(start: number, end: number): Promise<CalendarEvent[]>;
  /** Save an event and mirror it to its collection when that collection is on a server. */
  saveEvent(input: CalendarEventInput): Promise<CalendarEvent>;
  deleteEvent(id: number): Promise<void>;
  /** The `text/calendar` invitation a message carries, when it has one. */
  messageInvite(messageId: number): Promise<string | null>;
  /** Add a message's invitation to a calendar. */
  importInvite(messageId: number, calendarId: number): Promise<CalendarEvent>;
  listTags(): Promise<Tag[]>;
  saveTag(input: TagInput): Promise<Tag>;
  deleteTag(id: number): Promise<void>;
  messageTags(id: number): Promise<Tag[]>;
  tagsForMessages(ids: number[]): Promise<TaggedMessage[]>;
  messagesWithTag(tagId: number, limit?: number | null): Promise<MessageSummary[]>;
  setMessageTag(id: number, tagId: number, on: boolean): Promise<void>;
  createFolder(accountId: number, name: string): Promise<Folder>;
  renameFolder(folderId: number, name: string): Promise<void>;
  deleteFolder(folderId: number): Promise<void>;
  /** Import an mbox archive or a single `.eml` message; resolves with how many were imported. */
  importMail(accountId: number, role: FolderRole, content: Uint8Array): Promise<number>;
  /** Open Proton's own sign-in page in a small window. */
  openProtonSignin(): Promise<void>;
  /** Show Proton's human-verification page; the answer arrives through `onProtonEvent`. */
  openProtonChallenge(url: string): Promise<void>;
  /** Open the provider's sign-in page; the result arrives through `onOAuthEvent`. */
  startOAuth(input: OAuthStartInput): Promise<void>;
  /** True when an account has an OAuth sign-in stored in the keyring. */
  oauthStatus(accountId: number): Promise<boolean>;
  /** Forget an account's OAuth sign-in. */
  clearOAuth(accountId: number): Promise<void>;
}

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** True when the UI runs in a plain browser without the Rust store behind it. */
export const browserPreview = !isTauri;

const tauriBackend: Backend = {
  appInfo: () => invoke<AppInfo>('app_info'),
  listProviders: () => invoke<ProviderPreset[]>('list_providers'),
  listAccounts: () => invoke<Account[]>('list_accounts'),
  addAccount: (input) => invoke<Account>('add_account', { input }),
  deleteAccount: (id) => invoke<void>('delete_account', { id }),
  setAccountPassword: (accountId, password) =>
    invoke<void>('set_account_password', { accountId, password }),
  clearAccountPassword: (accountId) => invoke<void>('clear_account_password', { accountId }),
  accountPasswordState: (accountId) => invoke<boolean>('account_password_state', { accountId }),
  startSync: (accountId) => invoke<number[]>('start_sync', { accountId }),
  startBackfill: (folderId) => invoke<void>('start_backfill', { folderId }),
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
  listEvents: () => invoke<CalendarEvent[]>('list_events'),
  threadMessages: (threadId) => invoke<MessageSummary[]>('thread_messages', { threadId }),
  listRules: () => invoke<Rule[]>('list_rules'),
  saveRule: (rule) => invoke<Rule>('save_rule', { rule }),
  deleteRule: (id) => invoke<void>('delete_rule', { id }),
  runRules: () => invoke<number>('run_rules'),
  listContacts: () => invoke<Contact[]>('list_contacts'),
  searchContacts: (query) => invoke<Contact[]>('search_contacts', { query }),
  saveContact: (contact) => invoke<Contact>('save_contact', { contact }),
  deleteContact: (id) => invoke<void>('delete_contact', { id }),
  addressBook: () => invoke<Contact[]>('address_book'),
  listSignatures: () => invoke<Signature[]>('list_signatures'),
  saveSignature: (signature) => invoke<Signature>('save_signature', { signature }),
  deleteSignature: (id) => invoke<void>('delete_signature', { id }),
  getSetting: (key) => invoke<string | null>('get_setting', { key }),
  setSetting: (key, value) => invoke<void>('set_setting', { key, value }),
  pendingOutbox: () => invoke<number>('pending_outbox'),
  flushOutbox: () => invoke<void>('flush_outbox_now'),
  saveAttachment: (id, directory) =>
    invoke<void>('save_attachment', { input: { id, directory: directory ?? null } }),
  listCalendarSources: () => invoke<CalendarSource[]>('list_calendar_sources'),
  removeCalendar: (id) => invoke<void>('remove_calendar', { id }),
  connectCalendar: (input) => invoke<void>('connect_calendar', { input }),
  disconnectCalendar: (accountId) => invoke<void>('disconnect_calendar', { accountId }),
  startCalendarSync: (accountId) => invoke<number[]>('start_calendar_sync', { accountId }),
  listAddressBooks: () => invoke<AddressBookInfo[]>('list_address_books'),
  connectContacts: (input) => invoke<void>('connect_contacts', { input }),
  disconnectContacts: (accountId) => invoke<void>('disconnect_contacts', { accountId }),
  startContactsSync: (accountId) => invoke<number[]>('start_contacts_sync', { accountId }),
  eventsBetween: (start, end) => invoke<CalendarEvent[]>('events_between', { start, end }),
  saveEvent: (input) => invoke<CalendarEvent>('save_event', { input }),
  deleteEvent: (id) => invoke<void>('delete_event', { id }),
  messageInvite: (messageId) => invoke<string | null>('message_invite', { id: messageId }),
  importInvite: (messageId, calendarId) =>
    invoke<CalendarEvent>('import_invite', { input: { messageId, calendarId } }),
  importMail: (accountId, role, content) =>
    invoke<number>('import_mail', content, {
      headers: { 'account-id': String(accountId), 'folder-role': role }
    }),
  listTags: () => invoke<Tag[]>('list_tags'),
  saveTag: (input) => invoke<Tag>('save_tag', { input }),
  deleteTag: (id) => invoke<void>('delete_tag', { id }),
  messageTags: (id) => invoke<Tag[]>('message_tags', { id }),
  tagsForMessages: (ids) => invoke<TaggedMessage[]>('tags_for_messages', { ids }),
  messagesWithTag: (tagId, limit = null) =>
    invoke<MessageSummary[]>('messages_with_tag', { tagId, limit }),
  setMessageTag: (id, tagId, on) => invoke<void>('set_message_tag', { id, tagId, on }),
  createFolder: (accountId, name) => invoke<Folder>('create_folder', { accountId, name }),
  renameFolder: (folderId, name) => invoke<void>('rename_folder', { folderId, name }),
  deleteFolder: (folderId) => invoke<void>('delete_folder', { folderId }),
  startOAuth: (input) => invoke<void>('start_oauth', { input }),
  openProtonSignin: () => invoke<void>('open_proton_signin'),
  openProtonChallenge: (url) => invoke<void>('open_proton_challenge', { url }),
  oauthStatus: (accountId) => invoke<boolean>('oauth_status', { accountId }),
  clearOAuth: (accountId) => invoke<void>('clear_oauth', { accountId })
};

export const backend: Backend = isTauri ? tauriBackend : createBrowserBackend();

/** Subscribe to sync progress. Resolves to an unsubscribe function; a no-op outside Tauri. */
export async function onSyncEvent(handler: (event: SyncEvent) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<SyncEvent>(SYNC_EVENT, (event) => handler(event.payload));
}

/** Subscribe to older-mail progress. A no-op outside Tauri. */
export async function onBackfillEvent(
  handler: (event: BackfillEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<BackfillEvent>(BACKFILL_EVENT, (event) => handler(event.payload));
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

/** Subscribe to attachment downloads. A no-op outside Tauri. */
export async function onAttachmentEvent(
  handler: (event: AttachmentEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<AttachmentEvent>(ATTACHMENT_EVENT, (event) => handler(event.payload));
}

/** Subscribe to outbox delivery attempts. A no-op outside Tauri. */
export async function onOutboxEvent(
  handler: (event: OutboxEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<OutboxEvent>(OUTBOX_EVENT, (event) => handler(event.payload));
}

/** Subscribe to calendar sync progress and write failures. A no-op outside Tauri. */
export async function onCalendarEvent(
  handler: (event: CalendarSyncEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<CalendarSyncEvent>(CALENDAR_EVENT, (event) => handler(event.payload));
}

/** Subscribe to contacts sync progress and write failures. A no-op outside Tauri. */
export async function onContactsEvent(
  handler: (event: ContactSyncEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<ContactSyncEvent>(CONTACTS_EVENT, (event) => handler(event.payload));
}

/** Subscribe to provider sign-in results. A no-op outside Tauri. */
export async function onOAuthEvent(
  handler: (event: OAuthSignInEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<OAuthSignInEvent>(OAUTH_EVENT, (event) => handler(event.payload));
}

/** Fires when Proton's sign-in window reaches a signed-in page, or when a check was answered. */
export interface ProtonSignInEvent {
  ready: boolean;
  verification?: ProtonChallenge | null;
}

export async function onProtonEvent(
  handler: (event: ProtonSignInEvent) => void
): Promise<() => void> {
  if (!isTauri) return () => {};
  return listen<ProtonSignInEvent>(PROTON_EVENT, (event) => handler(event.payload));
}
