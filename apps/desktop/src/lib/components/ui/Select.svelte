<script lang="ts">
  import Icon from '../../Icon.svelte';
  import { cn } from '../../cn';

  interface Option {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    options: Option[];
    onchange: (value: string) => void;
    ariaLabel: string;
    label?: string;
    class?: string;
    align?: 'start' | 'end';
  }

  let {
    value,
    options,
    onchange,
    ariaLabel,
    label,
    class: className = '',
    align = 'start'
  }: Props = $props();

  let open = $state(false);

  const current = $derived(options.find((option) => option.value === value) ?? options[0] ?? null);

  function pick(next: string) {
    open = false;
    if (next !== value) onchange(next);
  }

  function onTriggerKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') open = false;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      open = !open;
    }
  }
</script>

<div class={cn('relative', className)}>
  <button
    type="button"
    class="flex h-7 w-full cursor-pointer items-center gap-1.5 rounded-md border border-input/70 bg-transparent px-2 text-[11px] outline-none transition-colors hover:bg-accent/50 focus-visible:ring-2 focus-visible:ring-ring/50"
    onclick={() => (open = !open)}
    onkeydown={onTriggerKeydown}
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-label={ariaLabel}
    title={ariaLabel}
  >
    {#if label}
      <span class="shrink-0 text-muted-foreground">{label}</span>
    {/if}
    <span class="min-w-0 flex-1 truncate text-left">{current?.label ?? ''}</span>
    <span class="shrink-0 text-muted-foreground">
      <Icon name="chevronDown" size={12} />
    </span>
  </button>

  {#if open}
    <button
      type="button"
      class="fixed inset-0 z-30 cursor-default"
      tabindex="-1"
      aria-hidden="true"
      onclick={() => (open = false)}
    ></button>
    <div
      class={cn(
        'absolute top-full z-40 mt-1 max-h-72 min-w-44 overflow-y-auto rounded-lg bg-popover p-1 shadow-xl shadow-black/40',
        align === 'end' ? 'right-0' : 'left-0'
      )}
      role="listbox"
      aria-label={ariaLabel}
    >
      {#each options as option (option.value)}
        <button
          type="button"
          role="option"
          aria-selected={option.value === value}
          class={cn(
            'flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-[12px] transition-colors',
            option.value === value
              ? 'bg-accent text-accent-foreground'
              : 'hover:bg-accent/60'
          )}
          onclick={() => pick(option.value)}
        >
          <span class="min-w-0 flex-1 truncate">{option.label}</span>
          {#if option.value === value}
            <Icon name="check" size={12} />
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>
