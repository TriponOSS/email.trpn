/**
 * Small message catalogue for the app shell.
 *
 * Coverage is deliberately the chrome — navigation, the settings categories, the command palette,
 * and the shared actions — rather than every sentence in every view. Add a key to both tables when
 * you translate another string.
 */

export type Locale = 'en' | 'de';

const MESSAGES: Record<Locale, Record<string, string>> = {
  en: {
    'app.skip': 'Skip to content',
    'nav.mail': 'Mail',
    'nav.calendar': 'Calendar',
    'nav.notes': 'Notes',
    'nav.settings': 'Settings',
    'nav.theme.toLight': 'Switch to light mode',
    'nav.theme.toDark': 'Switch to dark mode',
    'settings.appearance': 'Appearance',
    'settings.accounts': 'Accounts',
    'settings.rules': 'Rules',
    'settings.contacts': 'Contacts',
    'settings.tags': 'Tags',
    'settings.signatures': 'Signatures',
    'settings.sync': 'Sync',
    'settings.about': 'About',
    'settings.language': 'Language',
    'settings.language.system': 'Follow the system',
    'settings.language.en': 'English',
    'settings.language.de': 'Deutsch',
    'mail.search': 'Search all mail',
    'mail.sync': 'Sync',
    'mail.syncing': 'Syncing…',
    'mail.compose': 'Compose',
    'palette.mail': 'Go to Mail',
    'palette.calendar': 'Go to Calendar',
    'palette.notes': 'Go to Notes',
    'palette.settings': 'Go to Settings',
    'palette.theme': 'Toggle theme',
    'palette.addAccount': 'Add account',
    'palette.syncNow': 'Sync now'
  },
  de: {
    'app.skip': 'Zum Inhalt springen',
    'nav.mail': 'E-Mail',
    'nav.calendar': 'Kalender',
    'nav.notes': 'Notizen',
    'nav.settings': 'Einstellungen',
    'nav.theme.toLight': 'Zum hellen Modus wechseln',
    'nav.theme.toDark': 'Zum dunklen Modus wechseln',
    'settings.appearance': 'Darstellung',
    'settings.accounts': 'Konten',
    'settings.rules': 'Regeln',
    'settings.contacts': 'Kontakte',
    'settings.tags': 'Schlagwörter',
    'settings.signatures': 'Signaturen',
    'settings.sync': 'Abgleich',
    'settings.about': 'Über',
    'settings.language': 'Sprache',
    'settings.language.system': 'Systemeinstellung folgen',
    'settings.language.en': 'English',
    'settings.language.de': 'Deutsch',
    'mail.search': 'Alle Nachrichten durchsuchen',
    'mail.sync': 'Abgleichen',
    'mail.syncing': 'Gleiche ab…',
    'mail.compose': 'Verfassen',
    'palette.mail': 'Zu E-Mail',
    'palette.calendar': 'Zum Kalender',
    'palette.notes': 'Zu Notizen',
    'palette.settings': 'Zu Einstellungen',
    'palette.theme': 'Design wechseln',
    'palette.addAccount': 'Konto hinzufügen',
    'palette.syncNow': 'Jetzt abgleichen'
  }
};

export const i18n = $state<{ locale: Locale }>({ locale: 'en' });

/** Look up a message, falling back to English and then to the key itself. */
export function t(key: string, params?: Record<string, string | number>): string {
  const table = MESSAGES[i18n.locale] ?? MESSAGES.en;
  let value = table[key] ?? MESSAGES.en[key] ?? key;
  if (params) {
    for (const [name, replacement] of Object.entries(params)) {
      value = value.replaceAll(`{${name}}`, String(replacement));
    }
  }
  return value;
}

export function setLocale(locale: Locale) {
  i18n.locale = locale;
  try {
    document.documentElement.lang = locale;
  } catch {
    // The document is unavailable outside a browser; the locale still applies.
  }
}

/** A stored preference, or the closest match to the system language. */
export function localeFor(stored: string | null | undefined): Locale {
  if (stored === 'en' || stored === 'de') return stored;
  const guess =
    typeof navigator === 'undefined' ? 'en' : (navigator.language || 'en').slice(0, 2).toLowerCase();
  return guess === 'de' ? 'de' : 'en';
}
