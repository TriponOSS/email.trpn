<script lang="ts">
  import { onMount } from 'svelte';
  import Sidebar from './lib/Sidebar.svelte';
  import Topbar from './lib/Topbar.svelte';
  import MailView from './lib/MailView.svelte';
  import CalendarView from './lib/CalendarView.svelte';
  import NotesView from './lib/NotesView.svelte';
  import WalletsView from './lib/WalletsView.svelte';
  import AddAccountDialog from './lib/AddAccountDialog.svelte';
  import { backend, demoMode } from './lib/backend';
  import type { Account, AppInfo, Folder, ProviderPreset, ViewId } from './lib/types';

  let view = $state<ViewId>('mail');
  let theme = $state<'light' | 'dark'>('dark');
  let appInfo = $state<AppInfo>({ name: 'trpn.mail', version: '0.1.0' });
  let accounts = $state<Account[]>([]);
  let activeAccountId = $state<number | null>(null);
  let folders = $state<Folder[]>([]);
  let activeFolderId = $state<number | null>(null);
  let providers = $state<ProviderPreset[]>([]);
  let showAddAccount = $state(false);
  let loadedFoldersFor = $state<number | null>(null);

  async function loadFolders(accountId: number) {
    loadedFoldersFor = accountId;
    const loaded = await backend.listFolders(accountId);
    if (activeAccountId !== accountId) return;
    folders = loaded;
    const preferred = loaded.find((f) => f.role === 'inbox') ?? loaded[0] ?? null;
    if (activeFolderId === null || !loaded.some((f) => f.id === activeFolderId)) {
      activeFolderId = preferred?.id ?? null;
    }
  }

  $effect(() => {
    const id = activeAccountId;
    if (id === null) {
      loadedFoldersFor = null;
      folders = [];
      activeFolderId = null;
      return;
    }
    if (id !== loadedFoldersFor) void loadFolders(id);
  });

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
    activeFolderId = null;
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
          {folders}
          {activeFolderId}
          onfolderchange={(id) => (activeFolderId = id)}
          onaddaccount={() => (showAddAccount = true)}
          onrefreshfolders={() => {
            if (activeAccountId !== null) void loadFolders(activeAccountId);
          }}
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

{#if showAddAccount}
  <AddAccountDialog
    {providers}
    onclose={() => (showAddAccount = false)}
    oncreated={async (account) => {
      accounts = await backend.listAccounts();
      switchAccount(account.id);
    }}
  />
{/if}
