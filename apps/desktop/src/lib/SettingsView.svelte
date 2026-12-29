<script lang="ts">
  import { onMount } from 'svelte';
  import {
    backend,
    browserPreview,
    SETTING_SYNC_INTERVAL,
    oauthClientSetting,
    onContactsEvent,
    onOAuthEvent,
    onOutboxEvent,
    onSyncEvent
  } from './backend';
  import type {
    Account,
    AddressBookInfo,
    AppInfo,
    FolderRole,
    ProviderPreset,
    Rule,
    RuleAction,
    RuleField,
    RuleInput,
    RuleOperator,
    Contact,
    ContactInput,
    Signature,
    SignatureInput,
    Tag,
    TagInput
  } from './types';
  import { avatarTint, initials } from './format';
  import { sidemenu, type SideMenu } from './sidemenu.svelte';
  import { localeFor, setLocale, t, type Locale } from './i18n.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Input from './components/ui/Input.svelte';
  import Select from './components/ui/Select.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import ProviderLogo, { hasProviderLogo } from './ProviderLogo.svelte';

  interface Props {
    accounts: Account[];
    activeAccountId: number | null;
    theme: 'light' | 'dark';
    ontheme: () => void;
    onaccountchange: (id: number) => void;
    onaddaccount: () => void;
    onaccountschange: () => Promise<void>;
  }

  let {
    accounts,
    activeAccountId,
    theme,
    ontheme,
    onaccountchange,
    onaddaccount,
    onaccountschange
  }: Props = $props();

  type Category =
    | 'appearance'
    | 'accounts'
    | 'rules'
    | 'contacts'
    | 'tags'
    | 'signatures'
    | 'sync'
    | 'about';

  const categories = $derived<Array<{ id: Category; label: string; icon: string }>>([
    { id: 'appearance', label: t('settings.appearance'), icon: 'sun' },
    { id: 'accounts', label: t('settings.accounts'), icon: 'mail' },
    { id: 'rules', label: t('settings.rules'), icon: 'check' },
    { id: 'contacts', label: t('settings.contacts'), icon: 'note' },
    { id: 'tags', label: t('settings.tags'), icon: 'star' },
    { id: 'signatures', label: t('settings.signatures'), icon: 'compose' },
    { id: 'sync', label: t('settings.sync'), icon: 'refresh' },
    { id: 'about', label: t('settings.about'), icon: 'shield' }
  ]);

  let category = $state<Category>('appearance');
  let providers = $state<ProviderPreset[]>([]);
  let info = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let confirmId = $state<number | null>(null);
  let passwordFor = $state<number | null>(null);
  let passwordDraft = $state('');
  let error = $state<string | null>(null);

  // Provider sign-in
  const oauthProviders = [
    {
      id: 'google',
      label: 'Google',
      placeholder: '1234567890-abc.apps.googleusercontent.com'
    },
    { id: 'microsoft', label: 'Microsoft', placeholder: 'Application (client) ID from Entra' }
  ];
  let clientDraft = $state<Record<string, string>>({ google: '', microsoft: '' });
  let clientFeedback = $state<Record<string, { text: string; ok: boolean }>>({});
  let connectProvider = $state('google');
  let connectEmail = $state('');
  let connectWaiting = $state(false);
  let connectMessage = $state<string | null>(null);
  let connectOk = $state(false);
  let accountOauth = $state<Record<number, boolean>>({});
  let accountSync = $state<Record<number, string>>({});
  let accountSyncOk = $state<Record<number, boolean>>({});

  const protonAccounts = $derived(accounts.filter((account) => account.kind === 'protonApi'));
  const accountOptions = $derived(
    accounts.map((account) => ({ value: String(account.id), label: account.displayName || account.email }))
  );

  function describe(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  // Rules
  const ruleFields: Array<{ value: RuleField; label: string }> = [
    { value: 'from', label: 'From' },
    { value: 'to', label: 'To' },
    { value: 'subject', label: 'Subject' },
    { value: 'body', label: 'Body' }
  ];
  const ruleOperators: Array<{ value: RuleOperator; label: string }> = [
    { value: 'contains', label: 'contains' },
    { value: 'equals', label: 'equals' },
    { value: 'startsWith', label: 'starts with' },
    { value: 'endsWith', label: 'ends with' }
  ];
  const ruleActions: Array<{ value: RuleAction; label: string }> = [
    { value: 'moveToRole', label: 'Move to folder' },
    { value: 'star', label: 'Star' },
    { value: 'markRead', label: 'Mark read' },
    { value: 'delete', label: 'Delete' }
  ];
  const roleOptions = ['inbox', 'sent', 'drafts', 'archive', 'trash', 'spam'].map((role) => ({
    value: role,
    label: role.charAt(0).toUpperCase() + role.slice(1)
  }));

  let rules = $state<Rule[]>([]);
  let ruleForm = $state<RuleInput | null>(null);
  let ruleResult = $state<string | null>(null);

  function ruleSummary(rule: Rule): string {
    const operator = ruleOperators.find((entry) => entry.value === rule.operator)?.label ?? rule.operator;
    const action =
      rule.action === 'moveToRole'
        ? `move to ${(rule.actionValue ?? 'folder').charAt(0).toUpperCase()}${(rule.actionValue ?? 'folder').slice(1)}`
        : (ruleActions.find((entry) => entry.value === rule.action)?.label ?? rule.action).toLowerCase();
    return `${rule.field} ${operator} ${rule.value} → ${action}`;
  }

  function patchRule<K extends keyof RuleInput>(key: K, value: RuleInput[K]) {
    if (ruleForm) ruleForm[key] = value;
  }

  async function loadRules() {
    error = null;
    try {
      rules = await backend.listRules();
    } catch (err) {
      error = describe(err);
    }
  }

  function newRule() {
    ruleForm = {
      id: null,
      name: '',
      enabled: true,
      field: 'from',
      operator: 'contains',
      value: '',
      action: 'moveToRole',
      actionValue: 'archive',
      position: rules.length
    };
  }

  function editRule(rule: Rule) {
    ruleForm = { ...rule };
  }

  async function saveRule() {
    if (!ruleForm) return;
    error = null;
    try {
      await backend.saveRule(ruleForm);
      ruleForm = null;
      await loadRules();
    } catch (err) {
      error = describe(err);
    }
  }

  async function removeRule(id: number) {
    error = null;
    try {
      await backend.deleteRule(id);
      await loadRules();
    } catch (err) {
      error = describe(err);
    }
  }

  async function toggleRule(rule: Rule) {
    error = null;
    try {
      await backend.saveRule({ ...rule, enabled: !rule.enabled });
      await loadRules();
    } catch (err) {
      error = describe(err);
    }
  }

  async function runRules() {
    error = null;
    ruleResult = null;
    try {
      const count = await backend.runRules();
      ruleResult = count === 1 ? '1 cached message matched.' : `${count} cached messages matched.`;
    } catch (err) {
      error = describe(err);
    }
  }

  // Language
  let language = $state<string>('system');
  let languageFeedback = $state<string | null>(null);

  async function loadLanguage() {
    try {
      const stored = await backend.getSetting('ui.language');
      language = stored === 'en' || stored === 'de' ? stored : 'system';
    } catch {
      language = 'system';
    }
    setLocale(localeFor(language === 'system' ? null : language));
  }

  async function chooseLanguage(value: string) {
    language = value;
    const locale: Locale = localeFor(value === 'system' ? null : value);
    setLocale(locale);
    try {
      await backend.setSetting('ui.language', value === 'system' ? '' : value);
      languageFeedback = value === 'system' ? 'Follows the system language.' : 'Saved.';
    } catch (err) {
      languageFeedback = describe(err);
    }
  }

  // Tags
  const TAG_COLORS = [
    '#3b82f6',
    '#22c55e',
    '#f59e0b',
    '#ef4444',
    '#a855f7',
    '#14b8a6',
    '#ec4899',
    '#64748b'
  ];
  let tagList = $state<Tag[]>([]);
  let tagDraft = $state<TagInput>({ id: null, name: '', color: TAG_COLORS[0] });
  let tagError = $state<string | null>(null);
  let tagBusy = $state(false);

  async function loadTags() {
    try {
      tagList = await backend.listTags();
    } catch (err) {
      error = describe(err);
    }
  }

  function editTag(tag: Tag) {
    tagError = null;
    tagDraft = { id: tag.id, name: tag.name, color: tag.color };
  }

  async function saveTagDraft() {
    if (tagBusy) return;
    tagBusy = true;
    tagError = null;
    try {
      await backend.saveTag({ ...tagDraft, name: tagDraft.name.trim() });
      tagDraft = { id: null, name: '', color: TAG_COLORS[0] };
      await loadTags();
    } catch (err) {
      tagError = describe(err);
    } finally {
      tagBusy = false;
    }
  }

  async function removeTag(id: number) {
    try {
      await backend.deleteTag(id);
      if (tagDraft.id === id) tagDraft = { id: null, name: '', color: TAG_COLORS[0] };
      await loadTags();
    } catch (err) {
      error = describe(err);
    }
  }

  // Per-account automatic sync interval overrides
  let intervalDraft = $state<Record<number, string>>({});
  let intervalFeedback = $state<Record<number, { ok: boolean; text: string }>>({});

  const intervalKey = (accountId: number) => `sync.intervalMinutes.${accountId}`;

  async function loadIntervals() {
    const next: Record<number, string> = {};
    await Promise.all(
      accounts.map(async (account) => {
        try {
          next[account.id] = (await backend.getSetting(intervalKey(account.id))) ?? '';
        } catch {
          next[account.id] = '';
        }
      })
    );
    intervalDraft = next;
  }

  async function saveInterval(accountId: number) {
    const raw = (intervalDraft[accountId] ?? '').trim();
    const minutes = raw === '' ? null : Number(raw);
    if (minutes !== null && (!Number.isInteger(minutes) || minutes < 0)) {
      intervalFeedback = {
        ...intervalFeedback,
        [accountId]: { ok: false, text: 'Whole minutes, or 0 to stop checking this account.' }
      };
      return;
    }
    try {
      await backend.setSetting(intervalKey(accountId), minutes === null ? '' : String(minutes));
      intervalFeedback = {
        ...intervalFeedback,
        [accountId]: {
          ok: true,
          text:
            minutes === null
              ? 'Follows the default interval.'
              : minutes === 0
                ? 'Automatic checking is off for this account.'
                : `Checked every ${minutes} minute${minutes === 1 ? '' : 's'}.`
        }
      };
    } catch (err) {
      intervalFeedback = { ...intervalFeedback, [accountId]: { ok: false, text: describe(err) } };
    }
  }

  // CardDAV address books
  let books = $state<AddressBookInfo[]>([]);
  let bookAccountId = $state('');
  let bookUrl = $state('');
  let bookUsername = $state('');
  let bookPassword = $state('');
  let bookStatus = $state<string | null>(null);
  let bookOk = $state(false);
  let bookBusy = $state(false);

  async function loadBooks() {
    try {
      books = await backend.listAddressBooks();
      if (!bookAccountId && accounts.length > 0) bookAccountId = String(accounts[0].id);
    } catch (err) {
      error = describe(err);
    }
  }

  async function connectBook() {
    if (!bookAccountId || !bookUrl.trim() || !bookPassword) return;
    bookBusy = true;
    bookStatus = null;
    try {
      await backend.connectContacts({
        accountId: Number(bookAccountId),
        url: bookUrl.trim(),
        username: bookUsername.trim() || null,
        password: bookPassword
      });
      bookOk = true;
      bookStatus = 'Connecting to the address book…';
      bookPassword = '';
    } catch (err) {
      bookOk = false;
      bookStatus = describe(err);
    } finally {
      bookBusy = false;
    }
  }

  async function disconnectBook(accountId: number) {
    try {
      await backend.disconnectContacts(accountId);
      await loadBooks();
      await loadContacts(contactQuery);
    } catch (err) {
      error = describe(err);
    }
  }

  async function syncBooks(accountId: number | null) {
    try {
      await backend.startContactsSync(accountId);
    } catch (err) {
      error = describe(err);
    }
  }

  // Contacts
  let contacts = $state<Contact[]>([]);
  let contactQuery = $state('');
  let contactForm = $state<ContactInput | null>(null);
  let contactTimer: ReturnType<typeof setTimeout> | undefined;

  function patchContact<K extends keyof ContactInput>(key: K, value: ContactInput[K]) {
    if (contactForm) contactForm[key] = value;
  }

  async function loadContacts(query: string) {
    error = null;
    try {
      const trimmed = query.trim();
      contacts = trimmed ? await backend.searchContacts(trimmed) : await backend.listContacts();
    } catch (err) {
      error = describe(err);
    }
  }

  function onContactQuery(next: string) {
    contactQuery = next;
    clearTimeout(contactTimer);
    contactTimer = setTimeout(() => void loadContacts(next), 200);
  }

  function newContact() {
    contactForm = { id: null, name: '', email: '', organization: null, notes: null };
  }

  function editContact(contact: Contact) {
    contactForm = { ...contact };
  }

  async function saveContact() {
    if (!contactForm) return;
    error = null;
    try {
      await backend.saveContact(contactForm);
      contactForm = null;
      await loadContacts(contactQuery);
    } catch (err) {
      error = describe(err);
    }
  }

  async function removeContact(id: number) {
    error = null;
    try {
      await backend.deleteContact(id);
      await loadContacts(contactQuery);
    } catch (err) {
      error = describe(err);
    }
  }

  // Signatures
  let signatures = $state<Signature[]>([]);
  let signatureForm = $state<SignatureInput | null>(null);

  function patchSignature<K extends keyof SignatureInput>(key: K, value: SignatureInput[K]) {
    if (signatureForm) signatureForm[key] = value;
  }

  function signaturePreview(body: string): string {
    const line = body
      .split('\n')
      .map((entry) => entry.trim())
      .find((entry) => entry.length > 0);
    if (!line) return '';
    return line.length > 80 ? `${line.slice(0, 80)}…` : line;
  }

  async function loadSignatures() {
    error = null;
    try {
      signatures = await backend.listSignatures();
    } catch (err) {
      error = describe(err);
    }
  }

  function newSignature() {
    signatureForm = { id: null, accountId: null, name: '', body: '', isDefault: false };
  }

  function editSignature(signature: Signature) {
    signatureForm = { ...signature };
  }

  async function saveSignature() {
    if (!signatureForm) return;
    error = null;
    try {
      await backend.saveSignature(signatureForm);
      signatureForm = null;
      await loadSignatures();
    } catch (err) {
      error = describe(err);
    }
  }

  async function removeSignature(id: number) {
    error = null;
    try {
      await backend.deleteSignature(id);
      await loadSignatures();
    } catch (err) {
      error = describe(err);
    }
  }

  // Sync
  let syncInterval = $state('10');
  let pending = $state(0);
  let syncStatus = $state<string | null>(null);
  let idlePush = $state(true);
  let notifications = $state(true);
  const HOOK_NEW_MAIL = 'hooks.newMail';
  const HOOK_SYNC_ERROR = 'hooks.syncError';
  let hookNewMail = $state('');
  let hookSyncError = $state('');
  let hookFeedback = $state<Record<string, { ok: boolean; text: string }>>({});

  async function saveHook(key: string, value: string) {
    try {
      await backend.setSetting(key, value.trim());
      hookFeedback = {
        ...hookFeedback,
        [key]: { ok: true, text: value.trim() ? 'Saved.' : 'Cleared.' }
      };
    } catch (err) {
      hookFeedback = { ...hookFeedback, [key]: { ok: false, text: describe(err) } };
    }
  }

  async function loadSync() {
    error = null;
    try {
      const [rawInterval, rawPush, rawNotify] = await Promise.all([
        backend.getSetting(SETTING_SYNC_INTERVAL),
        backend.getSetting('sync.idlePush'),
        backend.getSetting('ui.notifications')
      ]);
      syncInterval = rawInterval ?? '10';
      idlePush = rawPush !== '0';
      notifications = rawNotify !== '0';
      hookNewMail = (await backend.getSetting(HOOK_NEW_MAIL)) ?? '';
      hookSyncError = (await backend.getSetting(HOOK_SYNC_ERROR)) ?? '';
      pending = await backend.pendingOutbox();
    } catch (err) {
      error = describe(err);
    }
  }

  async function saveIdlePush() {
    error = null;
    try {
      await backend.setSetting('sync.idlePush', idlePush ? '1' : '0');
    } catch (err) {
      error = describe(err);
    }
  }

  async function saveNotifications() {
    error = null;
    try {
      await backend.setSetting('ui.notifications', notifications ? '1' : '0');
    } catch (err) {
      error = describe(err);
    }
  }

  async function saveSyncInterval() {
    error = null;
    const minutes = Math.max(0, Math.floor(Number(syncInterval) || 0));
    syncInterval = String(minutes);
    try {
      await backend.setSetting(SETTING_SYNC_INTERVAL, syncInterval);
    } catch (err) {
      error = describe(err);
    }
  }

  async function syncNow() {
    error = null;
    syncStatus = null;
    try {
      await backend.startSync(null);
      syncStatus = 'Sync started.';
    } catch (err) {
      error = describe(err);
    }
  }

  async function sendQueued() {
    error = null;
    syncStatus = null;
    try {
      await backend.flushOutbox();
      syncStatus = 'Sending queued mail.';
    } catch (err) {
      error = describe(err);
    }
  }

  // Import mail
  const IMPORT_ROLE_OPTIONS: { value: FolderRole; label: string }[] = [
    { value: 'inbox', label: 'Inbox' },
    { value: 'archive', label: 'Archive' },
    { value: 'sent', label: 'Sent' },
    { value: 'trash', label: 'Trash' }
  ];

  let importAccounts = $state<Account[]>([]);
  let importAccountId = $state('');
  let importRole = $state<FolderRole>('inbox');
  let importFile = $state<File | null>(null);
  let importStatus = $state<string | null>(null);
  let importFailed = $state(false);
  let importBusy = $state(false);

  const importAccountOptions = $derived(
    importAccounts.map((account) => ({
      value: String(account.id),
      label: account.displayName || account.email
    }))
  );

  async function loadImportAccounts() {
    try {
      importAccounts = await backend.listAccounts();
      if (!importAccountId && importAccounts.length > 0) {
        importAccountId = String(importAccounts[0].id);
      }
    } catch (err) {
      error = describe(err);
    }
  }

  async function runImport() {
    if (!importFile || !importAccountId) return;
    error = null;
    importStatus = null;
    importFailed = false;
    importBusy = true;
    try {
      const content = new Uint8Array(await importFile.arrayBuffer());
      const count = await backend.importMail(Number(importAccountId), importRole, content);
      importStatus = count === 1 ? 'Imported 1 message.' : `Imported ${count} messages.`;
      importFile = null;
    } catch (err) {
      importFailed = true;
      importStatus = describe(err);
    } finally {
      importBusy = false;
    }
  }

  // Updates
  type AvailableUpdate = { version: string; downloadAndInstall: () => Promise<void> };

  let availableUpdate = $state<AvailableUpdate | null>(null);
  let updateStatus = $state<string | null>(null);
  let updateFailed = $state(false);
  let updateBusy = $state(false);

  async function checkForUpdates() {
    updateStatus = null;
    availableUpdate = null;
    updateFailed = false;
    updateBusy = true;
    try {
      const { check } = await import('@tauri-apps/plugin-updater');
      const update = await check();
      if (update) {
        availableUpdate = update;
        updateStatus = `${info.name} ${update.version} is available.`;
      } else {
        updateStatus = `${info.name} is up to date`;
      }
    } catch (err) {
      updateFailed = true;
      updateStatus = describe(err);
    } finally {
      updateBusy = false;
    }
  }

  async function installUpdate() {
    if (!availableUpdate) return;
    updateStatus = null;
    updateFailed = false;
    updateBusy = true;
    try {
      await availableUpdate.downloadAndInstall();
      const { relaunch } = await import('@tauri-apps/plugin-process');
      await relaunch();
    } catch (err) {
      updateFailed = true;
      updateStatus = describe(err);
    } finally {
      updateBusy = false;
    }
  }

  function providerLabel(id: string): string {
    return providers.find((p) => p.id === id)?.label ?? id;
  }

  function kindLabel(account: Account): string {
    if (account.kind === 'protonApi') return 'Proton · unofficial';
    if (account.kind === 'protonBridge') return 'Proton Bridge';
    return 'IMAP / SMTP';
  }

  async function savePassword(accountId: number) {
    error = null;
    try {
      await backend.setAccountPassword(accountId, passwordDraft);
      passwordFor = null;
      passwordDraft = '';
      await onaccountschange();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  async function forgetPassword(accountId: number) {
    error = null;
    try {
      await backend.clearAccountPassword(accountId);
      await onaccountschange();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  async function loadProviderSignIn() {
    try {
      const [google, microsoft] = await Promise.all([
        backend.getSetting(oauthClientSetting('google')),
        backend.getSetting(oauthClientSetting('microsoft'))
      ]);
      clientDraft = { google: google ?? '', microsoft: microsoft ?? '' };
    } catch (err) {
      error = describe(err);
    }
  }

  async function saveClientId(providerId: string) {
    const value = (clientDraft[providerId] ?? '').trim();
    if (!value) return;
    try {
      await backend.setSetting(oauthClientSetting(providerId), value);
      clientFeedback = { ...clientFeedback, [providerId]: { text: 'Saved', ok: true } };
    } catch (err) {
      clientFeedback = { ...clientFeedback, [providerId]: { text: describe(err), ok: false } };
    }
  }

  async function connectAccount() {
    if (connectWaiting || !connectEmail.includes('@')) return;
    connectWaiting = true;
    connectOk = false;
    connectMessage = 'Waiting for your browser…';
    try {
      await backend.startOAuth({
        accountId: null,
        provider: connectProvider,
        email: connectEmail.trim(),
        displayName: null
      });
    } catch (err) {
      connectWaiting = false;
      connectMessage = describe(err);
    }
  }

  async function refreshOAuthStatus() {
    try {
      const entries = await Promise.all(
        accounts.map(async (account) => [account.id, await backend.oauthStatus(account.id)] as const)
      );
      const next: Record<number, boolean> = {};
      for (const [id, signedIn] of entries) next[id] = signedIn;
      accountOauth = next;
    } catch (err) {
      error = describe(err);
    }
  }

  async function signOutOAuth(accountId: number) {
    error = null;
    try {
      await backend.clearOAuth(accountId);
      await onaccountschange();
      await refreshOAuthStatus();
    } catch (err) {
      error = describe(err);
    }
  }

  async function syncAccount(accountId: number) {
    error = null;
    accountSync = { ...accountSync, [accountId]: 'Sync started.' };
    accountSyncOk = { ...accountSyncOk, [accountId]: true };
    try {
      await backend.startSync(accountId);
    } catch (err) {
      accountSync = { ...accountSync, [accountId]: describe(err) };
      accountSyncOk = { ...accountSyncOk, [accountId]: false };
    }
  }

  async function removeAccount(id: number) {
    error = null;
    try {
      await backend.deleteAccount(id);
      confirmId = null;
      await onaccountschange();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  $effect(() => {
    const menu: SideMenu = {
      title: 'Settings',
      sections: [
        {
          items: categories.map((entry) => ({
            id: entry.id,
            label: entry.label,
            icon: entry.icon,
            active: entry.id === category
          }))
        }
      ],
      onselect: (id) => {
        const next = categories.find((entry) => entry.id === id);
        if (next) category = next.id;
      }
    };
    sidemenu.current = menu;
    return () => {
      if (sidemenu.current === menu) sidemenu.current = null;
    };
  });

  $effect(() => {
    const active = category;
    if (active === 'rules') {
      void loadRules();
    } else if (active === 'contacts') {
      contactQuery = '';
      void loadContacts('');
      void loadBooks();
    } else if (active === 'tags') {
      void loadTags();
    } else if (active === 'signatures') {
      void loadSignatures();
    } else if (active === 'sync') {
      void loadSync();
    } else if (active === 'accounts') {
      void loadProviderSignIn();
      void loadImportAccounts();
      void loadIntervals();
    }
  });

  // Keep the per-account "Signed in" state in step with the account list.
  $effect(() => {
    if (category !== 'accounts') return;
    void accounts;
    if (accounts.length === 0) return;
    void refreshOAuthStatus();
  });

  onMount(() => {
    void loadLanguage();
    let cancelled = false;
    let unsubscribe: (() => void) | null = null;
    let stopOAuth: (() => void) | null = null;
    let stopSync: (() => void) | null = null;
    let stopContacts: (() => void) | null = null;
    void (async () => {
      try {
        const [provs, appInfo] = await Promise.all([backend.listProviders(), backend.appInfo()]);
        if (cancelled) return;
        providers = provs;
        info = appInfo;
      } catch (err) {
        if (!cancelled) error = err instanceof Error ? err.message : String(err);
      }
    })();
    void onOutboxEvent((event) => {
      pending = event.pending;
    }).then((fn) => {
      if (cancelled) fn();
      else unsubscribe = fn;
    });
    void onOAuthEvent((event) => {
      connectWaiting = false;
      if (event.error) {
        connectOk = false;
        connectMessage = event.error;
        return;
      }
      connectOk = true;
      connectMessage = `Signed in as ${event.email ?? 'your account'}.`;
      void (async () => {
        await onaccountschange();
        await refreshOAuthStatus();
      })();
    }).then((fn) => {
      if (cancelled) fn();
      else stopOAuth = fn;
    });
    void onSyncEvent((event) => {
      const report = event.report;
      accountSyncOk = { ...accountSyncOk, [event.accountId]: !event.error };
      accountSync = {
        ...accountSync,
        [event.accountId]: event.error
          ? event.error
          : report
            ? `${report.fetched} new message${report.fetched === 1 ? '' : 's'} in ${report.folders} folder${report.folders === 1 ? '' : 's'}.`
            : 'Sync finished.'
      };
    }).then((fn) => {
      if (cancelled) fn();
      else stopSync = fn;
    });
    void onContactsEvent((event) => {
      if (event.error) {
        bookOk = false;
        bookStatus = event.error;
        return;
      }
      bookOk = true;
      const cards = event.contacts === 1 ? '1 contact' : `${event.contacts} contacts`;
      const shelves = event.addressBooks === 1 ? '1 address book' : `${event.addressBooks} address books`;
      bookStatus = `Synced ${cards} from ${shelves}.`;
      void loadBooks();
      void loadContacts(contactQuery);
    }).then((fn) => {
      if (cancelled) fn();
      else stopContacts = fn;
    });
    return () => {
      cancelled = true;
      clearTimeout(contactTimer);
      unsubscribe?.();
      stopOAuth?.();
      stopSync?.();
      stopContacts?.();
    };
  });
</script>

<div class="scroll-area mx-auto flex h-full min-h-0 w-full max-w-3xl flex-col gap-3 pr-0.5">
  {#if error}
    <p class="shrink-0 text-xs text-destructive" role="alert">{error}</p>
  {/if}

  {#if category === 'appearance'}
    <section class="pt-1">
      <h2 class="font-display text-base font-semibold tracking-tight">Appearance</h2>
      <p class="mt-1 text-xs text-muted-foreground">
        Dark is the default; the choice is remembered on this device.
      </p>
      <div class="mt-3 flex gap-2">
        {#each [{ id: 'dark', label: 'Dark', icon: 'moon' }, { id: 'light', label: 'Light', icon: 'sun' }] as option (option.id)}
          <Button
            variant={theme === option.id ? 'default' : 'outline'}
            size="sm"
            onclick={() => theme !== option.id && ontheme()}
            aria-pressed={theme === option.id}
          >
            <Icon name={option.icon} size={14} /> {option.label}
          </Button>
        {/each}
      </div>
      <p class="mt-3 text-xs text-muted-foreground">
        Type: Sora for text, Heming for titles and the wordmark.
      </p>

      <div class="mt-4 h-px bg-border/60" aria-hidden="true"></div>

      <div class="mt-4 flex flex-wrap items-center gap-2">
        <span class="w-24 shrink-0 text-[13px] font-medium">{t('settings.language')}</span>
        <Select
          value={language}
          options={[
            { value: 'system', label: t('settings.language.system') },
            { value: 'en', label: t('settings.language.en') },
            { value: 'de', label: t('settings.language.de') }
          ]}
          onchange={(value) => void chooseLanguage(value)}
          ariaLabel={t('settings.language')}
          class="w-48"
        />
        {#if languageFeedback}
          <span class="min-w-0 text-[11px] text-muted-foreground" role="status">
            {languageFeedback}
          </span>
        {/if}
      </div>
    </section>
  {:else if category === 'accounts'}
    <section class="pt-1">
      <div class="flex items-start gap-3">
        <div class="min-w-0">
          <h2 class="font-display text-base font-semibold tracking-tight">Accounts</h2>
          <p class="mt-1 text-xs text-muted-foreground">
            Every account feeds the combined inbox; mail is labelled with the address it arrived on.
          </p>
        </div>
        <Button variant="secondary" size="sm" class="ml-auto shrink-0" onclick={onaddaccount}>
          <Icon name="plus" size={14} /> Add account
        </Button>
      </div>

      <h3 class="mt-4 font-display text-sm font-semibold tracking-tight">Provider sign-in</h3>
      <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
        A mail client cannot ship someone else's OAuth client, so Google and Microsoft sign-in uses a
        client ID from your own registration; the sign-in itself opens in your browser.
      </p>
      <div class="mt-2 divide-y divide-border/50">
        {#each oauthProviders as entry (entry.id)}
          <div class="flex flex-wrap items-center gap-2 py-3">
            <span class="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted/40">
              <ProviderLogo id={entry.id} label={entry.label} size={16} />
            </span>
            <span class="w-16 shrink-0 text-[13px] font-medium">{entry.label}</span>
            <Input
              value={clientDraft[entry.id] ?? ''}
              oninput={(e) => (clientDraft = { ...clientDraft, [entry.id]: e.currentTarget.value })}
              placeholder={entry.placeholder}
              autocomplete="off"
              spellcheck="false"
              aria-label={`${entry.label} OAuth client ID`}
              class="h-8 min-w-0 flex-1 text-xs"
            />
            <Button
              size="sm"
              onclick={() => void saveClientId(entry.id)}
              disabled={!(clientDraft[entry.id] ?? '').trim()}
            >
              Save
            </Button>
            {#if clientFeedback[entry.id]}
              <span
                class={cn(
                  'min-w-0 text-[11px]',
                  clientFeedback[entry.id].ok ? 'text-muted-foreground' : 'text-destructive'
                )}
                role="status"
              >
                {clientFeedback[entry.id].text}
              </span>
            {/if}
          </div>
        {/each}

        <div class="flex flex-wrap items-center gap-2 py-3">
          <Input
            type="email"
            value={connectEmail}
            oninput={(e) => (connectEmail = e.currentTarget.value)}
            placeholder="you@example.com"
            autocomplete="email"
            aria-label="Sign-in address"
            class="h-8 min-w-0 flex-1 text-xs"
          />
          <Select
            value={connectProvider}
            options={oauthProviders.map((entry) => ({ value: entry.id, label: entry.label }))}
            onchange={(value) => (connectProvider = value)}
            ariaLabel="Sign-in provider"
            class="w-36"
          />
          <Button
            size="sm"
            onclick={() => void connectAccount()}
            disabled={connectWaiting || !connectEmail.includes('@')}
          >
            {connectWaiting ? 'Waiting for your browser…' : 'Connect'}
          </Button>
          {#if connectMessage}
            <span
              class={cn('min-w-0 text-[11px]', connectOk ? 'text-muted-foreground' : 'text-destructive')}
              role="status"
            >
              {connectMessage}
            </span>
          {/if}
        </div>
      </div>

      <div class="my-4 h-px bg-border/60" aria-hidden="true"></div>

      {#if protonAccounts.length > 0}
        <p class="mt-3 rounded-lg bg-primary/10 px-3 py-2 text-xs leading-relaxed text-primary">
          Proton free-plan accounts connect through Proton's undocumented API. Mail may stop working
          without notice; this client is not affiliated with Proton AG. The official alternative is
          Proton Mail Bridge on a paid plan.
        </p>
      {/if}

      <div class="mt-3 divide-y divide-border/50">
        {#if accounts.length === 0}
          <p class="py-6 text-center text-xs text-muted-foreground">
            No accounts yet. Add Google, Microsoft, Proton, or any IMAP/SMTP provider.
          </p>
        {:else}
          {#each accounts as account (account.id)}
            <div class="py-3">
              <div class="flex items-center gap-3">
              {#if hasProviderLogo(account.provider)}
                <span class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted/40">
                  <ProviderLogo id={account.provider} label={providerLabel(account.provider)} size={18} />
                </span>
              {:else}
                <span
                  class="flex size-9 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
                  style:background={avatarTint(account.email)}
                >
                  {initials(account.displayName, account.email)}
                </span>
              {/if}
              <div class="min-w-0 flex-1">
                <p class="truncate text-[13px] font-medium">{account.displayName || account.email}</p>
                <p class="truncate text-[11px] text-muted-foreground">{account.email}</p>
              </div>
              <div class="hidden shrink-0 items-center gap-1.5 sm:flex">
                <Badge variant="outline">{providerLabel(account.provider)}</Badge>
                <Badge variant={account.kind === 'protonApi' ? 'accent' : 'secondary'}>
                  {kindLabel(account)}
                </Badge>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <Button
                  variant={account.id === activeAccountId ? 'secondary' : 'ghost'}
                  size="sm"
                  onclick={() => onaccountchange(account.id)}
                  disabled={account.id === activeAccountId}
                >
                  {account.id === activeAccountId ? 'Active' : 'Use'}
                </Button>
                {#if confirmId === account.id}
                  <Button variant="destructive" size="sm" onclick={() => void removeAccount(account.id)}>
                    Confirm
                  </Button>
                  <Button variant="ghost" size="sm" onclick={() => (confirmId = null)}>Cancel</Button>
                {:else}
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    class="hover:text-destructive"
                    onclick={() => (confirmId = account.id)}
                    aria-label="Remove account"
                    title="Remove account"
                  >
                    <Icon name="trash" size={14} />
                  </Button>
                {/if}
                </div>
              </div>

              <div class="mt-2.5 flex flex-wrap items-center gap-2 pl-12 text-[11px] text-muted-foreground">
                {#if account.imapHost}
                  <span class="font-mono">{account.imapHost}:{account.imapPort ?? '—'}</span>
                {/if}
                {#if accountOauth[account.id]}
                  <Badge variant="secondary">Signed in</Badge>
                  <Button variant="ghost" size="sm" onclick={() => void signOutOAuth(account.id)}>
                    Sign out
                  </Button>
                {:else}
                  {#if account.hasPassword}
                    <Badge variant="secondary">Password in keyring</Badge>
                  {:else}
                    <Badge variant="outline">No password</Badge>
                  {/if}

                  {#if passwordFor === account.id}
                    <Input
                      type="password"
                      value={passwordDraft}
                      oninput={(e) => (passwordDraft = e.currentTarget.value)}
                      placeholder="App password"
                      autocomplete="off"
                      class="h-7 w-44 text-xs"
                    />
                    <Button
                      size="sm"
                      onclick={() => void savePassword(account.id)}
                      disabled={!passwordDraft}
                    >
                      Save
                    </Button>
                    <Button variant="ghost" size="sm" onclick={() => (passwordFor = null)}>Cancel</Button>
                  {:else}
                    <Button
                      variant="ghost"
                      size="sm"
                      onclick={() => {
                        passwordFor = account.id;
                        passwordDraft = '';
                      }}
                    >
                      Set password
                    </Button>
                    {#if account.hasPassword}
                      <Button
                        variant="ghost"
                        size="sm"
                        class="hover:text-destructive"
                        onclick={() => void forgetPassword(account.id)}
                      >
                        Clear
                      </Button>
                    {/if}
                  {/if}
                {/if}

                <Button variant="ghost" size="sm" onclick={() => void syncAccount(account.id)}>
                  <Icon name="refresh" size={13} /> Sync now
                </Button>
                <span class="flex shrink-0 items-center gap-1.5">
                  <Input
                    value={intervalDraft[account.id] ?? ''}
                    oninput={(e) =>
                      (intervalDraft = {
                        ...intervalDraft,
                        [account.id]: e.currentTarget.value
                      })}
                    placeholder="Default"
                    inputmode="numeric"
                    aria-label={`Automatic sync interval for ${account.email}, in minutes`}
                    class="h-8 w-20 text-xs"
                  />
                  <span class="text-[11px] text-muted-foreground">min</span>
                  <Button variant="ghost" size="sm" onclick={() => void saveInterval(account.id)}>
                    Save
                  </Button>
                </span>
                {#if accountSync[account.id]}
                  <span
                    class={cn(
                      'min-w-0 text-[11px]',
                      accountSyncOk[account.id] ? 'text-muted-foreground' : 'text-destructive'
                    )}
                    role="status"
                  >
                    {accountSync[account.id]}
                  </span>
                {/if}
                {#if intervalFeedback[account.id]}
                  <span
                    class={cn(
                      'min-w-0 text-[11px]',
                      intervalFeedback[account.id].ok ? 'text-muted-foreground' : 'text-destructive'
                    )}
                    role="status"
                  >
                    {intervalFeedback[account.id].text}
                  </span>
                {/if}
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </section>

    <div class="my-6 h-px bg-border/60" aria-hidden="true"></div>

    <section class="pt-1">
      <h2 class="font-display text-base font-semibold tracking-tight">Import mail</h2>
      <p class="mt-1 text-xs text-muted-foreground">
        An mbox export from Thunderbird or another mail client imports into the chosen folder.
      </p>

      {#if browserPreview}
        <p class="mt-3 text-xs text-muted-foreground">Import needs the desktop build.</p>
      {:else}
        <div class="mt-3 flex flex-wrap items-center gap-2">
          <Select
            value={importAccountId}
            options={importAccountOptions}
            onchange={(value) => (importAccountId = value)}
            ariaLabel="Import account"
            class="w-48"
          />
          <Select
            value={importRole}
            options={IMPORT_ROLE_OPTIONS}
            onchange={(value) => (importRole = value as FolderRole)}
            ariaLabel="Target folder"
            class="w-32"
          />
          <input
            type="file"
            accept=".mbox,.eml,.txt,application/mbox,message/rfc822"
            class="h-9 text-xs text-muted-foreground file:mr-2 file:h-8 file:cursor-pointer file:rounded-md file:border file:border-input file:bg-transparent file:px-2.5 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent"
            onchange={(e) => (importFile = e.currentTarget.files?.[0] ?? null)}
          />
          <Button
            size="sm"
            onclick={() => void runImport()}
            disabled={!importFile || !importAccountId || importBusy}
          >
            Import
          </Button>
        </div>
        {#if importStatus}
          <p class={cn('mt-3 text-xs', importFailed ? 'text-destructive' : 'text-muted-foreground')}>
            {importStatus}
          </p>
        {/if}
      {/if}
    </section>

    <div class="my-6 h-px bg-border/60" aria-hidden="true"></div>

    <section class="pt-1">
      <h2 class="font-display text-base font-semibold tracking-tight">Provider catalogue</h2>
      <p class="mt-1 text-xs text-muted-foreground">
        {providers.length} presets, plus any standard IMAP/SMTP server.
      </p>
      <div
        class="mt-3 grid grid-cols-2 gap-px overflow-hidden rounded-lg bg-border/50 sm:grid-cols-3 lg:grid-cols-4"
      >
        {#each providers as preset (preset.id)}
          <div
            class="relative flex flex-col items-center gap-2 bg-background px-3 py-3.5 text-center"
            title={preset.label}
          >
            <span class="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted/40">
              <ProviderLogo id={preset.id} label={preset.label} size={18} />
            </span>
            <span class="w-full truncate text-[12px] font-medium">{preset.label}</span>
            {#if preset.experimental}
              <span
                class="absolute top-2 right-2 size-1.5 rounded-full bg-primary"
                title="Uses an unofficial API"
                aria-label="Unofficial API"
                role="img"
              ></span>
            {/if}
          </div>
        {/each}
      </div>
    </section>
  {:else if category === 'rules'}
    <section class="pt-1">
      <div class="flex items-start gap-3">
        <div class="min-w-0">
          <h2 class="font-display text-base font-semibold tracking-tight">Rules</h2>
          <p class="mt-1 text-xs text-muted-foreground">
            Rules file incoming mail that matches a condition.
          </p>
        </div>
        <div class="ml-auto flex shrink-0 items-center gap-2">
          <Button variant="ghost" size="sm" onclick={() => void runRules()}>Run rules now</Button>
          <Button variant="secondary" size="sm" onclick={newRule}>
            <Icon name="plus" size={14} /> Add rule
          </Button>
        </div>
      </div>

      {#if ruleResult}
        <p class="mt-3 text-xs text-muted-foreground">{ruleResult}</p>
      {/if}

      {#if ruleForm}
        <div class="mt-3 grid gap-2 border-t border-border/60 pt-3">
          <div class="grid gap-2 sm:grid-cols-2">
            <Input
              placeholder="Rule name"
              value={ruleForm.name}
              oninput={(e) => patchRule('name', e.currentTarget.value)}
            />
            <Input
              placeholder="Value to match"
              value={ruleForm.value}
              oninput={(e) => patchRule('value', e.currentTarget.value)}
            />
          </div>
          <div class="flex flex-wrap gap-2">
            <Select
              value={ruleForm.field}
              options={ruleFields}
              onchange={(value) => patchRule('field', value as RuleField)}
              ariaLabel="Field"
              class="w-32"
            />
            <Select
              value={ruleForm.operator}
              options={ruleOperators}
              onchange={(value) => patchRule('operator', value as RuleOperator)}
              ariaLabel="Operator"
              class="w-32"
            />
            <Select
              value={ruleForm.action}
              options={ruleActions}
              onchange={(value) => patchRule('action', value as RuleAction)}
              ariaLabel="Action"
              class="w-40"
            />
            {#if ruleForm.action === 'moveToRole'}
              <Select
                value={ruleForm.actionValue ?? 'archive'}
                options={roleOptions}
                onchange={(value) => patchRule('actionValue', value)}
                ariaLabel="Folder"
                class="w-32"
              />
            {/if}
          </div>
          <div class="flex justify-end gap-2">
            <Button variant="ghost" size="sm" onclick={() => (ruleForm = null)}>Cancel</Button>
            <Button
              size="sm"
              onclick={() => void saveRule()}
              disabled={!ruleForm.name.trim() || !ruleForm.value.trim()}
            >
              Save
            </Button>
          </div>
        </div>
      {/if}

      <div class="mt-3 divide-y divide-border/50">
        {#if rules.length === 0}
          <p class="py-6 text-center text-xs text-muted-foreground">
            No rules yet. Add one to file incoming mail automatically.
          </p>
        {:else}
          {#each rules as rule (rule.id)}
            <div class="flex items-center gap-3 py-3">
              <input
                type="checkbox"
                class="size-4 shrink-0 cursor-pointer accent-primary"
                checked={rule.enabled}
                onchange={() => void toggleRule(rule)}
                aria-label="Enable rule"
              />
              <div class="min-w-0 flex-1">
                <p class="truncate text-[13px] font-medium">{rule.name}</p>
                <p class="truncate text-[11px] text-muted-foreground">{ruleSummary(rule)}</p>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <Button variant="ghost" size="sm" onclick={() => editRule(rule)}>Edit</Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="hover:text-destructive"
                  onclick={() => void removeRule(rule.id)}
                  aria-label="Delete rule"
                  title="Delete rule"
                >
                  <Icon name="trash" size={14} />
                </Button>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </section>
  {:else if category === 'contacts'}
    <section class="pt-1">
      <div class="flex items-start gap-3">
        <div class="min-w-0">
          <h2 class="font-display text-base font-semibold tracking-tight">Contacts</h2>
          <p class="mt-1 text-xs text-muted-foreground">
            Saved people appear in composer autocomplete.
          </p>
        </div>
        <Button variant="secondary" size="sm" class="ml-auto shrink-0" onclick={newContact}>
          <Icon name="plus" size={14} /> Add contact
        </Button>
      </div>

      <div class="mt-4 border-t border-border/60 pt-4">
        <h3 class="text-[13px] font-medium">Contacts sync</h3>
        <p class="mt-1 text-xs text-muted-foreground">
          Pull and edit contacts on a CardDAV server such as iCloud, Fastmail or Nextcloud.
        </p>
        {#if browserPreview}
          <p class="mt-2 text-xs text-muted-foreground">Contacts sync needs the desktop build.</p>
        {:else}
          {#if books.length > 0}
            <div class="mt-2 divide-y divide-border/50">
              {#each books as book (book.id)}
                <div class="flex items-center gap-3 py-2">
                  <div class="min-w-0 flex-1">
                    <p class="truncate text-[13px]">{book.name}</p>
                    <p class="truncate text-[11px] text-muted-foreground">{book.url}</p>
                  </div>
                  {#if book.accountId != null}
                    <Button variant="ghost" size="sm" onclick={() => void syncBooks(book.accountId ?? null)}>
                      Sync now
                    </Button>
                    <Button variant="ghost" size="sm" onclick={() => void disconnectBook(book.accountId ?? 0)}>
                      Disconnect
                    </Button>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
          <div class="mt-2 flex flex-wrap items-center gap-2">
            <Select
              value={bookAccountId}
              options={accountOptions}
              onchange={(value) => (bookAccountId = value)}
              ariaLabel="Account"
              class="w-40"
            />
            <Input
              placeholder="Address book URL"
              value={bookUrl}
              oninput={(e) => (bookUrl = e.currentTarget.value)}
              class="w-56"
            />
            <Input
              placeholder="Username (optional)"
              value={bookUsername}
              oninput={(e) => (bookUsername = e.currentTarget.value)}
              class="w-40"
            />
            <Input
              type="password"
              placeholder="Password"
              value={bookPassword}
              oninput={(e) => (bookPassword = e.currentTarget.value)}
              class="w-36"
            />
            <Button
              size="sm"
              onclick={() => void connectBook()}
              disabled={bookBusy || !bookAccountId || !bookUrl.trim() || !bookPassword}
            >
              Connect
            </Button>
            {#if books.length > 0}
              <Button variant="secondary" size="sm" onclick={() => void syncBooks(null)}>Sync all</Button>
            {/if}
          </div>
          {#if bookStatus}
            <p
              class={cn('mt-2 text-xs', bookOk ? 'text-muted-foreground' : 'text-destructive')}
              role="status"
            >
              {bookStatus}
            </p>
          {/if}
        {/if}
      </div>

      <div class="relative mt-3">
        <span class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted-foreground">
          <Icon name="search" size={14} />
        </span>
        <Input
          placeholder="Search contacts"
          value={contactQuery}
          oninput={(e) => onContactQuery(e.currentTarget.value)}
          class="pl-8"
        />
      </div>

      {#if contactForm}
        <div class="mt-3 grid gap-2 border-t border-border/60 pt-3">
          <div class="grid gap-2 sm:grid-cols-2">
            <Input
              placeholder="Name"
              value={contactForm.name}
              oninput={(e) => patchContact('name', e.currentTarget.value)}
            />
            <Input
              placeholder="Email"
              value={contactForm.email}
              oninput={(e) => patchContact('email', e.currentTarget.value)}
            />
          </div>
          <Input
            placeholder="Organization"
            value={contactForm.organization ?? ''}
            oninput={(e) => patchContact('organization', e.currentTarget.value || null)}
          />
          <Textarea
            placeholder="Notes"
            class="min-h-16"
            value={contactForm.notes ?? ''}
            oninput={(e) => patchContact('notes', e.currentTarget.value || null)}
          ></Textarea>
          <div class="flex justify-end gap-2">
            <Button variant="ghost" size="sm" onclick={() => (contactForm = null)}>Cancel</Button>
            <Button
              size="sm"
              onclick={() => void saveContact()}
              disabled={!contactForm.name.trim() || !contactForm.email.trim()}
            >
              Save
            </Button>
          </div>
        </div>
      {/if}

      <div class="mt-3 divide-y divide-border/50">
        {#if contacts.length === 0}
          <p class="py-6 text-center text-xs text-muted-foreground">
            {contactQuery.trim() ? 'No contacts match that search.' : 'No contacts yet.'}
          </p>
        {:else}
          {#each contacts as contact (contact.id)}
            <div class="flex items-center gap-3 py-3">
              <div class="min-w-0 flex-1">
                <p class="truncate text-[13px] font-medium">{contact.name || contact.email}</p>
                <p class="truncate text-[11px] text-muted-foreground">
                  {contact.email}{#if contact.organization} · {contact.organization}{/if}
                </p>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <Button variant="ghost" size="sm" onclick={() => editContact(contact)}>Edit</Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="hover:text-destructive"
                  onclick={() => void removeContact(contact.id)}
                  aria-label="Delete contact"
                  title="Delete contact"
                >
                  <Icon name="trash" size={14} />
                </Button>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </section>
  {:else if category === 'tags'}
    <section class="pt-1">
      <div class="flex items-start gap-3">
        <div class="min-w-0">
          <h2 class="font-display text-base font-semibold tracking-tight">Tags</h2>
          <p class="mt-1 text-xs text-muted-foreground">
            Tags label mail with a colour and become a filter in the mail sidebar.
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          class="ml-auto shrink-0"
          onclick={() => {
            tagError = null;
            tagDraft = { id: null, name: '', color: TAG_COLORS[0] };
          }}
        >
          <Icon name="plus" size={14} /> New tag
        </Button>
      </div>

      <div class="mt-3 flex flex-wrap items-center gap-2">
        <Input
          value={tagDraft.name}
          oninput={(e) => (tagDraft = { ...tagDraft, name: e.currentTarget.value })}
          placeholder="Tag name"
          aria-label="Tag name"
          class="h-8 w-40 text-xs"
        />
        <span class="flex items-center gap-1">
          {#each TAG_COLORS as color (color)}
            <button
              type="button"
              class={cn(
                'size-5 rounded-full ring-offset-2 ring-offset-background transition-shadow',
                tagDraft.color === color && 'ring-2 ring-ring/70'
              )}
              style:background={color}
              aria-label={`Use colour ${color}`}
              aria-pressed={tagDraft.color === color}
              onclick={() => (tagDraft = { ...tagDraft, color })}
            ></button>
          {/each}
        </span>
        <Button
          size="sm"
          onclick={() => void saveTagDraft()}
          disabled={tagBusy || !tagDraft.name.trim()}
        >
          {tagDraft.id === null ? 'Create' : 'Save'}
        </Button>
        {#if tagDraft.id !== null}
          <Button
            variant="ghost"
            size="sm"
            onclick={() => (tagDraft = { id: null, name: '', color: TAG_COLORS[0] })}
          >
            Cancel
          </Button>
        {/if}
        {#if tagError}
          <span class="min-w-0 text-[11px] text-destructive" role="alert">{tagError}</span>
        {/if}
      </div>

      <div class="mt-3 divide-y divide-border/50">
        {#if tagList.length === 0}
          <p class="py-6 text-center text-xs text-muted-foreground">No tags yet.</p>
        {:else}
          {#each tagList as tag (tag.id)}
            <div class="flex items-center gap-3 py-3">
              <span class="size-2.5 shrink-0 rounded-full" style:background={tag.color}></span>
              <span class="min-w-0 flex-1 truncate text-[13px] font-medium">{tag.name}</span>
              <div class="flex shrink-0 items-center gap-1">
                <Button variant="ghost" size="sm" onclick={() => editTag(tag)}>Edit</Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="hover:text-destructive"
                  onclick={() => void removeTag(tag.id)}
                  aria-label={`Delete tag ${tag.name}`}
                  title={`Delete tag ${tag.name}`}
                >
                  <Icon name="trash" size={14} />
                </Button>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </section>
  {:else if category === 'signatures'}
    <section class="pt-1">
      <div class="flex items-start gap-3">
        <div class="min-w-0">
          <h2 class="font-display text-base font-semibold tracking-tight">Signatures</h2>
          <p class="mt-1 text-xs text-muted-foreground">
            Signatures are appended when writing a message.
          </p>
        </div>
        <Button variant="secondary" size="sm" class="ml-auto shrink-0" onclick={newSignature}>
          <Icon name="plus" size={14} /> Add signature
        </Button>
      </div>

      {#if signatureForm}
        <div class="mt-3 grid gap-2 border-t border-border/60 pt-3">
          <div class="grid gap-2 sm:grid-cols-2">
            <Input
              placeholder="Name"
              value={signatureForm.name}
              oninput={(e) => patchSignature('name', e.currentTarget.value)}
            />
            <Select
              value={signatureForm.accountId == null ? '' : String(signatureForm.accountId)}
              options={[{ value: '', label: 'All accounts' }, ...accountOptions]}
              onchange={(value) => patchSignature('accountId', value ? Number(value) : null)}
              ariaLabel="Applies to"
              class="w-full"
            />
          </div>
          <Textarea
            placeholder="Signature body"
            class="min-h-20"
            value={signatureForm.body}
            oninput={(e) => patchSignature('body', e.currentTarget.value)}
          ></Textarea>
          <label class="flex items-center gap-2 text-xs text-muted-foreground">
            <input
              type="checkbox"
              class="size-4 cursor-pointer accent-primary"
              checked={signatureForm.isDefault}
              onchange={(e) => patchSignature('isDefault', e.currentTarget.checked)}
            />
            Use as default signature
          </label>
          <div class="flex justify-end gap-2">
            <Button variant="ghost" size="sm" onclick={() => (signatureForm = null)}>Cancel</Button>
            <Button size="sm" onclick={() => void saveSignature()} disabled={!signatureForm.name.trim()}>
              Save
            </Button>
          </div>
        </div>
      {/if}

      <div class="mt-3 divide-y divide-border/50">
        {#if signatures.length === 0}
          <p class="py-6 text-center text-xs text-muted-foreground">No signatures yet.</p>
        {:else}
          {#each signatures as signature (signature.id)}
            <div class="flex items-center gap-3 py-3">
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                  <p class="truncate text-[13px] font-medium">{signature.name}</p>
                  {#if signature.isDefault}
                    <Badge variant="accent">Default</Badge>
                  {/if}
                </div>
                <p class="truncate text-[11px] text-muted-foreground">
                  {signaturePreview(signature.body) || 'Empty'}
                </p>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <Button variant="ghost" size="sm" onclick={() => editSignature(signature)}>Edit</Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="hover:text-destructive"
                  onclick={() => void removeSignature(signature.id)}
                  aria-label="Delete signature"
                  title="Delete signature"
                >
                  <Icon name="trash" size={14} />
                </Button>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </section>
  {:else if category === 'sync'}
    <section class="pt-1">
      <h2 class="font-display text-base font-semibold tracking-tight">Sync</h2>
      <p class="mt-1 text-xs text-muted-foreground">How often mail is checked, in minutes.</p>
      <div class="mt-3 flex items-center gap-2">
        <Input
          type="number"
          min="0"
          step="1"
          class="w-24"
          value={syncInterval}
          oninput={(e) => (syncInterval = e.currentTarget.value)}
          onchange={() => void saveSyncInterval()}
        />
        <span class="text-xs text-muted-foreground">minutes between checks</span>
      </div>
      <p class="mt-2 text-xs text-muted-foreground">Set 0 to turn background sync off.</p>

      <div class="mt-4 h-px bg-border/60" aria-hidden="true"></div>

      <div class="divide-y divide-border/50">
        <label class="flex cursor-pointer items-start gap-3 py-3">
          <input
            type="checkbox"
            class="mt-0.5 size-4 shrink-0 cursor-pointer accent-primary"
            checked={idlePush}
            onchange={(e) => {
              idlePush = e.currentTarget.checked;
              void saveIdlePush();
            }}
          />
          <span class="min-w-0">
            <span class="block text-[13px] font-medium">Push new mail</span>
            <span class="mt-0.5 block text-[11px] text-muted-foreground">
              Hold a connection open so mail arrives the moment the server sees it.
            </span>
          </span>
        </label>
        <label class="flex cursor-pointer items-start gap-3 py-3">
          <input
            type="checkbox"
            class="mt-0.5 size-4 shrink-0 cursor-pointer accent-primary"
            checked={notifications}
            onchange={(e) => {
              notifications = e.currentTarget.checked;
              void saveNotifications();
            }}
          />
          <span class="min-w-0">
            <span class="block text-[13px] font-medium">Desktop notifications</span>
            <span class="mt-0.5 block text-[11px] text-muted-foreground">
              Desktop notifications for new mail and calendar reminders.
            </span>
          </span>
        </label>
      </div>

      <div class="mt-4 h-px bg-border/60" aria-hidden="true"></div>

      <h3 class="mt-4 font-display text-sm font-semibold tracking-tight">Commands</h3>
      <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
        Run a shell command when something happens. The event arrives as JSON on standard input and in
        <code>TRPN_EVENT</code> and <code>TRPN_PAYLOAD</code>; output is discarded.
      </p>
      <div class="mt-3 divide-y divide-border/50">
        <div class="flex flex-wrap items-center gap-2 py-3">
          <span class="w-24 shrink-0 text-[13px] font-medium">New mail</span>
          <Input
            value={hookNewMail}
            oninput={(e) => (hookNewMail = e.currentTarget.value)}
            placeholder="notify-send 'New mail'"
            autocomplete="off"
            spellcheck="false"
            aria-label="Command to run when new mail arrives"
            class="h-8 min-w-0 flex-1 font-mono text-xs"
          />
          <Button size="sm" onclick={() => void saveHook(HOOK_NEW_MAIL, hookNewMail)}>Save</Button>
          {#if hookFeedback[HOOK_NEW_MAIL]}
            <span
              class={cn(
                'min-w-0 text-[11px]',
                hookFeedback[HOOK_NEW_MAIL].ok ? 'text-muted-foreground' : 'text-destructive'
              )}
              role="status"
            >
              {hookFeedback[HOOK_NEW_MAIL].text}
            </span>
          {/if}
        </div>
        <div class="flex flex-wrap items-center gap-2 py-3">
          <span class="w-24 shrink-0 text-[13px] font-medium">Sync failure</span>
          <Input
            value={hookSyncError}
            oninput={(e) => (hookSyncError = e.currentTarget.value)}
            placeholder="logger -t trpn.mail"
            autocomplete="off"
            spellcheck="false"
            aria-label="Command to run when a sync pass fails"
            class="h-8 min-w-0 flex-1 font-mono text-xs"
          />
          <Button size="sm" onclick={() => void saveHook(HOOK_SYNC_ERROR, hookSyncError)}>Save</Button>
          {#if hookFeedback[HOOK_SYNC_ERROR]}
            <span
              class={cn(
                'min-w-0 text-[11px]',
                hookFeedback[HOOK_SYNC_ERROR].ok ? 'text-muted-foreground' : 'text-destructive'
              )}
              role="status"
            >
              {hookFeedback[HOOK_SYNC_ERROR].text}
            </span>
          {/if}
        </div>
      </div>

      <div class="mt-4 h-px bg-border/60" aria-hidden="true"></div>

      <div class="mt-4 flex items-center gap-3">
        <div class="min-w-0 flex-1">
          <p class="text-[13px] font-medium">Check all accounts now</p>
          <p class="mt-0.5 text-[11px] text-muted-foreground">Fetches new mail immediately.</p>
        </div>
        <Button variant="secondary" size="sm" class="shrink-0" onclick={() => void syncNow()}>
          Sync now
        </Button>
      </div>

      <div class="mt-4 h-px bg-border/60" aria-hidden="true"></div>

      <div class="mt-4 flex items-center gap-3">
        <div class="min-w-0 flex-1">
          <p class="text-[13px] font-medium">Queued mail</p>
          <p class="mt-0.5 text-[11px] text-muted-foreground">
            {pending === 0
              ? 'Nothing waiting to send.'
              : pending === 1
                ? '1 message waiting to send.'
                : `${pending} messages waiting to send.`}
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          class="shrink-0"
          onclick={() => void sendQueued()}
          disabled={pending === 0}
        >
          Send queued mail now
        </Button>
      </div>

      {#if syncStatus}
        <p class="mt-3 text-xs text-muted-foreground">{syncStatus}</p>
      {/if}
    </section>
  {:else}
    <section class="pt-1">
      <h2 class="font-display text-base font-semibold tracking-tight">About</h2>
      <p class="mt-1 text-[13px] font-medium">{info.name} v{info.version}</p>
      <ul class="mt-2 space-y-1 text-xs text-muted-foreground">
        <li>Fast native shell: Tauri 2 with a Rust core and SQLite storage on this device.</li>
        <li>No telemetry, no cloud sync. Google, Microsoft, Proton, and IMAP accounts are the only network peers.</li>
        <li>Shortcuts: Ctrl+1 mail, Ctrl+2 calendar, Ctrl+3 notes, Ctrl+4 settings.</li>
        <li>Brand marks come from simple-icons and each vendor's own favicon.</li>
      </ul>
    </section>
  {/if}
</div>
