import type { Backend } from './backend';
import type { AccountKind, FolderRole, ProviderAuth, ProviderPreset } from './types';

type ProviderSeed = Pick<ProviderPreset, 'id' | 'label' | 'kind' | 'auth' | 'notes'> &
  Partial<ProviderPreset>;

function provider(seed: ProviderSeed): ProviderPreset {
  return {
    imapHost: null,
    imapPort: null,
    smtpHost: null,
    smtpPort: null,
    caldavUrl: null,
    domains: [],
    experimental: false,
    ...seed
  };
}

/** Mirrors the Rust provider catalogue so the browser preview can render the same choices. */
const PRESETS: ProviderPreset[] = [
  provider({
    id: 'google',
    label: 'Google / Gmail',
    kind: 'imap',
    auth: 'oauth2',
    imapHost: 'imap.gmail.com',
    imapPort: 993,
    smtpHost: 'smtp.gmail.com',
    smtpPort: 465,
    domains: ['gmail.com', 'googlemail.com'],
    notes:
      'Sign in with Google (OAuth2). App passwords work when 2-Step Verification is on. Calendar uses the Google API.'
  }),
  provider({
    id: 'microsoft',
    label: 'Microsoft Outlook / 365',
    kind: 'imap',
    auth: 'oauth2',
    imapHost: 'outlook.office365.com',
    imapPort: 993,
    smtpHost: 'smtp-mail.outlook.com',
    smtpPort: 587,
    domains: ['outlook.com', 'hotmail.com', 'live.com', 'msn.com', 'office365.com'],
    notes: 'Microsoft disabled password sign-in for personal and work accounts; OAuth2 is required.'
  }),
  provider({
    id: 'proton',
    label: 'Proton Mail (free plan)',
    kind: 'protonApi',
    auth: 'password',
    domains: ['proton.me', 'protonmail.com', 'pm.me'],
    notes:
      "Uses Proton's undocumented API with end-to-end decryption. Works on free accounts; not affiliated with Proton AG and may break when Proton changes its API.",
    experimental: true
  }),
  provider({
    id: 'proton-bridge',
    label: 'Proton Mail (Bridge, paid plan)',
    kind: 'protonBridge',
    auth: 'appPassword',
    imapHost: '127.0.0.1',
    imapPort: 1143,
    smtpHost: '127.0.0.1',
    smtpPort: 1025,
    domains: ['proton.me', 'protonmail.com', 'pm.me'],
    notes:
      'Connects to Proton Mail Bridge running locally. Clean IMAP/SMTP; requires a paid Proton plan.'
  }),
  provider({
    id: 'icloud',
    label: 'iCloud Mail',
    kind: 'imap',
    auth: 'appPassword',
    imapHost: 'imap.mail.me.com',
    imapPort: 993,
    smtpHost: 'smtp.mail.me.com',
    smtpPort: 587,
    caldavUrl: 'https://caldav.icloud.com',
    domains: ['icloud.com', 'me.com', 'mac.com'],
    notes: 'Requires an app-specific password generated from an Apple ID.'
  }),
  provider({
    id: 'fastmail',
    label: 'Fastmail',
    kind: 'imap',
    auth: 'appPassword',
    imapHost: 'imap.fastmail.com',
    imapPort: 993,
    smtpHost: 'smtp.fastmail.com',
    smtpPort: 465,
    caldavUrl: 'https://caldav.fastmail.com',
    domains: ['fastmail.com', 'fastmail.fm'],
    notes: 'Use an app password with IMAP/SMTP and CalDAV scopes.'
  }),
  provider({
    id: 'yahoo',
    label: 'Yahoo Mail',
    kind: 'imap',
    auth: 'appPassword',
    imapHost: 'imap.mail.yahoo.com',
    imapPort: 993,
    smtpHost: 'smtp.mail.yahoo.com',
    smtpPort: 465,
    domains: ['yahoo.com', 'ymail.com', 'rocketmail.com'],
    notes: 'Requires an app password from Yahoo Account Security.'
  }),
  provider({
    id: 'zoho',
    label: 'Zoho Mail',
    kind: 'imap',
    auth: 'appPassword',
    imapHost: 'imap.zoho.com',
    imapPort: 993,
    smtpHost: 'smtp.zoho.com',
    smtpPort: 465,
    caldavUrl: 'https://calendar.zoho.com',
    domains: ['zoho.com', 'zohomail.com'],
    notes:
      'Personal Zoho accounts use imap.zoho.com; regional data centres use imap.zoho.eu, .in, .com.au, or .jp.'
  }),
  provider({
    id: 'gmx',
    label: 'GMX',
    kind: 'imap',
    auth: 'password',
    imapHost: 'imap.gmx.com',
    imapPort: 993,
    smtpHost: 'smtp.gmx.com',
    smtpPort: 587,
    domains: ['gmx.com', 'gmx.net', 'gmx.de'],
    notes: 'Enable IMAP and POP3 access in GMX settings first.'
  }),
  provider({
    id: 'mailbox-org',
    label: 'mailbox.org',
    kind: 'imap',
    auth: 'password',
    imapHost: 'imap.mailbox.org',
    imapPort: 993,
    smtpHost: 'smtp.mailbox.org',
    smtpPort: 465,
    caldavUrl: 'https://dav.mailbox.org',
    domains: ['mailbox.org'],
    notes: 'Standard IMAP/SMTP and CalDAV.'
  }),
  provider({
    id: 'posteo',
    label: 'Posteo',
    kind: 'imap',
    auth: 'password',
    imapHost: 'posteo.de',
    imapPort: 993,
    smtpHost: 'posteo.de',
    smtpPort: 465,
    caldavUrl: 'https://posteo.de:8843',
    domains: ['posteo.de', 'posteo.net'],
    notes: 'Standard IMAP/SMTP and CalDAV.'
  }),
  provider({
    id: 'custom',
    label: 'Other (IMAP / SMTP)',
    kind: 'imap',
    auth: 'password',
    notes: 'Any standard IMAP/SMTP provider. Manual host settings and autodiscovery arrive with mail sync.'
  })
];

const NO_STORE =
  'This browser preview has no store. Run the desktop build (Tauri) to read and write real data.';

/**
 * Browser-only backend: the provider catalogue plus empty reads. It carries no sample accounts,
 * mail, notes, or events, and every write fails loudly instead of pretending to persist.
 */
export function createBrowserBackend(): Backend {
  return {
    appInfo: async () => ({ name: 'trpn.mail', version: '0.1.0' }),
    listProviders: async () => PRESETS,
    listAccounts: async () => [],
    addAccount: async () => {
      throw new Error(NO_STORE);
    },
    deleteAccount: async () => {
      throw new Error(NO_STORE);
    },
    setAccountPassword: async () => {
      throw new Error(NO_STORE);
    },
    clearAccountPassword: async () => {
      throw new Error(NO_STORE);
    },
    accountPasswordState: async () => false,
    startSync: async () => {
      throw new Error(NO_STORE);
    },
    startBackfill: async () => {
      throw new Error(NO_STORE);
    },
    startSend: async () => {
      throw new Error(NO_STORE);
    },
    startCheck: async () => {
      throw new Error(NO_STORE);
    },
    listFolders: async () => [],
    unifiedFolders: async () => [],
    listMessages: async () => [],
    unifiedMessages: async () => [],
    getMessage: async () => null,
    saveDraft: async () => {
      throw new Error(NO_STORE);
    },
    deleteMessage: async () => {
      throw new Error(NO_STORE);
    },
    moveMessage: async () => {
      throw new Error(NO_STORE);
    },
    searchMessages: async () => [],
    setRead: async () => {
      throw new Error(NO_STORE);
    },
    setStarred: async () => {
      throw new Error(NO_STORE);
    },
    listNotes: async () => [],
    saveNote: async () => {
      throw new Error(NO_STORE);
    },
    deleteNote: async () => {
      throw new Error(NO_STORE);
    },
    listCalendars: async () => [],
    listEvents: async () => [],
    threadMessages: async () => [],
    listRules: async () => [],
    saveRule: async () => {
      throw new Error(NO_STORE);
    },
    deleteRule: async () => {
      throw new Error(NO_STORE);
    },
    runRules: async () => {
      throw new Error(NO_STORE);
    },
    listContacts: async () => [],
    searchContacts: async () => [],
    saveContact: async () => {
      throw new Error(NO_STORE);
    },
    deleteContact: async () => {
      throw new Error(NO_STORE);
    },
    addressBook: async () => [],
    listSignatures: async () => [],
    saveSignature: async () => {
      throw new Error(NO_STORE);
    },
    deleteSignature: async () => {
      throw new Error(NO_STORE);
    },
    getSetting: async () => null,
    setSetting: async () => {
      throw new Error(NO_STORE);
    },
    pendingOutbox: async () => 0,
    flushOutbox: async () => {
      throw new Error(NO_STORE);
    },
    saveAttachment: async () => {
      throw new Error(NO_STORE);
    },
    listCalendarSources: async () => [],
    removeCalendar: async () => {
      throw new Error(NO_STORE);
    },
    connectCalendar: async () => {
      throw new Error(NO_STORE);
    },
    disconnectCalendar: async () => {
      throw new Error(NO_STORE);
    },
    startCalendarSync: async () => {
      throw new Error(NO_STORE);
    },
    listAddressBooks: async () => [],
    connectContacts: async () => {
      throw new Error(NO_STORE);
    },
    disconnectContacts: async () => {
      throw new Error(NO_STORE);
    },
    startContactsSync: async () => {
      throw new Error(NO_STORE);
    },
    eventsBetween: async () => [],
    saveEvent: async () => {
      throw new Error(NO_STORE);
    },
    deleteEvent: async () => {
      throw new Error(NO_STORE);
    },
    messageInvite: async () => null,
    importInvite: async () => {
      throw new Error(NO_STORE);
    },
    importMail: async () => {
      throw new Error(NO_STORE);
    },
    listTags: async () => [],
    messageTags: async () => [],
    tagsForMessages: async () => [],
    messagesWithTag: async () => [],
    saveTag: async () => {
      throw new Error(NO_STORE);
    },
    deleteTag: async () => {
      throw new Error(NO_STORE);
    },
    setMessageTag: async () => {
      throw new Error(NO_STORE);
    },
    createFolder: async () => {
      throw new Error(NO_STORE);
    },
    renameFolder: async () => {
      throw new Error(NO_STORE);
    },
    deleteFolder: async () => {
      throw new Error(NO_STORE);
    },
    startOAuth: async () => {
      throw new Error(NO_STORE);
    },
    openProtonSignin: async () => {
      throw new Error(NO_STORE);
    },
    openProtonChallenge: async () => {
      throw new Error(NO_STORE);
    },
    oauthStatus: async () => false,
    clearOAuth: async () => {
      throw new Error(NO_STORE);
    }
  };
}

export type { AccountKind, FolderRole, ProviderAuth };
