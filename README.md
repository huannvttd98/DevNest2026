# DevNest

All-in-one Desktop Workspace for Developers — SSH connection manager + terminal (Phase 1–2).
Built with Tauri 2 · Vue 3 · TypeScript · Rust · Tailwind CSS · xterm.js · russh · SQLite.

- Requirements: [devnest-requirements.md](devnest-requirements.md)
- Plan & progress: [docs/PLAN.md](docs/PLAN.md)

## Features (current)

- **SSH Connection Manager** — create / edit / delete connections, groups, filter, move between groups.
- **Authentication** — password, private key (OpenSSH, PEM, PuTTY `.ppk`; Ed25519 / ECDSA / RSA),
  key from a file path or stored in the DevNest vault, optional passphrase, or an **SSH agent**
  (Windows OpenSSH agent / Pageant, `ssh-agent` on macOS; also hardware keys held by the agent).
  An OpenSSH user certificate next to the key file (`<key>-cert.pub`) is used automatically.
- **Two-step login** — servers that ask more after the first method (`AuthenticationMethods
  publickey,keyboard-interactive`, PAM password + one-time code, Duo, `publickey,password`) show the
  server's question in a dialog while the session waits; the connection's password answers a
  `Password:` prompt by itself. Codes are never saved. Not supported: `hostbased`, GSSAPI/Kerberos.
- **Test connection** from the form, with clear error messages (unreachable, timeout, auth failed, bad key…).
- **Host key verification (TOFU)** — unknown keys must be confirmed; a changed key shows a MITM warning.
- **Prompts on demand** — missing password / passphrase is asked at connect time, optionally saved.
- **SSH Terminal** — xterm.js, multiple tabs (rename, close, Ctrl+Tab), resize sync, search,
  copy/paste, clickable links (Ctrl+click), disconnect detection and reconnect that keeps scrollback.
- **SSH file download** — open a *Files* tab from the active terminal (one per server), browse remote files and local
  folders, then use Download or drag a remote file to a local folder. The remote list shows modification time,
  owner/group, and permissions; creation time is unavailable with SFTP v3. Preview remote `.doc` and `.docx`
  files in the app. Replacing an existing file requires confirmation.
- **Scripts** — built-in scripts can be viewed in the app and run in a connected terminal:
  *PHP execution – check* (is only `index.php` executable on each Nginx/Apache vhost?) and
  *PHP execution – fix (Apache)* (preview, then apply / roll back one server-wide rule with configtest
  and automatic revert). The script is uploaded
  over SFTP to a private `/tmp` file that is deleted as soon as it starts; optional `sudo`.
  Sources live in `src-tauri/scripts/` and are compiled into the app.
  **Run on servers…** runs a script on many saved connections at once (4 in parallel, over an exec
  channel; connects/disconnects as needed, asks for missing passwords one at a time, `sudo -n` for
  non-root users) and merges the results into one table that can be copied to Excel / Sheets.
  **My scripts**: create, edit, duplicate (also from a built-in script) and delete your own bash
  scripts in the app (stored in the local database), import a `.sh` file, pass arguments (`$1`, `$2`…)
  and optionally declare result columns so that `value|value` lines are merged into one table.
- **Notes & commands** — save commands you use often and free-text notes (local database). Click a
  command to paste it into the active terminal without pressing Enter (▶ runs it, or copy it);
  a multi-line paste into a shell without bracketed paste asks first. Notes are global or linked to
  one server (listed first while its terminal is active), with folders, pinning and search.
- **Info panel** (toggle) — host, port, user, auth, status, host-key fingerprint.
- Dark / light / system theme, loading / empty / error states.

## Data & security

All data is **local** (no server):

| OS | Location |
|---|---|
| Windows | `%APPDATA%\com.devnest.app\` |
| macOS | `~/Library/Application Support/com.devnest.app/` |

- `devnest.db` (SQLite, WAL) — connections, groups, known hosts, encrypted secrets.
- `backups/` — automatic DB copy before each schema migration (newest 5 kept).
- Logs: OS app log dir (`…/com.devnest.app/logs`), rotated daily, no secrets.

Secrets (passwords, passphrases, stored private keys) are encrypted with **XChaCha20-Poly1305**.
The 256-bit master key lives in the **OS keychain** (Windows Credential Manager / macOS Keychain).
Secrets are decrypted only in the Rust backend and are never sent to the UI. IDs are UUID v7 to
prepare for Export/Import (Phase 3.5).

## Development

Prerequisites: Node 24+, Rust stable (MSVC toolchain on Windows), WebView2 (Windows 11 has it).

```bash
npm install
npm run tauri dev        # run the app
npm run check            # typecheck + lint + frontend unit tests
npm run tauri build      # installers (MSI/NSIS on Windows, DMG on macOS)
```

Rust tests (unit + SSH integration against a throw-away OpenSSH container, requires Docker):

```bash
npm run test:rust        # = bash scripts/test-ssh.sh
```

> **Windows — Smart App Control:** if *Smart App Control* is **On**, Windows blocks every
> unsigned executable produced locally (Cargo build scripts, the Tailwind native addon, the app
> itself): `An Application Control policy has blocked this file (os error 4551)`.
> Turn it off in *Windows Security → App & browser control → Smart App Control* to develop locally,
> or build in CI / Docker.

## Releases & auto-update

Installed copies check GitHub Releases (`latest.json`) 5 s after start and every 6 h, and via the
↻ button in the status bar. Updates are downloaded, **verified with the update signing key** and
installed; user data (`%APPDATA%\com.devnest.app`, keychain) is kept.

Publish a new version (working tree must be clean):

```bash
npm run release:patch     # or release:minor / release:major
```

This bumps `package.json` (the single source of the app version), commits, tags `vX.Y.Z` and
pushes. [release.yml](.github/workflows/release.yml) builds Windows + macOS, signs the update
bundles and creates a **draft** GitHub Release. Review it and click **Publish release**; only then
do installed apps see the update.

One-time setup — GitHub → *Settings → Secrets and variables → Actions*:

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | content of `~/.tauri/devnest-updater.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | content of `~/.tauri/devnest-updater.password.txt` |

The public key is in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). **Back up the private
key and password**: if they are lost, already-installed apps can never be updated again. The update
key is not a code-signing certificate (SmartScreen still warns on first manual install).

## Project layout

```text
src/                      Vue frontend
  components/             sidebar, connections, terminal, tabs, info, dialogs, common
  modules/                connections & ssh (typed API wrappers, validation, prompt flow)
  stores/                 Pinia: connections, sessions, tabs, ui, dialogs, toasts, app
  layouts/AppLayout.vue
src-tauri/src/            Rust backend
  commands/               Tauri commands (the only API surface of the UI)
  database/               SQLite, migrations, repositories
  services/               connection use-cases (secrets + credentials)
  ssh/                    client (connect/auth/host key), terminal (PTY), manager (lifecycle)
  vault.rs                envelope encryption, OS keychain
  secret.rs               redacting, zeroizing secret type
scripts/test-ssh.sh       dockerized Rust test-suite incl. SSH integration tests
```
