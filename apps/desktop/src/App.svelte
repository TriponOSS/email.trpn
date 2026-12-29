<script lang="ts">
  import { onMount } from 'svelte';
  import { fade, fly } from 'svelte/transition';
  import Sidebar from './lib/Sidebar.svelte';
  import Topbar from './lib/Topbar.svelte';
  import MailView from './lib/MailView.svelte';
  import CalendarView from './lib/CalendarView.svelte';
  import NotesView from './lib/NotesView.svelte';
  import SettingsView from './lib/SettingsView.svelte';
  import AddAccountDialog from './lib/AddAccountDialog.svelte';
  import CommandPalette from './lib/CommandPalette.svelte';
  import { backend, browserPreview } from './lib/backend';
  import { localeFor, setLocale, t } from './lib/i18n.svelte';
  import type { Account, AppInfo, ProviderPreset, ViewId } from './lib/types';

  let view = $state<ViewId>('mail');
  let theme = $state<'light' | 'dark'>('dark');
  let appInfo = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let accounts = $state<Account[]>([]);
  let activeAccountId = $state<number | null>(null);
  let providers = $state<ProviderPreset[]>([]);
  let showAddAccount = $state(false);
  let paletteOpen = $state(false);
  let mailSearchTerm = $state<string | null>(null);
  let instant = $state(false);

  async function refreshAccounts() {
    accounts = await backend.listAccounts();
    if (activeAccountId !== null && !accounts.some((a) => a.id === activeAccountId)) {
      activeAccountId = accounts[0]?.id ?? null;
    }
  }

  function applyTheme(next: 'light' | 'dark') {
    theme = next;
    document.documentElement.dataset.theme = next;
    try {
      localStorage.setItem('trpn-theme', next);
    } catch {
      // Storage can be unavailable in restricted webviews; theme still applies for the session.
    }
  }

  function switchAccount(id: number) {
    activeAccountId = id;
    view = 'mail';
  }

  onMount(() => {
    let stored: string | null = null;
    try {
      stored = localStorage.getItem('trpn-theme');
    } catch {
      stored = null;
    }
    applyTheme(stored === 'light' ? 'light' : 'dark');

    try {
      instant = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    } catch {
      instant = false;
    }

    void (async () => {
      try {
        setLocale(localeFor(await backend.getSetting('ui.language')));
      } catch {
        setLocale(localeFor(null));
      }
      try {
        appInfo = await backend.appInfo();
      } catch {
        // Keep the built-in defaults.
      }
      try {
        providers = await backend.listProviders();
      } catch {
        providers = [];
      }
      try {
        const loaded = await backend.listAccounts();
        accounts = loaded;
        if (activeAccountId === null && loaded.length > 0) activeAccountId = loaded[0].id;
      } catch {
        // Mail view surfaces load errors in place.
      }
    })();

    const shortcuts: Record<string, ViewId> = {
      '1': 'mail',
      '2': 'calendar',
      '3': 'notes',
      '4': 'settings'
    };
    const onKeydown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      if (event.key === 'k' || event.key === 'K') {
        event.preventDefault();
        if (!showAddAccount) paletteOpen = !paletteOpen;
        return;
      }
      const target = shortcuts[event.key];
      if (!target) return;
      event.preventDefault();
      if (paletteOpen) return;
      view = target;
    };
    window.addEventListener('keydown', onKeydown);
    return () => window.removeEventListener('keydown', onKeydown);
  });
</script>

<div class="flex h-dvh overflow-hidden bg-background p-3 text-foreground">
  <a
    href="#main"
    class="sr-only rounded-md bg-card px-3 py-2 text-sm text-foreground focus:not-sr-only focus:absolute focus:top-3 focus:left-3 focus:z-50 focus:ring-2 focus:ring-ring/60"
  >
    {t('app.skip')}
  </a>
  <Sidebar />

  <div class="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
    <Topbar
      {view}
      preview={browserPreview}
      version={appInfo.version}
      {theme}
      onviewchange={(next) => (view = next)}
      ontheme={() => applyTheme(theme === 'dark' ? 'light' : 'dark')}
    />

    <main
      id="main"
      tabindex="-1"
      class="relative min-h-0 flex-1 overflow-hidden rounded-lg bg-secondary/30 p-2.5 outline-none"
    >
      {#key view}
        <div
          class="h-full"
          in:fly={{ y: 10, duration: instant ? 0 : 240 }}
          out:fade={{ duration: instant ? 0 : 120 }}
        >
          {#if view === 'mail'}
            <MailView
              {accounts}
              {activeAccountId}
              searchTerm={mailSearchTerm}
              onaccountchange={switchAccount}
              onaddaccount={() => (showAddAccount = true)}
              onsearchconsumed={() => (mailSearchTerm = null)}
            />
          {:else if view === 'calendar'}
            <CalendarView />
          {:else if view === 'notes'}
            <NotesView />
          {:else}
            <SettingsView
              {accounts}
              {activeAccountId}
              {theme}
              ontheme={() => applyTheme(theme === 'dark' ? 'light' : 'dark')}
              onaccountchange={switchAccount}
              onaddaccount={() => (showAddAccount = true)}
              onaccountschange={refreshAccounts}
            />
          {/if}
        </div>
      {/key}
    </main>
  </div>
</div>

{#if paletteOpen}
  <CommandPalette
    {instant}
    onclose={() => (paletteOpen = false)}
    onnavigate={(next) => (view = next)}
    onthemetoggle={() => applyTheme(theme === 'dark' ? 'light' : 'dark')}
    onaddaccount={() => (showAddAccount = true)}
    onsearch={(term) => {
      mailSearchTerm = term;
      view = 'mail';
    }}
  />
{/if}

{#if showAddAccount}
  <AddAccountDialog
    {providers}
    onclose={() => (showAddAccount = false)}
    oncreated={async (account) => {
      await refreshAccounts();
      switchAccount(account.id);
    }}
  />
{/if}
