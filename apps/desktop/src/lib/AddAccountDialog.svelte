<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { backend, onCheckEvent, onOAuthEvent, onProtonEvent } from './backend';
  import type { ProtonChallenge } from './backend';
  import type { Account, ProviderPreset } from './types';
  import Icon from './Icon.svelte';
  import Button from './components/ui/Button.svelte';
  import Input from './components/ui/Input.svelte';
  import Badge from './components/ui/Badge.svelte';
  import ProviderLogo from './ProviderLogo.svelte';
  import { cn } from './cn';

  interface Props {
    providers: ProviderPreset[];
    onclose: () => void;
    oncreated: (account: Account) => void;
  }

  let { providers, onclose, oncreated }: Props = $props();

  let step = $state<1 | 2 | 3>(1);
  let provider = $state('');
  let email = $state('');
  let displayName = $state('');
  let password = $state('');
  let username = $state('');
  let jmapUrl = $state('');
  let mailboxPassword = $state('');
  let imapHost = $state('');
  let imapPort = $state('');
  let smtpHost = $state('');
  let smtpPort = $state('');
  let manualOpen = $state(false);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let testing = $state(false);
  let checkMessage = $state<string | null>(null);
  let checkOk = $state(false);
  let appPasswordMode = $state(false);
  let oauthWaiting = $state(false);
  let oauthMessage = $state<string | null>(null);
  let oauthError = $state<string | null>(null);

  const selected = $derived(providers.find((p) => p.id === provider) ?? null);

  const steps: Array<{ id: 1 | 2 | 3; label: string }> = [
    { id: 1, label: 'Provider' },
    { id: 2, label: 'Sign in' },
    { id: 3, label: 'Review' }
  ];

  const passwordHint = $derived.by(() => {
    if (!selected) return 'Password';
    if (selected.auth === 'oauth2') return 'App password (OAuth2 arrives with mail sync)';
    if (selected.auth === 'appPassword') return 'App password';
    return 'Password';
  });

  const emailValid = $derived(email.includes('@') && email.trim().length > 3);

  const authLabel = $derived.by(() => {
    if (!selected) return '';
    if (selected.auth === 'oauth2') return 'OAuth2 sign-in (app password works today)';
    if (selected.auth === 'appPassword') return 'App password';
    return 'Password';
  });

  const isOauth = $derived(selected?.auth === 'oauth2');
  const browserPath = $derived(isOauth && !appPasswordMode);

  const providerName = $derived.by(() => {
    if (!selected) return '';
    if (selected.id === 'google') return 'Google';
    if (selected.id === 'microsoft') return 'Microsoft';
    return selected.label;
  });

  $effect(() => {
    let unlisten: (() => void) | undefined;
    void onCheckEvent((event) => {
      testing = false;
      if (event.challenge) {
        // Proton answered with a check: show its page and wait for the answer.
        checkOk = false;
        challenge = event.challenge;
        checkMessage = 'Proton wants to check it is you. Open the check, then the form carries on.';
        return;
      }
      if (event.error) {
        checkOk = false;
        checkMessage = event.error;
        return;
      }
      challenge = null;
      checkOk = true;
      checkMessage = `Signed in — ${event.mailboxes ?? 0} mailbox${event.mailboxes === 1 ? '' : 'es'} visible.`;
    }).then((off) => {
      unlisten = off;
    });
    return () => {
      unlisten?.();
    };
  });

  function handleOAuthEvent(event: { accountId: number | null; provider: string; error: string | null }) {
    if (!oauthWaiting || event.provider !== selected?.id) return;
    oauthWaiting = false;
    oauthMessage = null;
    if (event.error) {
      oauthError = event.error;
      return;
    }
    void (async () => {
      try {
        const accounts = await backend.listAccounts();
        const created =
          event.accountId === null
            ? (accounts.at(-1) ?? null)
            : (accounts.find((account) => account.id === event.accountId) ?? null);
        if (!created) {
          oauthError = 'Sign-in finished, but the account could not be read back.';
          return;
        }
        oncreated(created);
        onclose();
      } catch (err) {
        oauthError = err instanceof Error ? err.message : String(err);
      }
    })();
  }

  let stopOAuth: (() => void) | null = null;
  let stopProton: (() => void) | null = null;
  let disposed = false;
  let protonWaiting = $state(false);
  let protonMessage = $state<string | null>(null);
  // Set when Proton asked for a check, and when its answer came back.
  let challenge = $state<ProtonChallenge | null>(null);
  let challengeWaiting = $state(false);
  let answered = $state<ProtonChallenge | null>(null);
  // Set when Proton answered with a CAPTCHA: once the window reports a finished sign-in, the form
  // submits again by itself.
  let retryAfterProton = $state(false);

  onMount(() => {
    void onOAuthEvent(handleOAuthEvent).then((off) => {
      if (disposed) off();
      else stopOAuth = off;
    });
    void onProtonEvent(handleProtonEvent).then((off) => {
      if (disposed) off();
      else stopProton = off;
    });
  });

  onDestroy(() => {
    disposed = true;
    stopOAuth?.();
    stopOAuth = null;
    stopProton?.();
    stopProton = null;
  });

  function handleProtonEvent(event: { ready: boolean; verification?: ProtonChallenge | null }) {
    if (event.verification?.token) {
      // The check was answered: retry the sign-in with the token it produced.
      challengeWaiting = false;
      answered = event.verification;
      challenge = null;
      checkMessage = 'Check passed. Signing in…';
      void testConnection();
      return;
    }
    if (!event.ready) return;
    protonWaiting = false;
    if (retryAfterProton && password && emailValid && !saving) {
      retryAfterProton = false;
      protonMessage = 'Signed in to Proton. Trying again…';
      void submit();
      return;
    }
    protonMessage = 'Signed in to Proton. Add the account now.';
  }

  /// Show Proton's check page in its own window and wait for the answer.
  async function openChallenge() {
    if (!challenge) return;
    try {
      challengeWaiting = true;
      await backend.openProtonChallenge(challenge.url);
      checkMessage = 'Solve the check in that window; this form carries on by itself.';
    } catch (err) {
      challengeWaiting = false;
      checkMessage = err instanceof Error ? err.message : String(err);
    }
  }

  async function openProtonWindow() {
    protonMessage = null;
    try {
      await backend.openProtonSignin();
      protonWaiting = true;
      protonMessage =
        'Finish the sign-in (and any CAPTCHA) in that window; this form carries on by itself.';
    } catch (err) {
      protonWaiting = false;
      protonMessage = err instanceof Error ? err.message : String(err);
    }
  }

  async function signIn() {
    if (oauthWaiting || !selected || !emailValid) return;
    oauthWaiting = true;
    oauthError = null;
    oauthMessage = 'Waiting for your browser…';
    try {
      await backend.startOAuth({
        accountId: null,
        provider: selected.id,
        email: email.trim(),
        displayName: null
      });
    } catch (err) {
      oauthWaiting = false;
      oauthMessage = null;
      oauthError = err instanceof Error ? err.message : String(err);
    }
  }

  async function testConnection() {
    if (testing || !(imapHost.trim() || jmapUrl.trim())) return;
    testing = true;
    checkMessage = null;
    try {
      await backend.startCheck({
        host: jmapUrl.trim() || imapHost.trim(),
        port: portValue(imapPort) ?? 993,
        username: username.trim() || email.trim(),
        password,
        jmapUrl: jmapUrl.trim() || null,
        provider: selected?.id ?? null,
        mailboxPassword: mailboxPassword || null,
        humanVerification: answered
      });
    } catch (err) {
      testing = false;
      checkOk = false;
      checkMessage = err instanceof Error ? err.message : String(err);
    }
  }

  // Prefill server fields whenever the chosen provider changes.
  $effect(() => {
    const preset = selected;
    if (!preset) return;
    imapHost = preset.imapHost ?? '';
    imapPort = preset.imapPort ? String(preset.imapPort) : '';
    smtpHost = preset.smtpHost ?? '';
    smtpPort = preset.smtpPort ? String(preset.smtpPort) : '';
    jmapUrl = '';
    mailboxPassword = '';
    username = '';
    manualOpen = preset.imapHost === null && preset.kind !== 'jmap';
    appPasswordMode = false;
    oauthWaiting = false;
    oauthMessage = null;
    oauthError = null;
  });

  function chooseProvider(id: string) {
    provider = id;
    step = 2;
  }

  function portValue(value: string): number | null {
    const parsed = Number(value.trim());
    return value.trim() !== '' && Number.isFinite(parsed) ? parsed : null;
  }

  async function submit() {
    if (saving || !selected) return;
    saving = true;
    error = null;
    try {
      const created = await backend.addAccount({
        email,
        displayName,
        provider: selected.id,
        imapHost: imapHost.trim() || null,
        imapPort: portValue(imapPort),
        smtpHost: smtpHost.trim() || null,
        smtpPort: portValue(smtpPort),
        username: username.trim() || null,
        password: password || null,
        jmapUrl: selected.kind === 'jmap' ? jmapUrl.trim() || null : null,
        mailboxPassword: selected.id === 'proton' ? mailboxPassword || null : null
      });
      oncreated(created);
      onclose();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      retryAfterProton = /captcha|human verification/i.test(error);
      saving = false;
    }
  }
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
  <div
    class="scroll-area max-h-[92vh] w-full max-w-2xl rounded-xl bg-card p-5 text-card-foreground shadow-[0_20px_50px_-20px_rgba(0,0,0,0.8)]"
    role="dialog"
    aria-modal="true"
    aria-labelledby="add-account-title"
    tabindex="-1"
  >
    <div class="flex items-start justify-between gap-3">
      <div>
        <h2 id="add-account-title" class="font-display text-lg font-semibold">Add account</h2>
        <p class="mt-1 text-xs leading-relaxed text-muted-foreground">
          Passwords go to the OS keyring; server endpoints stay in the local database.
        </p>
      </div>
      <Button variant="ghost" size="icon-sm" onclick={onclose} aria-label="Close">
        <Icon name="close" size={16} />
      </Button>
    </div>

    <ol class="mt-4 flex items-center gap-2" aria-label="Steps">
      {#each steps as entry, index (entry.id)}
        <li class="flex min-w-0 items-center gap-2">
          <button
            type="button"
            class={cn(
              'flex items-center gap-2 rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors',
              step === entry.id
                ? 'bg-primary text-primary-foreground'
                : step > entry.id
                  ? 'cursor-pointer bg-accent text-accent-foreground'
                  : 'text-muted-foreground'
            )}
            onclick={() => {
              if (entry.id < step) step = entry.id;
            }}
            disabled={entry.id >= step}
            aria-current={step === entry.id ? 'step' : undefined}
          >
            <span class="flex size-4 items-center justify-center rounded-full bg-black/20 text-[10px]">
              {index + 1}
            </span>
            {entry.label}
          </button>
          {#if index < steps.length - 1}
            <span class="h-px w-6 bg-border/70" aria-hidden="true"></span>
          {/if}
        </li>
      {/each}
    </ol>

    {#if step === 1}
      <div class="mt-4 grid grid-cols-2 gap-px overflow-hidden rounded-lg bg-border/50 sm:grid-cols-3 lg:grid-cols-4">
        {#each providers as preset (preset.id)}
          <button
            type="button"
            class={cn(
              'relative flex cursor-pointer flex-col items-center gap-2 bg-background px-3 py-3.5 text-center transition-colors outline-none hover:bg-accent/50 focus-visible:ring-2 focus-visible:ring-primary/60',
              preset.id === provider && 'bg-accent/70'
            )}
            onclick={() => chooseProvider(preset.id)}
            title={preset.label}
          >
            <span class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted/40">
              <ProviderLogo id={preset.id} label={preset.label} size={20} />
            </span>
            <span class="w-full truncate text-[12px] font-medium">{preset.label}</span>
            {#if preset.experimental}
              <span
                class="absolute top-2 right-2 size-1.5 rounded-full bg-primary"
                title="Uses an unofficial API"
                aria-label="Unofficial API"
                role="img"
              ></span>
            {/if}
          </button>
        {/each}
      </div>
    {:else if step === 2}
      <div class="mt-4 space-y-3">
        {#if selected}
          <div class="flex items-center gap-3 rounded-lg bg-muted/30 p-3">
            <span class="flex size-8 shrink-0 items-center justify-center rounded-lg bg-background">
              <ProviderLogo id={selected.id} label={selected.label} size={18} />
            </span>
            <span class="min-w-0 flex-1 truncate text-[13px] font-medium">{selected.label}</span>
            {#if selected.experimental}
              <Badge variant="accent">unofficial</Badge>
            {/if}
            <Badge variant="secondary">{authLabel}</Badge>
          </div>
        {/if}

        {#if browserPath}
          <label class="block">
            <span class="mb-1.5 block text-xs font-medium">Email address</span>
            <Input
              type="email"
              value={email}
              oninput={(e) => (email = e.currentTarget.value)}
              placeholder="you@example.com"
              autocomplete="email"
            />
          </label>

          <div class="flex flex-wrap items-center gap-2">
            <Button size="sm" onclick={() => void signIn()} disabled={oauthWaiting || !emailValid}>
              {oauthWaiting ? 'Waiting for your browser…' : `Sign in with ${providerName}`}
            </Button>
            {#if oauthMessage}
              <span class="min-w-0 flex-1 text-[11px] text-muted-foreground" role="status">
                {oauthMessage}
              </span>
            {/if}
          </div>

          <p class="text-xs leading-relaxed text-muted-foreground">
            {providerName} opens in your browser; the account is added here once the sign-in comes back.
            The OAuth client ID comes from your own {providerName} registration, saved in Settings.
          </p>

          <button
            type="button"
            class="flex cursor-pointer items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
            onclick={() => {
              appPasswordMode = true;
              oauthError = null;
              oauthMessage = null;
            }}
          >
            <Icon name="chevronRight" size={13} />
            Use an app password instead
          </button>
        {/if}

        {#if !browserPath}
          <label class="block">
            <span class="mb-1.5 block text-xs font-medium">Email address</span>
            <Input
              type="email"
              value={email}
              oninput={(e) => (email = e.currentTarget.value)}
              placeholder="you@example.com"
              autocomplete="email"
            />
          </label>

          <label class="block">
            <span class="mb-1.5 block text-xs font-medium">Display name</span>
            <Input
              value={displayName}
              oninput={(e) => (displayName = e.currentTarget.value)}
              placeholder="Optional"
              autocomplete="name"
            />
          </label>

          <label class="block">
            <span class="mb-1.5 block text-xs font-medium">Password</span>
            <Input
              type="password"
              value={password}
              oninput={(e) => (password = e.currentTarget.value)}
              placeholder={passwordHint}
              autocomplete="current-password"
            />
          </label>

          {#if selected?.id === 'proton'}
            <label class="block">
              <span class="mb-1.5 block text-xs font-medium">Mailbox password (optional)</span>
              <Input
                value={mailboxPassword}
                oninput={(e) => (mailboxPassword = e.currentTarget.value)}
                type="password"
                placeholder="Only when it differs from the account password"
                autocomplete="off"
              />
              <span class="mt-1.5 block text-[11px] text-muted-foreground">
                Accounts with two-factor sign-in often unlock their keys with a mailbox password of
                their own. Leave this empty when your account uses one password.
              </span>
            </label>

            <div class="flex flex-wrap items-center gap-2">
              <Button variant="outline" size="sm" onclick={() => void openProtonWindow()}>
                <Icon name="shield" size={14} />
                {protonWaiting ? 'Waiting for Proton…' : 'Open Proton sign-in'}
              </Button>
              <span class="min-w-0 flex-1 text-[11px] text-muted-foreground">
                {protonMessage ??
                  'If Proton asks for a CAPTCHA, sign in there first: it clears the challenge for this network.'}
              </span>
            </div>
          {/if}

          {#if selected?.kind === 'jmap'}
            <label class="block">
              <span class="mb-1.5 block text-xs font-medium">JMAP address</span>
              <Input
                value={jmapUrl}
                oninput={(e) => (jmapUrl = e.currentTarget.value)}
                placeholder="https://mail.example.com"
                autocomplete="off"
                spellcheck="false"
              />
              <span class="mt-1.5 block text-[11px] text-muted-foreground">
                The server root or its session address. trpn.mail asks for {jmapUrl.trim() || 'the server'}
                /.well-known/jmap and signs in with the address and password above.
              </span>
            </label>
          {/if}

          <div class={selected?.kind === 'jmap' ? 'hidden' : undefined}>
            <button
              type="button"
              class="flex w-full cursor-pointer items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
              onclick={() => (manualOpen = !manualOpen)}
              aria-expanded={manualOpen}
            >
              <Icon name={manualOpen ? 'chevronUp' : 'chevronDown'} size={13} />
              Server settings
            </button>

            {#if manualOpen}
              <div class="mt-2 space-y-2 rounded-lg bg-muted/30 p-3">
                <div class="grid grid-cols-[minmax(0,1fr)_72px] gap-2">
                  <label class="block">
                    <span class="mb-1 block text-[11px] text-muted-foreground">IMAP host</span>
                    <Input
                      value={imapHost}
                      oninput={(e) => (imapHost = e.currentTarget.value)}
                      placeholder="imap.example.com"
                      autocomplete="off"
                      spellcheck="false"
                      class="h-8 text-xs"
                    />
                  </label>
                  <label class="block">
                    <span class="mb-1 block text-[11px] text-muted-foreground">Port</span>
                    <Input
                      value={imapPort}
                      oninput={(e) => (imapPort = e.currentTarget.value)}
                      placeholder="993"
                      autocomplete="off"
                      class="h-8 text-xs"
                    />
                  </label>
                </div>
                <div class="grid grid-cols-[minmax(0,1fr)_72px] gap-2">
                  <label class="block">
                    <span class="mb-1 block text-[11px] text-muted-foreground">SMTP host</span>
                    <Input
                      value={smtpHost}
                      oninput={(e) => (smtpHost = e.currentTarget.value)}
                      placeholder="smtp.example.com"
                      autocomplete="off"
                      spellcheck="false"
                      class="h-8 text-xs"
                    />
                  </label>
                  <label class="block">
                    <span class="mb-1 block text-[11px] text-muted-foreground">Port</span>
                    <Input
                      value={smtpPort}
                      oninput={(e) => (smtpPort = e.currentTarget.value)}
                      placeholder="465"
                      autocomplete="off"
                      class="h-8 text-xs"
                    />
                  </label>
                </div>
                <label class="block">
                  <span class="mb-1 block text-[11px] text-muted-foreground">Login name (optional)</span>
                  <Input
                    value={username}
                    oninput={(e) => (username = e.currentTarget.value)}
                    placeholder={email || 'you@example.com'}
                    autocomplete="off"
                    class="h-8 text-xs"
                  />
                </label>
              </div>
            {/if}
          </div>

          {#if selected?.notes}
            <p class="rounded-lg bg-muted/30 p-3 text-xs leading-relaxed text-muted-foreground">
              {selected.notes}
            </p>
          {/if}

          {#if isOauth}
            <button
              type="button"
              class="flex cursor-pointer items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
              onclick={() => {
                appPasswordMode = false;
                oauthError = null;
                oauthMessage = null;
              }}
            >
              <Icon name="chevronLeft" size={13} />
              Use browser sign-in instead
            </button>
          {/if}
        {/if}

        {#if oauthError}
          <p class="text-xs text-destructive" role="alert">{oauthError}</p>
        {/if}
      </div>
    {:else}
      <div class="mt-4 space-y-3">
        <dl class="divide-y divide-border/50 rounded-lg bg-muted/30 px-3">
          <div class="flex items-center gap-3 py-2.5">
            <dt class="w-24 shrink-0 text-xs text-muted-foreground">Provider</dt>
            <dd class="flex min-w-0 flex-1 items-center gap-2">
              {#if selected}
                <span class="flex size-6 shrink-0 items-center justify-center rounded bg-background">
                  <ProviderLogo id={selected.id} label={selected.label} size={14} />
                </span>
                <span class="truncate text-[13px] font-medium">{selected.label}</span>
                {#if selected.experimental}
                  <Badge variant="accent">unofficial</Badge>
                {/if}
              {/if}
            </dd>
          </div>
          <div class="flex items-center gap-3 py-2.5">
            <dt class="w-24 shrink-0 text-xs text-muted-foreground">Address</dt>
            <dd class="min-w-0 flex-1 truncate text-[13px] font-medium">{email || '—'}</dd>
          </div>
          <div class="flex items-center gap-3 py-2.5">
            <dt class="w-24 shrink-0 text-xs text-muted-foreground">Display name</dt>
            <dd class="min-w-0 flex-1 truncate text-[13px]">{displayName || '—'}</dd>
          </div>
          {#if selected?.kind === 'jmap'}
            <div class="flex items-center gap-3 py-2.5">
              <dt class="w-24 shrink-0 text-xs text-muted-foreground">JMAP</dt>
              <dd class="min-w-0 flex-1 truncate font-mono text-[11px]">{jmapUrl || '—'}</dd>
            </div>
          {:else}
            <div class="flex items-center gap-3 py-2.5">
              <dt class="w-24 shrink-0 text-xs text-muted-foreground">IMAP</dt>
              <dd class="min-w-0 flex-1 truncate font-mono text-[11px]">
                {imapHost || '—'}{imapPort ? `:${imapPort}` : ''}
              </dd>
            </div>
          {/if}
          {#if selected?.kind !== 'jmap'}
            <div class="flex items-center gap-3 py-2.5">
              <dt class="w-24 shrink-0 text-xs text-muted-foreground">SMTP</dt>
              <dd class="min-w-0 flex-1 truncate font-mono text-[11px]">
                {smtpHost || '—'}{smtpPort ? `:${smtpPort}` : ''}
              </dd>
            </div>
          {/if}
          <div class="flex items-center gap-3 py-2.5">
            <dt class="w-24 shrink-0 text-xs text-muted-foreground">Credentials</dt>
            <dd class="min-w-0 flex-1 text-[13px]">
              {password ? 'Stored in the OS keyring' : 'No password yet — set one later in Settings'}
            </dd>
          </div>
        </dl>

        <div class="flex flex-wrap items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            onclick={() => void testConnection()}
            disabled={testing || !(imapHost.trim() || jmapUrl.trim()) || !password}
          >
            {testing ? 'Testing…' : 'Test connection'}
          </Button>
          {#if challenge}
            <div class="flex flex-wrap items-center gap-2">
              <Button variant="outline" size="sm" disabled={challengeWaiting} onclick={() => void openChallenge()}>
                {challengeWaiting ? 'Waiting for Proton…' : 'Open Proton check'}
              </Button>
              <span class="text-[11px] text-muted-foreground">
                {challenge.methods.includes('email') || challenge.methods.includes('sms')
                  ? 'Proton will send a code; the window takes it.'
                  : 'Proton shows a CAPTCHA; the window takes the answer.'}
              </span>
            </div>
          {/if}
          {#if checkMessage}
            <span
              class={cn('min-w-0 flex-1 text-[11px]', checkOk ? 'text-muted-foreground' : 'text-destructive')}
              role="status"
            >
              {checkMessage}
            </span>
          {:else}
            <span class="text-[11px] text-muted-foreground">
              {#if selected?.kind === 'jmap'}
                Asks {jmapUrl || 'the server'} for its JMAP session before anything is stored.
              {:else}
                Signs in over TLS to {imapHost || 'the IMAP host'} before anything is stored.
              {/if}
            </span>
          {/if}
        </div>

        {#if selected && selected?.kind !== 'jmap' && !imapHost}
          <p class="rounded-lg bg-primary/10 px-3 py-2 text-xs leading-relaxed text-primary">
            No IMAP host yet: add one in the server settings step, otherwise syncing cannot start.
          </p>
        {/if}
      </div>
    {/if}

    {#if error}
      <p class="mt-3 text-xs text-destructive" role="alert">{error}</p>
    {/if}

    <div class="mt-4 flex items-center gap-2">
      {#if step > 1}
        <Button variant="ghost" size="sm" onclick={() => (step = (step - 1) as 1 | 2 | 3)}>
          Back
        </Button>
      {/if}
      <span class="ml-auto text-[11px] text-muted-foreground">Step {step} of 3</span>
      {#if step === 1}
        <Button size="sm" onclick={onclose} variant="outline">Cancel</Button>
      {:else if step === 2}
        {#if !browserPath}
          <Button size="sm" onclick={() => (step = 3)} disabled={!emailValid}>Next</Button>
        {/if}
      {:else}
        <Button size="sm" onclick={() => void submit()} disabled={saving || !emailValid}>
          {saving ? 'Saving…' : 'Save account'}
        </Button>
      {/if}
    </div>
  </div>
</div>
