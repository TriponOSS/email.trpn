<script lang="ts">
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import { cn } from './cn';
  import { sidemenu } from './sidemenu.svelte';

  const section = $derived(sidemenu.current);
</script>

<aside
  class={cn(
    'flex shrink-0 flex-col gap-1 overflow-hidden transition-[width,opacity,padding] duration-300 ease-out',
    section
      ? 'w-60 py-1 pr-2 opacity-100 max-[900px]:w-16'
      : 'pointer-events-none w-0 py-1 pr-0 opacity-0'
  )}
  aria-hidden={section ? undefined : 'true'}
  aria-label="Folders and accounts"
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
          <div class="group flex items-center">
          <button
            type="button"
            disabled={item.disabled}
            aria-current={item.active ? 'true' : undefined}
            class={cn(
              'flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/60 max-[900px]:justify-center max-[900px]:px-0',
              item.disabled ? 'cursor-default text-muted-foreground' : 'cursor-pointer',
              !item.disabled && item.active
                ? 'bg-accent text-accent-foreground'
                : !item.disabled && 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
            onclick={() => {
              if (!item.disabled) sidemenu.current?.onselect(item.id);
            }}
          >
            {#if item.chip}
              <span class="size-2.5 shrink-0 rounded-full" style:background={item.chip}></span>
            {:else if item.dot}
              <span class="size-2 shrink-0 rounded-full" style:background={item.dot}></span>
            {:else if item.icon}
              <span class="shrink-0">
                <Icon name={item.icon} size={15} />
              </span>
            {/if}
            <span class="min-w-0 flex-1 truncate text-[13px] max-[900px]:hidden">{item.label}</span>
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
          {#if item.onrename}
            <button
              type="button"
              class="shrink-0 rounded-md p-1 text-muted-foreground opacity-0 transition-opacity outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring/60 group-hover:opacity-100 max-[900px]:hidden"
              aria-label={`Rename ${item.label}`}
              title={`Rename ${item.label}`}
              onclick={() => item.onrename?.()}
            >
              <Icon name="compose" size={12} />
            </button>
          {/if}
          {#if item.onremove}
            <button
              type="button"
              class="shrink-0 rounded-md p-1 text-muted-foreground opacity-0 transition-opacity outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring/60 group-hover:opacity-100 max-[900px]:hidden"
              aria-label={`Remove ${item.label}`}
              title={`Remove ${item.label}`}
              onclick={() => item.onremove?.()}
            >
              <Icon name="close" size={12} />
            </button>
          {/if}
          </div>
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
</aside>
