<script lang="ts">
  import Icon from './Icon.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Button from './components/ui/Button.svelte';
  import { cn } from './cn';
  import { t } from './i18n.svelte';
  import type { ViewId } from './types';

  interface Props {
    view: ViewId;
    preview: boolean;
    version: string;
    theme: 'light' | 'dark';
    onviewchange: (view: ViewId) => void;
    ontheme: () => void;
  }

  let { view, preview, version, theme, onviewchange, ontheme }: Props = $props();

  const nav = $derived<Array<{ id: ViewId; icon: string; label: string; key: string }>>([
    { id: 'mail', icon: 'mail', label: t('nav.mail'), key: 'Ctrl+1' },
    { id: 'calendar', icon: 'calendar', label: t('nav.calendar'), key: 'Ctrl+2' },
    { id: 'notes', icon: 'note', label: t('nav.notes'), key: 'Ctrl+3' },
    { id: 'settings', icon: 'settings', label: t('nav.settings'), key: 'Ctrl+4' }
  ]);
</script>

<header class="flex h-12 shrink-0 items-center gap-2 rounded-lg px-3">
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
        aria-label={`${item.label} (${item.key})`}
        aria-current={view === item.id ? 'page' : undefined}
      >
        <Icon name={item.icon} size={15} />
        <span class="hidden sm:inline">{item.label}</span>
      </button>
    {/each}
  </nav>

  <div class="ml-auto flex shrink-0 items-center gap-2">
    {#if preview}
      <Badge variant="outline" title="Browser preview without the desktop store">No store</Badge>
    {/if}
    <span class="hidden text-xs text-muted-foreground lg:inline">v{version}</span>
    <Button
      variant="ghost"
      size="icon-sm"
      onclick={ontheme}
      aria-label={theme === 'dark' ? t('nav.theme.toLight') : t('nav.theme.toDark')}
      title={theme === 'dark' ? t('nav.theme.toLight') : t('nav.theme.toDark')}
    >
      <Icon name={theme === 'dark' ? 'sun' : 'moon'} size={16} />
    </Button>
  </div>
</header>
