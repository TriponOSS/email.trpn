<script lang="ts">
  import type { Snippet } from 'svelte';
  import { cn } from '../../cn';

  interface Props {
    variant?: 'default' | 'secondary' | 'outline' | 'accent';
    class?: string;
    title?: string;
    children?: Snippet;
  }

  let { variant = 'secondary', class: className = '', title, children }: Props = $props();

  const variants: Record<'default' | 'secondary' | 'outline' | 'accent', string> = {
    default: 'border-transparent bg-primary text-primary-foreground',
    secondary: 'border-transparent bg-secondary text-secondary-foreground',
    outline: 'border-border text-muted-foreground',
    accent: 'border-primary/25 bg-primary/10 text-primary'
  };
</script>

<span
  {title}
  class={cn(
    'inline-flex h-5 items-center rounded-md border px-1.5 text-[11px] font-medium whitespace-nowrap',
    variants[variant],
    className
  )}
>
  {@render children?.()}
</span>
