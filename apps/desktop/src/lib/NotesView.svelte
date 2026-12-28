<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Note } from './types';
  import { formatTime } from './format';
  import { sidemenu } from './sidemenu.svelte';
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

  const editorOpen = $derived(selectedId !== null || dirty);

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

  $effect(() => {
    const current = selectedId === null ? null : (notes.find((n) => n.id === selectedId) ?? null);
    sidemenu.current = {
      title: current ? current.title || 'Untitled' : 'Notes',
      sections: [
        {
          label: 'Notes',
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
    return () => {
      sidemenu.current = null;
    };
  });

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

<div class="h-full">
  <Card class="h-full overflow-hidden">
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
        <p class="font-display text-base font-medium">
          {loading ? 'Loading notes…' : 'Select or create a note'}
        </p>
        <p class="text-xs text-muted-foreground">
          Notes live in the sidebar menu and are stored locally in SQLite.
        </p>
        <Button variant="secondary" size="sm" class="mt-1" onclick={newNote}>
          <Icon name="plus" size={14} /> New note
        </Button>
      </div>
    {/if}
  </Card>
</div>
