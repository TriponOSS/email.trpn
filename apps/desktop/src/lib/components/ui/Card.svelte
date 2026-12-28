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
    'flex min-h-0 min-w-0 flex-col rounded-xl bg-card text-card-foreground shadow-[0_14px_36px_-22px_rgba(0,0,0,0.8)]',
    className
  )}
>
  {@render children?.()}
</div>
