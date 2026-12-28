<script lang="ts">
  import Icon from './Icon.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Button from './components/ui/Button.svelte';
  import { cn } from './cn';
  import type { ViewId } from './types';

  interface Props {
    view: ViewId;
    demo: boolean;
    version: string;
    theme: 'light' | 'dark';
    onviewchange: (view: ViewId) => void;
    ontheme: () => void;
  }

  let { view, demo, version, theme, onviewchange, ontheme }: Props = $props();

  const nav: Array<{ id: ViewId; icon: string; label: string; key: string }> = [
    { id: 'mail', icon: 'mail', label: 'Mail', key: 'Ctrl+1' },
    { id: 'calendar', icon: 'calendar', label: 'Calendar', key: 'Ctrl+2' },
    { id: 'notes', icon: 'note', label: 'Notes', key: 'Ctrl+3' },
    { id: 'wallets', icon: 'wallet', label: 'Wallets', key: 'Ctrl+4' },
    { id: 'settings', icon: 'settings', label: 'Settings', key: 'Ctrl+5' }
  ];
</script>

<header class="flex h-12 shrink-0 items-center gap-2 rounded-lg bg-card/60 px-3 backdrop-blur-md">
  <nav class="flex min-w-0 items-center gap-0.5 overflow-x-auto" aria-label="Primary">
    {#each nav as item (item.id)}
      <button
        type="button"
        class={cn(
          'flex h-8 shrink-0 cursor-pointer items-center gap-1.5 rounded-md px-2.5 text-[13px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/60',
          view === item.id
            ? 'bg-accent text-accent-foreground'
            : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
        )}
        onclick={() => onviewchange(item.id)}
        title="{item.label} ({item.key})"
        aria-current={view === item.id ? 'page' : undefined}
      >
        <Icon name={item.icon} size={15} />
        <span class="hidden sm:inline">{item.label}</span>
      </button>
    {/each}
  </nav>

  <div class="ml-auto flex shrink-0 items-center gap-2">
    {#if demo}
      <Badge variant="outline" title="Browser preview with sample data">Demo data</Badge>
    {/if}
    <span class="hidden text-xs text-muted-foreground lg:inline">v{version}</span>
    <Button
      variant="ghost"
      size="icon-sm"
      onclick={ontheme}
      aria-label={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
      title={theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'}
    >
      <Icon name={theme === 'dark' ? 'sun' : 'moon'} size={16} />
    </Button>
  </div>
</header>
