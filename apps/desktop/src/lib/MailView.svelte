<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Account, Folder, FolderRole, MessageBody, MessageSummary, ProviderPreset } from './types';
  import { avatarTint, formatBytes, formatFullDate, formatTime, initials } from './format';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Input from './components/ui/Input.svelte';
  import Card from './components/ui/Card.svelte';

  interface Props {
    accounts: Account[];
    activeAccountId: number | null;
    onaccountchange: (id: number) => void;
    onaccounts: (accounts: Account[]) => void;
  }

  let { accounts, activeAccountId, onaccountchange, onaccounts }: Props = $props();

  let providers = $state<ProviderPreset[]>([]);
  let loadedAccountId = $state<number | null>(null);
  let folders = $state<Folder[]>([]);
  let activeFolderId = $state<number | null>(null);
  let messages = $state<MessageSummary[]>([]);
  let selectedId = $state<number | null>(null);
  let selected = $state<MessageBody | null>(null);
  let query = $state('');
  let searchHits = $state<MessageSummary[]>([]);
  let searching = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);

  let showAdd = $state(false);
  let addEmail = $state('');
  let addName = $state('');
  let addProvider = $state('google');
  let addError = $state<string | null>(null);
  let adding = $state(false);

  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  const activeAccount = $derived(accounts.find((a) => a.id === activeAccountId) ?? null);
  const activeFolder = $derived(folders.find((f) => f.id === activeFolderId) ?? null);
  const shown = $derived(searching ? searchHits : messages);
  const providerNote = $derived(providers.find((p) => p.id === addProvider) ?? null);
  const paragraphs = $derived(
    (selected?.bodyText ?? '').split(/\n{2,}/).filter((p) => p.trim().length > 0)
  );

  function iconForRole(role: FolderRole): string {
    switch (role) {
      case 'inbox':
        return 'inbox';
      case 'sent':
        return 'sent';
      case 'drafts':
        return 'draft';
      case 'archive':
        return 'archive';
      case 'trash':
        return 'trash';
      case 'spam':
        return 'spam';
      default:
        return 'folder';
    }
  }

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function loadAccount(id: number) {
    loadedAccountId = id;
    loading = true;
    selectedId = null;
    selected = null;
    searching = false;
    query = '';
    searchHits = [];
    try {
      folders = await backend.listFolders(id);
      const preferred = folders.find((f) => f.role === 'inbox') ?? folders[0];
      if (preferred) {
        activeFolderId = preferred.id;
        messages = await backend.listMessages(preferred.id);
      } else {
        activeFolderId = null;
        messages = [];
      }
    } catch (err) {
      error = errorText(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const id = activeAccountId;
    if (id === null) {
      loadedAccountId = null;
      folders = [];
      activeFolderId = null;
      messages = [];
      selectedId = null;
      selected = null;
      loading = false;
      return;
    }
    if (id !== loadedAccountId) {
      void loadAccount(id);
    }
  });

  async function selectFolder(folder: Folder) {
    activeFolderId = folder.id;
    selectedId = null;
    selected = null;
    searching = false;
    query = '';
    searchHits = [];
    try {
      messages = await backend.listMessages(folder.id);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function selectMessage(summary: MessageSummary) {
    selectedId = summary.id;
    try {
      const body = await backend.getMessage(summary.id);
      selected = body;
      if (body && !body.isRead) {
        await backend.setRead(body.id, true);
        selected = { ...body, isRead: true };
        const patch = (m: MessageSummary) => (m.id === body.id ? { ...m, isRead: true } : m);
        messages = messages.map(patch);
        searchHits = searchHits.map(patch);
        if (activeAccountId !== null) folders = await backend.listFolders(activeAccountId);
      }
    } catch (err) {
      error = errorText(err);
    }
  }

  function closeReader() {
    selectedId = null;
    selected = null;
  }

  async function toggleStar(id: number, starred: boolean) {
    const next = !starred;
    try {
      await backend.setStarred(id, next);
      const patch = (m: MessageSummary) => (m.id === id ? { ...m, isStarred: next } : m);
      messages = messages.map(patch);
      searchHits = searchHits.map(patch);
      if (selected && selected.id === id) selected = { ...selected, isStarred: next };
    } catch (err) {
      error = errorText(err);
    }
  }

  function starSelected() {
    if (selected) void toggleStar(selected.id, selected.isStarred);
  }

  async function toggleSelectedRead() {
    const current = selected;
    if (!current) return;
    const next = !current.isRead;
    try {
      await backend.setRead(current.id, next);
      selected = { ...current, isRead: next };
      const patch = (m: MessageSummary) => (m.id === current.id ? { ...m, isRead: next } : m);
      messages = messages.map(patch);
      searchHits = searchHits.map(patch);
      if (activeAccountId !== null) folders = await backend.listFolders(activeAccountId);
    } catch (err) {
      error = errorText(err);
    }
  }

  function onSearchInput(value: string) {
    query = value;
    if (searchTimer) clearTimeout(searchTimer);
    const term = value.trim();
    if (!term) {
      searching = false;
      searchHits = [];
      return;
    }
    searchTimer = setTimeout(() => {
      void (async () => {
        try {
          searchHits = await backend.searchMessages(term);
          searching = true;
        } catch (err) {
          error = errorText(err);
        }
      })();
    }, 160);
  }

  function onRowKeydown(event: KeyboardEvent, summary: MessageSummary) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      void selectMessage(summary);
    }
  }

  function openAdd() {
    addError = null;
    showAdd = true;
  }

  async function submitAdd(event: SubmitEvent) {
    event.preventDefault();
    if (adding) return;
    adding = true;
    addError = null;
    try {
      const created = await backend.addAccount({
        email: addEmail,
        displayName: addName,
        provider: addProvider
      });
      const nextAccounts = await backend.listAccounts();
      onaccounts(nextAccounts);
      showAdd = false;
      addEmail = '';
      addName = '';
      onaccountchange(created.id);
    } catch (err) {
      addError = errorText(err);
    } finally {
      adding = false;
    }
  }

  onMount(() => {
    let cancelled = false;
    void (async () => {
      try {
        const provs = await backend.listProviders();
        if (cancelled) return;
        providers = provs;
        if (provs.length > 0 && !provs.some((p) => p.id === addProvider)) {
          addProvider = provs[0].id;
        }
      } catch (err) {
        if (!cancelled) error = errorText(err);
      }
    })();
    return () => {
      cancelled = true;
    };
  });
</script>

<div class={cn('mail-grid', selected && 'has-selection')}>
  <!-- Folders -->
  <Card class="folders overflow-hidden">
    <div class="shrink-0 p-2.5 pb-2">
      {#if activeAccount}
        <div class="flex items-center gap-2.5">
          <div
            class="flex size-8 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
            style:background={avatarTint(activeAccount.email)}
          >
            {initials(activeAccount.displayName, activeAccount.email)}
          </div>
          <div class="min-w-0 flex-1">
            <p class="truncate text-[13px] leading-tight font-medium">
              {activeAccount.displayName || activeAccount.email}
            </p>
            <p class="truncate text-[11px] text-muted-foreground">{activeAccount.email}</p>
          </div>
        </div>
        {#if activeAccount.kind === 'protonApi'}
          <p class="mt-2 rounded-md bg-primary/10 px-2 py-1.5 text-[11px] leading-snug text-primary">
            Proton free plan via unofficial API. May break without notice.
          </p>
        {/if}
      {:else}
        <p class="text-[13px] font-medium">No account yet</p>
        <p class="mt-0.5 text-[11px] text-muted-foreground">Add a provider to get started.</p>
      {/if}
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto p-1.5">
      {#each folders as folder (folder.id)}
        <button
          type="button"
          class={cn(
            'flex h-8 w-full cursor-pointer items-center gap-2 rounded-md px-2 text-left text-[13px] transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
            folder.id === activeFolderId
              ? 'bg-accent font-medium text-accent-foreground'
              : 'text-muted-foreground hover:bg-accent/60 hover:text-foreground'
          )}
          onclick={() => void selectFolder(folder)}
        >
          <Icon name={iconForRole(folder.role)} size={15} />
          <span class="flex-1 truncate">{folder.name}</span>
          {#if folder.unread > 0}
            <Badge
              variant={folder.id === activeFolderId ? 'default' : 'secondary'}
              class="h-4 min-w-5 justify-center px-1 text-[10px]"
            >
              {folder.unread}
            </Badge>
          {/if}
        </button>
      {/each}
    </div>

    <div class="shrink-0 p-2 pt-1">
      <Button variant="secondary" size="sm" class="w-full" onclick={openAdd}>
        <Icon name="plus" size={14} /> Add account
      </Button>
    </div>
  </Card>

  <!-- Message list -->
  <Card class="list overflow-hidden">
    <div class="flex shrink-0 items-center gap-1.5 p-2.5 pb-2">
      <div class="relative flex-1">
        <span class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted-foreground">
          <Icon name="search" size={14} />
        </span>
        <Input
          value={query}
          oninput={(e) => onSearchInput(e.currentTarget.value)}
          placeholder="Search mail"
          class="h-8 pl-8 text-[13px]"
          aria-label="Search mail"
        />
      </div>
      {#if query}
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => onSearchInput('')}
          aria-label="Clear search"
          title="Clear search"
        >
          <Icon name="close" size={14} />
        </Button>
      {/if}
    </div>

    <div class="flex shrink-0 items-center justify-between px-3 py-2 text-[11px] text-muted-foreground">
      <span class="truncate font-medium">{searching ? 'Search results' : (activeFolder?.name ?? 'Messages')}</span>
      <span>{shown.length} {shown.length === 1 ? 'message' : 'messages'}</span>
    </div>

    <div class="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-1.5 pb-1.5" role="listbox" aria-label="Messages">
      {#if loading}
        <p class="px-4 py-8 text-center text-xs text-muted-foreground">Loading…</p>
      {:else if error}
        <p class="px-4 py-8 text-center text-xs text-destructive" role="alert">{error}</p>
      {:else if shown.length === 0}
        <div class="flex flex-col items-center gap-1 px-6 py-12 text-center">
          <p class="text-[13px] font-medium">{searching ? 'No matches' : 'Nothing here'}</p>
          <p class="text-xs leading-relaxed text-muted-foreground">
            {searching ? 'Try a different search term.' : 'Messages appear here once this folder has mail.'}
          </p>
        </div>
      {:else}
        {#each shown as m (m.id)}
          <div
            class={cn(
              'relative flex cursor-pointer gap-2.5 rounded-lg px-2.5 py-2.5 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/50',
              m.id === selectedId ? 'bg-accent' : 'hover:bg-accent/50'
            )}
            role="option"
            tabindex="0"
            aria-selected={m.id === selectedId}
            onclick={() => void selectMessage(m)}
            onkeydown={(e) => onRowKeydown(e, m)}
          >
            {#if !m.isRead}
              <span class="absolute top-4 left-1 size-1.5 rounded-full bg-primary" aria-hidden="true"></span>
            {/if}
            <div
              class="flex size-8 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
              style:background={avatarTint(m.fromEmail ?? m.subject)}
              aria-hidden="true"
            >
              {initials(m.fromName, m.fromEmail ?? '?')}
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex items-baseline gap-2">
                <span
                  class={cn(
                    'truncate text-[13px]',
                    m.isRead ? 'text-foreground/85' : 'font-semibold text-foreground'
                  )}
                >
                  {m.fromName ?? m.fromEmail ?? 'Unknown sender'}
                </span>
                <time
                  class="ml-auto shrink-0 text-[11px] text-muted-foreground"
                  datetime={new Date(m.date * 1000).toISOString()}
                >
                  {formatTime(m.date)}
                </time>
              </div>
              <p
                class={cn(
                  'mt-0.5 truncate text-[13px]',
                  m.isRead ? 'text-foreground/80' : 'font-medium text-foreground'
                )}
              >
                {m.subject || '(no subject)'}
              </p>
              <p class="mt-0.5 line-clamp-2 text-xs leading-snug text-muted-foreground">{m.snippet}</p>
            </div>
            <div class="flex shrink-0 flex-col items-end justify-between py-0.5">
              <button
                type="button"
                class={cn(
                  'cursor-pointer rounded p-1 transition-colors hover:bg-background/60',
                  m.isStarred ? 'text-primary' : 'text-muted-foreground/70 hover:text-foreground'
                )}
                onclick={(e) => {
                  e.stopPropagation();
                  void toggleStar(m.id, m.isStarred);
                }}
                aria-label={m.isStarred ? 'Unstar message' : 'Star message'}
                aria-pressed={m.isStarred}
              >
                <Icon name="star" size={14} filled={m.isStarred} />
              </button>
              {#if m.hasAttachments}
                <span class="p-1 text-muted-foreground/70" aria-hidden="true">
                  <Icon name="attach" size={13} />
                </span>
              {/if}
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </Card>

  <!-- Reader -->
  <Card class="reader overflow-hidden">
    {#if selected}
      <div class="flex h-12 shrink-0 items-center gap-1 px-2 py-1">
        <Button
          variant="ghost"
          size="icon-sm"
          class="back-btn"
          onclick={closeReader}
          aria-label="Back to messages"
          title="Back"
        >
          <Icon name="arrowLeft" size={16} />
        </Button>
        <div class="ml-auto flex items-center gap-0.5">
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={starSelected}
            aria-label={selected.isStarred ? 'Unstar' : 'Star'}
            aria-pressed={selected.isStarred}
            title={selected.isStarred ? 'Unstar' : 'Star'}
          >
            <Icon name="star" size={15} filled={selected.isStarred} />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={() => void toggleSelectedRead()}
            aria-label={selected.isRead ? 'Mark as unread' : 'Mark as read'}
            title={selected.isRead ? 'Mark as unread' : 'Mark as read'}
          >
            <Icon name={selected.isRead ? 'mailOpen' : 'mail'} size={15} />
          </Button>
        </div>
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto">
        <article class="mx-auto max-w-2xl px-5 py-5 sm:px-7">
          <h2 class="font-display text-xl leading-snug font-semibold tracking-tight text-balance">
            {selected.subject || '(no subject)'}
          </h2>

          <div class="mt-4 flex items-start gap-3">
            <div
              class="flex size-9 shrink-0 items-center justify-center rounded-full text-xs font-semibold text-white"
              style:background={avatarTint(selected.fromEmail ?? selected.subject)}
              aria-hidden="true"
            >
              {initials(selected.fromName, selected.fromEmail ?? '?')}
            </div>
            <div class="min-w-0 flex-1">
              <p class="truncate text-[13px] font-medium">
                {selected.fromName ?? selected.fromEmail ?? 'Unknown sender'}
              </p>
              <p class="truncate text-xs text-muted-foreground">
                {selected.fromEmail ?? ''}
                {#if selected.to.length > 0}· to {selected.to.join(', ')}{/if}
                {#if selected.cc.length > 0}· cc {selected.cc.join(', ')}{/if}
              </p>
            </div>
            <time
              class="shrink-0 text-[11px] text-muted-foreground"
              datetime={new Date(selected.date * 1000).toISOString()}
            >
              {formatFullDate(selected.date)}
            </time>
          </div>

          {#if selected.attachments.length > 0}
            <div class="mt-4 flex flex-wrap gap-2">
              {#each selected.attachments as att (att.id)}
                <span
                  class="inline-flex items-center gap-1.5 rounded-md border border-border bg-background/40 px-2.5 py-1.5 text-xs"
                >
                  <Icon name="attach" size={13} />
                  <span class="max-w-48 truncate">{att.filename}</span>
                  <span class="text-muted-foreground">{formatBytes(att.size)}</span>
                </span>
              {/each}
            </div>
          {/if}

          <div class="mt-6 text-sm leading-relaxed text-foreground/90">
            {#if paragraphs.length > 0}
              {#each paragraphs as paragraph}
                <p class="mb-3 whitespace-pre-wrap last:mb-0">{paragraph}</p>
              {/each}
            {:else if selected.bodyHtml}
              <p class="text-xs leading-relaxed text-muted-foreground">
                This message has an HTML part only. Rich rendering unlocks once the sanitizer lands.
              </p>
            {:else}
              <p class="text-xs text-muted-foreground">This message is empty.</p>
            {/if}
          </div>
        </article>
      </div>
    {:else}
      <div class="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <div class="flex size-11 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <Icon name="mailOpen" size={20} />
        </div>
        {#if accounts.length === 0}
          <p class="text-sm font-medium">No accounts yet</p>
          <p class="max-w-64 text-xs leading-relaxed text-muted-foreground">
            Add Google, Microsoft, Proton, or any IMAP/SMTP provider to start.
          </p>
          <Button variant="secondary" size="sm" class="mt-1" onclick={openAdd}>
            <Icon name="plus" size={14} /> Add account
          </Button>
        {:else}
          <p class="text-sm font-medium">Select a message</p>
          <p class="text-xs text-muted-foreground">Pick a conversation from the list to read it.</p>
        {/if}
      </div>
    {/if}
  </Card>
</div>

{#if showAdd}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
    <div
      class="w-full max-w-md rounded-xl border border-border bg-card p-5 text-card-foreground shadow-2xl"
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-account-title"
      tabindex="-1"
    >
      <div class="flex items-start justify-between gap-3">
        <div>
          <h2 id="add-account-title" class="font-display text-lg font-semibold">Add account</h2>
          <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
            Saved locally as an account record. Mail sync (IMAP, OAuth2, Proton) is wired in M1.
          </p>
        </div>
        <Button variant="ghost" size="icon-sm" onclick={() => (showAdd = false)} aria-label="Close">
          <Icon name="close" size={16} />
        </Button>
      </div>

      <form class="mt-4 space-y-3" onsubmit={submitAdd}>
        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Provider</span>
          <select
            bind:value={addProvider}
            class="h-9 w-full rounded-md border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40"
          >
            {#each providers as p (p.id)}
              <option value={p.id}>{p.label}</option>
            {/each}
          </select>
        </label>

        {#if providerNote}
          <div class="rounded-md border border-border bg-background/50 p-3 text-xs leading-relaxed text-muted-foreground">
            <p>{providerNote.notes}</p>
            {#if providerNote.imapHost}
              <p class="mt-1.5 font-mono text-[11px] text-foreground/70">
                IMAP {providerNote.imapHost}:{providerNote.imapPort} · SMTP {providerNote.smtpHost}:{providerNote.smtpPort}
              </p>
            {/if}
            {#if providerNote.experimental}
              <p class="mt-1.5 text-primary">Experimental — uses an unofficial API.</p>
            {/if}
          </div>
        {/if}

        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Email address</span>
          <Input
            type="email"
            required
            value={addEmail}
            oninput={(e) => (addEmail = e.currentTarget.value)}
            placeholder="you@example.com"
            autocomplete="email"
          />
        </label>

        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Display name</span>
          <Input
            value={addName}
            oninput={(e) => (addName = e.currentTarget.value)}
            placeholder="Optional"
            autocomplete="name"
          />
        </label>

        {#if addError}
          <p class="text-xs text-destructive" role="alert">{addError}</p>
        {/if}

        <div class="flex justify-end gap-2 pt-1">
          <Button variant="outline" onclick={() => (showAdd = false)}>Cancel</Button>
          <Button type="submit" disabled={adding || !addEmail.trim()}>
            {adding ? 'Saving…' : 'Save account'}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}
