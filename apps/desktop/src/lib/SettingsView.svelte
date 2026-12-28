<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Account, AppInfo, ProviderPreset } from './types';
  import { avatarTint, initials } from './format';
  import { sidemenu, type SideMenu } from './sidemenu.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Input from './components/ui/Input.svelte';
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

  type Category = 'appearance' | 'accounts' | 'about';

  const categories: Array<{ id: Category; label: string; icon: string }> = [
    { id: 'appearance', label: 'Appearance', icon: 'sun' },
    { id: 'accounts', label: 'Accounts', icon: 'mail' },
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

  onMount(() => {
    let cancelled = false;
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
    return () => {
      cancelled = true;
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
