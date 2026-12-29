<script lang="ts">
  import {
    Archive,
    ArrowLeft,
    CalendarDays,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    Mail,
    MailOpen,
    Moon,
    Paperclip,
    Forward,
    Plus,
    RefreshCw,
    Reply,
    ReplyAll,
    Search,
    Settings,
    ShieldAlert,
    ShieldCheck,
    SquarePen,
    Star,
    StickyNote,
    Sun,
    Trash2,
    X
  } from 'lucide-svelte';

  interface Props {
    name: string;
    size?: number;
    filled?: boolean;
  }

  let { name, size = 18, filled = false }: Props = $props();

  const icons = {
    archive: Archive,
    arrowLeft: ArrowLeft,
    attach: Paperclip,
    calendar: CalendarDays,
    check: Check,
    chevronDown: ChevronDown,
    chevronLeft: ChevronLeft,
    chevronRight: ChevronRight,
    chevronUp: ChevronUp,
    close: X,
    compose: SquarePen,
    forward: Forward,
    mail: Mail,
    mailOpen: MailOpen,
    moon: Moon,
    note: StickyNote,
    plus: Plus,
    refresh: RefreshCw,
    reply: Reply,
    replyAll: ReplyAll,
    search: Search,
    settings: Settings,
    shield: ShieldCheck,
    spam: ShieldAlert,
    star: Star,
    sun: Sun,
    trash: Trash2
  } as const;

  const Comp = $derived(icons[name as keyof typeof icons] ?? Mail);
</script>

<span class="inline-flex shrink-0" aria-hidden="true">
  <Comp {size} strokeWidth={1.75} fill={filled ? 'currentColor' : 'none'} class="shrink-0" />
</span>
