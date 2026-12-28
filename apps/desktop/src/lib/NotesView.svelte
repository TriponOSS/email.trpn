<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Note } from './types';
  import { formatTime } from './format';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import Card from './components/ui/Card.svelte';

  let notes = $state<Note[]>([]);
  let selectedId = $state<number | null>(null);
  let title = $state('');
  let body = $state('');
  let pinned = $state(false);
  let editedAt = $state(0);
  let dirty = $state(false);
  let loading = $state(true);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let filter = $state('');

  const filtered = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return notes;
    return notes.filter(
      (n) => n.title.toLowerCase().includes(q) || n.bodyMd.toLowerCase().includes(q)
    );
  });

  const editorOpen = $derived(selectedId !== null || dirty);

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function openNote(n: Note) {
    selectedId = n.id;
    title = n.title;
    body = n.bodyMd;
    pinned = n.pinned;
    editedAt = n.updatedAt;
    dirty = false;
    error = null;
  }

  function newNote() {
    selectedId = null;
    title = '';
    body = '';
    pinned = false;
    editedAt = 0;
    dirty = true;
    error = null;
  }

  function onNoteKeydown(event: KeyboardEvent, note: Note) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      openNote(note);
    }
  }

  async function save() {
    if (saving) return;
    saving = true;
    error = null;
    try {
      const saved = await backend.saveNote({
        id: selectedId,
        title: title.trim() || 'Untitled',
        bodyMd: body,
        pinned
      });
      notes = await backend.listNotes();
      selectedId = saved.id;
      title = saved.title;
      body = saved.bodyMd;
      pinned = saved.pinned;
      editedAt = saved.updatedAt;
      dirty = false;
    } catch (err) {
      error = errorText(err);
    } finally {
      saving = false;
    }
  }

  async function remove() {
    if (selectedId === null) {
      selectedId = null;
      title = '';
      body = '';
      pinned = false;
      dirty = false;
      error = null;
      return;
    }
    try {
      await backend.deleteNote(selectedId);
      notes = await backend.listNotes();
      if (notes.length > 0) {
        openNote(notes[0]);
      } else {
        selectedId = null;
        title = '';
        body = '';
        pinned = false;
        dirty = false;
      }
    } catch (err) {
      error = errorText(err);
    }
  }

  async function togglePin(note: Note) {
    try {
      await backend.saveNote({
        id: note.id,
        title: note.title,
        bodyMd: note.bodyMd,
        pinned: !note.pinned
      });
      notes = await backend.listNotes();
      if (selectedId === note.id) pinned = !note.pinned;
    } catch (err) {
      error = errorText(err);
    }
  }

  onMount(() => {
    let cancelled = false;
    void (async () => {
      try {
        const loaded = await backend.listNotes();
        if (cancelled) return;
        notes = loaded;
        if (loaded.length > 0) openNote(loaded[0]);
      } catch (err) {
        if (!cancelled) error = errorText(err);
      } finally {
        if (!cancelled) loading = false;
      }
    })();
    return () => {
      cancelled = true;
    };
  });
</script>

<div class="grid h-full min-h-0 grid-cols-[264px_minmax(0,1fr)] gap-3 max-[780px]:grid-cols-1">
  <Card class="overflow-hidden max-[780px]:max-h-60">
    <div class="flex shrink-0 items-center gap-1.5 p-2.5 pb-2">
      <div class="relative flex-1">
        <span class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted-foreground">
          <Icon name="search" size={14} />
        </span>
        <Input
          value={filter}
          oninput={(e) => (filter = e.currentTarget.value)}
          placeholder="Filter notes"
          class="h-8 pl-8 text-[13px]"
          aria-label="Filter notes"
        />
      </div>
      <Button variant="secondary" size="icon-sm" onclick={newNote} aria-label="New note" title="New note">
        <Icon name="plus" size={15} />
      </Button>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto p-1.5" role="listbox" aria-label="Notes">
      {#if loading}
        <p class="px-3 py-8 text-center text-xs text-muted-foreground">Loading…</p>
      {:else if filtered.length === 0}
        <p class="px-3 py-8 text-center text-xs leading-relaxed text-muted-foreground">
          {filter.trim() ? 'No notes match that filter.' : 'No notes yet. Create one with +.'}
        </p>
      {:else}
        {#each filtered as note (note.id)}
          <div
            class={cn(
              'group flex cursor-pointer items-start gap-2 rounded-md px-2.5 py-2 transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
              note.id === selectedId && !dirty ? 'bg-accent' : 'hover:bg-accent/50'
            )}
            role="option"
            tabindex="0"
            aria-selected={note.id === selectedId}
            onclick={() => openNote(note)}
            onkeydown={(e) => onNoteKeydown(e, note)}
          >
            <div class="min-w-0 flex-1">
              <p class={cn('truncate text-[13px]', note.id === selectedId && 'font-medium')}>
                {note.title || 'Untitled'}
              </p>
              <p class="mt-0.5 line-clamp-1 text-xs text-muted-foreground">
                {note.bodyMd.replace(/\s+/g, ' ').slice(0, 90) || 'Empty note'}
              </p>
              <p class="mt-1 text-[10px] text-muted-foreground/70">{formatTime(note.updatedAt)}</p>
            </div>
            <button
              type="button"
              class={cn(
                'cursor-pointer rounded p-1 transition-colors hover:bg-background/60',
                note.pinned ? 'text-primary' : 'text-muted-foreground/50 hover:text-foreground'
              )}
              onclick={(e) => {
                e.stopPropagation();
                void togglePin(note);
              }}
              aria-label={note.pinned ? 'Unpin note' : 'Pin note'}
              aria-pressed={note.pinned}
              title={note.pinned ? 'Unpin' : 'Pin'}
            >
              <Icon name="star" size={13} filled={note.pinned} />
            </button>
          </div>
        {/each}
      {/if}
    </div>
  </Card>

  <Card class="overflow-hidden">
    {#if editorOpen}
      <div class="flex h-12 shrink-0 items-center gap-2 px-3.5 py-1">
        <span class="truncate text-[11px] text-muted-foreground">
          {dirty
            ? 'Unsaved changes'
            : selectedId === null
              ? 'New note'
              : `Edited ${formatTime(editedAt)}`}
        </span>
        {#if error}
          <span class="truncate text-xs text-destructive" role="alert">{error}</span>
        {/if}
        <div class="ml-auto flex shrink-0 items-center gap-1">
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={() => void remove()}
            aria-label={selectedId === null ? 'Discard note' : 'Delete note'}
            title={selectedId === null ? 'Discard' : 'Delete'}
          >
            <Icon name="trash" size={14} />
          </Button>
          <Button size="sm" onclick={() => void save()} disabled={!dirty || saving}>
            {saving ? 'Saving…' : 'Save'}
          </Button>
        </div>
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto">
        <div class="mx-auto flex h-full max-w-2xl flex-col px-5 py-5">
          <Input
            value={title}
            oninput={(e) => {
              title = e.currentTarget.value;
              dirty = true;
            }}
            placeholder="Untitled"
            class="font-display h-auto rounded-none border-0 bg-transparent px-0 py-1 text-2xl font-semibold focus-visible:ring-0"
            aria-label="Note title"
          />
          <Textarea
            value={body}
            oninput={(e) => {
              body = e.currentTarget.value;
              dirty = true;
            }}
            placeholder="Write in markdown…"
            class="mt-2 min-h-0 flex-1 resize-none rounded-none border-0 bg-transparent px-0 py-2 text-sm leading-relaxed focus-visible:ring-0"
            aria-label="Note body"
          />
        </div>
      </div>
    {:else}
      <div class="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <div class="flex size-11 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <Icon name="note" size={20} />
        </div>
        <p class="font-display text-base font-medium">{loading ? 'Loading notes…' : 'Select or create a note'}</p>
        <p class="text-xs text-muted-foreground">Notes are stored locally in SQLite.</p>
      </div>
    {/if}
  </Card>
</div>
