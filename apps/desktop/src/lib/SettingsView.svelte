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
  import Card from './components/ui/Card.svelte';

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

  type Category = 'appearance' | 'accounts' | 'providers' | 'about';

  const categories: Array<{ id: Category; label: string; sub: string; icon: string }> = [
    { id: 'appearance', label: 'Appearance', sub: 'Theme', icon: 'sun' },
    { id: 'accounts', label: 'Accounts', sub: 'Inboxes and providers', icon: 'mail' },
    { id: 'providers', label: 'Providers', sub: 'Presets and servers', icon: 'folder' },
    { id: 'about', label: 'About', sub: 'Version and policies', icon: 'shield' }
  ];

  let category = $state<Category>('appearance');
  let providers = $state<ProviderPreset[]>([]);
  let info = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let confirmId = $state<number | null>(null);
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
            sub: entry.sub,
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
    <Card class="p-4">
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
    </Card>
  {:else if category === 'accounts'}
    <Card class="p-4">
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

      <div class="mt-3 space-y-2">
        {#if accounts.length === 0}
          <p class="rounded-lg bg-background/50 px-3 py-6 text-center text-xs text-muted-foreground">
            No accounts yet. Add Google, Microsoft, Proton, or any IMAP/SMTP provider.
          </p>
        {:else}
          {#each accounts as account (account.id)}
            <div class="flex items-center gap-3 rounded-lg bg-background/50 p-3">
              <span
                class="flex size-9 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
                style:background={avatarTint(account.email)}
              >
                {initials(account.displayName, account.email)}
              </span>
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
          {/each}
        {/if}
      </div>
    </Card>
  {:else if category === 'providers'}
    <Card class="p-4">
      <h2 class="font-display text-base font-semibold tracking-tight">Supported providers</h2>
      <p class="mt-1 text-xs text-muted-foreground">
        {providers.length} presets, plus any standard IMAP/SMTP server. Sign-in flows land with mail
        sync in M1.
      </p>
      <div class="mt-3 grid gap-2 sm:grid-cols-2">
        {#each providers as preset (preset.id)}
          <div class={cn('rounded-lg bg-background/50 p-3', preset.experimental && 'ring-1 ring-primary/30 ring-inset')}>
            <div class="flex items-center gap-2">
              <p class="truncate text-[13px] font-medium">{preset.label}</p>
              {#if preset.experimental}
                <Badge variant="accent">unofficial</Badge>
              {/if}
            </div>
            <p class="mt-1 font-mono text-[10px] text-muted-foreground">
              {preset.auth === 'oauth2'
                ? 'OAuth2'
                : preset.auth === 'appPassword'
                  ? 'App password'
                  : 'Password'}
              {#if preset.imapHost}
                · {preset.imapHost}:{preset.imapPort}
              {/if}
            </p>
            {#if preset.caldavUrl}
              <p class="mt-0.5 truncate font-mono text-[10px] text-muted-foreground">
                CalDAV · {preset.caldavUrl}
              </p>
            {/if}
          </div>
        {/each}
      </div>
    </Card>
  {:else}
    <Card class="p-4">
      <h2 class="font-display text-base font-semibold tracking-tight">About</h2>
      <p class="mt-1 text-[13px] font-medium">{info.name} v{info.version}</p>
      <ul class="mt-2 space-y-1 text-xs text-muted-foreground">
        <li>Fast native shell: Tauri 2 with a Rust core and SQLite storage on this device.</li>
        <li>No telemetry, no cloud sync. Google, Microsoft, Proton, and IMAP accounts are the only network peers.</li>
        <li>Shortcuts: Ctrl+1 mail, Ctrl+2 calendar, Ctrl+3 notes, Ctrl+4 settings.</li>
      </ul>
    </Card>
  {/if}
</div>
