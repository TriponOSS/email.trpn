<script lang="ts">
  import {
    Archive,
    ArrowLeft,
    CalendarDays,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Copy,
    Ellipsis,
    FileText,
    Folder,
    Inbox,
    Mail,
    MailOpen,
    Moon,
    Paperclip,
    Plus,
    Search,
    Send,
    Settings,
    ShieldAlert,
    ShieldCheck,
    SquarePen,
    Star,
    StickyNote,
    Sun,
    Trash2,
    Wallet,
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
    close: X,
    compose: SquarePen,
    copy: Copy,
    draft: FileText,
    folder: Folder,
    inbox: Inbox,
    mail: Mail,
    mailOpen: MailOpen,
    moon: Moon,
    more: Ellipsis,
    note: StickyNote,
    plus: Plus,
    search: Search,
    sent: Send,
    settings: Settings,
    shield: ShieldCheck,
    spam: ShieldAlert,
    star: Star,
    sun: Sun,
    trash: Trash2,
    wallet: Wallet
  } as const;

  const Comp = $derived(icons[name as keyof typeof icons] ?? Mail);
</script>

<Comp {size} strokeWidth={1.75} fill={filled ? 'currentColor' : 'none'} class="shrink-0" />
