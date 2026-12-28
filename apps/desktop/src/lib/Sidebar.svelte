<script lang="ts">
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import { cn } from './cn';
  import { avatarTint, initials } from './format';
  import { sidemenu } from './sidemenu.svelte';
  import type { Account } from './types';

  interface Props {
    accounts: Account[];
    activeAccountId: number | null;
    onaccountchange: (id: number) => void;
  }

  let { accounts, activeAccountId, onaccountchange }: Props = $props();

  let menuOpen = $state(false);

  const activeAccount = $derived(
    accounts.find((a) => a.id === activeAccountId) ?? accounts[0] ?? null
  );
  const section = $derived(sidemenu.current);

  function pick(id: number) {
    menuOpen = false;
    onaccountchange(id);
  }
</script>

<aside
  class={cn(
    'flex shrink-0 flex-col gap-1 overflow-hidden transition-[width,opacity,padding] duration-300 ease-out',
    section
      ? 'w-60 py-1 pr-2 opacity-100 max-[900px]:w-16'
      : 'pointer-events-none w-0 py-1 pr-0 opacity-0'
  )}
  aria-hidden={section ? undefined : 'true'}
>
  <div class="flex h-10 shrink-0 items-center px-3">
    <span class="font-display text-[19px] leading-none font-semibold tracking-tight max-[900px]:hidden">
      trpn<span class="text-primary">.</span>mail
    </span>
    <span class="font-display hidden text-lg font-semibold max-[900px]:inline">t.</span>
  </div>

  {#if section}
    <p class="shrink-0 truncate px-3 text-[11px] font-medium text-muted-foreground max-[900px]:hidden">
      {section.title}
    </p>

    <div class="scroll-area min-h-0 flex-1 space-y-0.5 px-1 py-0.5">
      {#each section.sections as group, index (index)}
        {#if group.label}
          <p class="px-2 pt-2 pb-0.5 text-[10px] font-medium text-muted-foreground/80 max-[900px]:hidden">
            {group.label}
          </p>
        {/if}
        {#each group.items as item (item.id)}
          <button
            type="button"
            disabled={item.disabled}
            aria-current={item.active ? 'true' : undefined}
            class={cn(
              'flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/60 max-[900px]:justify-center max-[900px]:px-0',
              item.disabled
                ? 'cursor-default text-muted-foreground'
                : 'cursor-pointer',
              !item.disabled && item.active
                ? 'bg-accent text-accent-foreground'
                : !item.disabled && 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
            onclick={() => {
              if (!item.disabled) sidemenu.current?.onselect(item.id);
            }}
          >
            {#if item.dot}
              <span class="size-2 shrink-0 rounded-full" style:background={item.dot}></span>
            {:else if item.icon}
              <span class="shrink-0">
                <Icon name={item.icon} size={15} />
              </span>
            {/if}
            <span class="min-w-0 flex-1 max-[900px]:hidden">
              <span class="block truncate text-[13px]">{item.label}</span>
              {#if item.sub}
                <span class="block truncate text-[10px] text-muted-foreground">{item.sub}</span>
              {/if}
            </span>
            {#if item.badge}
              <span class="shrink-0 text-[10px] font-medium text-muted-foreground max-[900px]:hidden">
                {item.badge}
              </span>
            {/if}
            {#if item.active}
              <span class="shrink-0 max-[900px]:hidden" aria-hidden="true">
                <Icon name="check" size={13} />
              </span>
            {/if}
          </button>
        {/each}
      {/each}
    </div>

    {#if section.footer}
      <div class="shrink-0 px-1 pb-1">
        <Button
          variant="secondary"
          size="sm"
          class="w-full"
          onclick={() => sidemenu.current?.onfooter?.()}
        >
          <Icon name="plus" size={14} />
          <span class="truncate max-[900px]:hidden">{section.footer.label}</span>
        </Button>
      </div>
    {/if}
  {:else}
    <div class="flex-1"></div>
  {/if}

  <div class="relative shrink-0">
    {#if menuOpen}
      <div
        class="absolute bottom-full left-0 z-40 mb-1.5 w-full min-w-44 rounded-lg border border-border/50 bg-popover p-1 shadow-xl shadow-black/40"
        role="menu"
        aria-label="Accounts"
      >
        {#each accounts as acc (acc.id)}
          <button
            type="button"
            role="menuitemradio"
            class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors hover:bg-accent"
            onclick={() => pick(acc.id)}
            aria-checked={acc.id === activeAccount?.id}
          >
            <span
              class="flex size-6 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold text-white"
              style:background={avatarTint(acc.email)}
            >
              {initials(acc.displayName, acc.email)}
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-xs font-medium">{acc.displayName || acc.email}</span>
              <span class="block truncate text-[10px] text-muted-foreground">{acc.email}</span>
            </span>
            {#if acc.id === activeAccount?.id}
              <Icon name="check" size={13} />
            {/if}
          </button>
        {/each}
        {#if accounts.length === 0}
          <p class="px-2 py-2 text-xs text-muted-foreground">No accounts yet</p>
        {/if}
      </div>
    {/if}

    <button
      type="button"
      class="flex w-full cursor-pointer items-center gap-2.5 rounded-lg p-2 text-left transition-colors hover:bg-accent/50 max-[900px]:justify-center"
      onclick={() => (menuOpen = !menuOpen)}
      aria-expanded={menuOpen}
      aria-haspopup="menu"
      title="Switch account"
    >
      <span
        class="flex size-8 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
        style:background={avatarTint(activeAccount?.email ?? 'trpn.mail')}
      >
        {initials(activeAccount?.displayName ?? null, activeAccount?.email ?? 'trpn.mail')}
      </span>
      <span class="min-w-0 flex-1 max-[900px]:hidden">
        <span class="block truncate text-[13px] leading-tight font-medium">
          {activeAccount ? activeAccount.displayName || activeAccount.email : 'No account'}
        </span>
        <span class="block truncate text-[11px] text-muted-foreground">
          {activeAccount?.email ?? 'Add one in Mail'}
        </span>
      </span>
      <span class="text-muted-foreground max-[900px]:hidden">
        <Icon name="chevronDown" size={14} />
      </span>
    </button>
  </div>
</aside>
