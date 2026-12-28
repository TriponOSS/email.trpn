<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Wallet } from './types';
  import { sidemenu } from './sidemenu.svelte';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Card from './components/ui/Card.svelte';

  const CHAINS: Array<{ id: string; label: string; short: string }> = [
    { id: 'btc', label: 'Bitcoin', short: 'BTC' },
    { id: 'eth', label: 'Ethereum', short: 'ETH' },
    { id: 'sol', label: 'Solana', short: 'SOL' },
    { id: 'xrp', label: 'XRP Ledger', short: 'XRP' },
    { id: 'ltc', label: 'Litecoin', short: 'LTC' },
    { id: 'doge', label: 'Dogecoin', short: 'DOGE' },
    { id: 'other', label: 'Other', short: 'OTHER' }
  ];

  let wallets = $state<Wallet[]>([]);
  let loading = $state(true);
  let showForm = $state(false);
  let chain = $state('btc');
  let address = $state('');
  let label = $state('');
  let notes = $state('');
  let error = $state<string | null>(null);
  let saving = $state(false);
  let copiedId = $state<number | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  function chainShort(id: string): string {
    return CHAINS.find((c) => c.id === id)?.short ?? id.toUpperCase();
  }

  function chainLabel(id: string): string {
    return CHAINS.find((c) => c.id === id)?.label ?? 'Other';
  }

  function shortAddress(value: string): string {
    return value.length <= 18 ? value : `${value.slice(0, 9)}…${value.slice(-6)}`;
  }

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function copy(wallet: Wallet) {
    try {
      await navigator.clipboard.writeText(wallet.address);
      copiedId = wallet.id;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copiedId = null;
      }, 1500);
      error = null;
    } catch {
      error = 'Clipboard is not available in this window.';
    }
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = address.trim();
    if (!trimmed) {
      error = 'Enter a wallet address.';
      return;
    }
    if (saving) return;
    saving = true;
    error = null;
    try {
      await backend.addWallet({
        chain,
        address: trimmed,
        label: label.trim(),
        notes: notes.trim()
      });
      wallets = await backend.listWallets();
      address = '';
      label = '';
      notes = '';
      showForm = false;
    } catch (err) {
      error = errorText(err);
    } finally {
      saving = false;
    }
  }

  async function remove(id: number) {
    try {
      await backend.deleteWallet(id);
      wallets = await backend.listWallets();
    } catch (err) {
      error = errorText(err);
    }
  }

  $effect(() => {
    sidemenu.current = {
      title: wallets.length === 0 ? 'Wallets' : `${wallets.length} addresses`,
      sections: [
        {
          label: 'Watch-only',
          items: wallets.map((wallet) => ({
            id: String(wallet.id),
            label: wallet.label || chainLabel(wallet.chain),
            sub: `${chainShort(wallet.chain)} · ${shortAddress(wallet.address)}`,
            active: copiedId === wallet.id
          }))
        }
      ],
      footer: { label: 'Add address' },
      onselect: (id) => {
        const wallet = wallets.find((w) => String(w.id) === id);
        if (wallet) void copy(wallet);
      },
      onfooter: () => (showForm = true)
    };
    return () => {
      sidemenu.current = null;
    };
  });

  onMount(() => {
    let cancelled = false;
    void (async () => {
      try {
        const loaded = await backend.listWallets();
        if (!cancelled) wallets = loaded;
      } catch (err) {
        if (!cancelled) error = errorText(err);
      } finally {
        if (!cancelled) loading = false;
      }
    })();
    return () => {
      cancelled = true;
      if (copyTimer) clearTimeout(copyTimer);
    };
  });
</script>

<div class="mx-auto flex h-full min-h-0 w-full max-w-5xl flex-col gap-3 overflow-y-auto pr-0.5">
  <Card class="shrink-0 p-4">
    <div class="flex items-start gap-3">
      <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
        <Icon name="shield" size={18} />
      </div>
      <div class="min-w-0">
        <h2 class="font-display text-base font-semibold tracking-tight">Watch-only wallet addresses</h2>
        <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
          Store chain, address, label, and notes. trpn.mail never asks for or stores seed phrases or
          private keys, never signs transactions, and has no keys to lose.
        </p>
      </div>
      <Button variant="secondary" size="sm" class="ml-auto shrink-0" onclick={() => (showForm = true)}>
        <Icon name="plus" size={14} /> Add address
      </Button>
    </div>
  </Card>

  {#if error}
    <p class="shrink-0 text-xs text-destructive" role="alert">{error}</p>
  {/if}

  {#if loading}
    <Card class="shrink-0 p-8">
      <p class="text-center text-xs text-muted-foreground">Loading…</p>
    </Card>
  {:else if wallets.length === 0}
    <Card class="shrink-0 p-10">
      <div class="flex flex-col items-center gap-1 text-center">
        <div class="mb-1 flex size-10 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <Icon name="wallet" size={18} />
        </div>
        <p class="font-display text-[15px] font-medium">No addresses saved</p>
        <p class="max-w-64 text-xs leading-relaxed text-muted-foreground">
          Add a public address to keep it handy. Nothing here can move funds.
        </p>
      </div>
    </Card>
  {:else}
    <div class="grid shrink-0 gap-3 sm:grid-cols-2 xl:grid-cols-3">
      {#each wallets as wallet (wallet.id)}
        <Card class="group p-3.5">
          <div class="flex items-start gap-2.5">
            <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-background/60 text-[10px] font-semibold tracking-wide text-muted-foreground">
              {chainShort(wallet.chain)}
            </div>
            <div class="min-w-0 flex-1">
              <p class="truncate text-[13px] font-medium">{wallet.label || chainLabel(wallet.chain)}</p>
              <div class="mt-1">
                <Badge variant="outline">{chainLabel(wallet.chain)}</Badge>
              </div>
            </div>
            <Button
              variant="ghost"
              size="icon-sm"
              class="opacity-50 hover:text-destructive group-hover:opacity-100"
              onclick={() => void remove(wallet.id)}
              aria-label="Remove address"
              title="Remove"
            >
              <Icon name="trash" size={14} />
            </Button>
          </div>

          <button
            type="button"
            class="mt-3 flex w-full cursor-pointer items-center gap-1.5 rounded-md bg-background/60 px-2.5 py-2 text-left font-mono text-[11px] text-muted-foreground transition-colors hover:text-foreground"
            onclick={() => void copy(wallet)}
            title="Copy address"
            aria-label="Copy address"
          >
            <span class="truncate">{wallet.address}</span>
            <span class="ml-auto shrink-0">
              {#if copiedId === wallet.id}
                <Icon name="check" size={13} />
              {:else}
                <Icon name="copy" size={13} />
              {/if}
            </span>
          </button>

          {#if wallet.notes}
            <p class="mt-2.5 text-xs leading-snug text-muted-foreground">{wallet.notes}</p>
          {/if}
        </Card>
      {/each}
    </div>
  {/if}
</div>

{#if showForm}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
    <div
      class="w-full max-w-md rounded-xl border border-border/50 bg-card p-5 text-card-foreground shadow-[0_20px_50px_-20px_rgba(0,0,0,0.8)]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-address-title"
      tabindex="-1"
    >
      <div class="flex items-start justify-between gap-3">
        <div>
          <h2 id="add-address-title" class="font-display text-lg font-semibold">Add address</h2>
          <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
            Public address only — never a seed phrase or private key.
          </p>
        </div>
        <Button variant="ghost" size="icon-sm" onclick={() => (showForm = false)} aria-label="Close">
          <Icon name="close" size={16} />
        </Button>
      </div>

      <form class="mt-4 space-y-3" onsubmit={add}>
        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Chain</span>
          <select
            bind:value={chain}
            class="h-9 w-full rounded-md border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40"
          >
            {#each CHAINS as c (c.id)}
              <option value={c.id}>{c.label} ({c.short})</option>
            {/each}
          </select>
        </label>

        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Address</span>
          <Input
            value={address}
            oninput={(e) => (address = e.currentTarget.value)}
            placeholder="bc1q… / 0x…"
            spellcheck="false"
            autocomplete="off"
            class="font-mono text-xs"
          />
        </label>

        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">Label</span>
          <Input
            value={label}
            oninput={(e) => (label = e.currentTarget.value)}
            placeholder="Cold storage"
            autocomplete="off"
          />
        </label>

        <label class="block">
          <span class="mb-1.5 block text-xs font-medium">
            Notes <span class="font-normal text-muted-foreground">(optional)</span>
          </span>
          <Textarea
            value={notes}
            oninput={(e) => (notes = e.currentTarget.value)}
            placeholder="Anything to remember about this address"
            rows={2}
            class="min-h-0"
          />
        </label>

        {#if error}
          <p class="text-xs text-destructive" role="alert">{error}</p>
        {/if}

        <div class="flex justify-end gap-2 pt-1">
          <Button variant="outline" onclick={() => (showForm = false)}>Cancel</Button>
          <Button type="submit" disabled={saving || !address.trim()}>
            {saving ? 'Saving…' : 'Save address'}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}
