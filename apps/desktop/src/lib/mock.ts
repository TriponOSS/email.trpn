import type { AddAccountInput, Backend } from './backend';
import type {
  Account,
  AccountKind,
  AttachmentMeta,
  CalendarEvent,
  CalendarInfo,
  Folder,
  FolderRole,
  MailSort,
  MessageBody,
  MessageSummary,
  Note,
  ProviderAuth,
  ProviderPreset
} from './types';

const NOW = Math.floor(Date.now() / 1000);

type ProviderSeed = Pick<ProviderPreset, 'id' | 'label' | 'kind' | 'auth' | 'notes'> & Partial<ProviderPreset>;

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
    notes: 'Sign in with Google (OAuth2). App passwords work when 2-Step Verification is on. Calendar uses the Google API.'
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
    notes: "Uses Proton's undocumented API with end-to-end decryption. Works on free accounts; not affiliated with Proton AG and may break when Proton changes its API.",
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
    notes: 'Connects to Proton Mail Bridge running locally. Clean IMAP/SMTP; requires a paid Proton plan.'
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
    notes: 'Personal Zoho accounts use imap.zoho.com; regional data centres use imap.zoho.eu, .in, .com.au, or .jp.'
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
    notes: 'Any standard IMAP/SMTP provider. Manual host settings and autodiscovery arrive with mail sync in M1.'
  })
];

const accounts: Account[] = [
  { id: 1, email: 'mara@trpn.mail', displayName: 'Mara Lindqvist', kind: 'imap', provider: 'custom', color: null },
  { id: 2, email: 'mara.k@proton.me', displayName: 'Mara Lindqvist', kind: 'protonApi', provider: 'proton', color: null }
];

interface FolderSeed {
  id: number;
  accountId: number;
  name: string;
  role: FolderRole;
}

const folders: FolderSeed[] = [
  { id: 11, accountId: 1, name: 'Inbox', role: 'inbox' },
  { id: 12, accountId: 1, name: 'Sent', role: 'sent' },
  { id: 13, accountId: 1, name: 'Drafts', role: 'drafts' },
  { id: 14, accountId: 1, name: 'Archive', role: 'archive' },
  { id: 15, accountId: 1, name: 'Spam', role: 'spam' },
  { id: 16, accountId: 1, name: 'Trash', role: 'trash' },
  { id: 21, accountId: 2, name: 'Inbox', role: 'inbox' },
  { id: 22, accountId: 2, name: 'Sent', role: 'sent' },
  { id: 23, accountId: 2, name: 'Trash', role: 'trash' }
];

interface MockMessage extends MessageBody {
  snippet: string;
  hasAttachments: boolean;
  threadId: number | null;
}

interface MsgSeed {
  id: number;
  accountId: number;
  folderId: number;
  fromName: string | null;
  fromEmail: string;
  to: string[];
  subject: string;
  date: number;
  bodyText: string;
  isRead?: boolean;
  isStarred?: boolean;
  cc?: string[];
  attachments?: AttachmentMeta[];
}

function message(s: MsgSeed): MockMessage {
  return {
    id: s.id,
    accountId: s.accountId,
    folderId: s.folderId,
    subject: s.subject,
    fromName: s.fromName,
    fromEmail: s.fromEmail,
    to: s.to,
    cc: s.cc ?? [],
    date: s.date,
    isRead: s.isRead ?? true,
    isStarred: s.isStarred ?? false,
    bodyText: s.bodyText,
    bodyHtml: null,
    attachments: s.attachments ?? [],
    snippet: s.bodyText.replace(/\s+/g, ' ').slice(0, 120),
    hasAttachments: (s.attachments?.length ?? 0) > 0,
    threadId: null
  };
}

const messages: MockMessage[] = [
  message({
    id: 101,
    accountId: 1,
    folderId: 11,
    fromName: 'Aria Chen',
    fromEmail: 'aria@studio-north.example',
    to: ['mara@trpn.mail'],
    subject: 'Re: Q1 launch — final copy',
    date: NOW - 1800,
    isRead: false,
    isStarred: true,
    bodyText:
      "Hi Mara,\n\nFolded in the pricing changes and cut the intro down to two lines. The new draft reads much faster now, and the launch date is unchanged.\n\nCould you give the last section a quick pass before tomorrow's review? I've linked the updated copy in the shared folder.\n\nThanks,\nAria"
  }),
  message({
    id: 102,
    accountId: 1,
    folderId: 11,
    fromName: 'Billing',
    fromEmail: 'billing@server-host.example',
    to: ['mara@trpn.mail'],
    subject: 'Invoice 2026-1187',
    date: NOW - 7200,
    attachments: [{ id: 1, filename: 'invoice-2026-1187.pdf', mime: 'application/pdf', size: 86016 }],
    bodyText:
      "Hello Mara,\n\nYour invoice for December is attached. The total is due within 14 days. No action is needed if you pay by direct debit.\n\nBilling team"
  }),
  message({
    id: 103,
    accountId: 1,
    folderId: 11,
    fromName: 'GitHub',
    fromEmail: 'notifications@github.example',
    to: ['mara@trpn.mail'],
    subject: '[trpn.mail] CI failed on main',
    date: NOW - 14400,
    bodyText:
      "The workflow 'CI' failed on main.\n\nJob: rust (fmt + clippy + test)\nStep: Test\n\nOpen the run log to see the failing test output, then push a fix to re-run."
  }),
  message({
    id: 104,
    accountId: 1,
    folderId: 11,
    fromName: 'Calendar',
    fromEmail: 'calendar@trpn.mail',
    to: ['mara@trpn.mail'],
    subject: 'Invitation: Design review · Thu 14:00',
    date: NOW - 28800,
    isRead: false,
    bodyText:
      "You have been invited to Design review on Thursday at 14:00 (45 minutes).\n\nLocation: Studio, Room 2\n\nAgenda: launch copy walkthrough, component spacing pass, and open questions."
  }),
  message({
    id: 105,
    accountId: 1,
    folderId: 11,
    fromName: 'Nadia Okafor',
    fromEmail: 'nadia@fieldnotes.example',
    to: ['mara@trpn.mail'],
    subject: 'Photos from the coast trip',
    date: NOW - 86400,
    attachments: [
      { id: 2, filename: 'coast-01.jpg', mime: 'image/jpeg', size: 2411724 },
      { id: 3, filename: 'coast-02.jpg', mime: 'image/jpeg', size: 1982371 }
    ],
    bodyText:
      "Finally sorted through the photos! Two of my favourites are attached — the light on the cliffs was unreal.\n\nLet me know which one you want for the note page."
  }),
  message({
    id: 106,
    accountId: 1,
    folderId: 11,
    fromName: 'Proton',
    fromEmail: 'no-reply@proton.example',
    to: ['mara@trpn.mail'],
    subject: 'Welcome to Proton Mail',
    date: NOW - 172800,
    bodyText:
      "Welcome to Proton Mail.\n\nYour account is ready. Messages are encrypted end to end, so only your devices can read them."
  }),
  message({
    id: 111,
    accountId: 1,
    folderId: 12,
    fromName: 'Mara Lindqvist',
    fromEmail: 'mara@trpn.mail',
    to: ['aria@studio-north.example'],
    subject: 'Q1 launch — final copy',
    date: NOW - 3600,
    bodyText:
      "Hi Aria,\n\nHere is the final copy pass. I tightened the opening and kept the pricing section untouched.\n\nMara"
  }),
  message({
    id: 112,
    accountId: 1,
    folderId: 12,
    fromName: 'Mara Lindqvist',
    fromEmail: 'mara@trpn.mail',
    to: ['nadia@fieldnotes.example'],
    subject: 'Re: Photos from the coast trip',
    date: NOW - 80000,
    bodyText: 'These are great — the second one is my favourite. Thanks for sending them over!'
  }),
  message({
    id: 121,
    accountId: 1,
    folderId: 13,
    fromName: 'Mara Lindqvist',
    fromEmail: 'mara@trpn.mail',
    to: [],
    subject: 'Weekend plan',
    date: NOW - 600,
    bodyText: 'Book train tickets for Saturday morning.\n\nStill need to check the timetable.'
  }),
  message({
    id: 131,
    accountId: 1,
    folderId: 14,
    fromName: 'Studio North',
    fromEmail: 'accounts@studio-north.example',
    to: ['mara@trpn.mail'],
    subject: 'Receipt — studio rent December',
    date: NOW - 500000,
    bodyText: 'Receipt for December studio rent. Paid in full by bank transfer.'
  }),
  message({
    id: 132,
    accountId: 1,
    folderId: 14,
    fromName: 'Domain Registrar',
    fromEmail: 'renewals@registrar.example',
    to: ['mara@trpn.mail'],
    subject: 'Your domain renewal notice',
    date: NOW - 900000,
    bodyText: 'Your domain auto-renewed for another year. No action is required.'
  }),
  message({
    id: 141,
    accountId: 1,
    folderId: 15,
    fromName: 'Prize Desk',
    fromEmail: 'winner@promo.example',
    to: ['mara@trpn.mail'],
    subject: 'You have been selected!!!',
    date: NOW - 40000,
    isRead: false,
    bodyText: 'Claim your reward now by replying with your details. (Sample spam message.)'
  }),
  message({
    id: 151,
    accountId: 1,
    folderId: 16,
    fromName: 'Newsletter',
    fromEmail: 'digest@newsletter.example',
    to: ['mara@trpn.mail'],
    subject: 'Old newsletter',
    date: NOW - 300000,
    bodyText: 'This issue has been moved to trash.'
  }),
  message({
    id: 201,
    accountId: 2,
    folderId: 21,
    fromName: 'Aria Chen',
    fromEmail: 'aria@studio-north.example',
    to: ['mara.k@proton.me'],
    subject: 'Re: Q1 launch — final copy',
    date: NOW - 2400,
    isRead: false,
    bodyText:
      "Sent this to your Proton address too in case the other inbox is noisy.\n\nEverything is ready for the review — see you Thursday."
  }),
  message({
    id: 202,
    accountId: 2,
    folderId: 21,
    fromName: 'Proton Calendar',
    fromEmail: 'calendar@proton.example',
    to: ['mara.k@proton.me'],
    subject: 'Reminder: Design review tomorrow',
    date: NOW - 20000,
    isRead: false,
    bodyText: 'Design review starts tomorrow at 14:00. Room 2, Studio.'
  }),
  message({
    id: 203,
    accountId: 2,
    folderId: 21,
    fromName: 'GitHub',
    fromEmail: 'notifications@github.example',
    to: ['mara.k@proton.me'],
    subject: '[fieldnotes] New pull request #12',
    date: NOW - 100000,
    bodyText: 'A new pull request is ready for review: "Tidy spacing on the journal index".'
  }),
  message({
    id: 211,
    accountId: 2,
    folderId: 22,
    fromName: 'Mara Lindqvist',
    fromEmail: 'mara.k@proton.me',
    to: ['aria@studio-north.example'],
    subject: 'Proton reply test',
    date: NOW - 5000,
    bodyText: 'Testing the Proton path from trpn.mail. Got it?'
  })
];

const notes: Note[] = [
  {
    id: 1,
    title: 'Launch checklist',
    bodyMd:
      '- [x] Tighten the opening copy\n- [x] Confirm the launch date\n- [ ] Final review with Aria\n- [ ] Publish the announcement\n\nKeep the pricing section untouched.',
    pinned: true,
    updatedAt: NOW - 3600
  },
  {
    id: 2,
    title: 'Gift ideas',
    bodyMd: 'Ceramic pour-over set\nNotebook with grid paper\nTrain ticket to the coast',
    pinned: false,
    updatedAt: NOW - 86400
  },
  {
    id: 3,
    title: 'Server notes',
    bodyMd: 'Backup runs nightly at 03:00.\nLog retention: 14 days.\nSSH port is customised — see the password manager.',
    pinned: false,
    updatedAt: NOW - 200000
  }
];

const calendars: CalendarInfo[] = [
  { id: 1, name: 'Work', color: '#e07a3a', source: 'local' },
  { id: 2, name: 'Personal', color: '#5b8def', source: 'local' }
];

const nowDate = new Date();
function at(day: number, hour: number, minute = 0): number {
  return Math.floor(new Date(nowDate.getFullYear(), nowDate.getMonth(), day, hour, minute).getTime() / 1000);
}

const events: CalendarEvent[] = [
  { id: 1, calendarId: 1, summary: 'Sprint planning', startsAt: at(4, 10), endsAt: at(4, 11), allDay: false, location: 'Room 2' },
  { id: 2, calendarId: 1, summary: 'Design review', startsAt: at(9, 14), endsAt: at(9, 14, 45), allDay: false, location: 'Studio, Room 2' },
  { id: 3, calendarId: 2, summary: 'Coast trip', startsAt: at(12, 0), endsAt: at(13, 0), allDay: true, location: null },
  { id: 4, calendarId: 2, summary: 'Dinner with Nadia', startsAt: at(18, 18, 30), endsAt: at(18, 20), allDay: false, location: 'Café Nord' },
  { id: 5, calendarId: 2, summary: 'Dentist', startsAt: at(24, 9, 30), endsAt: at(24, 10), allDay: false, location: null },
  { id: 6, calendarId: 1, summary: 'Invoice deadline', startsAt: at(27, 11), endsAt: at(27, 12), allDay: false, location: null }
];

let nextAccountId = 100;
let nextFolderId = 100;
let nextMessageId = 1000;
let nextNoteId = 100;

function toSummary(m: MockMessage): MessageSummary {
  return {
    id: m.id,
    accountId: m.accountId,
    folderId: m.folderId,
    threadId: m.threadId,
    fromName: m.fromName,
    fromEmail: m.fromEmail,
    subject: m.subject,
    snippet: m.snippet,
    date: m.date,
    isRead: m.isRead,
    isStarred: m.isStarred,
    hasAttachments: m.hasAttachments,
    accountEmail: accounts.find((a) => a.id === m.accountId)?.email ?? '',
    folderName: folders.find((f) => f.id === m.folderId)?.name ?? ''
  };
}

function sortSummaries(list: MessageSummary[], sort: MailSort): MessageSummary[] {
  const copy = [...list];
  if (sort === 'sender') {
    copy.sort(
      (a, b) =>
        (a.fromName ?? a.fromEmail ?? '').localeCompare(b.fromName ?? b.fromEmail ?? '') ||
        b.date - a.date
    );
  } else if (sort === 'account') {
    copy.sort((a, b) => a.accountEmail.localeCompare(b.accountEmail) || b.date - a.date);
  } else {
    copy.sort((a, b) => b.date - a.date || b.id - a.id);
  }
  return copy;
}

const ROLE_BY_FOLDER = new Map<number, FolderRole>();

function folderRole(folderId: number): FolderRole | undefined {
  const cached = ROLE_BY_FOLDER.get(folderId);
  if (cached) return cached;
  const role = folders.find((f) => f.id === folderId)?.role;
  if (role) ROLE_BY_FOLDER.set(folderId, role);
  return role;
}

function toBody(m: MockMessage): MessageBody {
  return {
    id: m.id,
    accountId: m.accountId,
    folderId: m.folderId,
    subject: m.subject,
    fromName: m.fromName,
    fromEmail: m.fromEmail,
    to: m.to,
    cc: m.cc,
    date: m.date,
    isRead: m.isRead,
    isStarred: m.isStarred,
    bodyText: m.bodyText,
    bodyHtml: m.bodyHtml,
    attachments: m.attachments
  };
}

function findAccount(id: number): Account {
  const account = accounts.find((a) => a.id === id);
  if (!account) throw new Error(`Unknown account ${id}`);
  return account;
}

export function createMockBackend(): Backend {
  return {
    async appInfo() {
      return { name: 'trpn.mail', version: '0.1.0' };
    },

    async listProviders() {
      return PRESETS;
    },

    async listAccounts() {
      return [...accounts];
    },

    async addAccount(input: AddAccountInput) {
      const email = input.email.trim();
      if (!email.includes('@')) throw new Error('Enter a valid email address.');
      const preset = PRESETS.find((p) => p.id === input.provider);
      if (!preset) throw new Error(`Unknown provider: ${input.provider}`);
      const account: Account = {
        id: nextAccountId++,
        email,
        displayName: input.displayName.trim(),
        kind: preset.kind,
        provider: preset.id,
        color: null
      };
      accounts.push(account);
      const roles: Array<[string, FolderRole]> = [
        ['Inbox', 'inbox'],
        ['Sent', 'sent'],
        ['Drafts', 'drafts'],
        ['Trash', 'trash']
      ];
      for (const [name, role] of roles) {
        folders.push({ id: nextFolderId++, accountId: account.id, name, role });
      }
      return account;
    },

    async listFolders(accountId: number) {
      findAccount(accountId);
      const out: Folder[] = [];
      for (const f of folders) {
        if (f.accountId !== accountId) continue;
        const own = messages.filter((m) => m.folderId === f.id);
        out.push({
          id: f.id,
          accountId: f.accountId,
          name: f.name,
          role: f.role,
          unread: own.filter((m) => !m.isRead).length,
          total: own.length
        });
      }
      return out;
    },

    async deleteAccount(id: number) {
      const index = accounts.findIndex((a) => a.id === id);
      if (index >= 0) accounts.splice(index, 1);
      for (let i = folders.length - 1; i >= 0; i--) {
        if (folders[i].accountId === id) {
          ROLE_BY_FOLDER.delete(folders[i].id);
          folders.splice(i, 1);
        }
      }
      for (let i = messages.length - 1; i >= 0; i--) {
        if (messages[i].accountId === id) messages.splice(i, 1);
      }
    },

    async unifiedFolders() {
      const order: FolderRole[] = ['inbox', 'archive', 'sent', 'drafts', 'spam', 'trash', 'custom'];
      const out: Folder[] = [];
      for (const role of order) {
        const own = folders.filter((f) => f.role === role);
        if (own.length === 0) continue;
        const ids = new Set(own.map((f) => f.id));
        const mine = messages.filter((m) => ids.has(m.folderId));
        out.push({
          id: -(out.length + 1),
          accountId: 0,
          name: role === 'custom' ? 'Other' : role.charAt(0).toUpperCase() + role.slice(1),
          role,
          unread: mine.filter((m) => !m.isRead).length,
          total: mine.length
        });
      }
      return out;
    },

    async listMessages(folderId: number, sort: MailSort) {
      return sortSummaries(
        messages.filter((m) => m.folderId === folderId).map(toSummary),
        sort
      );
    },

    async unifiedMessages(accountId: number | null, roles: FolderRole[] | null, sort: MailSort) {
      const wanted = roles && roles.length > 0 ? roles : (['inbox', 'archive'] as FolderRole[]);
      const stream = messages.filter((m) => {
        const role = folderRole(m.folderId);
        if (!role || !wanted.includes(role)) return false;
        return accountId === null || m.accountId === accountId;
      });
      return sortSummaries(stream.map(toSummary), sort).slice(0, 200);
    },

    async getMessage(id: number) {
      const found = messages.find((m) => m.id === id);
      return found ? toBody(found) : null;
    },

    async saveDraft(input) {
      const owner = findAccount(input.accountId);
      let drafts = folders.find((f) => f.accountId === input.accountId && f.role === 'drafts');
      if (!drafts) {
        drafts = {
          id: nextFolderId++,
          accountId: input.accountId,
          name: 'Drafts',
          role: 'drafts'
        };
        folders.push(drafts);
      }
      const now = Math.floor(Date.now() / 1000);
      const existing = input.id === null ? null : messages.find((m) => m.id === input.id);
      const patch: Partial<MockMessage> = {
        folderId: drafts.id,
        accountId: input.accountId,
        fromName: owner.displayName || null,
        fromEmail: owner.email,
        to: input.to,
        cc: input.cc,
        subject: input.subject,
        bodyText: input.body,
        snippet: input.body.replace(/\s+/g, ' ').slice(0, 160),
        date: now,
        isRead: true
      };
      if (existing) {
        Object.assign(existing, patch);
        return toSummary(existing);
      }
      const created: MockMessage = {
        id: nextMessageId++,
        accountId: input.accountId,
        folderId: drafts.id,
        subject: input.subject,
        fromName: owner.displayName || null,
        fromEmail: owner.email,
        to: input.to,
        cc: input.cc,
        date: now,
        isRead: true,
        isStarred: false,
        bodyText: input.body,
        bodyHtml: null,
        attachments: [],
        snippet: input.body.replace(/\s+/g, ' ').slice(0, 160),
        hasAttachments: false,
        threadId: null
      };
      messages.push(created);
      return toSummary(created);
    },

    async deleteMessage(id: number) {
      const index = messages.findIndex((m) => m.id === id);
      if (index >= 0) messages.splice(index, 1);
    },

    async searchMessages(query: string, sort: MailSort) {
      const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
      if (terms.length === 0) return [];
      const hits = messages.filter((m) => {
        const hay = `${m.subject} ${m.snippet} ${m.bodyText ?? ''} ${m.fromName ?? ''} ${m.fromEmail ?? ''}`.toLowerCase();
        return terms.every((t) => hay.includes(t));
      });
      return sortSummaries(hits.map(toSummary), sort);
    },

    async setRead(id: number, read: boolean) {
      const found = messages.find((m) => m.id === id);
      if (found) found.isRead = read;
    },

    async setStarred(id: number, starred: boolean) {
      const found = messages.find((m) => m.id === id);
      if (found) found.isStarred = starred;
    },

    async listNotes() {
      return [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt);
    },

    async saveNote(input) {
      const now = Math.floor(Date.now() / 1000);
      if (input.id !== null) {
        const found = notes.find((n) => n.id === input.id);
        if (!found) throw new Error('Note no longer exists.');
        found.title = input.title;
        found.bodyMd = input.bodyMd;
        found.pinned = input.pinned;
        found.updatedAt = now;
        return { ...found };
      }
      const created: Note = {
        id: nextNoteId++,
        title: input.title,
        bodyMd: input.bodyMd,
        pinned: input.pinned,
        updatedAt: now
      };
      notes.push(created);
      return { ...created };
    },

    async deleteNote(id: number) {
      const index = notes.findIndex((n) => n.id === id);
      if (index >= 0) notes.splice(index, 1);
    },

    async listCalendars() {
      return [...calendars];
    },

    async listEvents() {
      return [...events].sort((a, b) => a.startsAt - b.startsAt);
    }
  };
}
