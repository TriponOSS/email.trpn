# trpn.mail

Fast native desktop mail client (Tauri 2 + Rust core + Svelte 5), with calendar and notes.
Not Electron: UI renders in the system WebView, backend is Rust + SQLite.

## Constraints

- Rust is built **only in GitHub Actions** (`cargo` is not run on the owner's workstation).

## Layout

- `crates/core` — domain types and the provider catalog (`google`, `microsoft`, `proton`,
  `proton-bridge`, `icloud`, `fastmail`, `yahoo`, `zoho`, `gmx`, `mailbox-org`, `posteo`, `custom`).
- `crates/store` — SQLite (WAL + FTS5) schema and storage layer, unit tests.
- `apps/desktop/src-tauri` — Tauri shell and IPC commands.
- `apps/desktop/src` — Svelte 5 UI (Heming font, dark default, shadcn-style tokens/components).
- `.github/workflows/ci.yml` — UI typecheck/build, Rust fmt/clippy/test, Linux deb package.

## Dev workflow

```sh
cd apps/desktop
bun install
bun run dev      # browser at http://localhost:1420 with mock data (no Tauri needed)
bun run check    # svelte-check
bun run build    # production UI bundle
```

Full desktop builds (`bun run tauri build`) run in CI; download the deb/binary from the workflow
artifacts.

## Status (M0)

- UI shell: main nav in the top bar, contextual sidebar lists, Mail / Calendar / Notes / Settings views.
- Mail opens on the combined inbox and labels each message with the address it arrived on.
- Mock backend in browser; real SQLite-backed IPC when built with Tauri.
- Provider catalog + Add account dialog persist an account record locally.
- Mail sync (IMAP/SMTP, OAuth2), Proton API adapter, CalDAV, and reminders are M1+.
