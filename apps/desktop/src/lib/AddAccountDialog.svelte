<script lang="ts">
  import { backend } from './backend';
  import type { Account, ProviderPreset } from './types';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';

  interface Props {
    providers: ProviderPreset[];
    onclose: () => void;
    oncreated: (account: Account) => void;
  }

  let { providers, onclose, oncreated }: Props = $props();

  let email = $state('');
  let displayName = $state('');
  let provider = $state('');
  let error = $state<string | null>(null);
  let saving = $state(false);

  const selected = $derived(providers.find((p) => p.id === provider) ?? providers[0] ?? null);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (saving) return;
    saving = true;
    error = null;
    try {
      if (!selected) {
        error = 'No provider available.';
        return;
      }
      const created = await backend.addAccount({
        email,
        displayName,
        provider: selected.id
      });
      oncreated(created);
      onclose();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
  <div
    class="w-full max-w-md rounded-xl border border-border/50 bg-card p-5 text-card-foreground shadow-[0_20px_50px_-20px_rgba(0,0,0,0.8)]"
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
      <Button variant="ghost" size="icon-sm" onclick={onclose} aria-label="Close">
        <Icon name="close" size={16} />
      </Button>
    </div>

    <form class="mt-4 space-y-3" onsubmit={submit}>
      <label class="block">
        <span class="mb-1.5 block text-xs font-medium">Provider</span>
        <select
          value={selected?.id ?? ''}
          onchange={(e) => (provider = e.currentTarget.value)}
          class="h-9 w-full rounded-md border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40"
        >
          {#each providers as preset (preset.id)}
            <option value={preset.id}>{preset.label}</option>
          {/each}
        </select>
      </label>

      {#if selected}
        <div class="rounded-md bg-background/50 p-3 text-xs leading-relaxed text-muted-foreground">
          <p>{selected.notes}</p>
          {#if selected.imapHost}
            <p class="mt-1.5 font-mono text-[11px] text-foreground/70">
              IMAP {selected.imapHost}:{selected.imapPort} · SMTP {selected.smtpHost}:{selected.smtpPort}
            </p>
          {/if}
          {#if selected.experimental}
            <p class="mt-1.5 text-primary">Experimental — uses an unofficial API.</p>
          {/if}
        </div>
      {/if}

      <label class="block">
        <span class="mb-1.5 block text-xs font-medium">Email address</span>
        <Input
          type="email"
          required
          value={email}
          oninput={(e) => (email = e.currentTarget.value)}
          placeholder="you@example.com"
          autocomplete="email"
        />
      </label>

      <label class="block">
        <span class="mb-1.5 block text-xs font-medium">Display name</span>
        <Input
          value={displayName}
          oninput={(e) => (displayName = e.currentTarget.value)}
          placeholder="Optional"
          autocomplete="name"
        />
      </label>

      {#if error}
        <p class="text-xs text-destructive" role="alert">{error}</p>
      {/if}

      <div class="flex justify-end gap-2 pt-1">
        <Button variant="outline" onclick={onclose}>Cancel</Button>
        <Button type="submit" disabled={saving || !email.trim()}>
          {saving ? 'Saving…' : 'Save account'}
        </Button>
      </div>
    </form>
  </div>
</div>
