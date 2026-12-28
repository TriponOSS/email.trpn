<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { Wallet } from './types';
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

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    const addr = address.trim();
    if (!addr) {
      error = 'Enter a wallet address.';
      return;
    }
    if (saving) return;
    saving = true;
    error = null;
    try {
      await backend.addWallet({
        chain,
        address: addr,
        label: label.trim(),
        notes: notes.trim()
      });
      wallets = await backend.listWallets();
      address = '';
      label = '';
      notes = '';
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
    </div>
  </Card>

  <div class="grid shrink-0 gap-3 lg:grid-cols-[minmax(0,1fr)_330px]">
    <Card class="overflow-hidden">
      <div class="flex shrink-0 items-center justify-between px-4 py-3 pb-2">
        <h3 class="font-display text-base font-semibold">Saved addresses</h3>
        <Badge variant="secondary">{wallets.length}</Badge>
      </div>

      <div class="p-2">
        {#if loading}
          <p class="px-3 py-8 text-center text-xs text-muted-foreground">Loading…</p>
        {:else if wallets.length === 0}
          <div class="flex flex-col items-center gap-1 px-4 py-10 text-center">
            <div class="mb-1 flex size-10 items-center justify-center rounded-full bg-muted text-muted-foreground">
              <Icon name="wallet" size={18} />
            </div>
            <p class="font-display text-[15px] font-medium">No addresses saved</p>
            <p class="max-w-60 text-xs leading-relaxed text-muted-foreground">
              Add a public address on the right to keep it handy. Nothing here can move funds.
            </p>
          </div>
        {:else}
          {#each wallets as wallet (wallet.id)}
            <div class="group flex items-start gap-3 rounded-lg p-2.5 transition-colors hover:bg-accent/50">
              <div class="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-background text-[10px] font-semibold tracking-wide text-muted-foreground">
                {chainShort(wallet.chain)}
              </div>
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <p class="truncate text-[13px] font-medium">{wallet.label || chainLabel(wallet.chain)}</p>
                  <Badge variant="outline">{chainLabel(wallet.chain)}</Badge>
                </div>
                <button
                  type="button"
                  class="mt-1 flex max-w-full cursor-pointer items-center gap-1.5 rounded-sm text-left font-mono text-xs text-muted-foreground transition-colors hover:text-foreground"
                  onclick={() => void copy(wallet)}
                  title="Copy address"
                  aria-label="Copy address"
                >
                  <span class="truncate">{wallet.address}</span>
                  <span class="shrink-0">
                    {#if copiedId === wallet.id}
                      <Icon name="check" size={13} />
                    {:else}
                      <Icon name="copy" size={13} />
                    {/if}
                  </span>
                </button>
                {#if wallet.notes}
                  <p class="mt-1 text-xs leading-snug text-muted-foreground">{wallet.notes}</p>
                {/if}
              </div>
              <Button
                variant="ghost"
                size="icon-sm"
                class="opacity-60 hover:text-destructive group-hover:opacity-100"
                onclick={() => void remove(wallet.id)}
                aria-label="Remove address"
                title="Remove"
              >
                <Icon name="trash" size={14} />
              </Button>
            </div>
          {/each}
        {/if}
      </div>
    </Card>

    <Card class="shrink-0 p-4">
      <h3 class="font-display text-base font-semibold">Add address</h3>
      <form class="mt-3 space-y-3" onsubmit={add}>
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

        <Button type="submit" class="w-full" disabled={saving || !address.trim()}>
          {saving ? 'Saving…' : 'Save address'}
        </Button>
      </form>
    </Card>
  </div>
</div>
