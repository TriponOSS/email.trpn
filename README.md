<div align="center">

# trpn.mail

**A fast, local-first desktop mail client — mail, calendar, and notes in one native shell.**

[![CI](https://github.com/TriponOSS/email.trpn/actions/workflows/ci.yml/badge.svg)](https://github.com/TriponOSS/email.trpn/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-3da639.svg)](LICENSE)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24c8db.svg)](https://tauri.app)
[![Rust](https://img.shields.io/badge/Rust-stable-b7410e.svg)](https://www.rust-lang.org)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-ff3e00.svg)](https://svelte.dev)

</div>

trpn.mail is **not Electron**. The UI is rendered by the system WebView through Tauri, the data
layer is Rust with SQLite on your disk, and the whole thing is built to stay small, quick, and
quiet: no telemetry, no cloud account, no background uploads.

```
┌─ sidebar ─┐┌───────── list ─────────┐┌──────── reader ────────┐
│ inboxes   ││ account · inbox · sort ││ reply / reply-all / fwd │
│ folders   ││ message rows           ││ sanitised body + files  │
│ + action  ││                        ││                        │
└───────────┘└────────────────────────┘└────────────────────────┘
```

## Highlights

- **Combined inbox** across every account, with per-account and per-folder selectors and
  sortable streams (newest, sender, account).
- **IMAP with IDLE push**: new mail is fetched the moment the server announces it, backed by an
  incremental cache (UIDVALIDITY/UIDNEXT aware) that survives a mailbox being rebuilt.
- **Sign-in that matches the provider**: OAuth2 with PKCE for Google and Microsoft (tokens in the
  OS keyring, refreshed before expiry), app passwords for everyone else, and XOAUTH2 for both
  IMAP and SMTP.
- **Server-side effects**: reading, starring, moving, archiving, and deleting are pushed back to
  the mailbox, and a sent message is appended to the server's Sent folder.
- **Outbox**: a failed send is queued locally and retried with backoff instead of being lost.
- **Import**: pull an mbox archive or a single `.eml` into any folder.
- **Compose, reply, reply-all, and forward** in a floating composer tab that can be minimised;
  drafts are stored locally in each account's Drafts folder.
- **Provider catalogue** for Google, Microsoft Outlook/365, Proton (free plan and Bridge),
  iCloud, Fastmail, Yahoo, Zoho, GMX, mailbox.org, Posteo, and any custom IMAP/SMTP server.
- **Notes** as a card grid with a focused editor, pinned items, and local persistence.
- **Calendar** month grid with an agenda in the sidebar and per-calendar colour legend.
- **Settings** categorised in the sidebar: appearance, accounts, provider reference, about.
- **Tags and folders**: coloured tags label mail, filter the list from the sidebar, and travel to
  JMAP servers as custom keywords; folders can be created, renamed, and deleted from the sidebar and
  the change is mirrored with IMAP `CREATE`/`RENAME`/`DELETE` or JMAP `Mailbox/set`.
- **Keyboard-first**: `Ctrl+1…4` for mail, calendar, notes, settings, and `Ctrl/Cmd+K` for the
  command palette.
- **Two languages**: English and German cover the shell — navigation, the settings categories, the
  command palette and the mail actions. Settings → Appearance switches it; the rest of the interface
  is still English.
- Dark theme by default, light theme one click away, reduced-motion respected.

## Design language

| Area | Choice |
| --- | --- |
| Type | **Sora** for text, **Heming** for titles and the wordmark (both bundled, OFL-friendly) |
| Shell | Borderless cards with soft depth, `rounded-lg` surfaces, flat message list over the layout surface |
| Tokens | shadcn-style CSS variables (`--background`, `--card`, `--primary`, …) with a dark-first palette |
| Icons | [Lucide](https://lucide.dev) exclusively |
| Motion | View transitions on tab switches, animated sidebar collapse, `prefers-reduced-motion` honoured |

## Architecture

```
crates/core        domain types + provider catalogue (unit-tested)
crates/store       SQLite schema, queries, FTS5 search (unit-tested)
crates/transport    IMAP sync engine, MIME parsing, folder-role mapping (unit-tested)
apps/desktop/
  src-tauri        Tauri shell, IPC commands, keyring-backed credentials, sync worker
  src              Svelte 5 + TypeScript UI, provider logos, browser preview backend
.github/workflows  UI typecheck/build, Rust fmt + clippy + tests, deb packaging
```

- **Store**: SQLite in WAL mode with FTS5 full-text search over subjects, snippets, and bodies;
  folders, threads, attachments, outbox, calendars, events, and notes.
- **Runtime**: Tauri commands expose the store to the UI; the browser build swaps in a mock
  backend so UI work needs no Rust toolchain.
- **Rust builds happen in CI only** — see [Development](#development).

## Provider support

| Provider | Transport | Auth | Status |
| --- | --- | --- | --- |
| Google / Gmail | IMAP + SMTP | OAuth2 (app password fallback) | catalogue ✅ · OAuth2 sign-in and sync written, unverified against a live mailbox |
| Microsoft Outlook / 365 | IMAP + SMTP | OAuth2 | catalogue ✅ · OAuth2 sign-in and sync written, unverified against a live mailbox |
| Proton Mail (free plan) | Proton API | password + OpenPGP keys | catalogue ✅ · adapter planned (unofficial API) |
| Proton Mail (paid) | Bridge IMAP + SMTP | app password | catalogue ✅ · IMAP/SMTP sync written, unverified |
| iCloud, Fastmail, Yahoo, Zoho, GMX, mailbox.org, Posteo | IMAP + SMTP | password / app password | catalogue ✅ · IMAP/SMTP sync written, unverified |
| Any other server | IMAP + SMTP | password | catalogue ✅ · manual host entry and sync written, unverified |
| JMAP servers (Fastmail, Cyrus, Stalwart, Apache James) | JMAP | password / app password | catalogue ✅ · session discovery, sync, flags, moves, deletes and submission written, unverified |

> Proton free accounts are reached through a small Go helper (`sidecars/proton`, built on
> go-proton-api and gopenpgp) that signs in with SRP, unlocks the account keys, and decrypts on the
> device. It is built and bundled with every release, so nothing extra has to be installed; building
> the app from source needs Go for that helper. Read/star flags, moves and deletes are pushed back to
> Proton, and two-factor sign-in is handled when the six-digit code is supplied. An account whose
> mailbox password differs from its login password is not supported yet: its keys are locked with
> the mailbox password, and the app only asks for the login one.
>
> Proton free accounts have no IMAP/SMTP/POP3 access, so they can only be reached through Proton's
> undocumented API (E2EE handled locally) or Proton Bridge on a paid plan. The unofficial path is
> flagged in the app and is not affiliated with Proton AG.

## Packaging

`bun run tauri build` produces the platform bundles configured in
`apps/desktop/src-tauri/tauri.conf.json`: `.deb`, `.rpm`, and `.AppImage` on Linux, NSIS and MSI
on Windows, `.app` and `.dmg` on macOS. Pushing a `v*` tag runs
[`.github/workflows/release.yml`](.github/workflows/release.yml), which builds every platform, opens
a draft GitHub release, and uploads the bundles as artifacts.

Signing is driven entirely by repository secrets and is skipped when they are absent:

| Platform | Secrets |
| --- | --- |
| Updater artifacts | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |
| macOS notarisation | `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` |
| Windows | `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` |

The updater plugin is wired to
`https://github.com/TriponOSS/email.trpn/releases/latest/download/latest.json`. Add your public key
to `plugins.updater.pubkey` and generate an update signing key with `bun run tauri signer generate`
to enable in-app updates; until then an update check reports that the build is unsigned rather than
updating silently.

## Roadmap

| Milestone | Scope | State |
| --- | --- | --- |
| **M0** Shell | Tauri + Rust core, SQLite store, LavUIX/shape UI, provider catalogue, CI pipeline | ✅ shipped |
| **M1** Mail engine | IMAP/SMTP transport, credentials, folder + message sync, send, outbox retry | 🔄 code complete: incremental sync, flag read-back, server-side move/delete, Sent APPEND, threaded cache, attachments, outbox with backoff, rules — not yet run against a live mailbox |
| **M2** Power mail | OAuth2 for Google/Microsoft, IDLE push, conversation UI, FTS search UI | 🔄 code complete: PKCE sign-in with keyring tokens, XOAUTH2, IDLE supervisor, conversations, full-text search — not yet run against a live account |
| **M3** Calendar & notes | CalDAV sync, ICS import/export, invites from mail, reminders | 🔄 discovery, pull, push, ICS read/write, invite import, event editor; reminders show in the agenda and as OS notifications |
| **M4** Proton | Free-plan adapter through Proton's open-source crypto libraries | planned |
| **M5** Packaging | Signed AppImage/deb/rpm, Windows and macOS bundles, auto-update | 🔄 the deb builds on every push; the tag-driven release workflow builds deb/rpm/AppImage/nsis/msi/dmg into a draft release and has never run. Set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_UPDATER_PUBKEY` and it also signs the updater manifest; Apple and Windows signing secrets are optional |
| **M6** Power features | Command palette, tray + OS notifications, mbox/eml import, saved searches, per-account schedules | ✅ palette, tray, notifications, mbox/`.eml` import, saved searches and per-account schedules |
| **M7** Ecosystem | CardDAV contacts, JMAP provider, plugin hooks, localisation, accessibility pass, portable mode | 🔄 CardDAV contacts, a JMAP provider, tags and folders, event hooks (see below), an accessibility pass, portable mode (`TRPN_DATA_DIR`, or a `portable.txt` marker beside the binary) and an English/German catalogue for the app shell landed; the remaining views are still English |

## Hooks

Two events can run a command of your choosing, set under Settings → Sync → Commands. The command
runs through `sh -c` with the event JSON on standard input and in `TRPN_PAYLOAD`, the event name in
`TRPN_EVENT`; output is discarded and a failing command is ignored.

| Setting | Fires when | Payload |
| --- | --- | --- |
| `hooks.newMail` | A sync pass stored new messages | `accountId`, `email`, `fetched`, `folders` |
| `hooks.syncError` | A sync pass failed | `accountId`, `email`, `error` |

## Development

```sh
cd apps/desktop
bun install
bun run dev      # browser preview at http://localhost:1420 with sample data
bun run check    # svelte-check
bun run build    # production UI bundle
```

Rust is compiled **only in GitHub Actions** for this project: push a branch and download the
build artifacts (`.deb`, binary) from the workflow run. The Rust job runs `cargo fmt --check`,
`cargo clippy -D warnings`, and the store/core test suites, and commits `Cargo.lock` when absent.

## Security & privacy

- Everything lives in a local SQLite database under the app data directory; there is no server.
- Account passwords live in the OS keyring (Secret Service, Keychain, Credential Manager), never in
  the database or the repository.
- No telemetry, no analytics, no crash reporting, no cloud sync.
- Mail HTML is sanitised in Rust before it reaches the UI: scripts, frames, form controls, and
  remote images (tracking pixels) are stripped, links are marked `noopener noreferrer`.
- The app never asks for wallet keys, seed phrases, or signing material — that feature is not
  part of trpn.mail.

## Contributing

Issues and pull requests are welcome. Please keep the two invariants intact: the UI stays native
(no Electron) and the store stays local-first. Run `bun run check` before opening a PR; Rust
checks run in CI.

## Credits

- Provider marks come from [simple-icons](https://simpleicons.org) (CC0) and each vendor's own
  favicon asset; brands remain the property of their owners.
- Typefaces: Sora and Heming, bundled under their respective open licences.
- Icons: [Lucide](https://lucide.dev).

## License

[MIT](LICENSE).
