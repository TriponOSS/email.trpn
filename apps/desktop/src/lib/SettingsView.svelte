<script lang="ts">
  import { onMount } from 'svelte';
  import { backend, SETTING_SYNC_INTERVAL, onOutboxEvent } from './backend';
  import type {
    Account,
    AppInfo,
    ProviderPreset,
    Rule,
    RuleAction,
    RuleField,
    RuleInput,
    RuleOperator,
    Contact,
    ContactInput,
    Signature,
    SignatureInput
  } from './types';
  import { avatarTint, initials } from './format';
  import { sidemenu, type SideMenu } from './sidemenu.svelte';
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

  type Category = 'appearance' | 'accounts' | 'rules' | 'contacts' | 'signatures' | 'sync' | 'about';

  const categories: Array<{ id: Category; label: string; icon: string }> = [
    { id: 'appearance', label: 'Appearance', icon: 'sun' },
    { id: 'accounts', label: 'Accounts', icon: 'mail' },
    { id: 'rules', label: 'Rules', icon: 'check' },
    { id: 'contacts', label: 'Contacts', icon: 'note' },
    { id: 'signatures', label: 'Signatures', icon: 'compose' },
    { id: 'sync', label: 'Sync', icon: 'refresh' },
    { id: 'about', label: 'About', icon: 'shield' }
  ];

  let category = $state<Category>('appearance');
  let providers = $state<ProviderPreset[]>([]);
  let info = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let confirmId = $state<number | null>(null);
  let passwordFor = $state<number | null>(null);
  let passwordDraft = $state('');
  let error = $state<string | null>(null);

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

  async function loadSync() {
    error = null;
    try {
      const raw = await backend.getSetting(SETTING_SYNC_INTERVAL);
      syncInterval = raw ?? '10';
      pending = await backend.pendingOutbox();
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
    } else if (active === 'signatures') {
      void loadSignatures();
    } else if (active === 'sync') {
      void loadSync();
    }
  });

  onMount(() => {
    let cancelled = false;
    let unsubscribe: (() => void) | null = null;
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
    return () => {
      cancelled = true;
      clearTimeout(contactTimer);
      unsubscribe?.();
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
              </div>
            </div>
          {/each}
        {/if}
      </div>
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
