<script lang="ts">
  import { onMount } from 'svelte';
  import Sidebar from './lib/Sidebar.svelte';
  import Topbar from './lib/Topbar.svelte';
  import MailView from './lib/MailView.svelte';
  import CalendarView from './lib/CalendarView.svelte';
  import NotesView from './lib/NotesView.svelte';
  import WalletsView from './lib/WalletsView.svelte';
  import { backend, demoMode } from './lib/backend';
  import type { Account, AppInfo, ViewId } from './lib/types';

  let view = $state<ViewId>('mail');
  let theme = $state<'light' | 'dark'>('dark');
  let appInfo = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let accounts = $state<Account[]>([]);
  let activeAccountId = $state<number | null>(null);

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

    void (async () => {
      try {
        const info = await backend.appInfo();
        appInfo = info;
      } catch {
        // Keep the built-in defaults.
      }
      try {
        const loaded = await backend.listAccounts();
        accounts = loaded;
        if (activeAccountId === null && loaded.length > 0) {
          activeAccountId = loaded[0].id;
        }
      } catch {
        // Mail view surfaces load errors in place.
      }
    })();

    const shortcuts: Record<string, ViewId> = {
      '1': 'mail',
      '2': 'calendar',
      '3': 'notes',
      '4': 'wallets'
    };
    const onKeydown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const target = shortcuts[event.key];
      if (!target) return;
      event.preventDefault();
      view = target;
    };
    window.addEventListener('keydown', onKeydown);
    return () => window.removeEventListener('keydown', onKeydown);
  });
</script>

<div class="flex h-dvh overflow-hidden bg-background p-3 text-foreground">
  <Sidebar
    {view}
    {accounts}
    {activeAccountId}
    onchange={(next) => (view = next)}
    onaccountchange={switchAccount}
  />

  <div class="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
    <Topbar
      {view}
      demo={demoMode}
      version={appInfo.version}
      {theme}
      ontheme={() => applyTheme(theme === 'dark' ? 'light' : 'dark')}
    />

    <main class="min-h-0 flex-1 overflow-hidden rounded-lg bg-secondary/30 p-2.5">
      {#if view === 'mail'}
        <MailView
          {accounts}
          {activeAccountId}
          onaccountchange={switchAccount}
          onaccounts={(next) => (accounts = next)}
        />
      {:else if view === 'calendar'}
        <CalendarView />
      {:else if view === 'notes'}
        <NotesView />
      {:else}
        <WalletsView />
      {/if}
    </main>
  </div>
</div>
