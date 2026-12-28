<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Note } from './types';
  import { formatTime } from './format';
  import { sidemenu, type SideMenu } from './sidemenu.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import Card from './components/ui/Card.svelte';

  let notes = $state<Note[]>([]);
  let open = $state(false);
  let selectedId = $state<number | null>(null);
  let title = $state('');
  let body = $state('');
  let pinned = $state(false);
  let editedAt = $state(0);
  let dirty = $state(false);
  let loading = $state(true);
  let saving = $state(false);
  let error = $state<string | null>(null);

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function openNote(note: Note) {
    selectedId = note.id;
    title = note.title;
    body = note.bodyMd;
    pinned = note.pinned;
    editedAt = note.updatedAt;
    dirty = false;
    error = null;
    open = true;
  }

  function closeNote() {
    open = false;
    selectedId = null;
    title = '';
    body = '';
    pinned = false;
    dirty = false;
  }

  function newNote() {
    selectedId = null;
    title = '';
    body = '';
    pinned = false;
    editedAt = 0;
    dirty = true;
    error = null;
    open = true;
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
      closeNote();
      return;
    }
    try {
      await backend.deleteNote(selectedId);
      notes = await backend.listNotes();
      closeNote();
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

  $effect(() => {
    const menu: SideMenu = {
      title: notes.length === 0 ? 'Notes' : `${notes.length} ${notes.length === 1 ? 'note' : 'notes'}`,
      sections: [
        {
          items: notes.map((note) => ({
            id: String(note.id),
            label: note.title || 'Untitled',
            sub: formatTime(note.updatedAt),
            active: note.id === selectedId
          }))
        }
      ],
      footer: { label: 'New note' },
      onselect: (id) => {
        const note = notes.find((n) => String(n.id) === id);
        if (note) openNote(note);
      },
      onfooter: newNote
    };
    sidemenu.current = menu;
    return () => {
      if (sidemenu.current === menu) sidemenu.current = null;
    };
  });

  function onCardKeydown(event: KeyboardEvent, note: Note) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      openNote(note);
    }
  }

  onMount(() => {
    let cancelled = false;
    void (async () => {
      try {
        const loaded = await backend.listNotes();
        if (!cancelled) notes = loaded;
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

<div class="flex h-full min-h-0 flex-col gap-3">
  {#if open}
    <Card class="h-full overflow-hidden">
      <div class="flex h-12 shrink-0 items-center gap-2 px-3 py-1">
        <Button variant="ghost" size="icon-sm" onclick={closeNote} aria-label="Back to notes" title="Back">
          <Icon name="arrowLeft" size={16} />
        </Button>
        <span class="truncate text-[11px] text-muted-foreground">
          {dirty ? 'Unsaved changes' : selectedId === null ? 'New note' : `Edited ${formatTime(editedAt)}`}
        </span>
        {#if error}
          <span class="truncate text-xs text-destructive" role="alert">{error}</span>
        {/if}
        <div class="ml-auto flex shrink-0 items-center gap-1">
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={() => {
              pinned = !pinned;
              dirty = true;
            }}
            aria-label={pinned ? 'Unpin note' : 'Pin note'}
            aria-pressed={pinned}
            title={pinned ? 'Unpin' : 'Pin'}
          >
            <Icon name="star" size={14} filled={pinned} />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            class="hover:text-destructive"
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

      <div class="scroll-area min-h-0 flex-1">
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
    </Card>
  {:else}
    <div class="flex shrink-0 items-center gap-3">
      <div class="min-w-0">
        <h2 class="font-display text-base font-semibold tracking-tight">Notes</h2>
        <p class="text-xs text-muted-foreground">
          {loading ? 'Loading…' : `${notes.length} ${notes.length === 1 ? 'note' : 'notes'} stored locally`}
        </p>
      </div>
      <Button variant="secondary" size="sm" class="ml-auto shrink-0" onclick={newNote}>
        <Icon name="plus" size={14} /> New note
      </Button>
    </div>

    {#if error}
      <p class="shrink-0 text-xs text-destructive" role="alert">{error}</p>
    {/if}

    {#if !loading && notes.length === 0}
      <Card class="flex-1 p-10">
        <div class="flex flex-1 flex-col items-center justify-center gap-1 text-center">
          <div class="mb-1 flex size-11 items-center justify-center rounded-full bg-muted text-muted-foreground">
            <Icon name="note" size={20} />
          </div>
          <p class="font-display text-base font-medium">No notes yet</p>
          <p class="max-w-64 text-xs leading-relaxed text-muted-foreground">
            Notes are plain markdown, stored on this device only.
          </p>
          <Button variant="secondary" size="sm" class="mt-2" onclick={newNote}>
            <Icon name="plus" size={14} /> New note
          </Button>
        </div>
      </Card>
    {:else}
      <div class="scroll-area min-h-0 flex-1 pr-0.5">
        <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {#each notes as note (note.id)}
            <div
              class={cn(
                'group flex h-44 cursor-pointer flex-col rounded-xl border border-border/50 bg-card p-3.5 shadow-[0_12px_32px_-20px_rgba(0,0,0,0.7)] transition-transform outline-none hover:-translate-y-0.5 focus-visible:ring-2 focus-visible:ring-ring/60'
              )}
              role="button"
              tabindex="0"
              onclick={() => openNote(note)}
              onkeydown={(e) => onCardKeydown(e, note)}
            >
              <div class="flex items-start gap-2">
                <p class="min-w-0 flex-1 truncate font-display text-[15px] font-semibold">
                  {note.title || 'Untitled'}
                </p>
                <button
                  type="button"
                  class={cn(
                    'shrink-0 cursor-pointer rounded p-1 transition-colors hover:bg-accent',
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
              <p class="mt-2 line-clamp-6 flex-1 text-xs leading-relaxed whitespace-pre-wrap text-muted-foreground">
                {note.bodyMd || 'Empty note'}
              </p>
              <p class="mt-2 text-[10px] text-muted-foreground/70">{formatTime(note.updatedAt)}</p>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  {/if}
</div>
