<script lang="ts">
  import Icon from './Icon.svelte';
  import { cn } from './cn';
  import { avatarTint, initials } from './format';
  import { sidemenu } from './sidemenu.svelte';
  import type { Account, ViewId } from './types';

  interface Props {
    view: ViewId;
    accounts: Account[];
    activeAccountId: number | null;
    onchange: (view: ViewId) => void;
    onaccountchange: (id: number) => void;
  }

  let { view, accounts, activeAccountId, onchange, onaccountchange }: Props = $props();

  let menuOpen = $state(false);
  let sectionOpen = $state(false);

  const items: Array<{ id: ViewId; icon: string; label: string; key: string }> = [
    { id: 'mail', icon: 'mail', label: 'Mail', key: 'Ctrl+1' },
    { id: 'calendar', icon: 'calendar', label: 'Calendar', key: 'Ctrl+2' },
    { id: 'notes', icon: 'note', label: 'Notes', key: 'Ctrl+3' },
    { id: 'wallets', icon: 'wallet', label: 'Wallets', key: 'Ctrl+4' }
  ];

  const activeAccount = $derived(
    accounts.find((a) => a.id === activeAccountId) ?? accounts[0] ?? null
  );
  const section = $derived(sidemenu.current);

  function pick(id: number) {
    menuOpen = false;
    onaccountchange(id);
  }

  function pickItem(id: string) {
    sectionOpen = false;
    sidemenu.current?.onselect(id);
  }

  function runFooter() {
    sectionOpen = false;
    sidemenu.current?.onfooter?.();
  }
</script>

<aside class="flex w-52 shrink-0 flex-col gap-1 py-1 pr-2 max-[900px]:w-16">
  <div class="flex h-11 items-center px-3">
    <span class="font-display text-[19px] leading-none font-semibold tracking-tight max-[900px]:hidden">
      trpn<span class="text-primary">.</span>mail
    </span>
    <span class="hidden font-display text-lg font-semibold max-[900px]:inline">t.</span>
  </div>

  <nav class="mt-2 flex flex-col gap-1" aria-label="Primary">
    {#each items as item (item.id)}
      <button
        type="button"
        class={cn(
          'flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg px-3 text-[13px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/60 max-[900px]:justify-center max-[900px]:px-0',
          view === item.id
            ? 'bg-accent text-accent-foreground shadow-sm shadow-black/20'
            : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
        )}
        onclick={() => onchange(item.id)}
        title="{item.label} ({item.key})"
        aria-current={view === item.id ? 'page' : undefined}
      >
        <Icon name={item.icon} size={17} />
        <span class="max-[900px]:hidden">{item.label}</span>
      </button>
    {/each}
  </nav>

  {#if section}
    <div class="relative mt-1">
      <button
        type="button"
        class="flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg px-3 text-left text-[13px] font-medium text-muted-foreground transition-colors outline-none hover:bg-accent/50 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/60 max-[900px]:justify-center max-[900px]:px-0"
        onclick={() => (sectionOpen = !sectionOpen)}
        aria-expanded={sectionOpen}
        aria-haspopup="menu"
        title={section.title}
      >
        <span class="min-w-0 flex-1 truncate max-[900px]:hidden">{section.title}</span>
        <Icon name="chevronDown" size={14} />
      </button>

      {#if sectionOpen}
        <div
          class="absolute top-full left-0 z-40 mt-1.5 max-h-96 w-full min-w-56 overflow-y-auto rounded-lg border border-border/50 bg-popover p-1 shadow-xl shadow-black/40"
          role="menu"
          aria-label={section.title}
        >
          {#each section.sections as group, index (index)}
            {#if group.label}
              <p class="px-2 pt-2 pb-1 text-[10px] font-medium text-muted-foreground/80">
                {group.label}
              </p>
            {/if}
            {#each group.items as item (item.id)}
              <button
                type="button"
                role="menuitem"
                disabled={item.disabled}
                class={cn(
                  'flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors',
                  item.disabled ? 'cursor-default' : 'cursor-pointer hover:bg-accent',
                  item.active && 'bg-accent/60'
                )}
                onclick={() => {
                  if (!item.disabled) pickItem(item.id);
                }}
              >
                {#if item.dot}
                  <span class="size-2 shrink-0 rounded-full" style:background={item.dot}></span>
                {/if}
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-[13px]">{item.label}</span>
                  {#if item.sub}
                    <span class="block truncate text-[10px] text-muted-foreground">{item.sub}</span>
                  {/if}
                </span>
                {#if item.badge}
                  <span class="shrink-0 text-[10px] font-medium text-muted-foreground">{item.badge}</span>
                {/if}
                {#if item.active}
                  <Icon name="check" size={13} />
                {/if}
              </button>
            {/each}
          {/each}

          {#if section.footer}
            <div class="my-1 h-px bg-border/60"></div>
            <button
              type="button"
              role="menuitem"
              class="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors hover:bg-accent"
              onclick={runFooter}
            >
              <Icon name="plus" size={15} />
              <span class="flex-1 text-[13px]">{section.footer.label}</span>
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if activeAccount?.kind === 'protonApi'}
    <p
      class="mt-1 rounded-lg bg-primary/10 px-2.5 py-2 text-[10px] leading-snug text-primary max-[900px]:hidden"
    >
      Proton free plan via unofficial API. May break without notice.
    </p>
  {/if}

  <div class="flex-1"></div>

  <div class="relative">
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
