<script lang="ts">
  import { onMount } from 'svelte';
  import { backend, onCalendarEvent, type CalendarSyncEvent } from './backend';
  import type {
    Account,
    CalendarEvent,
    CalendarEventInput,
    CalendarInfo,
    CalendarSource
  } from './types';
  import { sidemenu, type SideMenu } from './sidemenu.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Card from './components/ui/Card.svelte';
  import Input from './components/ui/Input.svelte';
  import Select from './components/ui/Select.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import Badge from './components/ui/Badge.svelte';

  interface Cell {
    key: string;
    day: number;
    inMonth: boolean;
    isToday: boolean;
  }

  interface Editor {
    id: number | null;
    uid: string | null;
    rrule: string | null;
    calendarId: number;
    title: string;
    date: string;
    start: string;
    end: string;
    allDay: boolean;
    location: string;
    description: string;
    reminder: string;
  }

  const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  const REMINDER_OPTIONS = [
    { value: 'none', label: 'None' },
    { value: '5', label: '5 minutes before' },
    { value: '10', label: '10 minutes before' },
    { value: '15', label: '15 minutes before' },
    { value: '30', label: '30 minutes before' },
    { value: '60', label: '60 minutes before' }
  ];

  let calendars = $state<CalendarInfo[]>([]);
  let sources = $state<CalendarSource[]>([]);
  let accounts = $state<Account[]>([]);
  let events = $state<CalendarEvent[]>([]);
  let hidden = $state<number[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);

  let editor = $state<Editor | null>(null);
  let editorError = $state<string | null>(null);
  let saving = $state(false);

  let addOpen = $state(false);
  let connectAccountId = $state('');
  let connectUrl = $state('');
  let connectUser = $state('');
  let connectPassword = $state('');
  let connecting = $state(false);
  let connectError = $state<string | null>(null);
  let connectResult = $state<string | null>(null);
  let confirmSourceId = $state<number | null>(null);

  const initial = new Date();
  let cursor = $state({ year: initial.getFullYear(), month: initial.getMonth() });
  let selectedKey = $state(dayKey(initial));

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function pad(n: number): string {
    return n < 10 ? `0${n}` : String(n);
  }

  function dayKey(d: Date): string {
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }

  function dayStart(key: string): number {
    const [y, m, d] = key.split('-').map(Number);
    return Math.floor(new Date(y, m - 1, d).getTime() / 1000);
  }

  function timeValue(sec: number): string {
    const d = new Date(sec * 1000);
    return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function clockToSeconds(value: string): number {
    const [h, m] = value.split(':').map(Number);
    return (h || 0) * 3600 + (m || 0) * 60;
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

  /** One window covering the visible month grid and the selected day, in unix seconds. */
  const windowRange = $derived.by(() => {
    const { year, month } = cursor;
    const offset = (new Date(year, month, 1).getDay() + 6) % 7;
    const gridStart = new Date(year, month, 1 - offset).getTime();
    const gridEnd = new Date(year, month, 1 - offset + 42).getTime();
    const parts = selectedKey.split('-').map(Number);
    let start = gridStart;
    let end = gridEnd;
    if (parts.length === 3 && parts.every((n) => Number.isFinite(n))) {
      const dayStartMs = new Date(parts[0], parts[1] - 1, parts[2]).getTime();
      const dayEndMs = new Date(parts[0], parts[1] - 1, parts[2] + 1).getTime();
      start = Math.min(start, dayStartMs);
      end = Math.max(end, dayEndMs);
    }
    return { start: Math.floor(start / 1000), end: Math.floor(end / 1000) };
  });

  const visibleEvents = $derived(events.filter((ev) => !hidden.includes(ev.calendarId)));

  const eventsByDay = $derived.by(() => {
    const map = new Map<string, CalendarEvent[]>();
    for (const ev of visibleEvents) {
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

  const calendarOptions = $derived(
    calendars.map((cal) => ({ value: String(cal.id), label: cal.name }))
  );

  const accountOptions = $derived(
    accounts.map((account) => ({
      value: String(account.id),
      label: account.displayName || account.email
    }))
  );

  function calendarColor(id: number): string {
    return (
      calendars.find((c) => c.id === id)?.color ??
      sources.find((s) => s.id === id)?.color ??
      '#71717a'
    );
  }

  function eventsFor(key: string): CalendarEvent[] {
    return eventsByDay.get(key) ?? [];
  }

  function eventTime(ev: CalendarEvent): string {
    if (ev.allDay) return 'All day';
    const start = new Date(ev.startsAt * 1000);
    const end = new Date(ev.endsAt * 1000);
    const opts: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };
    return `${start.toLocaleTimeString([], opts)} – ${end.toLocaleTimeString([], opts)}`;
  }

  function reminderLabel(minutes: number): string {
    return minutes === 1 ? '1 min before' : `${minutes} min before`;
  }

  function startingSoon(ev: CalendarEvent): boolean {
    if (ev.allDay) return false;
    const now = Math.floor(Date.now() / 1000);
    return ev.startsAt <= now + 3600 && ev.endsAt > now;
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

  let loadToken = 0;

  async function loadEvents(start: number, end: number) {
    const token = ++loadToken;
    try {
      const list = await backend.eventsBetween(start, end);
      if (token !== loadToken) return;
      events = list;
      error = null;
    } catch (err) {
      if (token !== loadToken) return;
      error = errorText(err);
    } finally {
      if (token === loadToken) loading = false;
    }
  }

  async function loadLists() {
    const [cals, srcs, accts] = await Promise.all([
      backend.listCalendars(),
      backend.listCalendarSources(),
      backend.listAccounts()
    ]);
    calendars = cals;
    sources = srcs;
    accounts = accts;
  }

  async function reload() {
    try {
      await loadLists();
    } catch (err) {
      error = errorText(err);
    }
    await loadEvents(windowRange.start, windowRange.end);
  }

  function selectDay(key: string) {
    selectedKey = key;
    openNewEvent(key);
  }

  function openNewEvent(key: string) {
    selectedKey = key;
    editor = {
      id: null,
      uid: null,
      rrule: null,
      calendarId: calendars[0]?.id ?? 0,
      title: '',
      date: key,
      start: '09:00',
      end: '10:00',
      allDay: false,
      location: '',
      description: '',
      reminder: 'none'
    };
    editorError = null;
    addOpen = false;
  }

  function openEvent(ev: CalendarEvent) {
    const date = dayKey(new Date(ev.startsAt * 1000));
    selectedKey = date;
    editor = {
      id: ev.id,
      uid: ev.uid,
      rrule: ev.rrule,
      calendarId: ev.calendarId,
      title: ev.summary,
      date,
      start: timeValue(ev.startsAt),
      end: timeValue(ev.endsAt),
      allDay: ev.allDay,
      location: ev.location ?? '',
      description: ev.description ?? '',
      reminder: ev.reminderMinutes === null ? 'none' : String(ev.reminderMinutes)
    };
    editorError = null;
    addOpen = false;
  }

  function closeEditor() {
    editor = null;
    editorError = null;
  }

  async function saveEvent() {
    if (!editor || saving) return;
    const title = editor.title.trim();
    if (!title) {
      editorError = 'Add a title.';
      return;
    }
    if (!editor.date) {
      editorError = 'Pick a date.';
      return;
    }
    if (editor.calendarId === 0) {
      editorError = 'Add a calendar first.';
      return;
    }
    const day = dayStart(editor.date);
    const startsAt = editor.allDay ? day : day + clockToSeconds(editor.start);
    const endsAt = editor.allDay ? day + 86400 : day + clockToSeconds(editor.end);
    if (endsAt <= startsAt) {
      editorError = 'The end time must be after the start time.';
      return;
    }
    const input: CalendarEventInput = {
      id: editor.id,
      calendarId: editor.calendarId,
      uid: editor.uid,
      summary: title,
      location: editor.location.trim() || null,
      description: editor.description.trim() || null,
      startsAt,
      endsAt,
      allDay: editor.allDay,
      rrule: editor.rrule,
      reminderMinutes: editor.reminder === 'none' ? null : Number(editor.reminder)
    };
    saving = true;
    editorError = null;
    actionError = null;
    try {
      await backend.saveEvent(input);
      closeEditor();
      await reload();
    } catch (err) {
      editorError = errorText(err);
    } finally {
      saving = false;
    }
  }

  async function removeEvent() {
    if (!editor || editor.id === null || saving) return;
    saving = true;
    editorError = null;
    actionError = null;
    try {
      await backend.deleteEvent(editor.id);
      closeEditor();
      await reload();
    } catch (err) {
      editorError = errorText(err);
    } finally {
      saving = false;
    }
  }

  function toggleCalendar(id: number) {
    hidden = hidden.includes(id) ? hidden.filter((x) => x !== id) : [...hidden, id];
  }

  function isHidden(id: number): boolean {
    return hidden.includes(id);
  }

  async function submitConnect() {
    if (connecting) return;
    const accountId = Number(connectAccountId);
    if (!accountId) {
      connectError = 'Choose an account.';
      return;
    }
    if (!connectUrl.trim()) {
      connectError = 'Enter the CalDAV address.';
      return;
    }
    if (!connectPassword) {
      connectError = 'Enter the password or app password.';
      return;
    }
    connecting = true;
    connectError = null;
    connectResult = null;
    actionError = null;
    try {
      await backend.connectCalendar({
        accountId,
        url: connectUrl.trim(),
        username: connectUser.trim() || null,
        password: connectPassword
      });
    } catch (err) {
      connectError = errorText(err);
      connecting = false;
    }
  }

  async function disconnectCalendar(accountId: number | null) {
    if (accountId === null) return;
    confirmSourceId = null;
    actionError = null;
    try {
      await backend.disconnectCalendar(accountId);
      await reload();
    } catch (err) {
      actionError = errorText(err);
    }
  }

  function handleCalendarEvent(event: CalendarSyncEvent) {
    if (event.error) {
      if (connecting) {
        connectError = event.error;
        connecting = false;
      } else {
        actionError = event.error;
      }
      return;
    }
    if (connecting) {
      connecting = false;
      connectResult = `Connected ${event.calendars} ${
        event.calendars === 1 ? 'calendar' : 'calendars'
      } and synced ${event.events} ${event.events === 1 ? 'event' : 'events'}.`;
      addOpen = false;
      connectUrl = '';
      connectUser = '';
      connectPassword = '';
    }
    void reload();
  }

  $effect(() => {
    const { start, end } = windowRange;
    void loadEvents(start, end);
  });

  $effect(() => {
    const menu: SideMenu = {
      title: selectedDateLabel || 'Agenda',
      sections: [
        {
          label: 'Agenda',
          items: selectedDayEvents.map((ev) => ({
            id: `event-${ev.id}`,
            label: ev.summary,
            dot: calendarColor(ev.calendarId)
          }))
        },
        {
          label: 'Calendars',
          items: sources.map((source) => ({
            id: `source-${source.id}`,
            label: source.name,
            dot: source.color,
            disabled: true
          }))
        }
      ],
      footer: { label: 'Today' },
      onselect: (id) => {
        const ev = selectedDayEvents.find((item) => `event-${item.id}` === id);
        if (ev) openEvent(ev);
      },
      onfooter: goToday
    };
    sidemenu.current = menu;
    return () => {
      if (sidemenu.current === menu) sidemenu.current = null;
    };
  });

  onMount(() => {
    let cancelled = false;
    let unsubscribe: (() => void) | null = null;
    void (async () => {
      unsubscribe = await onCalendarEvent(handleCalendarEvent);
      if (cancelled) {
        unsubscribe();
        return;
      }
      try {
        await loadLists();
      } catch (err) {
        if (!cancelled) error = errorText(err);
      }
    })();
    return () => {
      cancelled = true;
      unsubscribe?.();
    };
  });
</script>

<div class="h-full">
  <Card class="h-full overflow-hidden">
    <div class="flex h-12 shrink-0 items-center gap-2 border-b border-border/50 px-3.5">
      <h2 class="font-display text-base font-semibold tracking-tight">{monthLabel}</h2>
      <span class="hidden truncate text-xs text-muted-foreground sm:inline">{selectedDateLabel}</span>
      <div class="ml-auto flex items-center gap-1">
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => void reload()}
          aria-label="Refresh"
          title="Refresh"
        >
          <Icon name="refresh" size={15} />
        </Button>
        <Button variant="outline" size="sm" onclick={goToday}>Today</Button>
        <Button variant="ghost" size="icon-sm" onclick={() => shiftMonth(-1)} aria-label="Previous month" title="Previous month">
          <Icon name="chevronLeft" size={16} />
        </Button>
        <Button variant="ghost" size="icon-sm" onclick={() => shiftMonth(1)} aria-label="Next month" title="Next month">
          <Icon name="chevronRight" size={16} />
        </Button>
      </div>
    </div>

    <div class="flex min-h-0 flex-1">
      <div class="flex min-w-0 flex-1 flex-col">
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
              <div
                role="button"
                tabindex="0"
                class={cn(
                  'flex min-h-0 cursor-pointer flex-col gap-1 overflow-hidden rounded-lg p-1.5 text-left transition-colors outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring/50',
                  !cell.inMonth && 'text-muted-foreground/50',
                  cell.key === selectedKey && 'bg-accent ring-1 ring-primary/40 ring-inset'
                )}
                onclick={() => selectDay(cell.key)}
                onkeydown={(event) => {
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault();
                    selectDay(cell.key);
                  }
                }}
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
                    <button
                      type="button"
                      class="flex w-full cursor-pointer items-center gap-1 rounded text-left text-[10px] leading-tight text-foreground/85 hover:bg-accent/70"
                      onclick={(event) => {
                        event.stopPropagation();
                        openEvent(ev);
                      }}
                      title={ev.summary}
                    >
                      <span class="size-1.5 shrink-0 rounded-full" style:background={calendarColor(ev.calendarId)}></span>
                      <span class="truncate">{ev.summary}</span>
                    </button>
                  {/each}
                  {#if eventsFor(cell.key).length > 3}
                    <span class="text-[10px] text-muted-foreground">+{eventsFor(cell.key).length - 3} more</span>
                  {/if}
                </span>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <aside class="flex w-80 shrink-0 flex-col overflow-hidden border-l border-border/50">
        <div class="scroll-area min-h-0 flex-1 divide-y divide-border/50">
          {#if actionError}
            <p class="px-3.5 py-2.5 text-[11px] leading-relaxed text-destructive" role="alert">
              {actionError}
            </p>
          {/if}

          {#if editor}
            <div class="px-3.5 py-3">
              <h3 class="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
                {editor.id === null ? 'New event' : 'Edit event'}
              </h3>
              <div class="mt-2 space-y-2">
                <Input
                  value={editor.title}
                  oninput={(event) => {
                    if (editor) editor.title = event.currentTarget.value;
                  }}
                  placeholder="Title"
                  aria-label="Event title"
                />
                <Select
                  value={String(editor.calendarId)}
                  options={calendarOptions}
                  onchange={(value) => {
                    if (editor) editor.calendarId = Number(value);
                  }}
                  ariaLabel="Calendar"
                  label="Calendar"
                />
                <Input
                  type="date"
                  value={editor.date}
                  oninput={(event) => {
                    if (editor) editor.date = event.currentTarget.value;
                  }}
                  aria-label="Date"
                />
                {#if !editor.allDay}
                  <div class="grid grid-cols-2 gap-2">
                    <Input
                      type="time"
                      value={editor.start}
                      oninput={(event) => {
                        if (editor) editor.start = event.currentTarget.value;
                      }}
                      aria-label="Start time"
                    />
                    <Input
                      type="time"
                      value={editor.end}
                      oninput={(event) => {
                        if (editor) editor.end = event.currentTarget.value;
                      }}
                      aria-label="End time"
                    />
                  </div>
                {/if}
                <label class="flex cursor-pointer items-center gap-2 text-[12px]">
                  <input
                    type="checkbox"
                    class="size-3.5 accent-primary"
                    checked={editor.allDay}
                    onchange={(event) => {
                      if (editor) editor.allDay = event.currentTarget.checked;
                    }}
                  />
                  All day
                </label>
                <Input
                  value={editor.location}
                  oninput={(event) => {
                    if (editor) editor.location = event.currentTarget.value;
                  }}
                  placeholder="Location"
                  aria-label="Location"
                />
                <Textarea
                  value={editor.description}
                  oninput={(event) => {
                    if (editor) editor.description = event.currentTarget.value;
                  }}
                  placeholder="Description"
                  aria-label="Description"
                  class="min-h-16 text-xs"
                />
                <Select
                  value={editor.reminder}
                  options={REMINDER_OPTIONS}
                  onchange={(value) => {
                    if (editor) editor.reminder = value;
                  }}
                  ariaLabel="Reminder"
                  label="Reminder"
                />
                {#if calendars.length === 0}
                  <p class="text-[11px] leading-relaxed text-muted-foreground">
                    Add a calendar before saving an event.
                  </p>
                {/if}
                {#if editorError}
                  <p class="text-[11px] text-destructive" role="alert">{editorError}</p>
                {/if}
                <div class="flex items-center gap-2 pt-0.5">
                  <Button
                    size="sm"
                    onclick={() => void saveEvent()}
                    disabled={saving || calendars.length === 0}
                  >
                    {saving ? 'Saving…' : 'Save'}
                  </Button>
                  {#if editor.id !== null}
                    <Button
                      variant="ghost"
                      size="sm"
                      class="hover:text-destructive"
                      onclick={() => void removeEvent()}
                      disabled={saving}
                    >
                      Delete
                    </Button>
                  {/if}
                  <Button variant="ghost" size="sm" class="ml-auto" onclick={closeEditor}>
                    Cancel
                  </Button>
                </div>
              </div>
            </div>
          {:else}
            <div class="px-3.5 py-3">
              <div class="flex items-baseline gap-2">
                <h3 class="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
                  Agenda
                </h3>
                <span class="ml-auto truncate text-[11px] text-muted-foreground">{selectedDateLabel}</span>
              </div>
              {#if selectedDayEvents.length === 0}
                <p class="py-3 text-[11px] leading-relaxed text-muted-foreground">
                  Nothing scheduled. Pick a day to add an event.
                </p>
              {:else}
                <div class="mt-1.5 divide-y divide-border/50">
                  {#each selectedDayEvents as ev (ev.id)}
                    <button
                      type="button"
                      class="flex w-full cursor-pointer items-start gap-2 py-2 text-left"
                      onclick={() => openEvent(ev)}
                    >
                      <span class="mt-1.5 size-2 shrink-0 rounded-full" style:background={calendarColor(ev.calendarId)}></span>
                      <span class="min-w-0 flex-1">
                        <span class="block truncate text-[13px] font-medium">{ev.summary}</span>
                        <span class="block truncate text-[11px] text-muted-foreground">
                          {eventTime(ev)}{#if ev.location} · {ev.location}{/if}
                        </span>
                        {#if ev.reminderMinutes !== null}
                          <span class="block text-[11px] text-muted-foreground">
                            Reminder {reminderLabel(ev.reminderMinutes)}
                          </span>
                        {/if}
                      </span>
                      {#if startingSoon(ev)}
                        <Badge variant="accent">Starting soon</Badge>
                      {/if}
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}

          <div class="px-3.5 py-3">
            <div class="flex items-center gap-2">
              <h3 class="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
                Calendars
              </h3>
              <Button
                variant="ghost"
                size="sm"
                class="ml-auto"
                onclick={() => {
                  addOpen = !addOpen;
                  connectError = null;
                }}
                aria-expanded={addOpen}
              >
                <Icon name="plus" size={13} /> Add calendar
              </Button>
            </div>

            {#if connectResult}
              <p class="mt-2 text-[11px] leading-relaxed text-primary">{connectResult}</p>
            {/if}

            {#if addOpen}
              <div class="mt-2 space-y-2 border-t border-border/50 pt-2.5">
                {#if accounts.length === 0}
                  <p class="text-[11px] leading-relaxed text-muted-foreground">
                    No accounts yet. Add one in Settings, then connect its CalDAV address here.
                  </p>
                {:else}
                  <Select
                    value={connectAccountId}
                    options={accountOptions}
                    onchange={(value) => (connectAccountId = value)}
                    ariaLabel="Account"
                    label="Account"
                  />
                {/if}
                <Input
                  value={connectUrl}
                  oninput={(event) => (connectUrl = event.currentTarget.value)}
                  placeholder="https://caldav.fastmail.com"
                  aria-label="CalDAV address"
                />
                <Input
                  value={connectUser}
                  oninput={(event) => (connectUser = event.currentTarget.value)}
                  placeholder="account address"
                  aria-label="Username"
                />
                <Input
                  type="password"
                  value={connectPassword}
                  oninput={(event) => (connectPassword = event.currentTarget.value)}
                  placeholder="Password"
                  aria-label="Password"
                />
                <p class="text-[11px] leading-relaxed text-muted-foreground">
                  The password is stored in the OS keyring. Collections and cached events stay on this
                  device.
                </p>
                {#if connectError}
                  <p class="text-[11px] text-destructive" role="alert">{connectError}</p>
                {:else if connecting}
                  <p class="text-[11px] text-muted-foreground">Connecting and reading collections…</p>
                {/if}
                <div class="flex items-center gap-2">
                  <Button
                    size="sm"
                    onclick={() => void submitConnect()}
                    disabled={connecting || accounts.length === 0}
                  >
                    {connecting ? 'Connecting…' : 'Connect'}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    onclick={() => {
                      addOpen = false;
                      connectError = null;
                    }}
                  >
                    Cancel
                  </Button>
                </div>
              </div>
            {/if}

            <div class="mt-2 divide-y divide-border/50">
              {#if sources.length === 0}
                <p class="py-3 text-[11px] leading-relaxed text-muted-foreground">
                  No calendars yet. Connect a CalDAV address above, or review the provider catalogue in
                  Settings.
                </p>
              {:else}
                {#each sources as source (source.id)}
                  <div class="flex items-center gap-2 py-2">
                    <span class="size-2.5 shrink-0 rounded-full" style:background={source.color}></span>
                    <button
                      type="button"
                      class="min-w-0 flex-1 cursor-pointer text-left"
                      onclick={() => toggleCalendar(source.id)}
                      aria-pressed={!isHidden(source.id)}
                      aria-label={`${isHidden(source.id) ? 'Show' : 'Hide'} ${source.name} events`}
                      title={isHidden(source.id) ? 'Show events' : 'Hide events'}
                    >
                      <span
                        class={cn(
                          'block truncate text-[13px]',
                          isHidden(source.id) && 'text-muted-foreground line-through'
                        )}
                      >
                        {source.name}
                      </span>
                      {#if source.url}
                        <span class="block truncate text-[11px] text-muted-foreground">{source.url}</span>
                      {/if}
                    </button>
                    {#if source.accountId !== null}
                      {#if confirmSourceId === source.id}
                        <Button
                          variant="destructive"
                          size="sm"
                          onclick={() => void disconnectCalendar(source.accountId)}
                        >
                          Confirm
                        </Button>
                        <Button variant="ghost" size="sm" onclick={() => (confirmSourceId = null)}>
                          Cancel
                        </Button>
                      {:else}
                        <Button
                          variant="ghost"
                          size="sm"
                          class="hover:text-destructive"
                          onclick={() => (confirmSourceId = source.id)}
                        >
                          Disconnect
                        </Button>
                      {/if}
                    {/if}
                  </div>
                  {#if confirmSourceId === source.id}
                    <p class="pb-2 text-[11px] leading-relaxed text-muted-foreground">
                      Disconnecting drops this account's CalDAV calendars and their cached events. Mail
                      is unaffected.
                    </p>
                  {/if}
                {/each}
              {/if}
            </div>
          </div>
        </div>
      </aside>
    </div>
  </Card>
</div>
