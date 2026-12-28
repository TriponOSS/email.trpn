<script lang="ts">
  import { backend } from './backend';
  import type { Account, ProviderPreset } from './types';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Select from './components/ui/Select.svelte';

  interface Props {
    providers: ProviderPreset[];
    onclose: () => void;
    oncreated: (account: Account) => void;
  }

  let { providers, onclose, oncreated }: Props = $props();

  let email = $state('');
  let displayName = $state('');
  let provider = $state('');
  let password = $state('');
  let username = $state('');
  let imapHost = $state('');
  let imapPort = $state('');
  let smtpHost = $state('');
  let smtpPort = $state('');
  let manualOpen = $state(false);
  let error = $state<string | null>(null);
  let saving = $state(false);

  const selected = $derived(providers.find((p) => p.id === provider) ?? providers[0] ?? null);

  const passwordHint = $derived.by(() => {
    if (!selected) return 'Password';
    if (selected.auth === 'oauth2') return 'App password (OAuth2 sign-in lands with mail sync)';
    if (selected.auth === 'appPassword') return 'App password';
    return 'Password';
  });

  // Prefill the server fields whenever the chosen provider changes.
  $effect(() => {
    const preset = selected;
    if (!preset) return;
    imapHost = preset.imapHost ?? '';
    imapPort = preset.imapPort ? String(preset.imapPort) : '';
    smtpHost = preset.smtpHost ?? '';
    smtpPort = preset.smtpPort ? String(preset.smtpPort) : '';
    username = '';
    manualOpen = preset.imapHost === null;
  });

  function portValue(value: string): number | null {
    const parsed = Number(value.trim());
    return value.trim() !== '' && Number.isFinite(parsed) ? parsed : null;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (saving || !selected) return;
    saving = true;
    error = null;
    try {
      const created = await backend.addAccount({
        email,
        displayName,
        provider: selected.id,
        imapHost: imapHost.trim() || null,
        imapPort: portValue(imapPort),
        smtpHost: smtpHost.trim() || null,
        smtpPort: portValue(smtpPort),
        username: username.trim() || null,
        password: password || null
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
    class="scroll-area max-h-[90vh] w-full max-w-md rounded-xl bg-card p-5 text-card-foreground shadow-[0_20px_50px_-20px_rgba(0,0,0,0.8)]"
    role="dialog"
    aria-modal="true"
    aria-labelledby="add-account-title"
    tabindex="-1"
  >
    <div class="flex items-start justify-between gap-3">
      <div>
        <h2 id="add-account-title" class="font-display text-lg font-semibold">Add account</h2>
        <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
          Credentials go to the OS keyring; server endpoints stay in the local database.
        </p>
      </div>
      <Button variant="ghost" size="icon-sm" onclick={onclose} aria-label="Close">
        <Icon name="close" size={16} />
      </Button>
    </div>

    <form class="mt-4 space-y-3" onsubmit={submit}>
      <label class="block">
        <span class="mb-1.5 block text-xs font-medium">Provider</span>
        <Select
          class="[&>button]:h-9 [&>button]:text-sm"
          ariaLabel="Provider"
          value={selected?.id ?? ''}
          options={providers.map((preset) => ({ value: preset.id, label: preset.label }))}
          onchange={(next) => (provider = next)}
        />
      </label>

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

      <label class="block">
        <span class="mb-1.5 block text-xs font-medium">Password</span>
        <Input
          type="password"
          value={password}
          oninput={(e) => (password = e.currentTarget.value)}
          placeholder={passwordHint}
          autocomplete="current-password"
        />
      </label>

      <div>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
          onclick={() => (manualOpen = !manualOpen)}
          aria-expanded={manualOpen}
        >
          <Icon name={manualOpen ? 'chevronUp' : 'chevronDown'} size={13} />
          Server settings
        </button>

        {#if manualOpen}
          <div class="mt-2 space-y-2 rounded-lg bg-muted/30 p-3">
            <div class="grid grid-cols-[minmax(0,1fr)_72px] gap-2">
              <label class="block">
                <span class="mb-1 block text-[11px] text-muted-foreground">IMAP host</span>
                <Input
                  value={imapHost}
                  oninput={(e) => (imapHost = e.currentTarget.value)}
                  placeholder="imap.example.com"
                  autocomplete="off"
                  spellcheck="false"
                  class="h-8 text-xs"
                />
              </label>
              <label class="block">
                <span class="mb-1 block text-[11px] text-muted-foreground">Port</span>
                <Input
                  value={imapPort}
                  oninput={(e) => (imapPort = e.currentTarget.value)}
                  placeholder="993"
                  autocomplete="off"
                  class="h-8 text-xs"
                />
              </label>
            </div>
            <div class="grid grid-cols-[minmax(0,1fr)_72px] gap-2">
              <label class="block">
                <span class="mb-1 block text-[11px] text-muted-foreground">SMTP host</span>
                <Input
                  value={smtpHost}
                  oninput={(e) => (smtpHost = e.currentTarget.value)}
                  placeholder="smtp.example.com"
                  autocomplete="off"
                  spellcheck="false"
                  class="h-8 text-xs"
                />
              </label>
              <label class="block">
                <span class="mb-1 block text-[11px] text-muted-foreground">Port</span>
                <Input
                  value={smtpPort}
                  oninput={(e) => (smtpPort = e.currentTarget.value)}
                  placeholder="465"
                  autocomplete="off"
                  class="h-8 text-xs"
                />
              </label>
            </div>
            <label class="block">
              <span class="mb-1 block text-[11px] text-muted-foreground">Login name (optional)</span>
              <Input
                value={username}
                oninput={(e) => (username = e.currentTarget.value)}
                placeholder={email || 'you@example.com'}
                autocomplete="off"
                class="h-8 text-xs"
              />
            </label>
          </div>
        {/if}
      </div>

      {#if selected?.notes}
        <p class="rounded-lg bg-muted/30 p-3 text-xs leading-relaxed text-muted-foreground">
          {selected.notes}
        </p>
      {/if}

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
