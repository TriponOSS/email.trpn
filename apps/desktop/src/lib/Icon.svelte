<script lang="ts">
  import {
    ArrowLeft,
    CalendarDays,
    Check,
    ChevronLeft,
    ChevronRight,
    Folder,
    Mail,
    MailOpen,
    Moon,
    Paperclip,
    Forward,
    Plus,
    Reply,
    ReplyAll,
    Search,
    Settings,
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
    arrowLeft: ArrowLeft,
    attach: Paperclip,
    calendar: CalendarDays,
    check: Check,
    chevronLeft: ChevronLeft,
    chevronRight: ChevronRight,
    close: X,
    compose: SquarePen,
    folder: Folder,
    forward: Forward,
    mail: Mail,
    mailOpen: MailOpen,
    moon: Moon,
    note: StickyNote,
    plus: Plus,
    reply: Reply,
    replyAll: ReplyAll,
    search: Search,
    settings: Settings,
    shield: ShieldCheck,
    star: Star,
    sun: Sun,
    trash: Trash2
  } as const;

  const Comp = $derived(icons[name as keyof typeof icons] ?? Mail);
</script>

<Comp {size} strokeWidth={1.75} fill={filled ? 'currentColor' : 'none'} class="shrink-0" />
