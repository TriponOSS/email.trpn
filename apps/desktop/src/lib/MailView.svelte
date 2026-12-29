<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import {
    backend,
    browserPreview,
    onAttachmentEvent,
    onBackfillEvent,
    onCalendarEvent,
    onOutboxEvent,
    onSendEvent,
    onSyncEvent
  } from './backend';
  import { session } from './session';
  import type {
    Account,
    CalendarInfo,
    Folder,
    FolderRole,
    MailSort,
    MessageBody,
    MessageSummary,
    SavedSearch,
    Tag
  } from './types';
  import { avatarTint, formatFullDate, formatTime, initials } from './format';
  import { sidemenu, type SideMenu, type SideMenuItem } from './sidemenu.svelte';
  import { t } from './i18n.svelte';
  import { cn } from './cn';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Textarea from './components/ui/Textarea.svelte';
  import Select from './components/ui/Select.svelte';
  import Card from './components/ui/Card.svelte';

  interface Props {
    accounts: Account[];
    activeAccountId: number | null;
    /** Search handed over by the command palette; consumed once applied. */
    searchTerm?: string | null;
    onaccountchange: (id: number) => void;
    onaddaccount: () => void;
    onsearchconsumed?: () => void;
  }

  let {
    accounts,
    activeAccountId,
    searchTerm = null,
    onaccountchange,
    onaddaccount,
    onsearchconsumed
  }: Props = $props();

  let scope = $state<'all' | number>('all');
  let folders = $state<Folder[]>([]);
  let foldersFor = $state<number | null>(null);
  let activeFolderId = $state<number | null>(null);
  let sort = $state<MailSort>('date');
  let messages = $state<MessageSummary[]>([]);
  let loadedKey = $state('');
  let selectedId = $state<number | null>(null);
  let selected = $state<MessageBody | null>(null);
  let query = $state('');
  let savedSearches = $state<SavedSearch[]>([]);
  let saveName = $state<string | null>(null);
  let saveError = $state<string | null>(null);
  let tags = $state<Tag[]>([]);
  let rowTags = $state<Record<number, Tag[]>>({});
  let selectedTags = $state<Tag[]>([]);
  let tagMenuOpen = $state(false);
  let tagFilter = $state<Tag | null>(null);
  let folderDraft = $state<{
    mode: 'create' | 'rename' | 'delete';
    id: number | null;
    name: string;
  } | null>(null);
  let folderError = $state<string | null>(null);
  let folderBusy = $state(false);

  async function loadTags() {
    if (browserPreview) return;
    try {
      tags = await backend.listTags();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function loadSelectedTags() {
    const current = selected;
    if (!current || browserPreview) {
      selectedTags = [];
      return;
    }
    try {
      selectedTags = await backend.messageTags(current.id);
    } catch {
      selectedTags = [];
    }
  }

  async function toggleTag(tag: Tag, on: boolean) {
    const current = selected;
    if (!current) return;
    try {
      await backend.setMessageTag(current.id, tag.id, on);
      selectedTags = on
        ? [...selectedTags.filter((entry) => entry.id !== tag.id), tag]
        : selectedTags.filter((entry) => entry.id !== tag.id);
      rowTags = { ...rowTags, [current.id]: selectedTags };
      if (tagFilter && tagFilter.id === tag.id && !on) {
        await filterByTag(tag);
      }
    } catch (err) {
      error = errorText(err);
    }
  }

  async function filterByTag(tag: Tag) {
    tagFilter = tag;
    selectedId = null;
    selected = null;
    selectedTags = [];
    searching = false;
    query = '';
    try {
      messages = await backend.messagesWithTag(tag.id);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function submitFolderDraft() {
    const draft = folderDraft;
    if (!draft || folderBusy) return;
    folderBusy = true;
    folderError = null;
    try {
      if (draft.mode === 'create') {
        const accountId = scope === 'all' ? accounts[0]?.id : scope;
        if (accountId == null) {
          folderError = 'Add an account before creating folders.';
          return;
        }
        await backend.createFolder(accountId, draft.name);
      } else if (draft.mode === 'rename' && draft.id !== null) {
        await backend.renameFolder(draft.id, draft.name);
      } else if (draft.mode === 'delete' && draft.id !== null) {
        await backend.deleteFolder(draft.id);
        if (activeFolderId === draft.id) activeFolderId = null;
      }
      folderDraft = null;
      await refreshFolders();
    } catch (err) {
      folderError = errorText(err);
    } finally {
      folderBusy = false;
    }
  }

  // Tag dots for the rows currently on screen, in one call.
  $effect(() => {
    const ids = shown.map((message) => message.id);
    if (ids.length === 0 || browserPreview) {
      rowTags = {};
      return;
    }
    void (async () => {
      try {
        const decorated = await backend.tagsForMessages(ids);
        const next: Record<number, Tag[]> = {};
        for (const entry of decorated) next[entry.messageId] = entry.tags;
        rowTags = next;
      } catch {
        // Decoration only; a failure here must not disturb the list.
      }
    })();
  });
  // Keep the tag menu in step with the message it acts on.
  $effect(() => {
    if (selectedId === null) {
      selectedTags = [];
      tagMenuOpen = false;
      return;
    }
    void loadSelectedTags();
  });

  let searchHits = $state<MessageSummary[]>([]);
  let searching = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let lastAccountId: number | null = null;
  let primed = $state(false);
  let syncing = $state(false);
  let syncStatus = $state<string | null>(null);
  let syncError = $state(false);
  let queued = $state(0);
  let flushingQueued = $state(false);
  let outboxError = $state<string | null>(null);
  let attachmentStatus = $state<Record<number, { text: string; error: boolean }>>({});
  let conversation = $state<{
    threadId: number;
    items: ConversationItem[];
    expanded: number[];
  } | null>(null);
  let conversationLoading = $state(false);
  let calendars = $state<CalendarInfo[]>([]);
  let inviteRaw = $state<string | null>(null);
  let inviteCalendarId = $state<number | null>(null);
  let inviteResult = $state<{ text: string; error: boolean } | null>(null);
  let addingInvite = $state(false);

  interface ConversationItem {
    summary: MessageSummary;
    body: MessageBody | null;
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  const scopeAccount = $derived(
    typeof scope === 'number' ? (accounts.find((a) => a.id === scope) ?? null) : null
  );
  const activeFolder = $derived(folders.find((f) => f.id === activeFolderId) ?? null);
  const shown = $derived(searching ? searchHits : messages);
  const streamTitle = $derived(
    scope === 'all'
      ? 'All inboxes'
      : `${scopeAccount?.displayName || scopeAccount?.email || 'Account'}${activeFolder ? ` · ${activeFolder.name}` : ' · All mail'}`
  );
  const threadCounts = $derived.by(() => {
    const counts = new Map<number, number>();
    for (const message of messages) {
      if (message.threadId === null) continue;
      counts.set(message.threadId, (counts.get(message.threadId) ?? 0) + 1);
    }
    return counts;
  });
  const conversationSubject = $derived(
    conversation && conversation.items.length > 0
      ? conversation.items[conversation.items.length - 1].summary.subject
      : ''
  );
  const inviteSummary = $derived.by(() => {
    if (!inviteRaw) return null;
    const match = inviteRaw.match(/^SUMMARY(?:;[^:]*)*:(.*)$/im);
    const value = match?.[1]?.trim();
    return value
      ? value.replace(/\\n/gi, ' ').replace(/\\,/g, ',').replace(/\\;/g, ';').replace(/\\\\/g, '\\')
      : null;
  });

  function errorText(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function textParagraphs(bodyText: string | null): string[] {
    return (bodyText ?? '').split(/\n{2,}/).filter((p) => p.trim().length > 0);
  }

  function attachmentSize(bytes: number): string {
    if (bytes < 1000) return `${bytes} B`;
    if (bytes < 1000 * 1000) return `${(bytes / 1000).toFixed(1)} kB`;
    if (bytes < 1000 * 1000 * 1000) return `${(bytes / 1000000).toFixed(1)} MB`;
    return `${(bytes / 1000000000).toFixed(1)} GB`;
  }

  function threadCount(summary: MessageSummary): number {
    return summary.threadId === null ? 0 : (threadCounts.get(summary.threadId) ?? 0);
  }

  function closeReader() {
    selectedId = null;
    selected = null;
    conversation = null;
    conversationLoading = false;
    inviteRaw = null;
    inviteResult = null;
    inviteCalendarId = null;
  }

  let composer = $state<{
    open: boolean;
    id: number | null;
    accountId: number | null;
    to: string;
    cc: string;
    subject: string;
    body: string;
    saving: boolean;
    sending: boolean;
    error: string | null;
    minimized: boolean;
  }>({
    open: false,
    id: null,
    accountId: null,
    to: '',
    cc: '',
    subject: '',
    body: '',
    saving: false,
    sending: false,
    error: null,
    minimized: false
  });

  const defaultAccountId = $derived(
    typeof scope === 'number' ? scope : (accounts[0]?.id ?? null)
  );
  let recipientsOpen = $state(false);

  const selectedIsDraft = $derived(
    selected !== null && folders.some((f) => f.id === selected?.folderId && f.role === 'drafts')
  );
  const inTrash = $derived(
    selected !== null && folders.some((f) => f.id === selected?.folderId && f.role === 'trash')
  );
  const inSpam = $derived(
    selected !== null && folders.some((f) => f.id === selected?.folderId && f.role === 'spam')
  );
  const recipientsLine = $derived.by(() => {
    if (!selected) return '';
    const list = selected.to.length > 0 ? selected.to : [selected.fromEmail ?? ''];
    return list.filter(Boolean).join(', ');
  });

  function ownEmailFor(accountId: number): string | null {
    return accounts.find((a) => a.id === accountId)?.email ?? null;
  }

  function openComposer(prefill: {
    accountId: number | null;
    to: string;
    cc?: string;
    subject: string;
    body: string;
    id?: number | null;
  }) {
    composer = {
      open: true,
      id: prefill.id ?? null,
      accountId: prefill.accountId,
      to: prefill.to,
      cc: prefill.cc ?? '',
      subject: prefill.subject,
      body: prefill.body,
      saving: false,
      sending: false,
      error: null,
      minimized: false
    };
  }

  function composeNew() {
    openComposer({ accountId: defaultAccountId, to: '', subject: '', body: '' });
  }

  function quotedBody(message: MessageBody): string {
    const lines = (message.bodyText ?? '')
      .split('\n')
      .map((line) => `> ${line}`)
      .join('\n');
    const who = message.fromName ?? message.fromEmail ?? 'someone';
    return `\n\nOn ${formatFullDate(message.date)}, ${who} wrote:\n${lines}`;
  }

  function reply(all: boolean) {
    const current = selected;
    if (!current) return;
    const addresses = all
      ? [current.fromEmail, ...current.to, ...current.cc]
      : [current.fromEmail];
    const mine = ownEmailFor(current.accountId);
    const recipients = addresses.filter(
      (address): address is string => !!address && address !== mine
    );
    openComposer({
      accountId: current.accountId,
      to: recipients.join(', '),
      subject: current.subject.toLowerCase().startsWith('re:')
        ? current.subject
        : `Re: ${current.subject}`,
      body: quotedBody(current)
    });
  }

  function forward() {
    const current = selected;
    if (!current) return;
    openComposer({
      accountId: current.accountId,
      to: '',
      subject: current.subject.toLowerCase().startsWith('fwd:')
        ? current.subject
        : `Fwd: ${current.subject}`,
      body: quotedBody(current)
    });
  }

  function editDraft() {
    const current = selected;
    if (!current) return;
    openComposer({
      id: current.id,
      accountId: current.accountId,
      to: current.to.join(', '),
      cc: current.cc.join(', '),
      subject: current.subject,
      body: current.bodyText ?? ''
    });
  }

  function addressList(value: string): string[] {
    return value
      .split(/[,;\n]/)
      .map((part) => part.trim())
      .filter(Boolean);
  }

  async function sendNow() {
    const accountId = composer.accountId ?? defaultAccountId;
    if (accountId === null) {
      composer.error = 'Add an account first.';
      return;
    }
    composer.sending = true;
    composer.error = null;
    try {
      await backend.startSend({
        accountId,
        draftId: composer.id,
        to: addressList(composer.to),
        cc: addressList(composer.cc),
        subject: composer.subject.trim(),
        body: composer.body
      });
    } catch (err) {
      composer.sending = false;
      composer.error = errorText(err);
    }
  }

  async function reloadStream() {
    await refreshFolders();
    loadedKey = '';
    await loadStream(scope, activeFolderId, sort);
  }

  async function saveDraft() {
    const accountId = composer.accountId ?? defaultAccountId;
    if (accountId === null) {
      composer.error = 'Add an account first.';
      return;
    }
    composer.saving = true;
    composer.error = null;
    try {
      await backend.saveDraft({
        id: composer.id,
        accountId,
        to: addressList(composer.to),
        cc: addressList(composer.cc),
        subject: composer.subject.trim(),
        body: composer.body
      });
      composer.open = false;
      await reloadStream();
    } catch (err) {
      composer.error = errorText(err);
    } finally {
      composer.saving = false;
    }
  }

  async function discardDraft() {
    const id = composer.id;
    composer.open = false;
    if (id === null) return;
    try {
      await backend.deleteMessage(id);
      if (selectedId === id) closeReader();
      await reloadStream();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function deleteSelected() {
    const current = selected;
    if (!current) return;
    try {
      await backend.deleteMessage(current.id);
      closeReader();
      await reloadStream();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function moveSelected(role: FolderRole) {
    const current = selected;
    if (!current) return;
    try {
      await backend.moveMessage(current.id, role);
      closeReader();
      await reloadStream();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function trashSelected() {
    if (inTrash) {
      await deleteSelected();
      return;
    }
    await moveSelected('trash');
  }

  let loadingOlder = $state(false);
  let olderError = $state<string | null>(null);
  let olderDone = $state(false);

  /// Ask the backend for the next batch of older mail in the folder on screen.
  async function loadOlder() {
    if (typeof scope !== 'number') {
      olderError = 'Open one account to fetch its older mail.';
      return;
    }
    const folder = activeFolderId ?? folders.find((entry) => entry.role === 'inbox')?.id ?? null;
    if (folder === null) {
      olderError = 'Open a folder to fetch its older mail.';
      return;
    }
    olderError = null;
    loadingOlder = true;
    try {
      await backend.startBackfill(folder);
    } catch (err) {
      loadingOlder = false;
      olderError = errorText(err);
    }
  }

  const accountOptions = $derived([
    { value: 'all', label: 'All accounts' },
    ...accounts.map((account) => ({
      value: String(account.id),
      label: account.displayName || account.email
    }))
  ]);

  /// Narrow the stream to one account, or widen it to every account.
  function selectAccount(value: string) {
    tagFilter = null;
    activeFolderId = null;
    if (value === 'all') {
      scope = 'all';
      return;
    }
    const accountId = Number(value);
    scope = accountId;
    onaccountchange(accountId);
  }

  const inboxOptions = $derived([
    {
      value: 'all',
      label: scope === 'all' ? 'Inbox + Archive' : 'All mail'
    },
    ...folders.map((folder) => ({
      value: String(folder.id),
      label: folder.unread > 0 ? `${folder.name} (${folder.unread})` : folder.name
    }))
  ]);

  const sortOptions = [
    { value: 'date', label: 'Newest' },
    { value: 'sender', label: 'Sender' },
    { value: 'account', label: 'Account' }
  ];

  async function syncNow() {
    if (syncing) return;
    syncing = true;
    syncStatus = null;
    syncError = false;
    try {
      const queued = await backend.startSync(typeof scope === 'number' ? scope : null);
      if (queued.length === 0) {
        syncing = false;
        syncError = true;
        syncStatus = 'No accounts to sync yet.';
      }
    } catch (err) {
      syncing = false;
      syncError = true;
      syncStatus = errorText(err);
    }
  }

  function selectInbox(value: string) {
    if (value === 'all') {
      activeFolderId = null;
      return;
    }
    const folderId = Number(value);
    if (!Number.isNaN(folderId)) activeFolderId = folderId;
  }

  async function loadStream(scopeValue: 'all' | number, folder: number | null, order: MailSort) {
    const key = `${scopeValue}|${folder ?? '-'}|${order}`;
    if (key === loadedKey) return;
    loadedKey = key;
    loading = true;
    error = null;
    closeReader();
    try {
      if (scopeValue === 'all') {
        if (foldersFor !== 0) {
          folders = await backend.unifiedFolders();
          foldersFor = 0;
        }
        const role = folders.find((f) => f.id === folder)?.role ?? null;
        messages = await backend.unifiedMessages(null, role ? [role] : null, order);
      } else {
        if (foldersFor !== scopeValue) {
          folders = await backend.listFolders(scopeValue);
          foldersFor = scopeValue;
        }
        messages =
          folder === null
            ? await backend.unifiedMessages(scopeValue, null, order)
            : await backend.listMessages(folder, order);
      }
    } catch (err) {
      error = errorText(err);
      loadedKey = '';
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void loadStream(scope, activeFolderId, sort);
  });

  // Each folder starts with its own answer about older mail.
  $effect(() => {
    void activeFolderId;
    loadingOlder = false;
    olderError = null;
    olderDone = false;
  });

  onMount(() => {
    void loadSavedSearches();
    void loadTags();
    if (browserPreview || session.syncedOnLaunch) return;
    session.syncedOnLaunch = true;
    void syncNow();
  });

  $effect(() => {
    let unlisten: (() => void) | undefined;
    let unlistenSend: (() => void) | undefined;
    let unlistenBackfill: (() => void) | undefined;
    void onSendEvent((event) => {
      composer.sending = false;
      if (event.error) {
        composer.error = event.error;
        return;
      }
      composer.open = false;
      syncError = false;
      syncStatus = 'Message sent.';
      loadedKey = '';
      void loadStream(scope, activeFolderId, sort);
      void refreshFolders();
    }).then((off) => {
      unlistenSend = off;
    });
    void onBackfillEvent((event) => {
      if (event.folderId !== activeFolderId) return;
      loadingOlder = false;
      if (event.error) {
        olderError = event.error;
        return;
      }
      olderDone = event.done;
      if (event.added > 0) {
        loadedKey = '';
        void loadStream(scope, activeFolderId, sort);
      }
    }).then((off) => {
      unlistenBackfill = off;
    });
    void onSyncEvent((event) => {
      syncing = false;
      if (event.error) {
        syncError = true;
        syncStatus = event.error;
        return;
      }
      syncError = false;
      const report = event.report;
      syncStatus = report
        ? `Synced ${report.fetched} new message${report.fetched === 1 ? '' : 's'} across ${report.folders} folder${report.folders === 1 ? '' : 's'}.`
        : 'Sync finished.';
      loadedKey = '';
      void loadStream(scope, activeFolderId, sort);
      void refreshFolders();
    }).then((off) => {
      unlisten = off;
    });
    return () => {
      unlisten?.();
      unlistenSend?.();
      unlistenBackfill?.();
    };
  });

  // Choosing an account in the sidebar narrows the stream; the first resolved account does
  // not, so the app opens on the combined inbox.
  $effect(() => {
    const id = activeAccountId;
    if (!primed) {
      if (id !== null) {
        primed = true;
        lastAccountId = id;
      }
      return;
    }
    if (id !== lastAccountId) {
      lastAccountId = id;
      if (id !== null) {
        scope = id;
        activeFolderId = null;
      }
    }
  });

  // Re-run the active search when the sort order changes.
  $effect(() => {
    const order = sort;
    const term = query.trim();
    if (!searching || !term) return;
    void (async () => {
      try {
        searchHits = await backend.searchMessages(term, order);
      } catch (err) {
        error = errorText(err);
      }
    })();
  });

  $effect(() => {
    const inboxes: SideMenuItem[] = [
      {
        id: 'all',
        label: 'All accounts',
        active: scope === 'all'
      },
      ...accounts.map((acc) => ({
        id: `account-${acc.id}`,
        label: acc.displayName || acc.email,
        active: scope === acc.id
      }))
    ];

    const folderSection = [
      {
        label: 'Folders',
        items: [
          {
            id: 'folder-all',
            label: scope === 'all' ? 'Inbox + Archive' : 'All mail',
            active: activeFolderId === null
          },
                ...folders.map((folder) => ({
                  id: `folder-${folder.id}`,
                  label: folder.name,
                  badge: folder.unread > 0 ? folder.unread : undefined,
                  active: folder.id === activeFolderId,
                  onrename:
                    folder.role === 'custom'
                      ? () =>
                          (folderDraft = {
                            mode: 'rename',
                            id: folder.id,
                            name: folder.name
                          })
                      : undefined,
                  onremove:
                    folder.role === 'custom'
                      ? () =>
                          (folderDraft = {
                            mode: 'delete',
                            id: folder.id,
                            name: folder.name
                          })
                      : undefined
                })),
          { id: 'new-folder', label: 'New folder', icon: 'plus' }
        ]
      }
    ];

    const tagItems: SideMenuItem[] = tags.map((tag) => ({
      id: `tag-${tag.id}`,
      label: tag.name,
      chip: tag.color,
      active: tagFilter?.id === tag.id
    }));

    const savedItems: SideMenuItem[] = savedSearches.map((entry) => ({
      id: `search-${entry.id}`,
      label: entry.name,
      icon: 'search',
      active: query.trim() === entry.query,
      onremove: () => void removeSavedSearch(entry.id)
    }));

    const menu: SideMenu = {
      title: streamTitle,
      sections: [
        { label: 'Inboxes', items: inboxes },
        ...folderSection,
        ...(tagItems.length > 0 ? [{ label: 'Tags', items: tagItems }] : []),
        ...(savedItems.length > 0 ? [{ label: 'Saved searches', items: savedItems }] : [])
      ],
      footer: { label: 'Add account' },
      onselect: (id) => {
        if (id === 'new-folder') {
          folderError = null;
          folderDraft = { mode: 'create', id: null, name: '' };
          return;
        }
        if (id.startsWith('tag-')) {
          const tag = tags.find((entry) => `tag-${entry.id}` === id);
          if (tag) void filterByTag(tag);
          return;
        }
        if (id.startsWith('search-')) {
          const entry = savedSearches.find((item) => `search-${item.id}` === id);
          if (entry) onSearchInput(entry.query);
          return;
        }
        if (id === 'all') {
          scope = 'all';
          activeFolderId = null;
          tagFilter = null;
          return;
        }
        if (id === 'folder-all') {
          activeFolderId = null;
          return;
        }
        if (id.startsWith('folder-')) {
          tagFilter = null;
          activeFolderId = Number(id.slice('folder-'.length));
          return;
        }
        if (id.startsWith('account-')) {
          const accountId = Number(id.slice('account-'.length));
          scope = accountId;
          activeFolderId = null;
          tagFilter = null;
          onaccountchange(accountId);
        }
      },
      onfooter: onaddaccount
    };
    sidemenu.current = menu;
    return () => {
      if (sidemenu.current === menu) sidemenu.current = null;
    };
  });

  async function refreshFolders() {
    if (scope === 'all') {
      folders = await backend.unifiedFolders();
      foldersFor = 0;
      return;
    }
    folders = await backend.listFolders(scope);
    foldersFor = scope;
  }

  async function selectMessage(summary: MessageSummary) {
    selectedId = summary.id;
    try {
      const body = await backend.getMessage(summary.id);
      selected = body;
      if (body && !body.isRead) {
        await backend.setRead(body.id, true);
        selected = { ...body, isRead: true };
        const patch = (m: MessageSummary) => (m.id === body.id ? { ...m, isRead: true } : m);
        messages = messages.map(patch);
        searchHits = searchHits.map(patch);
        void refreshFolders();
      }
      void loadInvite(summary.id);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function loadInvite(messageId: number) {
    inviteRaw = null;
    inviteResult = null;
    inviteCalendarId = calendars[0]?.id ?? null;
    try {
      inviteRaw = await backend.messageInvite(messageId);
    } catch {
      inviteRaw = null;
    }
  }

  async function addInvite() {
    const message = selected;
    if (!message) return;
    const calendarId = inviteCalendarId ?? calendars[0]?.id ?? null;
    if (calendarId === null) return;
    addingInvite = true;
    inviteResult = null;
    try {
      const event = await backend.importInvite(message.id, calendarId);
      inviteResult = { text: `Added ${event.summary}.`, error: false };
    } catch (err) {
      inviteResult = { text: errorText(err), error: true };
    } finally {
      addingInvite = false;
    }
  }

  function starSelected() {
    if (selected) void toggleStar(selected.id, selected.isStarred);
  }

  async function toggleStar(id: number, starred: boolean) {
    const next = !starred;
    try {
      await backend.setStarred(id, next);
      const patch = (m: MessageSummary) => (m.id === id ? { ...m, isStarred: next } : m);
      messages = messages.map(patch);
      searchHits = searchHits.map(patch);
      if (selected && selected.id === id) selected = { ...selected, isStarred: next };
    } catch (err) {
      error = errorText(err);
    }
  }

  async function toggleSelectedRead() {
    const current = selected;
    if (!current) return;
    const next = !current.isRead;
    try {
      await backend.setRead(current.id, next);
      selected = { ...current, isRead: next };
      const patch = (m: MessageSummary) => (m.id === current.id ? { ...m, isRead: next } : m);
      messages = messages.map(patch);
      searchHits = searchHits.map(patch);
      void refreshFolders();
    } catch (err) {
      error = errorText(err);
    }
  }

  function onSearchInput(value: string) {
    query = value;
    if (searchTimer) clearTimeout(searchTimer);
    const term = value.trim();
    if (!term) {
      searching = false;
      searchHits = [];
      return;
    }
    searchTimer = setTimeout(() => {
      void (async () => {
        try {
          searchHits = await backend.searchMessages(term, sort);
          searching = true;
        } catch (err) {
          error = errorText(err);
        }
      })();
    }, 160);
  }

  const SAVED_SEARCHES_SETTING = 'mail.savedSearches';

  async function loadSavedSearches() {
    if (browserPreview) return;
    try {
      const raw = await backend.getSetting(SAVED_SEARCHES_SETTING);
      if (!raw) {
        savedSearches = [];
        return;
      }
      const parsed: unknown = JSON.parse(raw);
      savedSearches = Array.isArray(parsed)
        ? parsed.filter(
            (entry): entry is SavedSearch =>
              !!entry &&
              typeof entry === 'object' &&
              typeof (entry as SavedSearch).id === 'string' &&
              typeof (entry as SavedSearch).name === 'string' &&
              typeof (entry as SavedSearch).query === 'string'
          )
        : [];
    } catch (err) {
      error = errorText(err);
    }
  }

  async function writeSavedSearches(next: SavedSearch[]) {
    await backend.setSetting(SAVED_SEARCHES_SETTING, JSON.stringify(next));
    savedSearches = next;
  }

  async function saveSavedSearch() {
    const name = (saveName ?? '').trim();
    const term = query.trim();
    if (!name || !term) return;
    saveError = null;
    const existing = savedSearches.find(
      (entry) => entry.name.toLowerCase() === name.toLowerCase()
    );
    const next = existing
      ? savedSearches.map((entry) => (entry.id === existing.id ? { ...entry, query: term } : entry))
      : [
          ...savedSearches,
          { id: `${Date.now().toString(36)}-${savedSearches.length}`, name, query: term }
        ];
    try {
      await writeSavedSearches(next);
      saveName = null;
    } catch (err) {
      saveError = errorText(err);
    }
  }

  async function removeSavedSearch(id: string) {
    try {
      await writeSavedSearches(savedSearches.filter((entry) => entry.id !== id));
    } catch (err) {
      error = errorText(err);
    }
  }

  // A search handed over by the command palette runs through the same debounced path a typed
  // query uses, then reports back so the parent can clear the term.
  $effect(() => {
    const term = searchTerm;
    if (term === null || term === undefined || term.trim() === '') return;
    onSearchInput(term);
    onsearchconsumed?.();
  });

  function onRowKeydown(event: KeyboardEvent, summary: MessageSummary) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      void selectMessage(summary);
    }
  }

  async function openConversation(threadId: number) {
    conversationLoading = true;
    conversation = null;
    error = null;
    try {
      const summaries = await backend.threadMessages(threadId);
      const bodies = await Promise.all(summaries.map((summary) => backend.getMessage(summary.id)));
      const items: ConversationItem[] = summaries.map((summary, index) => ({
        summary: { ...summary, isRead: true },
        body: bodies[index] ? { ...bodies[index], isRead: true } : null
      }));
      for (const summary of summaries) {
        if (summary.isRead) continue;
        try {
          await backend.setRead(summary.id, true);
        } catch {
          // A failed read receipt should not block the conversation.
        }
      }
      const readIds = new Set(summaries.map((summary) => summary.id));
      const patch = (m: MessageSummary) => (readIds.has(m.id) ? { ...m, isRead: true } : m);
      messages = messages.map(patch);
      searchHits = searchHits.map(patch);
      conversation = {
        threadId,
        items,
        expanded: items.length > 0 ? [items[items.length - 1].summary.id] : []
      };
      void refreshFolders();
    } catch (err) {
      error = errorText(err);
    } finally {
      conversationLoading = false;
    }
  }

  function toggleConversation(id: number) {
    if (!conversation) return;
    const expanded = conversation.expanded.includes(id)
      ? conversation.expanded.filter((value) => value !== id)
      : [...conversation.expanded, id];
    conversation = { ...conversation, expanded };
  }

  function closeConversation() {
    conversation = null;
  }

  async function saveAttachment(id: number) {
    attachmentStatus = {
      ...attachmentStatus,
      [id]: { text: 'Saving…', error: false }
    };
    try {
      await backend.saveAttachment(id);
    } catch (err) {
      attachmentStatus = {
        ...attachmentStatus,
        [id]: { text: errorText(err), error: true }
      };
    }
  }

  async function sendQueued() {
    if (flushingQueued) return;
    flushingQueued = true;
    outboxError = null;
    try {
      await backend.flushOutbox();
    } catch (err) {
      outboxError = errorText(err);
    } finally {
      flushingQueued = false;
    }
  }

  let offAttachment: (() => void) | undefined;
  let offOutbox: (() => void) | undefined;
  let offCalendar: (() => void) | undefined;

  onMount(() => {
    void backend
      .pendingOutbox()
      .then((count) => (queued = count))
      .catch(() => {});
    void backend
      .listCalendars()
      .then((list) => (calendars = list))
      .catch(() => {});
    void onAttachmentEvent((event) => {
      attachmentStatus = {
        ...attachmentStatus,
        [event.id]: {
          text: event.error ? event.error : (event.path ?? 'Saved.'),
          error: event.error !== null
        }
      };
    }).then((off) => (offAttachment = off));
    void onOutboxEvent((event) => {
      queued = event.pending;
      outboxError = event.error;
    }).then((off) => (offOutbox = off));
    void onCalendarEvent((event) => {
      if (event.error) inviteResult = { text: event.error, error: true };
    }).then((off) => (offCalendar = off));
  });

  onDestroy(() => {
    offAttachment?.();
    offOutbox?.();
    offCalendar?.();
    if (searchTimer) clearTimeout(searchTimer);
  });
</script>

{#snippet messageBody(body: MessageBody)}
  {#if body.attachments.length > 0}
    <div class="mb-4 flex flex-col gap-1.5">
      {#each body.attachments as att (att.id)}
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <span class="inline-flex items-center gap-1.5 rounded-md bg-muted/40 px-2.5 py-1.5 text-xs">
            <Icon name="attach" size={13} />
            <span class="max-w-48 truncate">{att.filename}</span>
            <span class="text-muted-foreground">{attachmentSize(att.size)}</span>
          </span>
          <Button
            variant="ghost"
            size="sm"
            class="h-7 px-2 text-[11px]"
            onclick={() => void saveAttachment(att.id)}
          >
            Save
          </Button>
          {#if attachmentStatus[att.id]}
            <span
              class={cn(
                'min-w-0 flex-1 truncate text-[11px]',
                attachmentStatus[att.id].error ? 'text-destructive' : 'text-muted-foreground'
              )}
            >
              {attachmentStatus[att.id].text}
            </span>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if body.bodyHtml}
    <!-- Sanitised in the Rust transport layer: no scripts, frames, forms, or remote images. -->
    <div class="mail-html text-sm leading-relaxed text-foreground/90">
      {@html body.bodyHtml}
    </div>
    <p class="mt-3 text-[11px] text-muted-foreground">
      Rich text rendered from the HTML part · scripts, forms, and remote images removed.
    </p>
  {:else}
    <div class="text-sm leading-relaxed text-foreground/90">
      {#each textParagraphs(body.bodyText) as paragraph}
        <p class="mb-3 whitespace-pre-wrap last:mb-0">{paragraph}</p>
      {:else}
        <p class="text-xs text-muted-foreground">This message is empty.</p>
      {/each}
    </div>
  {/if}
{/snippet}

<div class={cn('mail-grid', selected && 'has-selection')}>
  <Card class="list overflow-hidden bg-transparent shadow-none">
    <div class="flex shrink-0 items-center gap-1.5 p-2.5 pb-2">
      <div class="relative flex-1">
        <span class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-muted-foreground">
          <Icon name="search" size={14} />
        </span>
        <Input
          value={query}
          oninput={(e) => onSearchInput(e.currentTarget.value)}
          placeholder={t('mail.search')}
          class="h-8 pl-8 text-[13px]"
          aria-label={t('mail.search')}
        />
      </div>
      {#if query}
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => onSearchInput('')}
          aria-label="Clear search"
          title="Clear search"
        >
          <Icon name="close" size={14} />
        </Button>
        {#if saveName === null}
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={() => {
              saveName = query.trim();
              saveError = null;
            }}
            aria-label="Save this search"
            title="Save this search"
          >
            <Icon name="star" size={14} />
          </Button>
        {/if}
      {/if}
      <Button
        variant="secondary"
        size="sm"
        class="shrink-0"
        onclick={() => void syncNow()}
        disabled={syncing}
        title="Fetch new mail"
      >
        <Icon name="refresh" size={15} />
        <span class="hidden sm:inline">{syncing ? t('mail.syncing') : t('mail.sync')}</span>
      </Button>
      <Button size="sm" class="shrink-0" onclick={composeNew} title="Compose a message">
        <Icon name="compose" size={15} />
        <span class="hidden sm:inline">{t('mail.compose')}</span>
      </Button>
      {#if selected}
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => (tagMenuOpen = !tagMenuOpen)}
          aria-expanded={tagMenuOpen}
          aria-label="Tags for this message"
          title="Tags"
        >
          <Icon name="note" size={14} />
        </Button>
      {/if}
    </div>

    {#if selectedTags.length > 0}
      <div class="flex shrink-0 flex-wrap items-center gap-1.5 px-2.5 pt-2">
        {#each selectedTags as tag (tag.id)}
          <button
            type="button"
            class="flex items-center gap-1.5 rounded-md bg-muted/50 px-1.5 py-0.5 text-[10px] text-muted-foreground transition-colors hover:text-foreground"
            aria-label={`Remove tag ${tag.name}`}
            title={`Remove tag ${tag.name}`}
            onclick={() => void toggleTag(tag, false)}
          >
            <span class="size-1.5 rounded-full" style:background={tag.color}></span>
            {tag.name}
            <Icon name="close" size={10} />
          </button>
        {/each}
      </div>
    {/if}

    {#if tagMenuOpen && selected}
      <div
        class="mx-2.5 mt-2 flex shrink-0 flex-col gap-0.5 rounded-lg border border-border/60 p-1"
        role="listbox"
        aria-label="Tags"
      >
        {#if tags.length === 0}
          <p class="px-1.5 py-1 text-[11px] text-muted-foreground">
            No tags yet. Create one in Settings, Tags.
          </p>
        {:else}
          {#each tags as tag (tag.id)}
            <button
              type="button"
              role="option"
              aria-selected={selectedTags.some((entry) => entry.id === tag.id)}
              class="flex items-center gap-2 rounded-md px-1.5 py-1 text-left text-[12px] transition-colors hover:bg-accent/50"
              onclick={() =>
                void toggleTag(tag, !selectedTags.some((entry) => entry.id === tag.id))}
            >
              <span class="size-2.5 shrink-0 rounded-full" style:background={tag.color}></span>
              <span class="min-w-0 flex-1 truncate">{tag.name}</span>
              {#if selectedTags.some((entry) => entry.id === tag.id)}
                <Icon name="check" size={12} />
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {/if}

    {#if tagFilter}
      <div class="flex shrink-0 items-center gap-2 border-t border-border/60 px-2.5 py-2">
        <span class="size-2.5 shrink-0 rounded-full" style:background={tagFilter.color}></span>
        <span class="min-w-0 flex-1 truncate text-xs text-muted-foreground">
          Mail tagged {tagFilter.name}
        </span>
        <Button
          variant="ghost"
          size="sm"
          onclick={() => {
            tagFilter = null;
            activeFolderId = null;
            void refreshFolders();
          }}
        >
          Clear
        </Button>
      </div>
    {/if}

    {#if folderDraft !== null}
      <div class="flex shrink-0 flex-wrap items-center gap-2 border-t border-border/60 px-2.5 py-2">
        {#if folderDraft.mode === 'delete'}
          <span class="min-w-0 flex-1 text-xs text-muted-foreground">
            Delete “{folderDraft.name}” and the mail cached in it?
          </span>
          <Button
            variant="secondary"
            size="sm"
            onclick={() => void submitFolderDraft()}
            disabled={folderBusy}
          >
            Delete
          </Button>
        {:else}
          <Input
            value={folderDraft.name}
            oninput={(e) =>
              (folderDraft = folderDraft ? { ...folderDraft, name: e.currentTarget.value } : null)}
            placeholder={folderDraft.mode === 'create' ? 'New folder name' : 'Folder name'}
            aria-label={folderDraft.mode === 'create' ? 'New folder name' : 'Folder name'}
            class="h-8 min-w-0 flex-1 text-xs"
          />
          <Button
            size="sm"
            onclick={() => void submitFolderDraft()}
            disabled={folderBusy || !folderDraft.name.trim()}
          >
            Save
          </Button>
        {/if}
        <Button
          variant="ghost"
          size="sm"
          onclick={() => {
            folderDraft = null;
            folderError = null;
          }}
        >
          Cancel
        </Button>
        {#if folderError}
          <span class="min-w-0 text-[11px] text-destructive" role="alert">{folderError}</span>
        {/if}
      </div>
    {/if}

    {#if saveName !== null}
      <div class="flex shrink-0 flex-wrap items-center gap-2 border-t border-border/60 px-2.5 py-2">
        <Input
          value={saveName}
          oninput={(e) => (saveName = e.currentTarget.value)}
          placeholder="Name this search"
          aria-label="Search name"
          class="h-8 min-w-0 flex-1 text-xs"
        />
        <Button size="sm" onclick={() => void saveSavedSearch()} disabled={!saveName.trim()}>
          Save
        </Button>
        <Button
          variant="ghost"
          size="sm"
          onclick={() => {
            saveName = null;
            saveError = null;
          }}
        >
          Cancel
        </Button>
        {#if saveError}
          <span class="min-w-0 text-[11px] text-destructive" role="alert">{saveError}</span>
        {/if}
      </div>
    {/if}

    {#if queued > 0}
      <div class="flex shrink-0 items-center gap-2 px-3.5 pb-1.5 text-[11px] text-muted-foreground">
        <span class="font-medium">{queued} queued</span>
        {#if outboxError}
          <span class="min-w-0 flex-1 truncate text-destructive" role="alert">{outboxError}</span>
        {/if}
        <Button
          variant="ghost"
          size="sm"
          class="ml-auto h-6 px-2 text-[11px]"
          onclick={() => void sendQueued()}
          disabled={flushingQueued}
        >
          {flushingQueued ? 'Sending…' : 'Send now'}
        </Button>
      </div>
    {/if}

    <div class="flex shrink-0 items-center gap-2 px-3.5 py-2 text-[11px] text-muted-foreground">
      <span class="truncate font-medium">{searching ? 'Search results' : streamTitle}</span>
      <span class="shrink-0">{shown.length}</span>
      {#if syncStatus}
        <span class={cn('min-w-0 flex-1 truncate', syncError ? 'text-destructive' : 'text-muted-foreground')}>
          {syncStatus}
        </span>
      {/if}
      {#if accounts.length > 0}
        <Select
          class="ml-auto w-36 shrink"
          ariaLabel="Account"
          value={scope === 'all' ? 'all' : String(scope)}
          options={accountOptions}
          onchange={selectAccount}
          align="end"
        />
      {/if}
      <Select
        class={cn('w-44 shrink', accounts.length === 0 && 'ml-auto')}
        ariaLabel="Inbox"
        value={activeFolderId === null ? 'all' : String(activeFolderId)}
        options={inboxOptions}
        onchange={selectInbox}
        align="end"
      />
      <Select
        class="w-28 shrink-0"
        ariaLabel="Sort messages"
        value={sort}
        options={sortOptions}
        onchange={(next) => (sort = next as MailSort)}
        align="end"
      />
    </div>

    <div class="scroll-area min-h-0 flex-1 space-y-0.5 px-1.5 pb-1.5" role="listbox" aria-label="Messages">
      {#if loading}
        <p class="px-4 py-8 text-center text-xs text-muted-foreground">Loading…</p>
      {:else if error}
        <p class="px-4 py-8 text-center text-xs text-destructive" role="alert">{error}</p>
      {:else if shown.length === 0}
        <div class="flex flex-col items-center gap-1 px-6 py-12 text-center">
          <p class="font-display text-[15px] font-medium">{searching ? 'No matches' : 'Nothing here'}</p>
          <p class="text-xs leading-relaxed text-muted-foreground">
            {searching ? 'Try a different search term.' : 'Messages appear here once this view has mail.'}
          </p>
          {#if accounts.length === 0}
            <Button variant="secondary" size="sm" class="mt-2" onclick={onaddaccount}>
              <Icon name="plus" size={14} /> Add account
            </Button>
          {/if}
        </div>
      {:else}
        {#each shown as m (m.id)}
          <div
            class={cn(
              'relative flex cursor-pointer gap-2.5 rounded-lg px-2.5 py-2.5 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/50',
              m.id === selectedId ? 'bg-accent' : 'hover:bg-accent/50'
            )}
            role="option"
            tabindex="0"
            aria-selected={m.id === selectedId}
            onclick={() => void selectMessage(m)}
            onkeydown={(e) => onRowKeydown(e, m)}
          >
            {#if !m.isRead}
              <span class="absolute top-4 left-1 size-1.5 rounded-full bg-primary" aria-hidden="true"></span>
            {/if}
            {#if rowTags[m.id]?.length}
              <span
                class="absolute right-2 bottom-2 flex items-center gap-1"
                title={rowTags[m.id].map((tag) => tag.name).join(', ')}
              >
                {#each rowTags[m.id] as tag (tag.id)}
                  <span class="size-1.5 rounded-full" style:background={tag.color}></span>
                {/each}
              </span>
            {/if}
            <div
              class="flex size-8 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold text-white"
              style:background={avatarTint(m.fromEmail ?? m.subject)}
              aria-hidden="true"
            >
              {initials(m.fromName, m.fromEmail ?? '?')}
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex items-baseline gap-2">
                <span
                  class={cn(
                    'truncate text-[13px]',
                    m.isRead ? 'text-foreground/85' : 'font-semibold text-foreground'
                  )}
                >
                  {m.fromName ?? m.fromEmail ?? 'Unknown sender'}
                </span>
                <time
                  class="ml-auto shrink-0 text-[11px] text-muted-foreground"
                  datetime={new Date(m.date * 1000).toISOString()}
                >
                  {formatTime(m.date)}
                </time>
              </div>
              <div class="mt-0.5 flex min-w-0 items-center gap-1.5">
                <p
                  class={cn(
                    'min-w-0 truncate text-[13px]',
                    m.isRead ? 'text-foreground/80' : 'font-medium text-foreground'
                  )}
                >
                  {m.subject || '(no subject)'}
                </p>
                {#if threadCount(m) > 1}
                  <button
                    type="button"
                    class="shrink-0 cursor-pointer rounded-full bg-muted/60 px-1.5 py-px text-[10px] font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                    onclick={(e) => {
                      e.stopPropagation();
                      void openConversation(m.threadId ?? 0);
                    }}
                    aria-label={`Open conversation, ${threadCount(m)} messages`}
                    title="Open conversation"
                  >
                    {threadCount(m)}
                  </button>
                {/if}
              </div>
              <p class="mt-0.5 line-clamp-2 text-xs leading-snug text-muted-foreground">{m.snippet}</p>
            </div>
            <div class="flex shrink-0 flex-col items-end justify-between py-0.5">
              <button
                type="button"
                class={cn(
                  'cursor-pointer rounded p-1 transition-colors hover:bg-background/60',
                  m.isStarred ? 'text-primary' : 'text-muted-foreground/70 hover:text-foreground'
                )}
                onclick={(e) => {
                  e.stopPropagation();
                  void toggleStar(m.id, m.isStarred);
                }}
                aria-label={m.isStarred ? 'Unstar message' : 'Star message'}
                aria-pressed={m.isStarred}
              >
                <Icon name="star" size={14} filled={m.isStarred} />
              </button>
              {#if m.hasAttachments}
                <span class="p-1 text-muted-foreground/70" aria-hidden="true">
                  <Icon name="attach" size={13} />
                </span>
              {/if}
            </div>
          </div>
        {/each}
        {#if !searching && typeof scope === 'number'}
          <div class="flex flex-col items-center gap-1 px-3 py-3">
            {#if olderError}
              <p class="text-center text-[11px] text-destructive" role="alert">{olderError}</p>
              <Button variant="ghost" size="sm" onclick={() => void loadOlder()}>
                Try again
              </Button>
            {:else if olderDone}
              <p class="text-[11px] text-muted-foreground">All mail in this folder is loaded.</p>
            {:else}
              <Button
                variant="ghost"
                size="sm"
                disabled={loadingOlder}
                onclick={() => void loadOlder()}
              >
                {loadingOlder ? 'Fetching older mail…' : 'Load older mail'}
              </Button>
            {/if}
          </div>
        {/if}
      {/if}
    </div>
  </Card>

  <div class="reader flex min-h-0 min-w-0 flex-col gap-2">
    {#if conversation}
      <div class="flex shrink-0 items-start gap-2 px-0.5">
        <h2
          class="font-display min-w-0 flex-1 text-xl leading-snug font-semibold tracking-tight text-balance"
        >
          {conversationSubject || '(no subject)'}
        </h2>
        <Button variant="ghost" size="sm" class="shrink-0" onclick={closeConversation}>
          <Icon name="arrowLeft" size={15} /> Back
        </Button>
      </div>
    {:else if selected}
      <div class="flex shrink-0 items-start gap-2 px-0.5">
        <h2
          class="font-display min-w-0 flex-1 text-xl leading-snug font-semibold tracking-tight text-balance"
        >
          {selected.subject || '(no subject)'}
        </h2>
        {#if !selected.isRead}
          <span
            class="mt-2 size-2 shrink-0 rounded-full bg-destructive"
            title="Unread"
            aria-label="Unread"
            role="img"
          ></span>
        {/if}
      </div>
      {#if inviteRaw}
        <div class="flex shrink-0 flex-wrap items-center gap-2 px-0.5 text-[11px] text-muted-foreground">
          <span class="inline-flex min-w-0 items-center gap-1.5">
            <Icon name="calendar" size={13} />
            <span class="min-w-0 truncate font-medium text-foreground/90">
              {inviteSummary ?? 'Meeting invitation'}
            </span>
          </span>
          {#if calendars.length === 0}
            <span class="min-w-0">No calendar yet — add one in Settings to save invitations.</span>
          {:else}
            <Select
              class="w-40 shrink"
              ariaLabel="Calendar"
              value={String(inviteCalendarId ?? calendars[0].id)}
              options={calendars.map((calendar) => ({
                value: String(calendar.id),
                label: calendar.name
              }))}
              onchange={(next) => (inviteCalendarId = Number(next))}
              align="end"
            />
            <Button
              variant="secondary"
              size="sm"
              class="h-7 px-2 text-[11px]"
              onclick={() => void addInvite()}
              disabled={addingInvite}
            >
              {addingInvite ? 'Adding…' : 'Add to calendar'}
            </Button>
          {/if}
          {#if inviteResult}
            <span
              class={cn(
                'min-w-0 flex-1 truncate',
                inviteResult.error ? 'text-destructive' : 'text-muted-foreground'
              )}
              role={inviteResult.error ? 'alert' : undefined}
            >
              {inviteResult.text}
            </span>
          {/if}
        </div>
      {/if}
    {/if}

    <Card class="min-h-0 flex-1 overflow-hidden">
      {#if conversationLoading}
        <p class="px-4 py-8 text-center text-xs text-muted-foreground">Loading conversation…</p>
      {:else if conversation}
        <div class="scroll-area min-h-0 flex-1 px-4 py-4">
          <ol class="space-y-3">
            {#each conversation.items as item (item.summary.id)}
              <li class="overflow-hidden rounded-lg border border-border/50">
                <button
                  type="button"
                  class="flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-left transition-colors hover:bg-accent/40"
                  onclick={() => toggleConversation(item.summary.id)}
                  aria-expanded={conversation.expanded.includes(item.summary.id)}
                >
                  <span
                    class="flex size-6 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold text-white"
                    style:background={avatarTint(item.summary.fromEmail ?? item.summary.subject)}
                    aria-hidden="true"
                  >
                    {initials(item.summary.fromName, item.summary.fromEmail ?? '?')}
                  </span>
                  <span class="min-w-0 flex-1 truncate text-[13px] font-medium">
                    {item.summary.fromName ?? item.summary.fromEmail ?? 'Unknown sender'}
                  </span>
                  <time
                    class="shrink-0 text-[11px] text-muted-foreground"
                    datetime={new Date(item.summary.date * 1000).toISOString()}
                  >
                    {formatTime(item.summary.date)}
                  </time>
                  <Icon
                    name={conversation.expanded.includes(item.summary.id)
                      ? 'chevronDown'
                      : 'chevronRight'}
                    size={14}
                  />
                </button>
                {#if conversation.expanded.includes(item.summary.id)}
                  <div class="border-t border-border/50 px-3 py-3">
                    {#if item.body}
                      {@render messageBody(item.body)}
                    {:else}
                      <p class="text-xs text-muted-foreground">This message could not be loaded.</p>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ol>
        </div>
      {:else if selected}
        <div class="flex shrink-0 items-center gap-2 px-4 pt-3">
          <span class="w-10 shrink-0 text-[11px] text-muted-foreground">From</span>
          <span
            class="flex size-6 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold text-white"
            style:background={avatarTint(selected.fromEmail ?? selected.subject)}
            aria-hidden="true"
          >
            {initials(selected.fromName, selected.fromEmail ?? '?')}
          </span>
          <span class="min-w-0 shrink truncate text-[13px] font-medium">
            {selected.fromName ?? selected.fromEmail ?? 'Unknown sender'}
          </span>
          {#if selected.fromEmail}
            <span class="hidden min-w-0 truncate font-mono text-[11px] text-muted-foreground sm:inline">
              &lt;{selected.fromEmail}&gt;
            </span>
          {/if}
          <div class="ml-auto flex shrink-0 items-center gap-1">
            <Button
              variant="ghost"
              size="icon-sm"
              onclick={starSelected}
              aria-label={selected.isStarred ? 'Unstar' : 'Star'}
              aria-pressed={selected.isStarred}
              title={selected.isStarred ? 'Unstar' : 'Star'}
            >
              <Icon name="star" size={14} filled={selected.isStarred} />
            </Button>
            <time
              class="shrink-0 text-[11px] text-muted-foreground"
              datetime={new Date(selected.date * 1000).toISOString()}
            >
              {formatTime(selected.date)}
            </time>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-2 px-4 pt-1.5">
          <span class="w-10 shrink-0 text-[11px] text-muted-foreground">To</span>
          <p class="min-w-0 flex-1 truncate text-[13px] text-foreground/90">{recipientsLine}</p>
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={() => (recipientsOpen = !recipientsOpen)}
            aria-expanded={recipientsOpen}
            aria-label={recipientsOpen ? 'Hide recipients' : 'Show recipients'}
            title={recipientsOpen ? 'Hide recipients' : 'Show recipients'}
          >
            <Icon name={recipientsOpen ? 'chevronUp' : 'chevronDown'} size={14} />
          </Button>
        </div>

        {#if recipientsOpen}
          <dl class="shrink-0 space-y-0.5 px-4 pt-1 text-[11px] leading-relaxed text-muted-foreground">
            <div class="flex gap-1.5">
              <dt class="w-10 shrink-0">to</dt>
              <dd class="min-w-0 break-words">{selected.to.join(', ') || '—'}</dd>
            </div>
            {#if selected.cc.length > 0}
              <div class="flex gap-1.5">
                <dt class="w-10 shrink-0">cc</dt>
                <dd class="min-w-0 break-words">{selected.cc.join(', ')}</dd>
              </div>
            {/if}
            <div class="flex gap-1.5">
              <dt class="w-10 shrink-0">date</dt>
              <dd>{formatFullDate(selected.date)}</dd>
            </div>
          </dl>
        {/if}

        <div class="flex shrink-0 items-center gap-2 px-4 py-3">
          <div class="flex items-center rounded-md border border-input/60">
            <Button
              variant="ghost"
              size="icon-sm"
              class="back-btn rounded-none"
              onclick={closeReader}
              aria-label="Back to messages"
              title="Back"
            >
              <Icon name="arrowLeft" size={15} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => void moveSelected('archive')}
              aria-label="Archive"
              title="Archive"
            >
              <Icon name="archive" size={15} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => void trashSelected()}
              aria-label={inTrash ? 'Delete permanently' : 'Move to trash'}
              title={inTrash ? 'Delete permanently' : 'Move to trash'}
            >
              <Icon name="trash" size={15} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => void moveSelected(inSpam ? 'inbox' : 'spam')}
              aria-label={inSpam ? 'Not spam' : 'Mark as spam'}
              title={inSpam ? 'Not spam' : 'Mark as spam'}
            >
              <Icon name={inSpam ? 'mail' : 'spam'} size={15} />
            </Button>
          </div>

          <div class="ml-auto flex items-center rounded-md border border-input/60">
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => reply(false)}
              aria-label="Reply"
              title="Reply"
            >
              <Icon name="reply" size={15} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => reply(true)}
              aria-label="Reply all"
              title="Reply all"
            >
              <Icon name="replyAll" size={15} />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={forward}
              aria-label="Forward"
              title="Forward"
            >
              <Icon name="forward" size={15} />
            </Button>
            {#if selectedIsDraft}
              <Button
                variant="ghost"
                size="icon-sm"
                class="rounded-none"
                onclick={editDraft}
                aria-label="Edit draft"
                title="Edit draft"
              >
                <Icon name="compose" size={15} />
              </Button>
            {/if}
            <Button
              variant="ghost"
              size="icon-sm"
              class="rounded-none"
              onclick={() => void toggleSelectedRead()}
              aria-label={selected.isRead ? 'Mark as unread' : 'Mark as read'}
              title={selected.isRead ? 'Mark as unread' : 'Mark as read'}
            >
              <Icon name={selected.isRead ? 'mailOpen' : 'mail'} size={15} />
            </Button>
          </div>
        </div>

        <div class="h-px shrink-0 bg-border/60"></div>

        <div class="scroll-area min-h-0 flex-1 px-4 py-4">
          {@render messageBody(selected)}
        </div>
      {:else}
      <div class="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
        <div class="flex size-11 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <Icon name="mailOpen" size={20} />
        </div>
        {#if accounts.length === 0}
          <p class="font-display text-base font-medium">No accounts yet</p>
          <p class="max-w-64 text-xs leading-relaxed text-muted-foreground">
            Add Google, Microsoft, Proton, or any IMAP/SMTP provider to start.
          </p>
          <Button variant="secondary" size="sm" class="mt-1" onclick={onaddaccount}>
            <Icon name="plus" size={14} /> Add account
          </Button>
        {:else}
          <p class="font-display text-base font-medium">Select a message</p>
          <p class="text-xs text-muted-foreground">Pick a conversation from the list to read it.</p>
        {/if}
      </div>
      {/if}
    </Card>
  </div>
</div>

{#if composer.open}
  <div
    class={cn(
      'fixed right-3 bottom-3 z-50 flex w-[min(560px,calc(100vw-1.5rem))] flex-col overflow-hidden rounded-xl bg-card text-card-foreground shadow-[0_24px_60px_-18px_rgba(0,0,0,0.9)]',
      composer.minimized ? 'h-10' : 'h-[min(520px,78vh)]'
    )}
    role="dialog"
    aria-labelledby="compose-title"
  >
    <div class="flex h-10 shrink-0 items-center gap-2 bg-secondary/40 px-3">
      <h2 id="compose-title" class="font-display text-[13px] font-semibold tracking-tight">
        {composer.id === null ? 'New message' : 'Edit draft'}
      </h2>
      <span class="truncate text-[11px] text-muted-foreground">
        {ownEmailFor(composer.accountId ?? defaultAccountId ?? -1) ?? 'no account'}
      </span>
      <div class="ml-auto flex items-center gap-0.5">
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => (composer.minimized = !composer.minimized)}
          aria-label={composer.minimized ? 'Expand composer' : 'Minimize composer'}
          aria-expanded={!composer.minimized}
          title={composer.minimized ? 'Expand' : 'Minimize'}
        >
          <Icon name="chevronDown" size={14} />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          onclick={() => (composer.open = false)}
          aria-label="Close composer"
          title="Close"
        >
          <Icon name="close" size={14} />
        </Button>
      </div>
    </div>

      {#if !composer.minimized}
      <div class="grid shrink-0 grid-cols-[64px_minmax(0,1fr)] items-center gap-x-3 gap-y-1 px-4 pb-2">
        <label class="text-[11px] font-medium text-muted-foreground" for="compose-to">To</label>
        <Input
          id="compose-to"
          value={composer.to}
          oninput={(e) => (composer.to = e.currentTarget.value)}
          placeholder="name@example.com, another@example.com"
          autocomplete="off"
        />
        <label class="text-[11px] font-medium text-muted-foreground" for="compose-cc">Cc</label>
        <Input
          id="compose-cc"
          value={composer.cc}
          oninput={(e) => (composer.cc = e.currentTarget.value)}
          placeholder="Optional"
          autocomplete="off"
        />
        <label class="text-[11px] font-medium text-muted-foreground" for="compose-subject">
          Subject
        </label>
        <Input
          id="compose-subject"
          value={composer.subject}
          oninput={(e) => (composer.subject = e.currentTarget.value)}
          placeholder="Subject"
          autocomplete="off"
        />
      </div>

      <div class="scroll-area min-h-40 flex-1 px-4">
        <Textarea
          value={composer.body}
          oninput={(e) => (composer.body = e.currentTarget.value)}
          placeholder="Write your message…"
          class="min-h-40 resize-none rounded-lg border-0 bg-muted/30 px-3 py-2.5 text-sm leading-relaxed"
          aria-label="Message body"
        />
      </div>

      {#if composer.error}
        <p class="shrink-0 px-4 pt-2 text-xs text-destructive" role="alert">{composer.error}</p>
      {/if}

      <div class="flex shrink-0 items-center gap-2 px-4 py-3">
        <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">
          Drafts save locally. Sending arrives with mail sync.
        </span>
        <Button variant="ghost" size="sm" onclick={() => void discardDraft()}>
          {composer.id === null ? 'Cancel' : 'Discard'}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onclick={() => void saveDraft()}
          disabled={composer.saving || composer.sending}
        >
          {composer.saving ? 'Saving…' : 'Save draft'}
        </Button>
        <Button
          size="sm"
          onclick={() => void sendNow()}
          disabled={composer.sending || !composer.to.trim()}
        >
          {composer.sending ? 'Sending…' : 'Send'}
        </Button>
      </div>
      {/if}
    </div>
{/if}
