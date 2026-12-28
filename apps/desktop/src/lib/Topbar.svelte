<script lang="ts">
  import Icon from './Icon.svelte';
  import Badge from './components/ui/Badge.svelte';
  import Button from './components/ui/Button.svelte';
  import type { ViewId } from './types';

  interface Props {
    view: ViewId;
    demo: boolean;
    version: string;
    theme: 'light' | 'dark';
    ontheme: () => void;
  }

  let { view, demo, version, theme, ontheme }: Props = $props();

  const titles: Record<ViewId, { title: string; sub: string }> = {
    mail: { title: 'Mail', sub: 'Unified inbox' },
    calendar: { title: 'Calendar', sub: 'Local calendars' },
    notes: { title: 'Notes', sub: 'Stored locally' },
    wallets: { title: 'Wallets', sub: 'Watch-only addresses' }
  };

  const head = $derived(titles[view]);
</script>

<header
  class="flex h-12 shrink-0 items-center gap-3 rounded-lg bg-card/60 px-3.5 backdrop-blur-md"
>
  <div class="flex min-w-0 items-baseline gap-2.5">
    <h1 class="font-display truncate text-base font-semibold tracking-tight">{head.title}</h1>
    <span class="hidden truncate text-xs text-muted-foreground sm:inline">{head.sub}</span>
  </div>

  <div class="ml-auto flex items-center gap-2">
    {#if demo}
      <Badge variant="outline" title="Browser preview with sample data">Demo data</Badge>
    {/if}
    <span class="hidden text-xs text-muted-foreground md:inline">trpn.mail v{version}</span>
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
