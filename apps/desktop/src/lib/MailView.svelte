<script lang="ts">
  import { backend } from './backend';
  import type { Account, Folder, MessageBody, MessageSummary } from './types';
  import { avatarTint, formatBytes, formatFullDate, formatTime, initials } from './format';
  import { sidemenu } from './sidemenu.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Card from './components/ui/Card.svelte';

  interface Props {
    accounts: Account[];
    activeAccountId: number | null;
    folders: Folder[];
    activeFolderId: number | null;
    onfolderchange: (id: number) => void;
    onaddaccount: () => void;
    onrefreshfolders: () => void;
  }

  let {
    accounts,
    activeAccountId,
    folders,
    activeFolderId,
    onfolderchange,
    onaddaccount,
    onrefreshfolders
  }: Props = $props();

  let messages = $state<MessageSummary[]>([]);
  let selectedId = $state<number | null>(null);
  let selected = $state<MessageBody | null>(null);
  let query = $state('');
  let searchHits = $state<MessageSummary[]>([]);
  let searching = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let loadedFolderId = $state<number | null>(null);

  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  const activeFolder = $derived(folders.find((f) => f.id === activeFolderId) ?? null);
  const shown = $derived(searching ? searchHits : messages);
  const paragraphs = $derived(
    (selected?.bodyText ?? '').split(/\n{2,}/).filter((p) => p.trim().length > 0)
  );

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function closeReader() {
    selectedId = null;
    selected = null;
  }

  async function loadFolder(id: number) {
    loadedFolderId = id;
    loading = true;
    closeReader();
    searching = false;
    query = '';
    searchHits = [];
    try {
      messages = await backend.listMessages(id);
    } catch (err) {
      error = errorText(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const accountId = activeAccountId;
    const folderId = activeFolderId;
    if (accountId === null || folderId === null) {
      loadedFolderId = null;
      messages = [];
      loading = false;
      closeReader();
      return;
    }
    if (folderId !== loadedFolderId) {
      void loadFolder(folderId);
    }
  });

  $effect(() => {
    sidemenu.current = {
      title: activeFolder?.name ?? 'Folders',
      sections: [
        {
          items: folders.map((folder) => ({
            id: String(folder.id),
            label: folder.name,
            badge: folder.unread > 0 ? folder.unread : undefined,
            active: folder.id === activeFolderId
          }))
        }
      ],
      footer: { label: 'Add account' },
      onselect: (id) => onfolderchange(Number(id)),
      onfooter: onaddaccount
    };
    return () => {
      sidemenu.current = null;
    };
  });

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
        onrefreshfolders();
      }
    } catch (err) {
      error = errorText(err);
    }
  }

  function starSelected() {
    if (selected) void toggleStar(selected.id, selected.isStarred);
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
      onrefreshfolders();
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
</script>

<div class={cn('mail-grid', selected && 'has-selection')}>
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

    <div class="flex shrink-0 items-center justify-between px-3.5 py-2 text-[11px] text-muted-foreground">
      <span class="truncate font-medium">
        {searching ? 'Search results' : (activeFolder?.name ?? 'Messages')}
      </span>
      <span>{shown.length} {shown.length === 1 ? 'message' : 'messages'}</span>
    </div>

    <div class="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-1.5 pb-1.5" role="listbox" aria-label="Messages">
      {#if loading}
        <p class="px-4 py-8 text-center text-xs text-muted-foreground">Loading…</p>
      {:else if error}
        <p class="px-4 py-8 text-center text-xs text-destructive" role="alert">{error}</p>
      {:else if shown.length === 0}
        <div class="flex flex-col items-center gap-1 px-6 py-12 text-center">
          <p class="font-display text-[15px] font-medium">{searching ? 'No matches' : 'Nothing here'}</p>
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
                <span class="inline-flex items-center gap-1.5 rounded-md bg-background/50 px-2.5 py-1.5 text-xs">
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
          <p class="font-display text-base font-medium">No accounts yet</p>
          <p class="max-w-64 text-xs leading-relaxed text-muted-foreground">
            Add Google, Microsoft, Proton, or any IMAP/SMTP provider to start.
          </p>
          <Button variant="secondary" size="sm" class="mt-1" onclick={onaddaccount}>
            <Icon name="plus" size={14} /> Add account
          </Button>
        {:else}
          <p class="font-display text-base font-medium">Select a message</p>
          <p class="text-xs text-muted-foreground">Pick a conversation from the list to read it.</p>
        {/if}
      </div>
    {/if}
  </Card>
</div>
