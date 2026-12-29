<script lang="ts">
  import { onDestroy } from 'svelte';
  import { fade, fly } from 'svelte/transition';
  import { backend, onSyncEvent } from './backend';
  import type { MessageSummary, ViewId } from './types';
  import Icon from './Icon.svelte';
  import { cn } from './cn';
  import { t } from './i18n.svelte';

  interface Props {
    instant: boolean;
    onclose: () => void;
    onnavigate: (view: ViewId) => void;
    onthemetoggle: () => void;
    onaddaccount: () => void;
    onsearch: (term: string) => void;
  }

  let { instant, onclose, onnavigate, onthemetoggle, onaddaccount, onsearch }: Props = $props();

  interface Command {
    id: string;
    label: string;
    icon: string;
    hint: string | null;
    keywords: string[];
    /** Rows that report progress in place stay open after they run. */
    keepOpen: boolean;
    run: () => void;
  }

  interface Row {
    id: string;
    icon: string;
    primary: string;
    secondary: string;
    hint: string | null;
    keepOpen: boolean;
    run: () => void;
  }

  let query = $state('');
  let activeIndex = $state(0);
  let results = $state<MessageSummary[]>([]);
  let searchError = $state<string | null>(null);
  let syncStatus = $state<string | null>(null);
  let syncFailed = $state(false);
  let inputEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let syncUnsub: (() => void) | null = null;

  const commands: Command[] = $derived<Command[]>([
    {
      id: 'mail',
      label: t('palette.mail'),
      icon: 'mail',
      hint: 'Ctrl+1',
      keywords: ['inbox', 'messages', 'folder'],
      keepOpen: false,
      run: () => onnavigate('mail')
    },
    {
      id: 'calendar',
      label: t('palette.calendar'),
      icon: 'calendar',
      hint: 'Ctrl+2',
      keywords: ['events', 'agenda', 'schedule'],
      keepOpen: false,
      run: () => onnavigate('calendar')
    },
    {
      id: 'notes',
      label: t('palette.notes'),
      icon: 'note',
      hint: 'Ctrl+3',
      keywords: ['notebook', 'memo'],
      keepOpen: false,
      run: () => onnavigate('notes')
    },
    {
      id: 'settings',
      label: t('palette.settings'),
      icon: 'settings',
      hint: 'Ctrl+4',
      keywords: ['preferences', 'accounts', 'config'],
      keepOpen: false,
      run: () => onnavigate('settings')
    },
    {
      id: 'theme',
      label: t('palette.theme'),
      icon: 'moon',
      hint: null,
      keywords: ['dark', 'light', 'appearance', 'colour', 'color'],
      keepOpen: false,
      run: () => onthemetoggle()
    },
    {
      id: 'add-account',
      label: t('palette.addAccount'),
      icon: 'plus',
      hint: null,
      keywords: ['connect', 'provider', 'sign in', 'login'],
      keepOpen: false,
      run: () => onaddaccount()
    },
    {
      id: 'sync',
      label: t('palette.syncNow'),
      icon: 'refresh',
      hint: null,
      keywords: ['fetch', 'refresh', 'download', 'check mail'],
      keepOpen: true,
      run: () => void runSync()
    }
  ]);

  const trimmed = $derived(query.trim());

  const matches = $derived.by(() => {
    const needle = trimmed.toLowerCase();
    if (!needle) return commands;
    return commands.filter(
      (command) =>
        command.label.toLowerCase().includes(needle) ||
        command.keywords.some((keyword) => keyword.includes(needle))
    );
  });

  const mailResults = $derived(trimmed.length >= 2 ? results : []);

  const rows = $derived.by<Row[]>(() => {
    const list: Row[] = matches.map((command) => ({
      id: `palette-command-${command.id}`,
      icon: command.icon,
      primary: command.label,
      secondary: '',
      hint: command.hint,
      keepOpen: command.keepOpen,
      run: command.run
    }));
    for (const message of mailResults) {
      list.push({
        id: `palette-mail-${message.id}`,
        icon: 'mail',
        primary: message.fromName?.trim() || message.fromEmail?.trim() || message.accountEmail,
        secondary: message.subject.trim() || '(no subject)',
        hint: relativeDate(message.date),
        keepOpen: false,
        run: () => onsearch(trimmed)
      });
    }
    return list;
  });

  const activeId = $derived(rows[activeIndex]?.id);

  $effect(() => {
    inputEl?.focus();
  });

  $effect(() => {
    const total = rows.length;
    if (total === 0) {
      if (activeIndex !== 0) activeIndex = 0;
    } else if (activeIndex > total - 1) {
      activeIndex = total - 1;
    }
  });

  $effect(() => {
    void activeIndex;
    listEl?.querySelector<HTMLElement>('[role="option"][aria-selected="true"]')?.scrollIntoView({
      block: 'nearest'
    });
  });

  let searchToken = 0;
  $effect(() => {
    const needle = trimmed;
    const token = ++searchToken;
    activeIndex = 0;
    if (needle.length < 2) {
      results = [];
      searchError = null;
      return;
    }
    const timer = setTimeout(() => {
      backend.searchMessages(needle, 'date').then(
        (found) => {
          if (token !== searchToken) return;
          results = found.slice(0, 8);
          searchError = null;
        },
        (err: unknown) => {
          if (token !== searchToken) return;
          results = [];
          searchError = err instanceof Error ? err.message : String(err);
        }
      );
    }, 180);
    return () => clearTimeout(timer);
  });

  onDestroy(() => syncUnsub?.());

  function relativeDate(unixSeconds: number): string {
    const then = unixSeconds * 1000;
    const elapsed = Date.now() - then;
    const minute = 60_000;
    const hour = 3_600_000;
    const day = 86_400_000;
    if (elapsed < minute) return 'now';
    if (elapsed < hour) return `${Math.floor(elapsed / minute)}m ago`;
    if (elapsed < day) return `${Math.floor(elapsed / hour)}h ago`;
    if (elapsed < 7 * day) return `${Math.floor(elapsed / day)}d ago`;
    return new Date(then).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  }

  async function runSync() {
    syncStatus = 'Starting sync…';
    syncFailed = false;
    let ids: number[];
    try {
      ids = await backend.startSync(null);
    } catch (err) {
      syncStatus = err instanceof Error ? err.message : String(err);
      syncFailed = true;
      return;
    }
    syncStatus =
      ids.length === 0
        ? 'No accounts to sync'
        : `Syncing ${ids.length} ${ids.length === 1 ? 'account' : 'accounts'}…`;
    if (syncUnsub) return;
    syncUnsub = await onSyncEvent((event) => {
      if (event.error) {
        syncStatus = event.error;
        syncFailed = true;
        return;
      }
      const report = event.report;
      syncFailed = false;
      if (!report) {
        syncStatus = 'Sync finished';
        return;
      }
      const parts = [`${report.fetched} fetched`];
      if (report.skipped > 0) parts.push(`${report.skipped} skipped`);
      syncStatus = parts.join(' · ');
    });
  }

  function onInputKeydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (rows.length > 0) activeIndex = (activeIndex + 1) % rows.length;
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (rows.length > 0) activeIndex = (activeIndex - 1 + rows.length) % rows.length;
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const row = rows[activeIndex];
      if (!row) return;
      activate(row);
    }
  }

  function onWindowKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    onclose();
  }

  function activate(row: Row) {
    row.run();
    if (!row.keepOpen) onclose();
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<div
  class="fixed inset-0 z-50 flex items-start justify-center bg-black/50 p-4 pt-[12vh]"
  role="presentation"
  in:fade={{ duration: instant ? 0 : 120 }}
  onclick={(event) => {
    if (event.target === event.currentTarget) onclose();
  }}
>
  <div
    class="flex max-h-[80vh] w-full max-w-[560px] flex-col overflow-hidden rounded-lg border border-border bg-popover text-popover-foreground shadow-2xl shadow-black/40"
    in:fly={{ y: -8, duration: instant ? 0 : 160 }}
  >
    <div class="flex items-center gap-2.5 border-b border-border/60 px-3">
      <span class="text-muted-foreground"><Icon name="search" size={16} /></span>
      <input
        bind:this={inputEl}
        bind:value={query}
        role="combobox"
        aria-expanded="true"
        aria-controls="palette-list"
        aria-activedescendant={activeId}
        aria-autocomplete="list"
        aria-label="Search mail or run a command"
        placeholder="Search mail or run a command"
        class="h-11 min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
        onkeydown={onInputKeydown}
      />
    </div>

    {#if searchError}
      <p class="border-b border-border/60 px-3 py-2 text-xs text-destructive">{searchError}</p>
    {/if}

    {#if syncStatus}
      <p
        class={cn(
          'border-b border-border/60 px-3 py-2 text-xs',
          syncFailed ? 'text-destructive' : 'text-muted-foreground'
        )}
      >
        {syncStatus}
      </p>
    {/if}

    <div
      id="palette-list"
      role="listbox"
      aria-label="Commands and mail"
      bind:this={listEl}
      class="min-h-0 flex-1 divide-y divide-border/60 overflow-y-auto"
    >
      {#snippet option(row: Row, index: number)}
        <div
          id={row.id}
          role="option"
          tabindex="-1"
          aria-selected={index === activeIndex}
          class={cn(
            'flex cursor-pointer items-center gap-2.5 px-3 py-2 text-sm',
            index === activeIndex ? 'bg-accent text-accent-foreground' : 'text-foreground'
          )}
          onclick={() => activate(row)}
          onmouseenter={() => (activeIndex = index)}
          onkeydown={(event) => {
            if (event.key !== 'Enter' && event.key !== ' ') return;
            event.preventDefault();
            activate(row);
          }}
        >
          <span class="text-muted-foreground"><Icon name={row.icon} size={16} /></span>
          <span class="min-w-0 flex-1 truncate">{row.primary}</span>
          {#if row.secondary}
            <span class="min-w-0 max-w-[45%] truncate text-xs text-muted-foreground">
              {row.secondary}
            </span>
          {/if}
          {#if row.hint}
            <span class="ml-auto shrink-0 text-xs text-muted-foreground">{row.hint}</span>
          {/if}
        </div>
      {/snippet}

      {#if matches.length > 0}
        <div role="group" aria-labelledby="palette-commands-heading" class="divide-y divide-border/60">
          <div
            id="palette-commands-heading"
            class="px-3 py-1.5 text-xs font-medium text-muted-foreground"
          >
            Commands
          </div>
          {#each matches as command, i (command.id)}
            {@render option(rows[i], i)}
          {/each}
        </div>
      {/if}

      {#if mailResults.length > 0}
        <div role="group" aria-labelledby="palette-mail-heading" class="divide-y divide-border/60">
          <div id="palette-mail-heading" class="px-3 py-1.5 text-xs font-medium text-muted-foreground">
            Mail
          </div>
          {#each mailResults as message, i (message.id)}
            {@render option(rows[matches.length + i], matches.length + i)}
          {/each}
        </div>
      {/if}

      {#if rows.length === 0 && !searchError}
        <div role="presentation" class="px-3 py-6 text-center text-sm text-muted-foreground">
          No matches
        </div>
      {/if}
    </div>

    <div class="sr-only" role="status" aria-live="polite">
      {rows.length === 1 ? '1 result' : `${rows.length} results`}
    </div>
  </div>
</div>
