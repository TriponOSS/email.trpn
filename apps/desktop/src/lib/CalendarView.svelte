<script lang="ts">
  import { onMount } from 'svelte';
  import { backend } from './backend';
  import type { CalendarEvent, CalendarInfo } from './types';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Card from './components/ui/Card.svelte';

  interface Cell {
    key: string;
    day: number;
    inMonth: boolean;
    isToday: boolean;
  }

  const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

  let calendars = $state<CalendarInfo[]>([]);
  let events = $state<CalendarEvent[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);

  const initial = new Date();
  let cursor = $state({ year: initial.getFullYear(), month: initial.getMonth() });
  let selectedKey = $state(dayKey(initial));

  function pad(n: number): string {
    return n < 10 ? `0${n}` : String(n);
  }

  function dayKey(d: Date): string {
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }

  const cells = $derived.by((): Cell[] => {
    const { year, month } = cursor;
    const first = new Date(year, month, 1);
    const offset = (first.getDay() + 6) % 7; // Monday-first grid
    const todayKey = dayKey(new Date());
    const out: Cell[] = [];
    for (let i = 0; i < 42; i++) {
      const date = new Date(year, month, i - offset + 1);
      const key = dayKey(date);
      out.push({
        key,
        day: date.getDate(),
        inMonth: date.getMonth() === month,
        isToday: key === todayKey
      });
    }
    return out;
  });

  const eventsByDay = $derived.by(() => {
    const map = new Map<string, CalendarEvent[]>();
    for (const ev of events) {
      const key = dayKey(new Date(ev.startsAt * 1000));
      const list = map.get(key);
      if (list) list.push(ev);
      else map.set(key, [ev]);
    }
    return map;
  });

  const monthLabel = $derived(
    new Date(cursor.year, cursor.month, 1).toLocaleDateString([], { month: 'long', year: 'numeric' })
  );

  const selectedDayEvents = $derived(eventsByDay.get(selectedKey) ?? []);

  const selectedDateLabel = $derived.by(() => {
    const [y, m, d] = selectedKey.split('-').map(Number);
    if (!y || !m || !d) return '';
    return new Date(y, m - 1, d).toLocaleDateString([], {
      weekday: 'long',
      month: 'long',
      day: 'numeric'
    });
  });

  function calendarColor(id: number): string {
    return calendars.find((c) => c.id === id)?.color ?? '#71717a';
  }

  function eventsFor(key: string): CalendarEvent[] {
    return eventsByDay.get(key) ?? [];
  }

  function shiftMonth(delta: number) {
    const d = new Date(cursor.year, cursor.month + delta, 1);
    cursor = { year: d.getFullYear(), month: d.getMonth() };
  }

  function goToday() {
    const now = new Date();
    cursor = { year: now.getFullYear(), month: now.getMonth() };
    selectedKey = dayKey(now);
  }

  function eventTime(ev: CalendarEvent): string {
    if (ev.allDay) return 'All day';
    const start = new Date(ev.startsAt * 1000);
    const end = new Date(ev.endsAt * 1000);
    const opts: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
    return `${start.toLocaleTimeString([], opts)} – ${end.toLocaleTimeString([], opts)}`;
  }

  onMount(() => {
    let cancelled = false;
    void (async () => {
      try {
        const [cals, evs] = await Promise.all([backend.listCalendars(), backend.listEvents()]);
        if (cancelled) return;
        calendars = cals;
        events = evs;
      } catch (err) {
        if (!cancelled) error = err instanceof Error ? err.message : String(err);
      } finally {
        if (!cancelled) loading = false;
      }
    })();
    return () => {
      cancelled = true;
    };
  });
</script>

<div class="grid h-full min-h-0 grid-cols-[minmax(0,1fr)_300px] gap-3 max-[940px]:grid-cols-1">
  <Card class="overflow-hidden">
    <div class="flex h-12 shrink-0 items-center gap-2 px-3.5">
      <h2 class="font-display text-base font-semibold tracking-tight">{monthLabel}</h2>
      <div class="ml-auto flex items-center gap-1">
        <Button variant="outline" size="sm" onclick={goToday}>Today</Button>
        <Button variant="ghost" size="icon-sm" onclick={() => shiftMonth(-1)} aria-label="Previous month" title="Previous month">
          <Icon name="chevronLeft" size={16} />
        </Button>
        <Button variant="ghost" size="icon-sm" onclick={() => shiftMonth(1)} aria-label="Next month" title="Next month">
          <Icon name="chevronRight" size={16} />
        </Button>
      </div>
    </div>

    <div class="grid shrink-0 grid-cols-7 px-2.5 pb-1 text-[11px] font-medium text-muted-foreground">
      {#each WEEKDAYS as weekday (weekday)}
        <div class="px-1.5 py-1.5">{weekday}</div>
      {/each}
    </div>

    {#if error}
      <p class="p-6 text-center text-xs text-destructive" role="alert">{error}</p>
    {:else if loading}
      <p class="p-6 text-center text-xs text-muted-foreground">Loading…</p>
    {:else}
      <div class="grid min-h-0 flex-1 grid-cols-7 grid-rows-6 gap-1 overflow-hidden p-2.5 pt-1">
        {#each cells as cell (cell.key)}
          <button
            type="button"
            class={cn(
              'flex min-h-0 cursor-pointer flex-col gap-1 overflow-hidden rounded-lg bg-background/40 p-1.5 text-left transition-colors outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring/50',
              !cell.inMonth && 'bg-transparent text-muted-foreground/50',
              cell.key === selectedKey && 'bg-accent ring-1 ring-primary/40 ring-inset'
            )}
            onclick={() => (selectedKey = cell.key)}
            aria-label={cell.key}
            aria-pressed={cell.key === selectedKey}
          >
            <span
              class={cn(
                'flex size-6 shrink-0 items-center justify-center rounded-full text-xs',
                cell.isToday && 'bg-primary font-semibold text-primary-foreground'
              )}
            >
              {cell.day}
            </span>
            <span class="flex min-h-0 flex-col gap-0.5 overflow-hidden">
              {#each eventsFor(cell.key).slice(0, 3) as ev (ev.id)}
                <span class="flex items-center gap-1 text-[10px] leading-tight text-foreground/85">
                  <span class="size-1.5 shrink-0 rounded-full" style:background={calendarColor(ev.calendarId)}></span>
                  <span class="truncate">{ev.summary}</span>
                </span>
              {/each}
              {#if eventsFor(cell.key).length > 3}
                <span class="text-[10px] text-muted-foreground">+{eventsFor(cell.key).length - 3} more</span>
              {/if}
            </span>
          </button>
        {/each}
      </div>
    {/if}
  </Card>

  <Card class="overflow-hidden max-[940px]:hidden">
    <div class="shrink-0 px-4 py-3 pb-2">
      <h3 class="font-display text-base font-semibold">{selectedDateLabel}</h3>
      <p class="mt-0.5 text-xs text-muted-foreground">
        {selectedDayEvents.length === 0
          ? 'Nothing scheduled'
          : `${selectedDayEvents.length} ${selectedDayEvents.length === 1 ? 'event' : 'events'}`}
      </p>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto p-2">
      {#if selectedDayEvents.length === 0}
        <p class="px-2 py-6 text-center text-xs leading-relaxed text-muted-foreground">
          Pick another day to see its schedule.
        </p>
      {:else}
        {#each selectedDayEvents as ev (ev.id)}
          <div class="mb-2 rounded-lg bg-background/40 p-3 last:mb-0">
            <div class="flex items-start gap-2">
              <span class="mt-1.5 size-2 shrink-0 rounded-full" style:background={calendarColor(ev.calendarId)}></span>
              <div class="min-w-0">
                <p class="text-[13px] leading-snug font-medium">{ev.summary}</p>
                <p class="mt-0.5 text-xs text-muted-foreground">
                  {eventTime(ev)}{#if ev.location} · {ev.location}{/if}
                </p>
              </div>
            </div>
          </div>
        {/each}
      {/if}
    </div>

    <div class="shrink-0 px-3.5 py-2.5">
      <div class="flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
        {#each calendars as cal (cal.id)}
          <span class="inline-flex items-center gap-1.5">
            <span class="size-2 rounded-full" style:background={cal.color}></span>{cal.name}
          </span>
        {/each}
      </div>
    </div>
  </Card>
</div>
