export type ViewId = 'mail' | 'calendar' | 'notes' | 'settings';

/** Sort order for message streams. */
export type MailSort = 'date' | 'sender' | 'account';

export type AccountKind = 'imap' | 'jmap' | 'protonBridge' | 'protonApi';
export type ProviderAuth = 'password' | 'appPassword' | 'oauth2';

export interface ProviderPreset {
  id: string;
  label: string;
  kind: AccountKind;
  auth: ProviderAuth;
  imapHost: string | null;
  imapPort: number | null;
  smtpHost: string | null;
  smtpPort: number | null;
  caldavUrl: string | null;
  domains: string[];
  notes: string;
  experimental: boolean;
}

export interface Account {
  id: number;
  email: string;
  displayName: string;
  kind: AccountKind;
  provider: string;
  color: string | null;
  imapHost: string | null;
  imapPort: number | null;
  smtpHost: string | null;
  smtpPort: number | null;
  username: string | null;
  /** JMAP session address, for accounts whose kind is `jmap`. */
  jmapUrl: string | null;
  /** True when a password or token is stored in the OS keyring for this account. */
  hasPassword: boolean;
}

export type FolderRole = 'inbox' | 'sent' | 'drafts' | 'archive' | 'trash' | 'spam' | 'custom';

export interface Folder {
  id: number;
  accountId: number;
  name: string;
  role: FolderRole;
  unread: number;
  total: number;
}

export interface MessageSummary {
  id: number;
  accountId: number;
  folderId: number;
  threadId: number | null;
  fromName: string | null;
  fromEmail: string | null;
  subject: string;
  snippet: string;
  /** Unix seconds. */
  date: number;
  isRead: boolean;
  isStarred: boolean;
  hasAttachments: boolean;
  /** Owning account address, so a combined stream can show where mail came from. */
  accountEmail: string;
  folderName: string;
}

export interface AttachmentMeta {
  id: number;
  filename: string;
  mime: string;
  size: number;
}

export interface MessageBody {
  id: number;
  accountId: number;
  folderId: number;
  subject: string;
  fromName: string | null;
  fromEmail: string | null;
  to: string[];
  cc: string[];
  /** Unix seconds. */
  date: number;
  isRead: boolean;
  isStarred: boolean;
  bodyText: string | null;
  bodyHtml: string | null;
  attachments: AttachmentMeta[];
}

/// Payload for creating or updating a draft in the account's Drafts folder.
export interface DraftInput {
  id: number | null;
  accountId: number;
  to: string[];
  cc: string[];
  subject: string;
  body: string;
}

export interface Note {
  id: number;
  title: string;
  bodyMd: string;
  pinned: boolean;
  /** Unix seconds. */
  updatedAt: number;
}

export interface NoteInput {
  id: number | null;
  title: string;
  bodyMd: string;
  pinned: boolean;
}

export interface CalendarInfo {
  id: number;
  name: string;
  color: string;
  source: string;
}

export interface CalendarEvent {
  id: number;
  calendarId: number;
  summary: string;
  /** Unix seconds. */
  startsAt: number;
  /** Unix seconds. */
  endsAt: number;
  allDay: boolean;
  location: string | null;
  description: string | null;
  /** Minutes before the start to remind, when the event asks for one. */
  reminderMinutes: number | null;
  /** iCalendar UID, present for anything that came from or goes to a server. */
  uid: string | null;
  rrule: string | null;
}

/** A calendar collection: local, or a CalDAV collection on a server. */
export interface CalendarSource {
  id: number;
  accountId: number | null;
  name: string;
  color: string;
  url: string | null;
  username: string | null;
  syncToken: string | null;
}

/** One CardDAV address book connected for an account. */
export interface AddressBookInfo {
  id: number;
  accountId: number | null;
  name: string;
  url: string;
}

/** A coloured label a message can carry. */
export interface Tag {
  id: number;
  name: string;
  color: string;
}

export interface TagInput {
  id: number | null;
  name: string;
  color: string;
}

/** The tags one message carries, so a list can decorate its rows in one call. */
export interface TaggedMessage {
  messageId: number;
  tags: Tag[];
}

export interface SavedSearch {
  id: string;
  name: string;
  query: string;
}

export interface CalendarEventInput {
  id: number | null;
  calendarId: number;
  uid: string | null;
  summary: string;
  location: string | null;
  description: string | null;
  /** Unix seconds. */
  startsAt: number;
  /** Unix seconds. */
  endsAt: number;
  allDay: boolean;
  rrule: string | null;
  reminderMinutes: number | null;
}

export interface ConnectCalendarInput {
  accountId: number;
  url: string;
  username: string | null;
  password: string;
}

export interface ConnectContactsInput {
  accountId: number;
  url: string;
  username: string | null;
  password: string;
}

export interface ContactSyncEvent {
  accountId: number | null;
  addressBooks: number;
  contacts: number;
  error: string | null;
}

export interface OAuthStartInput {
  /** Existing account to sign in for; a new account is created when this is null. */
  accountId: number | null;
  provider: string;
  email: string;
  displayName: string | null;
}

export interface AppInfo {
  name: string;
  version: string;
}

/** Which part of an incoming message a rule looks at. */
export type RuleField = 'from' | 'to' | 'subject' | 'body';
export type RuleOperator = 'contains' | 'equals' | 'startsWith' | 'endsWith';
/** What a matching rule does. */
export type RuleAction = 'moveToRole' | 'star' | 'markRead' | 'delete';

export interface Rule {
  id: number;
  name: string;
  enabled: boolean;
  field: RuleField;
  operator: RuleOperator;
  value: string;
  action: RuleAction;
  /** Folder role for `moveToRole` rules, ignored otherwise. */
  actionValue: string | null;
  position: number;
}

export interface RuleInput {
  id: number | null;
  name: string;
  enabled: boolean;
  field: RuleField;
  operator: RuleOperator;
  value: string;
  action: RuleAction;
  actionValue: string | null;
  position: number;
}

export interface Contact {
  id: number;
  name: string;
  email: string;
  organization: string | null;
  notes: string | null;
}

export interface ContactInput {
  id: number | null;
  name: string;
  email: string;
  organization: string | null;
  notes: string | null;
}

export interface Signature {
  id: number;
  accountId: number | null;
  name: string;
  body: string;
  isDefault: boolean;
}

export interface SignatureInput {
  id: number | null;
  accountId: number | null;
  name: string;
  body: string;
  isDefault: boolean;
}
