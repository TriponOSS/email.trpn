import { invoke } from '@tauri-apps/api/core';
import type {
  Account,
  AppInfo,
  CalendarEvent,
  CalendarInfo,
  Folder,
  MessageBody,
  MessageSummary,
  Note,
  NoteInput,
  MailSort,
  ProviderPreset,
  Wallet,
  WalletInput
} from './types';
import { createMockBackend } from './mock';

export interface AddAccountInput {
  email: string;
  displayName: string;
  provider: string;
}

export interface Backend {
  appInfo(): Promise<AppInfo>;
  listProviders(): Promise<ProviderPreset[]>;
  listAccounts(): Promise<Account[]>;
  addAccount(input: AddAccountInput): Promise<Account>;
  deleteAccount(id: number): Promise<void>;
  listFolders(accountId: number): Promise<Folder[]>;
  listMessages(folderId: number, sort: MailSort): Promise<MessageSummary[]>;
  /** Combined inbox + archive stream, optionally limited to one account. */
  unifiedMessages(accountId: number | null, sort: MailSort): Promise<MessageSummary[]>;
  getMessage(id: number): Promise<MessageBody | null>;
  searchMessages(query: string, sort: MailSort): Promise<MessageSummary[]>;
  setRead(id: number, read: boolean): Promise<void>;
  setStarred(id: number, starred: boolean): Promise<void>;
  listNotes(): Promise<Note[]>;
  saveNote(note: NoteInput): Promise<Note>;
  deleteNote(id: number): Promise<void>;
  listCalendars(): Promise<CalendarInfo[]>;
  listEvents(): Promise<CalendarEvent[]>;
  listWallets(): Promise<Wallet[]>;
  addWallet(input: WalletInput): Promise<Wallet>;
  deleteWallet(id: number): Promise<void>;
}

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** True when the UI runs in a plain browser against the sample-data mock. */
export const demoMode = !isTauri;

const tauriBackend: Backend = {
  appInfo: () => invoke<AppInfo>('app_info'),
  listProviders: () => invoke<ProviderPreset[]>('list_providers'),
  listAccounts: () => invoke<Account[]>('list_accounts'),
  addAccount: (input) => invoke<Account>('add_account', { ...input }),
  deleteAccount: (id) => invoke<void>('delete_account', { id }),
  listFolders: (accountId) => invoke<Folder[]>('list_folders', { accountId }),
  listMessages: (folderId, sort) => invoke<MessageSummary[]>('list_messages', { folderId, sort }),
  unifiedMessages: (accountId, sort) =>
    invoke<MessageSummary[]>('unified_messages', { accountId, sort }),
  getMessage: (id) => invoke<MessageBody | null>('get_message', { id }),
  searchMessages: (query, sort) => invoke<MessageSummary[]>('search_messages', { query, sort }),
  setRead: (id, read) => invoke<void>('set_read', { id, read }),
  setStarred: (id, starred) => invoke<void>('set_starred', { id, starred }),
  listNotes: () => invoke<Note[]>('list_notes'),
  saveNote: (note) => invoke<Note>('save_note', { note }),
  deleteNote: (id) => invoke<void>('delete_note', { id }),
  listCalendars: () => invoke<CalendarInfo[]>('list_calendars'),
  listEvents: () => invoke<CalendarEvent[]>('list_events'),
  listWallets: () => invoke<Wallet[]>('list_wallets'),
  addWallet: (input) => invoke<Wallet>('add_wallet', { input }),
  deleteWallet: (id) => invoke<void>('delete_wallet', { id })
};

export const backend: Backend = isTauri ? tauriBackend : createMockBackend();
