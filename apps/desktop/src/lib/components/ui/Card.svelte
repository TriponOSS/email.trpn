<script lang="ts">
  import type { Snippet } from 'svelte';
  import { cn } from '../../cn';

  interface Props {
    class?: string;
    children?: Snippet;
  }

  let { class: className = '', children }: Props = $props();
</script>

<div
  class={cn(
    'flex min-h-0 min-w-0 flex-col rounded-xl border border-border/50 bg-card text-card-foreground shadow-[0_12px_32px_-20px_rgba(0,0,0,0.7)]',
    className
  )}
>
  {@render children?.()}
</div>
