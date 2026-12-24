# Installation and Deployment

Configuration reference for Roamgate. For a guided walkthrough and private
remote access, see the [tutorial](./TUTORIAL.md#networking).

## Requirements

- A running Herdr server, or let Roamgate [set one up](#managed-herdr-setup).
  Roamgate uses Herdr's default sockets (`~/.config/herdr/herdr.sock` and
  `herdr-client.sock`; named pipes under `%APPDATA%\herdr\` on Windows).
- Release binaries need nothing else: `roamgate` is one native (Rust)
  executable with the web app and Ranger model clients embedded. Source builds need
  [Bun](https://bun.sh) 1.5.0+ (the web app) and a stable Rust toolchain.
- On Windows, local Git features and conversation mode's `!` shell lines need
  [Git for Windows](https://gitforwindows.org/): its Bash is found from Git on
  PATH or a standard Program Files or per-user install.
- On Windows, the files and folders Roamgate keeps private (0600 and 0700 on
  Unix: the login token, the session secret, the review agent socket's
  folder) get an access list with your account alone, without inherited
  entries; what is created in such a folder inherits it. A file system
  without access lists (FAT) keeps what it has, with a warning in the log.

### Windows limits

A server running on Windows serves its local Herdr only: it cannot open
[SSH profiles](#multiple-and-remote-herdr-connections), and `roamgate node`
does not run there. A Windows machine reached over SSH from a Linux or macOS
server gets terminals and Herdr operations; file, Git, worktree, worktree hook
and agent-history features need a Unix host, and Ranger can only read status
and terminal output there.

### Herdr compatibility

| Herdr                            | Support                              |
| -------------------------------- | ------------------------------------ |
| 0.7.0–0.8.2 (protocols 14–20)    | Legacy terminal mode                 |
| 0.9.0 and 0.9.4 (protocol 22)    | Endpoint terminal mode (recommended) |
| Protocol 21 and unknown versions | Rejected                             |

Do not downgrade a live Herdr server. The [plugin](#herdr-plugin) and tab
reordering need Herdr 0.7.2+. `ROAMGATE_DISABLE_ENDPOINT=1` forces legacy mode.

Known limitations:

- Endpoint mode shares pane focus, layout, and terminal size between clients;
  only workspace/tab selection is per browser. Legacy mode shares everything and
  may take over the terminal from another client.
- Creating tabs or workspaces needs a connected terminal (except the first
  workspace in an empty session) and keeps Herdr's `terminal.new_cwd` policy.
- Pixel mouse reporting and enhanced Kitty keyboard modes are not supported.
- **OSC 52 clipboard writes** go only to the browser that typed into that
  session in the last 30 seconds. Herdr does not say which pane produced a
  write, so a late write can reach the wrong recent typist. Clipboard reads are
  disabled. OSC 52 is unavailable in protocol 22 legacy mode.
- Closing a workspace never closes its linked group. To do that, inspect the
  group and run `herdr --session <name> workspace close <workspace_id> --group`.

See [endpoint contracts](./ARCHITECTURE.md#terminal-endpoints).

## Install a release

Releases include Linux, macOS, and Windows binaries for x86-64 and ARM64, and
a Linux x86-64 musl build. Each archive (`.tar.xz`, `.zip` on Windows) holds
`roamgate`, `VERSION` and `THIRD_PARTY_LICENSES.md`.

On Linux/macOS the checksum-verifying installer writes `~/.local/bin/roamgate`.
On Linux x86-64 it installs the musl build when `ldd` is musl's (Alpine).
There the installer and `roamgate update` need `curl` (`apk add curl`).

```bash
curl -fsSL https://github.com/powerfooI/roamgate/releases/latest/download/install-roamgate.sh | sh
```

The installer then sets up Herdr ([managed Herdr setup](#managed-herdr-setup):
`roamgate herdr setup`), unless `ROAMGATE_SKIP_HERDR=1`; where no user service
can run it (a container, no user bus) it starts Herdr in the background
instead (`roamgate herdr setup --no-service`). A Herdr failure leaves Roamgate
installed and prints what to run. Under `sudo` it leaves Herdr to your own
user. Add `~/.local/bin` to PATH if the installer says so, then:

1. Run `roamgate` and keep it running. It serves on `http://localhost:8787`.
2. In another terminal, run `roamgate url`. It prints the login link,
   `http://localhost:8787/?token=...`; open it in a browser, and the token in
   it logs you in. The login page also takes that token, which stays in
   `~/.config/roamgate/auth-token` (`roamgate auth show` tells where).

`roamgate update` updates (or rerun the installer); `roamgate rollback` restores
the previous binary (`roamgate.previous`).

On Windows (10 1803 or later), the PowerShell installer does the same into
`%LOCALAPPDATA%\Programs\roamgate` and prints how to add it to PATH; Herdr has
no Windows ARM64 release, so there it says so and leaves Herdr to you:

```powershell
irm https://github.com/powerfooI/roamgate/releases/latest/download/install-roamgate.ps1 | iex
```

Then start and log in as above, with `roamgate` and `roamgate url` in
PowerShell.

`roamgate update` and `roamgate rollback` work there too: Windows cannot
overwrite a running executable. It renames `roamgate.exe` to
`roamgate.exe.previous` before installing its replacement. Restart Roamgate
to use the new version.

Installer settings go on the `sh` side of the pipe (`curl ... | <setting> sh`),
or in the environment before `irm ... | iex` on Windows
(`$env:ROAMGATE_VERSION = 'X.Y.Z'`):

| Installer setting | Example / behavior                                                   |
| ----------------- | -------------------------------------------------------------------- |
| Pin a version     | `ROAMGATE_VERSION=X.Y.Z sh` (no `v`; empty means latest)             |
| Install directory | `sudo env ROAMGATE_INSTALL_DIR=/usr/local/bin sh`                    |
| Release mirror    | `ROAMGATE_RELEASE_BASE_URL=<https URL of a flat asset directory> sh` |
| Leave Herdr alone | `ROAMGATE_SKIP_HERDR=1 sh`                                           |
| Herdr, no service | `ROAMGATE_HERDR_SERVICE=0 sh` (background, until the next reboot)    |

The release mirror is how the same lines install another build, a fork's
prerelease for example: fetch the installer from that directory and point
`ROAMGATE_RELEASE_BASE_URL` at it (`curl -fsSL <dir>/install-roamgate.sh |
ROAMGATE_RELEASE_BASE_URL=<dir> sh`, or `$env:ROAMGATE_RELEASE_BASE_URL =
'<dir>'` before `irm <dir>/install-roamgate.ps1 | iex`). CI runs these lines
against each run's own packages this way (`cargo xtask getting-started`).

## Managed Herdr setup

```bash
roamgate herdr setup
roamgate herdr status
```

If Herdr is missing, setup downloads Herdr 0.9.4, verifies its pinned SHA-256,
and installs it (`~/.local/bin/herdr`, or `%APPDATA%\roamgate\herdr\0.9.4` on
Windows x64). An existing Herdr on PATH is used as is. Setup then runs
`herdr server` as a user service: `roamgate-herdr.service` (Linux),
`dev.roamgate.herdr` (macOS), or a per-user scheduled task (Windows). The web UI
offers the same **Set up Herdr / Start Herdr** action when the local server is
unreachable.

`roamgate herdr setup --no-service` starts `herdr server` in the background
instead of a service (output in `~/.config/roamgate/herdr-server.log`, or
`herdr-server.log` beside `herdr.exe` on Windows; when the server does not
come up, setup prints that log's last line), for containers and machines without a user service manager;
it does not start again after a reboot.

Only the default local setup is supported; for SSH, named sessions, or custom
sockets, start Herdr yourself. On Windows with `HOME` set (Git Bash, for
example), Herdr looks for its sockets under `%HOME%\.config\herdr` while
Roamgate uses `%APPDATA%\herdr`: the background start passes Roamgate's
paths to Herdr, a scheduled task does not.

To remove the service:

```bash
systemctl --user disable --now roamgate-herdr.service  # Linux
launchctl bootout gui/$(id -u)/dev.roamgate.herdr      # macOS
# Windows: find the task name (dev.roamgate.herdr-<key>) in herdr-task.ps1
schtasks /End /TN "<task-name>"
schtasks /Delete /TN "<task-name>" /F
```

Then delete its definition (`~/.config/systemd/user/roamgate-herdr.service` plus
`systemctl --user daemon-reload`, `~/Library/LaunchAgents/dev.roamgate.herdr.plist`,
or `%APPDATA%\roamgate\herdr-task.ps1`).

## Transition from Herdr Studio / herdr-gui

**Herdr Studio / herdr-gui 0.6.2 and earlier cannot auto-update to Roamgate.**
Their update channel no longer receives fixes. Service, data, and plugin
migration needs Roamgate **0.7.1+**.

1. Back up the executable, service definition, and config, keeping permissions:
   `~/.config/herdr-gui/`, plus `%APPDATA%\herdr-gui\` on Windows (Windows
   also keeps settings and connections in `~/.config/herdr-gui/`).
2. Stop and uninstall the old service with `herdr-gui service uninstall` (or the
   old binary's `service uninstall`). Stop any unmanaged processes too. Never
   leave both services enabled.
3. Install Roamgate and run `roamgate service install`. It refuses to run while
   a legacy service exists, even with `--force`.
4. Check status, login, and connections. To roll back, uninstall with the new
   binary and restore the old binary and service.

On first use, Roamgate copies missing tokens, settings, and connections into
`~/.config/roamgate` (`%APPDATA%\roamgate` on Windows), and service install
copies `herdr-gui.env` to `roamgate.env`. Existing new files always win. The
copy is one-way; stop old processes first. Files at custom
`HERDR_GUI_SETTINGS_PATH`/`HERDR_GUI_CONNECTIONS_PATH` locations are not copied.
Browser preferences carry over only when the URL (host and port) is unchanged.
Migrate the [plugin](#herdr-plugin) separately.

After an in-place update from 0.7.0, the new CLI manages an old service only if
it is the single unmodified generated definition for this executable. Otherwise
(custom, ambiguous, or missing definitions), use the previous binary or the
native service manager.

### Repository and website addresses

The project lives at [powerfooI/roamgate](https://github.com/powerfooI/roamgate)
and <https://roamgate.dev/>. Old `powerfooI/herdr-studio` URLs redirect.

### Install historical Herdr Studio

The [legacy installer](../scripts/install-herdr-gui.sh) installs `herdr-gui`
only and must be pinned to a historical tag:

```bash
curl -fsSL \
  https://github.com/powerfooI/roamgate/releases/download/v0.6.2/install-herdr-gui.sh \
  | HERDR_GUI_VERSION=0.6.2 sh
```

## Herdr plugin

The plugin (ID `roamgate`; `herdr.studio` in 0.7.0) needs Herdr 0.7.2+ and Git.
It uses the standalone executable, so Bun is not required.

Install a published release (0.7.1 or newer):

```bash
herdr plugin install powerfooI/roamgate --ref vX.Y.Z
```

The installer verifies the package checksum, version, and platform before
replacing the executable in `server/`. To upgrade, run the same command with the new tag;
`herdr plugin update` stays on the original tag.

For an unreleased checkout, build before linking, and rebuild after updates:

```bash
git clone https://github.com/powerfooI/roamgate.git
cd roamgate
bun scripts/studio-plugin.ts build-source
herdr plugin link .
```

Plugin actions manage the same [user service](#run-as-a-user-service):

```bash
herdr plugin action invoke roamgate.start      # install/start
herdr plugin action invoke roamgate.url        # login URL
herdr plugin action invoke roamgate.status
herdr plugin action invoke roamgate.restart
herdr plugin action invoke roamgate.uninstall  # remove service, keep data
```

Actions run asynchronously; check `herdr plugin log list --plugin roamgate`, or
open the panel with `herdr plugin pane open --plugin roamgate --entrypoint panel`.
After updating the plugin, reopen the panel before Start or Restart.

**Migrating from `herdr.studio`:** uninstall its service, close its panes, then
run `herdr plugin disable herdr.studio` and `herdr plugin unlink herdr.studio`.

## Basic runtime configuration

Flags override environment variables, which override defaults. Release binaries
ignore `.env` files: export variables, pass flags, or edit the service
environment file. `roamgate --help` lists everything.

| Flag                                    | Environment variable           | Default                                           |
| --------------------------------------- | ------------------------------ | ------------------------------------------------- |
| `--host <addr>`                         | `HOST`                         | `127.0.0.1`                                       |
| `--port <n>`                            | `PORT`                         | `8787`                                            |
| `--password <pw>`                       | `ROAMGATE_PASSWORD`            | Generated token                                   |
| None                                    | `ROAMGATE_PIN`                 | Disabled; see [PIN login](#optional-pin-login)    |
| `--tls-cert <path>`                     | `ROAMGATE_TLS_CERT`            | Disabled; PEM chain                               |
| `--tls-key <path>`                      | `ROAMGATE_TLS_KEY`             | Disabled; PEM key                                 |
| `--socket-path <path>`                  | `HERDR_SOCKET_PATH`            | Default control socket                            |
| `--client-socket-path <path>`           | `HERDR_CLIENT_SOCKET_PATH`     | Default render socket                             |
| `--ssh-host <user@host>`                | `HERDR_SSH_HOST`               | Disabled; Linux/macOS only                        |
| `--session <name>`                      | `HERDR_SESSION`                | Default session                                   |
| `--public-dir <path>`                   | `PUBLIC_DIR`                   | Embedded assets                                   |
| `--log-level <level>`                   | `ROAMGATE_LOG_LEVEL`           | `info`                                            |
| `--notification-source <herdr\|status>` | `ROAMGATE_NOTIFICATION_SOURCE` | `herdr`                                           |
| `--profile`                             | `ROAMGATE_PROFILE=1`           | Disabled; see [profiling](#performance-profiling) |
| `--profile-duration <seconds>`          | `ROAMGATE_PROFILE_DURATION`    | `30` (1-300)                                      |
| `--profile-dir <path>`                  | `ROAMGATE_PROFILE_DIR`         | `<data dir>/profiles`                             |
| `--open`                                | `OPEN_BROWSER=1`               | Disabled                                          |

| Other environment variable                             | Purpose                                                                                                                                             |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ROAMGATE_UPDATE_BASE_URL`                             | HTTPS update mirror directory                                                                                                                       |
| `ROAMGATE_DISABLE_UPDATE_CHECK=1`                      | Disable update checks                                                                                                                               |
| `ROAMGATE_RESTART_SUPERVISOR=0\|1`                     | Override supervisor detection                                                                                                                       |
| `ROAMGATE_DISABLE_ENDPOINT=1`                          | Force legacy terminal mode                                                                                                                          |
| `ROAMGATE_DISABLE_SSH_MASTER=1`                        | Give every SSH host command its own login; see [SSH transport](./ARCHITECTURE.md#ssh-transport)                                                     |
| `ROAMGATE_ALLOW_SSH=1`                                 | Connect SSH profiles even with a `$HOME` other than the account's (a test server's own HOME)                                                        |
| `ROAMGATE_ALLOW_FILE_REVEAL=1`                         | Enable [host file reveal](#host-file-reveal)                                                                                                        |
| `ROAMGATE_UPLOAD_MAX_BYTES`                            | Max terminal upload size (default 100 MiB)                                                                                                          |
| `ROAMGATE_UPLOAD_RETENTION_HOURS`                      | Upload retention (default 24)                                                                                                                       |
| `ROAMGATE_SETTINGS_PATH`                               | GUI settings file (one per bridge)                                                                                                                  |
| `ROAMGATE_CONNECTIONS_PATH`                            | Connection profiles file                                                                                                                            |
| `ROAMGATE_ASSISTANT_DIR`                               | Ranger data directory                                                                                                                               |
| `ROAMGATE_REVIEW_DIR`                                  | Review sessions and agent sockets                                                                                                                   |
| `ROAMGATE_WEB_PUSH_PATH` / `ROAMGATE_WEB_PUSH_SUBJECT` | [Web Push](#web-push-notifications)                                                                                                                 |
| `ROAMGATE_NOTIFICATIONS_PATH`                          | [Notification feed](#android-notification-feed) (default `notifications.json`)                                                                      |
| `ROAMGATE_NODE_ORIGINS`                                | Node page origins (comma separated) allowed to fetch `/api/` with CORS, added to those [`roamgate setup node`](#node-pages) records in the settings |

Legacy `HERDR_GUI_*` names still work; the `ROAMGATE_*` name wins, even when
empty.

```bash
roamgate                                # loopback, generated token
roamgate --host 0.0.0.0 --port 8787     # all interfaces, generated token
```

Prefer `ROAMGATE_PASSWORD` over `--password`. Passwords must be 8-1024
characters; use 15+ for anything beyond a trusted private network. See
[Security](../SECURITY.md#trust-model).

### Optional PIN login

For a server reachable only through a trusted VPN or private network, set
`ROAMGATE_PIN` to 6-12 digits (environment or service file only; there is no
flag) and restart. The login form then starts in PIN mode, with the
password/token still available. Changing the PIN signs out all browsers. See
[PIN security](../SECURITY.md#optional-pin-login).

### Host file reveal

**Off by default.** With `ROAMGATE_ALLOW_FILE_REVEAL=1`, local profiles accessed
over loopback get **Reveal on host** and **Open folder on host**, which open the
file manager on the Roamgate host. SSH profiles and non-loopback clients are
refused. **Tunnelled or reverse-proxied loopback clients count as local too**,
so enable it only if every such client may open windows on the host.

### Native HTTPS

Pass a PEM certificate chain (leaf first) and its unencrypted key:

```bash
roamgate --host 0.0.0.0 --port 8443 \
  --tls-cert /path/to/cert-chain.pem \
  --tls-key /path/to/private-key.pem
```

Invalid files stop startup instead of falling back to HTTP. HTTPS only adds
encryption. Authentication stays the same. The local CLI verifies the
listener certificate before sending a login token. Include the service host
in the certificate, or the loopback address for a wildcard listener
(`127.0.0.1` for `0.0.0.0`, `::1` for `::`).

For LAN testing with [mkcert](https://github.com/FiloSottile/mkcert) (use your
host's real LAN IP):

```bash
mkcert -install
mkcert -cert-file cert.pem -key-file key.pem localhost 127.0.0.1 ::1 192.0.2.10
roamgate --host 0.0.0.0 --port 8443 \
  --tls-cert "$PWD/cert.pem" --tls-key "$PWD/key.pem"
```

Every device must trust the CA: copy only `rootCA.pem` (from `mkcert -CAROOT`),
**never `rootCA-key.pem`**. On iOS, install the profile and enable it under
Settings > General > About > Certificate Trust Settings. Clicking through
certificate warnings does not enable PWA features. Restart after renewing
certificates; services need absolute paths.

## Ranger model connection

Open **Preferences > Ranger > Models & credentials** from the main menu or
the gear in Ranger. Choose a **Provider** and **Sign in** or **Enter API key**.
Pick a default model and select **Save settings**. Then open **Workspace access**
in the Ranger group, select the workspaces Ranger may use and save that selection.

- **Claude Code** runs Ranger's turns on the bridge's `claude` command, signed
  in as it is (a Claude subscription or API key), with the Opus, Sonnet or
  Haiku model; its effort follows the thinking level. It is listed when
  `claude` is on the bridge's `PATH`. Claude Code's own tools, MCP servers,
  skills and hooks are off: it gets only Ranger's tools.
- Under **Credential source**, **Ranger connection** keeps a separate store.
  **Shared Pi credentials** uses Pi's `auth.json` and `models.json` for the
  bridge account. Switching sources takes effect immediately and clears the
  provider and model selection. Workspace permissions stay the same.
- **Custom models** add an OpenAI- or Anthropic-compatible endpoint; use a
  separate provider ID per endpoint.
- Sign in to Codex or Kimi with a device code. For other model APIs enter
  an API key or set the provider's key in the server environment. Imported
  credentials that require shell commands are unsupported.
- **High-permission mode** in **Workspace access** grants every workspace and
  skips confirmations. Workspace content may be sent to the model provider.
  High-permission settings saved by older versions keep their selected
  workspaces until you confirm the all-workspaces option once.
- On Windows SSH hosts, Ranger can read status and terminal output only.

Ranger runs as the bridge's OS account and keeps its data (credentials,
conversations, and scheduled tasks) in `~/.config/roamgate/assistant/`
(`%APPDATA%\roamgate\assistant\`, or `ROAMGATE_ASSISTANT_DIR`). It may contain
secrets: keep it private, use one bridge per directory, and stop the bridge
before backing it up. **Upgrades can migrate `tasks.sqlite` irreversibly**, so
older builds cannot open it: back up the directory before upgrading if you may
roll back.

Ranger can read completed turns from an older `durable/<id>/execution.sqlite`
without changing it. It saves subsequent turns in `durable/<id>/native.json`.
Older builds cannot read these new turns. Finish active runs before upgrading.
For interrupted legacy turns or remote actions, check the outcome and send
a new request if needed. Ranger will not automatically repeat these actions.

### Connect an existing agent

Add a provider to `models.json` in the assistant directory (merge it with
existing entries). Use the agent's full A2A 0.3 JSON-RPC endpoint. For example,
a service on the bridge's loopback interface could use this configuration.

```json
{
  "providers": {
    "my-agent": {
      "api": "a2a-jsonrpc",
      "baseUrl": "http://127.0.0.1:8081/agent",
      "models": [{ "id": "agent" }]
    }
  }
}
```

Select **Ranger connection**, choose **my-agent**, enter its bearer token
with **Enter API key** and select **agent**. Use HTTPS for a remote host.
Roamgate does not start or manage the agent. The agent receives the user's
text and its own conversation ID. It can act with its own permissions.
Its text replies cannot request local tools. The endpoint must support
blocking [message/send](https://a2a-protocol.org/v0.3.0/specification/#71-messagesend).
Streaming, background task polling and remote cancellation are unsupported.
Stopping a local request may leave work running on the agent.

See [Ranger](../FEATURES.md#ranger) and [contracts](ARCHITECTURE.md#ranger).

## Web Push notifications

1. Use trusted HTTPS (or loopback HTTP). On iOS/iPadOS 16.4+, open the installed
   Home Screen app.
2. Enable **Task notifications** and grant permission. **Task needs
   attention** (an agent waits for you, a review asks for you) is on;
   **Task completed** (finished work) is off until you turn it on.
   **Background push** confirms the device is enrolled.

`roamgate push test` sends a test notification to every enrolled device. Push is
on by default; setting `ROAMGATE_WEB_PUSH_SUBJECT` to an empty value disables it
(otherwise it is an optional `mailto:` or HTTPS contact). After upgrading,
reload each browser/PWA once so the new notification worker is active.

VAPID keys and subscriptions live in `~/.config/roamgate/web-push.json`
(`%APPDATA%\roamgate\web-push.json`). **Keep it private and backed up**;
replacing it requires every device to re-enroll.

Delivery needs outbound HTTPS to the browser's push service (Apple, Google,
Mozilla, or Microsoft); no inbound port is needed. The bridge and Herdr must stay
running. By default (`--notification-source herdr`, Herdr 0.9+), Roamgate relays
Herdr's own notifications, matching its toasts and suppression rules. With
`status` (or older Herdr), Roamgate watches agents go from working to
blocked/done. Delivery is best-effort; messages expire after five minutes.

Turning notifications off revokes the subscription on the server first. Changing
the password does not revoke devices. Notification text can appear on lock
screens.

### Android notification feed

The Android app keeps one WebSocket, `/api/notifications/ws`, open from a
foreground service and posts the same notifications natively, with Allow and
Deny on agents' permission prompts; no FCM or Google service is involved. It
logs in like a browser; the feed needs nothing on the server. The last 200
events of the last day are kept in `~/.config/roamgate/notifications.json`, so
the app catches up after a reconnect or a server restart; a new install (or
cleared app data) starts with no history, only what comes next.

A phone that also has Roamgate installed from its browser would notify twice:
enable **Don't send Web Push while the Android app is connected** in that
browser's **Task notifications** settings. Push to that browser then pauses
while the app is connected (heard from within 70 s) and resumes when it is not.
The contract is in [Notification feed](./ARCHITECTURE.md#notification-feed).

### Local notification testing

`http://localhost` and `http://127.0.0.1` are secure contexts, so notifications
work without TLS. Use an isolated data directory and browser profile. To test
end to end, enable **Task notifications**, ask Ranger for a monitoring task with
**Let Ranger decide**, confirm it, and use **Run now**. The parity suite's
scenario covers scheduling and deduplication, but not real browser delivery:

```sh
cargo test -p roamgate-parity --test scenarios -- assistant/proposal-notifications
```

## Logging

Logs have one line per event. `info` covers lifecycle events and failures. Use
`--log-level debug` (or `ROAMGATE_LOG_LEVEL=debug`) temporarily; debug logs can
include paths and IDs, but never URL tokens. `roamgate service logs -f` follows a
managed service.

### Latency samples

At `debug`, the server logs one line per Herdr control call (`herdr call`:
method, sizes, `total_ms`, `connect_ms`, `first_byte_ms` from request write to
first response byte), per ssh child exit (`ssh process exited`: caller `tag`,
`connection`, `master=true` for multiplexed commands, `host`, `code`, `total_ms`, live children, and
`startup_failures` for sshd `kex_exchange_identification` drops), and per typed
character echo (`terminal echo`: `input_to_surface_max_ms`,
`surface_to_send_ms`). The echo sample runs to the pane's next surface, which
other output can trigger first, so it is an upper bound; a character with no
surface within 5 s is not sampled. Tags ride on the argv array itself, so an
argv copied before it is spawned logs as `untagged`. Attach phases appear in `endpoint connected`.

The browser keeps its samples off by default. Add `?debugLatency` to the page
URL, or run `localStorage.setItem("roamgate:debugLatency", "1")` and reload,
then show the console's Verbose level. Lines start with `[latency]`: `refresh`
and `refresh call` per connection and method, `terminal echo` with
`input_to_frame_ms`, and `attach watchdog fired`.

### Performance profiling

Run a short CPU capture on a spare port, then reproduce the slow interaction in
that instance:

```bash
roamgate --host 127.0.0.1 --port 8788 --profile --profile-duration 30 --open
```

The capture stops automatically and writes a private directory under
`--profile-dir` containing `summary.txt` (CPU, memory, event-loop delay, hottest
functions) and `cpu.json` (the server's samples, **not** Chrome's
`.cpuprofile` format). Functions are sampled on Linux and macOS, CPU time and
memory are read on Linux; a Windows capture has its timing only. Files may
contain source paths; review before sharing and delete when done. Release
binaries are stripped: for readable function names, profile a build with symbols
(`CARGO_PROFILE_RELEASE_STRIP=false cargo build --release -p roamgate`). For
services, set `ROAMGATE_PROFILE=1` in the environment file, restart, and remove
it afterwards.

### Contract recording

`ROAMGATE_CONTRACT_RECORD=1` (or a directory path) makes the server and the CLI
record their external traffic as JSONL under `<data dir>/contract-record`:
browser, voice, notification and call-signalling WebSocket messages, HTTP
exchanges, agent socket and Ranger MCP calls, CLI runs and the processes the
server starts (arguments and exit codes, not their output or environment). It
is off by default and costs nothing when unset. Recordings are redacted before
they are written: credential keys and values (passwords, PINs, cookies, tokens,
forge and API keys, push endpoints, URL passwords, the server's own secrets)
become `[redacted:<tag>]`, terminal bytes and keystrokes keep only their
length, and long strings are cut. Files are 0600 in a 0700 directory, rotate at
`ROAMGATE_CONTRACT_RECORD_SEGMENT_MB` (32) and the oldest are removed past
`ROAMGATE_CONTRACT_RECORD_KEEP_MB` (1024). They still hold conversation text and
file paths: keep them private.

`bun run contract:record check` validates a recording against `contract/` and
reports mismatches, unknown fields and unlisted messages (with no contract, it
only builds a shape census to compare with `--baseline`); `list` shows the
recorded sockets and `seed --sock <id>` turns one into a scenario seed.

## Multiple and remote Herdr connections

The connection selector in the title bar adds, tests, connects, edits, and
removes profiles shared by all browsers; each browser picks its own.
`roamgate connections` does the same from a terminal. Disconnecting never stops
Herdr.

![Connection selector with local and SSH profiles](./screenshots/multi-connection-selector.png)

**SSH profiles** need an already-running remote Herdr and an OpenSSH alias or
`user@host`. Put ports, keys, and jump hosts in `~/.ssh/config`; Roamgate stores
no SSH secrets. Verify host keys and make sure non-interactive login works. Leave
socket paths empty to use the remote defaults. SSH profiles need a Linux/macOS
bridge; a Windows bridge supports local profiles only.

**What a Linux/macOS SSH host needs:** a POSIX shell, and `python3` (standard
library only) on the login shell's `PATH`. Roamgate installs no binary on SSH
hosts; it runs shell scripts and Python 3 programs there: the review client and
conversation mode's pane holder (`~/.cache/roamgate/bin/roamgate-review` and
`roamgate-hold`, installed when the connection starts), the Herdr control
relay, file moves, the Codex transcript lookup, agent tab titles and the
installer of the claude start hook. A host without `python3` still connects,
with Herdr's calls through a plain forward (slower), and without those
features. A node host (`"node": true`, below) needs it as well: its agents run
the same Python clients. The machine Roamgate runs on needs no Python: there
`roamgate-review` and `roamgate-hold` are the `roamgate` binary itself, run
under those names (`roamgate review ...` and `roamgate hold ...` are the same).

**Windows SSH hosts:** choose **Windows** as the remote OS, install Herdr 0.9.1+
(including its `conpty/` directory), and start the session first. The SSH shell
must be able to run `powershell.exe`. Roamgate looks for `herdr.exe` on PATH and
in `%LOCALAPPDATA%\Programs\Herdr\bin\`, or you can set its path and session
name. Terminals and Herdr operations work; file, Git, worktree, and agent-history
features need a Unix host. Run Herdr and the SSH user at the same privilege
level: an elevated Herdr 0.9.4 server rejects ordinary clients unless started
with `--allow-unelevated-clients`.

Profiles are stored in `~/.config/roamgate/connections.json`
(`%APPDATA%\roamgate\connections.json`). `auto_connect` controls whether a
profile connects at startup. Transient SSH failures retry; authentication and
host-key failures do not. A Unix-host SSH profile holds two connections to its
host: the terminal tunnel and a command master shared by file, Git, search, and
upload commands; Roamgate keeps at most eight of these command sessions per
host, within sshd's default `MaxSessions 10`. A Windows-host profile opens one
connection per bridged socket client and has no command master. GUI preferences live in `settings.json` beside it.
Give each bridge on the same account its own `ROAMGATE_SETTINGS_PATH` (an
absolute, stable path; changing it requires logging in again).

**Node link:** an SSH profile on a Linux/macOS host can be served through the
host's own Roamgate node (the **Node link** switch in the connection form,
`"node": true` in `connections.json`; the node does not run on Windows). The
server then runs `~/.local/share/roamgate-node/bin/roamgate node --stdio` on
the host over the profile's command master and sends Herdr's control calls,
its event subscription, its terminals and host commands (Git, files,
transcripts) through that one link, where they run as local calls on the host.
The host's agent socket (`roamgate-review`, conversation mode's holders) is
the node's too, instead of the master's reverse forward. When the node is
missing, fails to start, does not answer within 8 seconds or speaks another
node contract, the server logs `node unavailable, using the SSH tunnel` once
and the profile works as one without the link; a link that drops
mid-connection falls back the same way (terminals reconnect through the
tunnel, the agent socket is forwarded by the master again) and is brought back
in the background. The connection form shows the link's state: up with the
node's version, or why it uses the tunnel. [`roamgate setup node`](#node-pages)
installs the node. The link's contract is
[contract/wire/node-link.md](../contract/wire/node-link.md).

Connection flags or variables such as `--ssh-host` create a read-only
`legacy-default` profile:

```bash
roamgate --ssh-host user@host
```

Explicit socket flags/variables override the SSH tunnel paths. See
[isolation](./ARCHITECTURE.md#connection-isolation) and
[SSH transport](./ARCHITECTURE.md#ssh-transport).

## Node pages

A node page is Roamgate served by an SSH host's own node, beside the home: a
browser on that machine uses it (terminals and Herdr stay local there) while
the home keeps the shared state (Work, reviews, settings), and a browser on
that machine that opens the home is sent to it
([architecture](./ARCHITECTURE.md#node-pages)). One command on the home sets
it up:

```bash
roamgate setup node <profile or host> --tailscale
roamgate setup node <profile or host> --public-origin https://box.example.net
```

The connection form's **Set up node page** (an SSH profile's edit form) runs
the same setup on the server and shows its steps. It:

1. finds the host's system and architecture over SSH (macOS or Linux, arm64 or
   x86_64; a Windows host is refused);
2. installs this home's version of `roamgate` there, as
   `~/.local/share/roamgate-node/versions/<version>/` with one `bin` symlink
   switched in a rename: this home's own executable when the host has the same
   platform (with its web app), else the release of this home's version for
   the host's platform (checked against its manifest's sha256). `--binary
   <file> [--web <dir>]` installs a build of your own for the host instead,
   `--keep-binary` keeps the one it has. Three older versions are kept for a
   rollback;
3. copies this home's `auth-token` and `session-secret.json` to the node's
   `~/.config/roamgate-node/` once, so the same password and cookies work on
   both;
4. gives the page an HTTPS address on the home's site: `--tailscale` runs
   `tailscale serve` on the host (its tailnet name, `https://<host>.<tailnet>.ts.net`),
   `--public-origin <url>` takes the address of a reverse proxy you set up to
   the host's `127.0.0.1:<port>` (`--port`, default 8787). The page needs to
   be on the home's site: opened at its loopback address it offers this one;
5. writes and starts `roamgate node --listen 127.0.0.1:<port> --home <this
   home> --public-origin <address>` as a user service: a launchd agent on
   macOS (`~/Library/LaunchAgents/dev.roamgate.node.plist`, its log
   `~/Library/Logs/roamgate-node.log`), a systemd user unit on Linux
   (`~/.config/systemd/user/roamgate-node.service`; `loginctl enable-linger`
   keeps it up while you are logged out). A changed unit is loaded again
   (bootout and bootstrap, or daemon-reload); a new binary restarts it;
6. turns the profile's node link on (adding an SSH profile for a host that has
   none) and records the page in this home's settings (`node_pages` in
   `settings.json`), which lets the page read this home's `/api/` (CORS) and
   send its browsers there; `--home-origin` gives the address browsers open
   this home at, when the host's node was not given one already;
7. checks it end to end: the page's `/healthz` on the host and at its address
   (from this home, else from the host, with a warning, when this home's
   network does not reach it), the node link and the page it reports, that a browser on
   the host would be sent there, and that Claude starts signed in on the host
   (`--no-probe` skips it). When a check fails after a new binary, the host
   goes back to the version before.

Run it again at any time: it changes only what differs from what it would set
up, and says what it changed; a node installed by hand with the same layout is
recognised and adopted. `--check` changes nothing and says what a run would
change. `--remove` stops and deletes the service, the versions and the copied
secrets (the node's data stays), turns off the `tailscale serve` it set up,
turns the node link off and drops the page from the settings. With a server
of this home running, the command asks it to run the setup (it holds
`settings.json` and `connections.json`); otherwise it writes them itself.

`roamgate update` updates the node pages it set up to the same version after
the home, with the same checks and rollback, one node at a time. On the host,
`~/.local/share/roamgate-node/roamgate-node status`, `versions`, `rollback
[<version>]` and `restart` look after the node by hand.

`ROAMGATE_NODE_ORIGINS` still adds node page origins of its own, for a node
not set up by this command.

## PWA instance names

**Preferences > Instance > Title suffix** turns `Roamgate` into, for example,
`Roamgate - Home` in the page title and PWA name, so several servers are easy to
tell apart. The suffix (up to 32 characters) is saved on the server and shared by
all viewers. Set it before installing the PWA; already installed apps (especially
on Android) may keep the old name until the browser updates the manifest or you
reinstall.

## Reviews

Agents use `~/.cache/roamgate/bin/roamgate-review`, which Roamgate installs on
this machine and on each SSH host when the connection starts. On this machine
it is a link to the `roamgate` binary (on Windows, `roamgate-review.exe`, a
hard link or a copy of it); on an SSH host it is the Python client, which needs
`python3` there, and SSH hosts must allow stream-local forwarding (sshd's
default); a host without either only loses the review client. Merge request
reviews use the `glab` login on the checkout host, like the PR/MR status card.

### Export and import of the Reviews' state

What the Reviews panel authors lives in `settings.json` (`mr_reviews`: the
order, pins, removals, overrides, saved views, requests not proposed yet,
groups and workspaces headed upstream, efforts, merge rules, and the forge
hosts list, followed projects and suggestion hints) and, per upstreaming effort,
in `~/.config/roamgate/mr-reviews/efforts/<id>/` (`ledger.json` and the
append-only `history.jsonl`). To keep or move it:

```sh
roamgate reviews export --out reviews.json   # or to stdout without --out
roamgate reviews import reviews.json         # what it would change
roamgate reviews import reviews.json --apply # change it
```

The export is stable, key-sorted JSON: the same state gives the same file,
so it diffs and versions well. It never holds secrets (keys or values that
look like tokens, passwords or private keys are dropped), nor anything read
again from the forges or derived (inference, caches, `derived.json`), nor
the Undo journal; the clones and other settings stay out (the backup of
the rest of Roamgate is a separate matter). Forge tokens stay in `glab` and
`gh`'s own configuration, never in the hosts list. An export from an older
Roamgate (version 1) has no hosts, followed projects or hints, and importing
it keeps the local ones. An import lists every
added, removed and changed item, flags the ones whose local value is newer,
and changes nothing without `--apply`; it replaces the exported keys and
each effort's ledger and merges histories. The commands read the service's
`ROAMGATE_SETTINGS_PATH` like the server; a running server reads the
settings again on its next use, so reload the panel. The Reviews settings
have the same **Export** and **Import** (with the list of changes and an
**Apply** confirmation). The same export is written and committed
automatically by the [local history](#local-history).

### Permission prompts

The same client answers Claude Code's permission prompts from Roamgate (the
agent chat, or a card over the terminal) when it is registered as a
`PermissionRequest` hook in `~/.claude/settings.json` on each host:

```json
{
  "hooks": {
    "PermissionRequest": [
      {
        "matcher": "",
        "hooks": [
          {
            "type": "command",
            "command": "~/.cache/roamgate/bin/roamgate-review permission --timeout 60",
            "timeout": 90
          }
        ]
      }
    ],
    "PreToolUse": [
      {
        "matcher": "AskUserQuestion",
        "hooks": [
          {
            "type": "command",
            "command": "~/.cache/roamgate/bin/roamgate-review questions --timeout 180",
            "timeout": 210
          }
        ]
      }
    ]
  }
}
```

In conversation mode (`ROAMGATE_HEADLESS=1`) both hooks print nothing:
Roamgate asks over the headless process's own permission channel instead.

The `PreToolUse` hook answers Claude's multiple-choice questions
(`AskUserQuestion`) the same way: a form with each question's choices (or
several) and a field for one's own answer; the answers go back as the tool's
input, so Claude Code does not ask them again.

Claude Code holds its own dialog while the hook runs, so the hook waits only
while a browser is connected, for `--timeout` seconds at most (60 by
default); unanswered, the terminal asks as usual. Outside Herdr, or without
Roamgate, it returns at once.

### Starting claude in conversation mode

**Preferences > Sessions > Start Claude in conversation mode** (the
`claude_start_mode` key of `settings.json`: `terminal`, the default, or
`conversation`) makes a `claude` started by hand in a Herdr pane go to
conversation mode once it is up. Nothing is set up by hand: once the
setting is `conversation`, Roamgate adds this `SessionStart` hook to
`~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`) on this
machine and on each SSH host it connects to, beside the hooks already
there:

```json
{
  "matcher": "startup|resume",
  "hooks": [
    {
      "type": "command",
      "command": "~/.cache/roamgate/bin/roamgate-review claude-start",
      "timeout": 10
    }
  ]
}
```

A settings file that is not plain JSON is left alone (the log says so); add
the entry by hand then. The hook stays when the setting goes back to
`terminal`: it then does nothing. Remove the entry to take it out.

The hook prints nothing and does not wait: it tells Roamgate which pane and
session started (a claude started or resumed, not `/clear`, not `claude
-p`), and Roamgate hands the session over as the chat's switch does, once
Claude shows its empty prompt: `/exit`, then the pane holder. `claude`,
`claude -c` and `claude --resume <id>` keep their session; `--model`,
`--permission-mode`, `--add-dir` and the other flags the terminal keeps on
a hand-back go to the headless process too. A prompt given on the command
line runs in the terminal, and the session moves once that turn ends.
Claude stays in the terminal when its prompt box has text in it, when it
is started with `ROAMGATE_CLAUDE_START=terminal` in its environment, and
when its pane's session went back to the terminal less than a minute
before (the claude the holder resumes on a hand-back has that variable
set, so it is never taken again at once). Enter in the pane, or the
chat's switch, takes a session back to the terminal as usual.

### Claude Code mod

**Configuration > Integrations > Claude Code mod** installs Roamgate's
Claude Code mod on the connection's host (this machine, or the SSH host).
It needs Claude Code 2.1.304 or newer (`claude update`) and a Unix host.
**Install** runs Claude Code's own command there:

```sh
claude plugin install roamgate --marketplace ~/.cache/roamgate/claude-plugins --scope user
```

Roamgate keeps that folder up to date (it writes it at start, beside the
review client); Claude Code reads the plugin from it in place, so a Roamgate
update reaches a session when it starts or at `/reload-plugins`. **Remove**
runs `claude plugin uninstall roamgate@roamgate` and removes the
marketplace. The same commands can be run by hand.

With the mod, a Claude session in a Herdr pane receives what Roamgate has
for it (review and chat comments, other sessions' messages, companion
errands, the usage-limit resume, Retry) as prompts submitted once Claude is
idle, instead of typed into the terminal; a message for a session you
stopped with Esc waits until your next prompt's turn ends. Roamgate also
learns exactly when turns start and end, when Claude waits on you, and its
model, context and plan usage (shown by the profile chip). A session
without the mod (another agent, an older Claude, the mod not installed) is
typed into as before. Every session with the mod, conversation mode
included, also has Roamgate's tools (`mcp__roamgate__*`: `review_reply`,
`review_add`, `agent_message`...) and the commands `/rg-review` and
`/threads`; Claude prefers the tools to the `roamgate-review` client, which
stays for other agents. To allow the tools explicitly in your permission
rules, add `mcp__roamgate__*`. A running session takes a new version of the
mod at `/reload-plugins`. Start one claude without it with
`ROAMGATE_CLAUDE_MOD=off claude`. An organization policy that admits only
its own mods keeps it from loading; Roamgate then types as before.

### Stopping idle conversations

**Preferences > Sessions > Stop idle conversations** (the
`conversation.idle_stop_minutes` key of `settings.json`, a whole number of
minutes from 0 to 1440, 30 by default, 0 for never) stops the headless
claude of a conversation-mode session that sat idle that long, checked once
a minute; its pane holder stays, and so does the chat. The next message
starts it again (`--resume`) and is then delivered once:

```json
{ "conversation": { "idle_stop_minutes": 30 } }
```

A session is never stopped while a turn runs, a permission or question
waits for you, background work (a background command, a subagent) or a
`!` line runs, messages wait in its queue, a voice socket is open or was
used in the last 10 minutes, the voice companion has a job on it, or
another session's message reached it in the last 10 minutes.

### Denying unanswered permissions

**Preferences > Permissions & trust > Deny unanswered permissions** (the
`conversation.permission_timeout_seconds` key of `settings.json`, a whole
number of seconds from 0 to 86400, 900 by default, 0 for never) is how long
a permission a conversation-mode agent (Claude or AGY) asks for waits in the
browser. Unanswered by then, Roamgate denies it and tells the agent nobody
answered within that time: it should do the work another way that needs no
permission if it can, and otherwise say in the chat what it needs and go on
with the rest. Claude reads this in the denial itself; ACP's answer carries
no message, so AGY gets its reject option and the same words as a message
after that turn, shown in the chat as a notice. At 0 a permission waits
until it is answered. The setting is read as each permission comes, so a
change applies to the next one. Questions (`AskUserQuestion`) keep their
own 30 minutes.

```json
{ "conversation": { "permission_timeout_seconds": 900 } }
```

Terminal-mode panes are not concerned: there Claude Code's own dialog asks
once the permission hook stops waiting (`--timeout`). Claude Code has no
setting of its own that denies every unanswered prompt after a while; its
two-minute limit applies only to the critical-path `rm` prompt in `auto`
and `bypassPermissions` modes.

## Resuming after a usage limit

When a Claude session stops on a usage limit (the 5-hour or the weekly
one), in a terminal or in conversation mode, on any connection, Roamgate
resumes it once the limit resets. Set it in
**Preferences > Sessions > Resume sessions after a usage limit**, or
under `limit_resume` in `settings.json`:

```json
{
  "limit_resume": {
    "enabled": true,
    "margin_seconds": 60,
    "message": "The usage limit has reset. Continue where you stopped, and restart any background agents or workflows that failed because of the limit (resume workflows from their run id)."
  }
}
```

- `enabled` (default `true`): `false` leaves paused sessions to you; they
  still show as paused, with **Resume now**.
- `margin_seconds` (a whole number from 0 to 3600, default 60): how long
  after the reset the message is sent.
- `message` (at most 4000 characters, default above): what the session is
  sent, as if you typed it: typed into the terminal's Claude when it is
  idle, or queued in conversation mode, waking a session that sleeps. The
  default also asks it to restart the background agents and workflows the
  limit stopped.

A session is resumed only while its transcript still ends on that limit
(not when you resumed it yourself), and once per reset: if the limit stops
it again with the same reset time, it waits for you; a new reset schedules
it again. Each paused session offers **Resume now** and **Don't resume**,
which holds that session until **Resume at the reset** undoes it. Roamgate
keeps, by session id, the reset each session was seen paused by, the reset
it was resumed for and **Don't resume** in `limit-resume.json` in its data
directory. After a restart it resumes the pauses it saw before their time,
up to a day late; a pause whose time passed before Roamgate saw it (the
server or that connection was down) waits for **Resume now**.

## Agent profiles

A profile says how Roamgate starts Claude Code: mostly the environment it
starts with (another endpoint, its token, the models of Claude Code's model
slots), and optionally another program. The built-in **Claude** profile is
plain `claude`; with no other profile, every agent starts exactly as it
always did. Edit them in **Preferences > Profiles & accounts**,
or under `profiles` in `settings.json`:

```json
{
  "profiles": {
    "list": [
      {
        "name": "Team GLM",
        "agent": "claude",
        "env": {
          "ANTHROPIC_BASE_URL": "https://ai.example.com",
          "ANTHROPIC_AUTH_TOKEN": {
            "file": "~/.config/roamgate/secrets/ai-token"
          },
          "ANTHROPIC_MODEL": "glm-5p3",
          "ANTHROPIC_DEFAULT_OPUS_MODEL": "glm-5p3",
          "ANTHROPIC_DEFAULT_SONNET_MODEL": "glm-5p3",
          "ANTHROPIC_DEFAULT_HAIKU_MODEL": "glm-5p3-flash",
          "ANTHROPIC_SMALL_FAST_MODEL": "glm-5p3-flash",
          "CLAUDE_CODE_SUBAGENT_MODEL": "glm-5p3"
        }
      }
    ],
    "default": "Claude",
    "return_after_reset": false
  }
}
```

- `agent` is the agent (`claude`, `codex`, `agy` or `maki`); `command`
  names another program (default: the agent's own, `claude`, `codex`,
  `agy` or `maki`); `unset` lists variables to remove.
- A `maki` profile names its `model`, `provider/model` as maki's
  `--model` takes it (`"model": "team/kimi-k3"`): maki runs on its
  providers' keys (`providers.toml`, `maki auth`), so its profile is the
  model it starts on, and it has no accounts. The settings list what
  `maki --no-plugins models` lists as its choices.
  A profile that sets `ANTHROPIC_AUTH_TOKEN` or `ANTHROPIC_API_KEY` also
  removes the other one, `CLAUDE_CODE_OAUTH_TOKEN` and the Bedrock/Vertex
  switches, so the pane's own key never goes with it; one that sets
  `ANTHROPIC_BASE_URL` removes the Bedrock/Vertex switches.
- A value is text, or `{"file": "<path>"}`: a secret file Roamgate reads
  (its final newline dropped) each time it starts the agent. The file must
  be readable by its owner only (`chmod 600`); Roamgate refuses it
  otherwise. Browsers see the path, never the value, and logs name only the
  variables. Keep tokens in files: plain values are shown in the settings.
- `default` (the built-in Claude unless set) is what new sessions, the
  Claude in conversation mode, the reviews' Claude (in the review
  workspace and in a request's home), Ranger's Claude Code turns, the
  reviews agent and the voice helpers (front, router, cleaner, research,
  tools) start with. `claude_command` in `voice.json` still wins
  for the voice helpers.
- For a profile with `ANTHROPIC_BASE_URL`, the settings list its server's
  models (`GET <base>/v1/models`, with its token as both `Authorization:
  Bearer` and `x-api-key`, kept an hour, embedding models left out) as
  choices for the model slots, and warn about a configured model the server
  no longer offers. The built-in Claude offers its aliases.
- A usage limit is read from the end of the session's transcript: the
  newest assistant record, when it is Claude Code's limit message (or an
  API 429), and only until its reset time (Claude Code's `resetsAt` when
  the record has it, else the time the message gives, read from when it
  was hit). **Retry** sends `continue` on the same profile.
- `return_after_reset`: after a usage limit sent a session to another
  profile (**Continue with**), it goes back to the default once the reset
  time the limit message gave has passed, checked each minute (when idle;
  else at the next check). With an account chain, it also takes back
  what the chain moved (see [the account chain](#the-account-chain)).

Each session can run with another profile (**Run with**): Roamgate
remembers that choice by session id (`session-profiles.json` in its data
directory). A session in the terminal is exited with `/exit` when idle and
resumed (`--resume`, same transcript) with the profile; one in conversation
mode has its headless process restarted with it. Switching between Claude
and another Anthropic-compatible backend keeps the conversation both ways,
thinking turns of either side included. Claude Code resumes a session on the model
it last answered with; when the new profile's endpoint does not have that
model (`kimi-k3p1-pro` back on Claude), Roamgate starts the session with
`--model`: the last model it had on that endpoint, else the profile's own
model, else `opus`. Once the session answered there, its own model choice
(`/model`) holds again. A `/model` in conversation mode is kept the same
way: the next starts use it until the session has answered with it, and
a `--model` the pane's Claude was started with gives way to it.

### Account profiles

An account profile is one sign-in of its agent, so that several Claude,
Codex or Antigravity accounts can be used side by side. Choose
**Preferences > Profiles & accounts > Add account** and enter a name,
agent and unique account ID. **Add profile** also supports a launch
configuration without a separate sign-in. An account profile adds
`"account": {"id": "<id>"}` (1 to 40 lower-case letters, digits, `-` or
`_`; two profiles cannot share one) to a profile, which may still set
`command`, `env` and `unset`:

```json
{
  "profiles": {
    "list": [
      { "name": "Work", "agent": "claude", "account": { "id": "work" } },
      { "name": "Perso", "agent": "claude", "account": { "id": "perso" } },
      { "name": "Codex", "agent": "codex", "account": { "id": "codex" } },
      { "name": "Agy 2", "agent": "agy", "account": { "id": "second" } }
    ],
    "default": "Work"
  }
}
```

Each account has a directory of its own in the data directory,
`accounts/<agent>/<id>/`, made (0700) and prepared each time the agent
starts there; the sign-in stays in that directory.

An account runs only the sessions that chose it: a session started or
moved on it (its profile menu, the command menu's Run with, a chain
move), or started from Roamgate's launcher while it is the default (until
it restarts: choose the account in the session's menu to keep it). A
session that never chose one keeps your own configuration, even when the
default profile is an account, and so do Roamgate's helpers. Accounts
work on every machine: a session on an SSH connection runs on an account
too, in the directory this machine gives it there (see "Accounts on
other machines").

An account starts its agent only once its directory is complete: signed
in (Claude's `.credentials.json` holding a sign-in, but on macOS where the
Keychain holds it; Codex's `auth.json`) and, for Claude, a `.claude.json`
(seeded from yours, or empty when you have none; Claude Code fills in the
account's identity on its first start). Otherwise
starting or moving a session on it is refused with "account work is not
ready: ...", and a session that chose it starts with your own
configuration, its chat saying why.

- **Claude Code** starts with `CLAUDE_CONFIG_DIR=<dir>`, without
  `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` or `CLAUDE_CODE_OAUTH_TOKEN`
  unless the profile sets them. `.credentials.json` and `.claude.json` are
  the account's own. The first start seeds `.claude.json` from yours
  (`~/.claude.json`, or in your `$CLAUDE_CONFIG_DIR`) without your
  account's identity and plan caches; afterwards each start and each
  minute keep yours and every account's in step, the most recently
  written one winning for every key but the account's own (`oauthAccount`
  and the plan, organisation and model caches). A copy lacking more than
  three of another's keys, its `projects`, or the onboarding another has
  completed (a Claude Code's first start on an unseeded copy) never wins:
  it is given the keys back instead, and no key is ever deleted by keeping
  them in step. An account never starts on an unseeded copy: when yours
  cannot be read, the start is refused. A `$CLAUDE_CONFIG_DIR` or
  `$CODEX_HOME` naming an account directory is not taken for yours.
  Every other entry of your
  `~/.claude` (settings, plugins, skills, agents, commands, `projects`,
  `sessions`, `jobs`) is linked, so sessions, transcripts and settings
  are the same as yours; `projects`, `sessions` and `jobs` are made in
  `~/.claude` when missing.
- **Codex** starts with `CODEX_HOME=<dir>`, without `CODEX_API_KEY` or
  `OPENAI_API_KEY` unless the profile sets them. `auth.json` and
  `models_cache.json` are the account's own; every other entry of your
  `~/.codex` (or `$CODEX_HOME`: `config.toml`, `AGENTS.md`, prompts,
  skills, `sessions`) is linked.
- **Antigravity** (`agy`) starts with `HOME=<dir>/home` (and the XDG
  directories under it, `USERPROFILE` on Windows) and, off Windows, with
  `DBUS_SESSION_BUS_ADDRESS` naming a bus that is not there: `agy` cannot
  reach the keyring, whose one entry every home shares, and keeps the
  account's sign-in in its own token file in that home. That home links
  your `.gitconfig`, `.config/git`, `.ssh` and `.gnupg` (those you have),
  so the tools `agy` runs behave as yours; nothing else of your home is
  shared. Roamgate never reads, writes or sends an `agy` token; your own
  `agy` (with no account profile) is unchanged.

Links are symbolic links; on Windows without the right to make them,
directories are junctions and files are copied (the settings files,
`CLAUDE.md`, `config.toml`, `AGENTS.md`, plugin and skill folders), a
copied file being refreshed when yours is newer; a copied folder is
copied once and not refreshed afterwards. Where neither works, the entry
stays the account's own: a Claude account's `projects` or a Codex
account's `sessions` that could not be linked is then read by session
discovery, the agent history and the archive beside yours, as every
`agy` account's conversations are. Your own `~/.claude`, `~/.codex` and
`~/.gemini` are never changed but for the stores made when missing,
`.claude.json` kept in step and your own sign-in once it follows an
account (see "Your own sign-in").

#### Signing in

**Preferences > Profiles & accounts** shows each account's
sign-in (`settings.profiles.get`: its directory and `auth`) with **Sign
in** (again) and **Sign out** buttons; the profile editor's **Account**
field makes a profile an account profile. Wherever an account is said to
be signed out (its state there, its row in a session's profile menu, the
menu's header when the session runs on it, its card in the Usage view), a
click opens the same sign-in for it. In the Android app the sign-in link
opens in the system browser.

- **Claude**: **Sign in** gives Claude Code's own sign-in link. Open it in
  any browser (the one you use Roamgate from is fine: nothing needs this
  machine's browser), sign in to the account, and paste back the code the
  page shows (`code#state`). Roamgate exchanges it and writes the tokens
  in the account's `.credentials.json` (0600), Claude Code's format.
- **Codex**: **Sign in** gives Codex's sign-in link. Its sign-in ends on
  `http://localhost:1455/auth/callback?code=...`, a page that does not load
  when the browser is not on this machine: paste that page's address
  back. Roamgate exchanges it and writes the account's `auth.json`.
- **agy**: sign in inside `agy` itself: start a session on the profile
  (the agent launcher) and follow its sign-in there; then **Check the
  sign-in** runs `agy models` in the account's environment and keeps what
  it answers (`unknown` until then). Sign out inside `agy` too.

Roamgate keeps the Claude and Codex sign-ins alive, each minute, under a
lock per account and after reading the file again (an agent may have
refreshed it meanwhile): a Claude account's tokens are refreshed when
they expire within 20 minutes, well before Claude Code would; Claude
Code reads the file again before it uses its tokens, so a running Claude
follows (on macOS, whose Claude keeps them in the Keychain, an account a
Claude runs on is not refreshed). A Codex account's are refreshed after
seven days, a day before Codex itself would, but only while no Codex
runs on it: a refresh token is good once and a running Codex keeps its
own in memory, so it refreshes them itself. Roamgate tells an account in
use by the processes whose environment names its directory (Linux), or
elsewhere by an agent started there within the last 12 hours. The
previous `auth.json` is kept as `.roamgate/auth.last-good.json`. A refresh token the server refuses as
dead is quarantined (`needs_relogin`): it is never sent again, and the
account needs a new sign-in. Roamgate's own records of an account
(locks, quarantine, last checks) are in its `.roamgate/` and hold
fingerprints, never tokens.

MCP server logins (Claude Code keeps them with the sign-in, as
`mcpOAuth` in `.credentials.json`; on macOS in the accounts' Keychain
items) are kept as one live copy per machine: every 5 seconds each
server's freshest login reaches every Claude account, a login a
conversation's own directory refreshed included, and a sign-out from
one server in any of them removes that login from all. Some servers
(mcp-auth-proxy among them) rotate the refresh token on each use and
refuse the spent one after a minute, so a copy left behind would sign
that account out. Each store is written under Claude Code's own locks on
its directory, never with an older login over a newer one. Your own
`.credentials.json` is only read (once it follows an account, see "Your
own sign-in", it is that account's file).

#### Usage

Each signed-in account's usage is read by one scheduler in Roamgate,
whatever the number of browsers: about every 90 seconds (with jitter;
after a failure it waits longer, up to 15 minutes, and it keeps a
server's `Retry-After`).

- **Claude**: Anthropic's `api/oauth/usage` (the 5-hour and 7-day
  windows, each per-model week, extra usage) and, hourly,
  `api/oauth/profile` (plan, email), with the account's own token.
- **Codex**: ChatGPT's `backend-api/wham/usage` (its two windows, placed
  as 5-hour and 7-day by their length; a reached limit reads 100 %).
- **agy**: Roamgate never asks Google. Every 5 minutes it runs
  `agy -p /usage` in the account's environment, which prints agy's own
  records: model group, window, percent remaining and reset time. Each
  group's windows show as `5h <group>` and `7d <group>` (agy serves
  Gemini models and, with their own windows, Claude and GPT models); a
  window not used yet has no reset time. An agy that prints nothing it
  can read shows `unknown`.
- **An account clauth manages** (imported from clauth, see below):
  Roamgate never asks Anthropic or ChatGPT, since two pollers with one
  token get rate limited. It reads clauth's own readings from
  `~/.clauth/status.json` (only when that file changed), Claude and
  Codex alike. When that file is missing, older than 10 minutes, or
  `clauthd` is not running, Roamgate reads the usage itself, every 5
  minutes instead of 90 seconds.

Each reading has a status: `fresh`, `cached` (the last reading, from
before a restart, or kept when the server rate limits Roamgate),
`failed`, `rate_limited`, `auth_expired` (signed out, or the token
refused) or `unknown`. The readings are kept in
`accounts/usage.json` in the data directory, so a restart shows the last
ones. Browsers read them with `agent_profile.account.usage` and are then
told what changed, once for all of them (the `account_usage` push); the
agent profiles settings show each account's windows as bars with their
reset times, and where the reading comes from (clauth or Roamgate).
An account with no reading yet says why: "Rate limited, waiting for a
first reading" or "Reading from clauth".

The **Usage** view (`Option+U` / `Alt+U`, the menu, or the header's usage
chip) shows every account's reading, the chain, the sessions that spent
each account (`agent_profile.account.sessions`, named by their pane or
their transcript's title) and the chain's recent moves
(`agent_profile.account.switches`, kept in `accounts/switches.jsonl`, the
last 500). Roamgate records which account each session runs on, from when it
starts or finds the session there until it moves to another profile
(`accounts/sessions.json`). **Sessions this week** on an account
(`agent_profile.account.sessions`, any window) lists those sessions with
the tokens their transcripts record while they ran there. The quota
itself is the account's: sessions on one account share its windows.

#### The account chain

Account profiles can form a chain under `profiles.chain`, with any other
profile whose usage Roamgate reads, whatever its agent: your own agy (a
plain `agy` profile, read as `agy/own`) can be a step, and a session
reaching it goes on in agy. A profile with no usage to read (an endpoint
or API key profile, the built-in Claude) cannot. A step without an
account runs on your own sign-in and configuration: it has nothing to
prepare and is always ready, and is never the default of a session that
did not choose it.

```json
{
  "profiles": {
    "default": "Work",
    "chain": {
      "accounts": ["Work", "Perso", "Codex", "Agy 2"],
      "auto_switch": true,
      "five_hour_line": 95,
      "weekly_line": 98,
      "lines": { "Perso": { "five_hour": 90 } },
      "preferred": "Perso",
      "preferred_days": [0],
      "last_resort": "Agy 2",
      "walk": "chain"
    }
  }
}
```

- An account is past its lines when a live window (its reset still
  ahead) reaches the 5-hour line (5-hour windows) or the weekly line (the
  week, each per-model week and agy's group weeks), or when its recent
  readings say it will within about two readings. An account's own
  `lines` win over the chain's; no account is used past 100 %.
- The next account is the first of `accounts` with headroom (`walk`:
  `chain`), the one whose weekly window resets first (`soonest_reset`),
  or the one with the most headroom (`most_headroom`); `preferred` comes
  first on its `preferred_days` (0 is Sunday; none: every day), and
  `last_resort` only when no other account has headroom. Signed-out
  accounts are skipped.
- The global default account is `profiles.default` (the default radio in
  the settings): the sessions you start from Roamgate's launcher run on
  it; sessions that never chose an account are left on your own
  configuration. With `auto_switch`, each minute it moves to the next
  account when its
  account crosses a line (and back to the preferred account on its days),
  and the live sessions on the account it leaves move with it. A session
  pinned to its account (**Pin to** in its profile menu, or **Move to**
  an account) stays there until the account reaches 100 %.
- With `auto_switch`, a session a usage limit stops goes on with the next
  account instead of only waiting for the reset; a stop from before the
  session's last move, or within 45 s after it (an earlier account's),
  moves nothing. Without a chain for it,
  a conversation goes on with `conversation.fallback_agent`, as before.
- A move to an account of the same agent resumes the same session there
  (its transcripts are shared). A Claude conversation started on an
  account runs on a configuration directory of its own on its machine
  (`<data>/accounts/claude-sessions/<session>`, linked to the account's),
  so a move to another Claude account with the same command, model and
  environment swaps the sign-in under the running process, at any time,
  busy or not, with no restart, as clauth does: on Linux at once; on a
  Mac, where the sign-in is the directory's own Keychain item, Claude
  Code takes the new one within about 30 s. A session on another
  machine is swapped there by its node. This needs Claude Code 2.1.223
  or later, which saves a refreshed sign-in only over the one it spent;
  on Windows, with an older Claude Code, or when Claude Code is in the
  middle of a refresh for more than 10 s, the process restarts instead.
  A pane holder lives as long as its pane, across Roamgate's updates: for
  one older than this (it does not say `session_dirs` in its status),
  Roamgate prepares the session's directory itself when the holder runs
  on its machine (Linux) and starts the session there, so such a pane's
  session moves to its own directory at its next start or restart.
  Any other conversation's process
  restarts on the new account once idle, a terminal's Claude exits and
  resumes when idle
  (a busy one is left, and tried again at the next minute). A move to
  another agent goes through conversation mode's handoff to that agent,
  on the chain's first account of it with headroom; a terminal session
  cannot change agent and is left as it is. A conversation's chat says
  "Continued on <account>", and every move is logged with the reading
  that caused it.
- With `return_after_reset`, what the chain moved off an account (past a
  line, a usage limit, a sign-out) goes back: each minute, the global
  default, each unpinned session and the account your own sign-in follows
  return to the earliest account of `accounts` before their own that is
  ready again, so the later accounts (a personal one last) serve only
  while the earlier ones are spent. Ready: signed in, a reading at most 15
  minutes old (a rate-limited poll keeps showing the last one, as
  cached), no line crossed or projected, and each window it uses either
  reset since the move or 5 points under its line. A session returns
  when idle (tried again each minute, as any move), within its agent
  unless conversation mode runs it; a move you made (**Move to**, the
  Usage view's own sign-in choice) and the preferred account on its day
  stay. Each return is logged in `accounts/switches.jsonl` with `why:
  "reset"` and the reading of the account it returns to.
- A chain step can also be a model, `model:<family>` (`model:astra`):
  a Claude conversation launched through an endpoint that serves other
  models too (a profile whose `env` sets `ANTHROPIC_BASE_URL`, such as
  Roamgate's proxy) stays in the same process and switches its model
  live to the newest `gpt-<version>-<family>` that endpoint lists (its
  `-fast` variant left out), as /model does. Its usage is your own
  Codex sign-in's: with that spent, the step is skipped. Sessions not on
  such an endpoint (a terminal, another agent, an endpoint without the
  model) skip it. A session a usage limit stops is told `continue` on
  the new model; your own sign-in's sessions take the step when no other
  Claude account has headroom. Leaving the step (a return once the
  account resets, a move) sets back the model the session had chosen;
  `accounts/model-steps.json` keeps what the step replaced. A step can
  have its own `lines`, and is never `preferred` nor `last_resort`.
- The account your own sign-in follows moves with the chain too (see
  below).

#### The Claude proxy

Roamgate runs its own Claude API proxy, `roamgate proxy serve` (the
`roamgate` binary's `proxy` command, crates/roamgate-proxy, brought in
from claude-code-proxy), as a process of its own on `127.0.0.1:18765`.
Claude panes reach it through a launch profile whose `env` sets
`ANTHROPIC_BASE_URL` to that address (the usual **Proxy** profile, made the
default launch profile). For Claude models it picks the account per
request from the account chain's pool: the chain's Claude accounts and its
model steps, in the chain's order (for example office, work,
model:astra, perso).

- The pool serves this machine only: a request from another host is
  refused (403), whatever address the proxy binds (`CCP_BIND_ADDRESS`),
  since the pool spends the user's own accounts with no key of the
  client's.
- Each member is judged as the chain judges it, from Roamgate's usage
  readings: open while no live window is past its line (or projected to
  cross it). An account with no 5-hour window (a plan without one) is
  judged on its weekly window alone.
- A conversation (Claude Code's session id, its subagents included)
  stays on the member that served it while that member is open, so its
  prompt cache stays warm. A new one takes the first member 5 points
  under its lines once the conversations just sent there took 2 points
  each.
- A usage limit (429) or a refused sign-in before the first byte is
  streamed is replayed on the next member; the member stays out until the
  reset its answer names.
- A model step (`model:astra`) is reached only after the accounts before
  it are at their lines: the request goes to the Codex backend with the
  family's newest model (`gpt-6.3-astra`), translated, and the answer says
  so (`x-claude-code-proxy-backend: codex`). A conversation returns to an
  earlier account once the chain would return to it (a window of it reset,
  15 minutes on the step at least).
- When every member is full the request waits, up to
  `profiles.proxy.hold_when_full_minutes` (default 15; 0 refuses at once),
  then fails as a usage limit naming the first reset.
- Every answer names its member in `x-claude-code-proxy-account`, and the
  proxy logs each choice (`pool account chosen`, with the request, session,
  account and model) and each refusal it replays.

The proxy reads the accounts' tokens from Roamgate's account directories
(`.credentials.json`, the Keychain on macOS) on each request and never
refreshes them: only Roamgate holds and refreshes tokens. While the pool
serves Claude sessions, the chain does not move them between accounts
itself. Its other backends are those of claude-code-proxy (Codex, Kimi,
Cursor, Grok, OpenCode Go, Antigravity, and named Anthropic-compatible
upstreams such as a LiteLLM gateway), configured as before in
`~/.config/claude-code-proxy/config.json`; a named upstream stays outside
the pool.

```json
{
  "profiles": {
    "launch": "Proxy",
    "proxy": { "enabled": true, "hold_when_full_minutes": 15 }
  }
}
```

Roamgate supervises it while a launch profile goes through it and
`profiles.proxy.enabled` is on (Settings, Profiles: **Claude through
Roamgate's proxy**). The account pool serves only while the default launch
profile goes through it; when only another profile does (for example one
running Claude Code on a GPT model through the proxy's Codex backend,
Claude itself starting as installed), Claude requests pass through on
their own credentials, as the standalone proxy did.

A node (`roamgate node --listen`) supervises its machine's proxy the same
way, from that machine's own settings and accounts: the ones in the user's
data root (`~/.config/roamgate` on macOS and Linux, where `roamgate node
accounts` keeps them), not the node's own data root. Its `state.json` and
`proxy.log` are there too.

- It starts it detached (its own process group), so the proxy outlives
  Roamgate's restarts and deploys; its output goes to
  `<data>/proxy/proxy.log` and what Roamgate last saw of it to
  `<data>/proxy/state.json`.
- It checks `/healthz` every 10 seconds and starts it again after two
  failed checks. Until it answers, new Claude panes start on the direct
  path (without the proxy's `ANTHROPIC_BASE_URL`, on the pane's own
  account).
- When Roamgate runs a new binary, the new proxy binds the shared port
  (`SO_REUSEPORT`) and the old one gets SIGTERM: it stops accepting and
  exits once its requests are done. On Windows the old one is asked to
  drain (`POST /control/drain`) before the new one binds.
- With the switch off, new Claude panes take the direct path; a running
  proxy keeps serving the panes that use it.

A proxy that is not Roamgate's on the port (an older standalone
claude-code-proxy) is left alone and used as it is: stop it before
Roamgate takes over. On Linux the standalone one ran as the
`claude-code-proxy.service` systemd user unit:

```sh
cp ~/.config/systemd/user/claude-code-proxy.service \
  ~/.config/systemd/user/claude-code-proxy.service.bak
systemctl --user disable --now claude-code-proxy.service
```

and on macOS as a launchd agent (a Homebrew service, or a plist of your
own under `~/Library/LaunchAgents`): copy its plist to a `.bak`, then
`launchctl bootout gui/$(id -u) <plist>` (or `brew services stop
claude-code-proxy`). Roamgate starts its own at its next check.

#### Your own sign-in

Roamgate owns every Claude and Codex sign-in it knows of, and runs your
own Claude Code and Codex on one of them: a plain `claude` (or `codex`) in
a terminal pane, and a session that never chose an account, run on the
account your own sign-in follows. `accounts/own.json` names it per agent;
the **Usage** view shows it ("Your own Claude Code (~/.claude) runs on")
and changes it (`agent_profile.account.own {agent, profile}`, `null`:
none). A take-over from clauth sets it to the account clauth ran your
own sign-in on.

- Your `~/.claude/.credentials.json` (`~/.codex/auth.json`) is then a
  link to that account's sign-in, made at once and checked each minute:
  Roamgate's own refresh of the account is what your own Claude Code
  uses. The file it replaced the first time is kept as
  `.credentials.json.before-roamgate-<YYYYMMDD-HHMMSS>`, and your
  `.claude.json` takes the account's identity (`oauthAccount`).
- Claude Code saves its credentials by writing a new file, which replaces
  the link. Each minute such a file is kept as
  `.credentials.json.replaced-<YYYYMMDD-HHMMSS>`, its MCP logins and, when
  Claude Code refreshed the sign-in itself (written at least two minutes
  after the link last moved, fresher than the account's), its sign-in are
  taken into the account, and the link is made again.
- With `auto_switch`, it leaves an account past its lines for the next of
  the same agent (and goes back to the preferred account on its days), as
  the default does; a usage limit in a session on your own configuration
  moves it on too. Each move is in the switch log (`kind: own`). A
  running plain `claude` picks the new account up when it next reads its
  sign-in; a plain `codex` keeps its sign-in in memory, so Roamgate does
  not refresh the Codex account your own sign-in follows while a plain
  `codex` runs (Linux).
- Without an account set, your own sign-in is left as it is. Where
  Roamgate itself runs on macOS, Claude Code keeps it in the Keychain:
  only Codex's follows there. On every other machine your own sign-in
  follows the same account (see "Accounts on other machines").

#### Accounts on other machines

The machine Roamgate runs on (the home) owns every Claude and Codex
sign-in and is the only one to refresh them; the other machines its SSH
connections reach (nodes or not) get them from it. They need Roamgate's
node installed (`roamgate setup node <host>`, see "Node link"): the home
runs `~/.local/share/roamgate-node/bin/roamgate node accounts` there (over
the node link when it is up, else over ssh), the sign-ins on its standard
input, never in an argument or a log. A host without it refuses an account
("Roamgate's node is not installed on <host>"); a Windows host takes
none. agy accounts stay on the machine that holds them.

- **Starting or moving a session there on an account** gives the
  account to that machine first: its directory there,
  `~/.config/roamgate/accounts/<agent>/<id>/`, is prepared as the home's
  (that machine's own configuration linked in, the account's identity
  given) and gets the home's current sign-in (`.credentials.json` or
  `auth.json`, 0600; only the sign-in, that machine's MCP logins are its
  own); the session starts there with that directory. On macOS Claude
  Code reads its sign-in from the login Keychain: the account's goes to
  the item Claude Code reads for that directory,
  `Claude Code-credentials-<first 8 hex digits of the SHA-256 of its
  path>`, through `/usr/bin/security`, run as a one-shot launchd job in
  your GUI session (an ssh login cannot reach the unlocked Keychain).
  Each write reads the item first and replaces only the sign-in (its MCP
  logins stay), is read back and compared, and bytes that are not
  Claude Code's JSON are kept in `accounts/keychain-kept/` (0600) before
  the item is written again. A copy there Roamgate never wrote is kept as
  `.before-roamgate-<date>` (an item: in `accounts/keychain-kept/`) the
  first time it is replaced. A default account that cannot be given there
  starts the launcher's session on your own configuration instead.
- **Each minute** the home goes over every such machine: the accounts it
  gave there, and those your own sign-ins follow, get the home's sign-in
  when it changed (a refresh here), and a sign-in an agent refreshed
  there by itself (it changed since Roamgate wrote it there and is
  fresher than the home's) is taken into the home's account, then given
  to every other machine. The home does not refresh a Codex account a
  Codex runs on there. `accounts/machines.json` records what each
  machine holds (directories and fingerprints, no token); each machine
  records what the home last wrote there in its `accounts/machine.json`.
- **Your own sign-in there** follows the same account as on the home
  (see "Your own sign-in"): on Linux `~/.claude/.credentials.json` and
  `~/.codex/auth.json` become links to the account's files there, a file
  found in their place kept as on the home; on macOS the
  `Claude Code-credentials` item your own `claude` reads takes the
  account's sign-in, its MCP logins kept, what it held before kept in
  `accounts/keychain-kept/`, and a sign-in Claude Code refreshes there by
  itself goes back to the account (two minutes after Roamgate wrote it,
  as on the home). When the chain or you move your own account, every
  machine follows within the minute. Not while clauth's daemon runs on
  that machine (`~/.clauth/clauthd.pid`): clauth switches that sign-in
  itself there; stop it to let Roamgate do it.

#### Moving from clauth

When `~/.clauth` is there, **Preferences > Profiles & accounts** offers its accounts (`agent_profile.import.scan`): "clauth
accounts found: import them?", a checklist of its Claude and Codex
profiles (API key profiles are not accounts and are left out), and your
own agy when `~/.gemini/antigravity-cli` is there. **Import**
(`agent_profile.import.apply`):

- makes each chosen profile an account profile of the same name (Codex
  ones as Codex accounts), and your own agy a plain `agy` profile, which
  runs as it does now (its home and sign-in untouched);
- carries clauth's chain over: `fallback_chain` (Claude's, then Codex's)
  as the account chain's order with auto-switch on, each profile's
  `fallback_threshold` and `weekly_threshold` as its 5-hour and weekly
  lines, the `preferred` profile and its `preferred_days`, the
  `last_resort` profile and `walk_order`. The default profile is left as
  it is (make an account the default in the settings if you want it). An
  existing chain keeps its own settings and gains the new accounts at its
  end; a profile already named so is left as it is;
- makes each imported account's directory complete at once (a Claude
  account's `.claude.json` seeded; while it is clauth's active account it
  also takes its identity, `oauthAccount`, from your `.claude.json`); one
  that cannot start yet (not signed in) is listed with the reason
  (`not_ready`). **Take over** completes the directory the same way.

Roamgate owns the sign-ins: clauth is only what they are moved from. Two
managers must never refresh one sign-in, so until it is taken over an
imported account's sign-in stays clauth's: its `.credentials.json`
(Codex: `auth.json`) is a link to clauth's own file, which Claude Code and
Codex use and Roamgate only reads (its usage from clauth's `status.json`,
see Usage): the settings say "clauth manages this sign-in". Claude Code's
own save, which replaces the link with a file, is moved aside as
`.credentials.json.replaced-<YYYYMMDD-HHMMSS>` and the link made again (on
start, each minute and before each start). An account whose sign-in
clauth's daemon says is dead (`auth_status: "broken"`) reads as needing a
new sign-in, and the chain passes it by.

**Take over from clauth** (each account's button,
`agent_profile.import.take_over {profile}`; **Take all over**,
`agent_profile.import.take_over_all`, every one clauth still manages)
makes a sign-in Roamgate's own, without signing in again:

1. `clauth disable --yes <profile>` (`ROAMGATE_CLAUTH` names another
   program): clauth no longer refreshes the profile, reads its usage or
   switches to it. clauth refuses for its active account, for a profile a
   session of its own runs on, and for every Codex profile; while its
   daemon runs (`~/.clauth/clauthd.pid`) the take-over of such a profile
   is refused too, saying so: stop clauth (`systemctl --user stop
   clauth.service`) and take it over then, when nothing refreshes it.
2. With clauth's daemon running, it is given three seconds to read the
   change, and a refresh it is making of the profile is waited out under
   its own lock (`~/.clauth/rotation-locks/<profile>.lock`), held until
   the copy is made.
3. The newest copy of the sign-in (clauth's file; Claude Code's own save
   in the account; your own sign-in, while it is clauth's active account)
   becomes the account's own file (0600) in place of the link. What it
   replaced is kept as `<name>.clauth-<YYYYMMDD-HHMMSS>` and clauth's
   record as `.roamgate/clauth.json.taken-over-<YYYYMMDD-HHMMSS>`.
   Roamgate refreshes it from then on.
4. A sign-in clauth says is dead is quarantined: the account says **Sign
   in again**; sign it in from the settings. The account your own sign-in
   follows is set to the one clauth ran it on (see "Your own sign-in").

The take-over completes the account's directory as the import does. Once
every sign-in is taken over, clauth's service, its Herdr plugin (`clauth
herdr uninstall`) and its MCP server in Claude Code's settings can go;
`~/.clauth` stays as it is. Where no link can be made (Windows without
the right to make one) a profile is not imported: sign it in from Roamgate
instead. Nothing under `~/.clauth` is written by Roamgate itself.

On macOS Claude Code keeps its sign-in in the Keychain, not in the file.
Where Roamgate itself runs on macOS, a Claude account signed in from
Roamgate is not seen by Claude Code there yet (sign in with `/login` in a
session on the profile instead), and its state shows `unknown`. A Mac
reached as an SSH host or a node gets its Keychain items from the home
(see "Accounts on other machines").

Nothing secret is ever typed into a pane. When the profile is not plain
`claude`, what Roamgate types is `roamgate-hold --launch <token>`: the
pane's holder trades the one-use token (two minutes, that pane only) for the
program and environment over Roamgate's socket and becomes the agent. The
same goes for conversation mode's headless process and a hand-back to the
terminal. So profiles work on SSH hosts too: the secret file is read on this
machine and the environment travels to the host's holder; the program must
exist on the host.

## Voice chat

Without this setup, Speak reads replies with the browser's speech synthesis
and voice chat cannot listen (see the Speak entry in
[FEATURES.md](../FEATURES.md)). An agent chat can be spoken to and listened
to (the microphone beside its message box) when the server has a voice
helper, Roamgate's voice engine: `voice/helper`, a small Rust
program that keeps two models loaded, Whisper for speech to text
(`whispertranscriber`) and Kokoro for text to speech (`kokorosynthesizer`),
both GStreamer elements from gst-plugins-rs. The browser streams its microphone
to it over `/api/voice/ws`, or in a call by WebRTC (see "Voice calls"); the
helper tells speech from noise and silence
with RNNoise (`audiornnoise`), and `speechgate` (from the same
gst-plugins-rs branch as the Parakeet element) lets only the speech through
to the transcriber, ending each utterance when the speaker is done; the
speaker and turn models below are its properties.
`cargo build --release` in `voice/helper` makes one binary
(`voice/helper/target/release/roamgate-voice`: the helper is a Cargo
workspace of its own, with its own lockfile, outside the repository's, and
its `.cargo/config.toml` adds the C++ runtime to the link)
with GStreamer, those plugins and ONNX Runtime linked in: it downloads a prebuilt GStreamer
package once through gstreamer-rs's `binary` feature, GStreamer's official
one on macOS (about 720 MB), and on Linux (x86-64) the bundle
`voice/helper/Cargo.toml` names (about 580 MB). Whisper and the any-tts
models run on the GPU with Metal on macOS. On Linux, whisper.cpp is linked
for the CPU and its CUDA backend is a module of its own,
`lib/libggml-cuda.so` beside the binary, which the helper loads when it
starts if it is there and the NVIDIA driver is, Whisper staying on the CPU
otherwise; the any-tts models run with CUDA when the helper is built with
its `cuda` feature, which links the CUDA libraries, so that binary needs the
NVIDIA driver to start. Both need the CUDA toolkit to build.
`voice/helper/linux/build.sh [--test] [directory]` builds the Linux binary
with Podman, in a container that has the toolkit, and writes it to the
directory with, in `lib/` beside it where it finds them, Whisper's CUDA
module, the CUDA libraries and espeak-ng's library (Kokoro's phonemes), and
espeak-ng's data in `share/`: installed as a whole, it needs on the host
only the NVIDIA driver, PulseAudio's client library (`libpulse`, which
PipeWire's PulseAudio service also provides) and glibc 2.38 or newer.
`ROAMGATE_VOICE_FEATURES=` (empty) builds it without the `cuda` feature:
the any-tts models then run on the CPU and the binary starts without the
driver. A `cargo build` uses the espeak-ng installed (`brew install
espeak-ng`, or the distribution's `espeak-ng` package). The voice helper
does not build for Windows yet.

### Voice setup assistant

`roamgate setup voice`, or **Set up voice** in Configuration > Speech, sets
up the models: it detects the hardware (the GPUs with `nvidia-smi`,
`rocm-smi` and Linux's `/sys/class/drm`, `system_profiler` on macOS, and
PowerShell's video controllers on Windows; the memory and the CPU),
proposes a tier and a model for each part the helper loads, downloads the
chosen ones into `~/.local/share/roamgate/voice/models`
(`%APPDATA%\roamgate\voice\models` on Windows) and writes their paths to
`voice.json`, its other settings untouched.

The helper runs its GPU models with CUDA on Linux (an NVIDIA card and its
driver's `nvidia-smi`; the any-tts models only in a build with the `cuda`
feature, see above) and with Metal on Apple silicon; an AMD or Intel GPU is
listed but not used, as there is no ROCm or Vulkan build, and there is no
Windows helper yet.
With about 6 GB or more for the GPU, the **heavy** tier is proposed: Parakeet,
Whisper large-v3-turbo reading again, Qwen3-TTS (1.7B from 8 GB, 0.6B
below) with Kokoro-82M and Pocket TTS beside it, WeSpeaker, Smart Turn and
Qwen3 0.6B (about 7.3 GB on disk). Otherwise the **light** tier runs
everything on the CPU: Parakeet, Pocket TTS (Kokoro's int8 ONNX model under
8 GB of memory), WeSpeaker, Smart Turn, and Qwen3 0.6B from 12 GB of memory
(about 1.8 GB). Each part can be chosen on its own, or left out when
optional:

| Part (flag)                        | Options                                                                                                                | voice.json                                                            |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Speech recognition (`--speech`)    | `parakeet`, `whisper-large-v3-turbo`, `whisper-small`, `whisper-base`                                                  | `parakeet_model` or `whisper_model`                                   |
| Second reading (`--reread`)        | `whisper-large-v3-turbo`, `whisper-small`, `none` (with Parakeet only)                                                 | `whisper_model`                                                       |
| Reading voice (`--tts`)            | `qwen3-tts-1.7b`, `qwen3-tts-0.6b`, `kokoro-82m` (any-tts, GPU), `pocket-tts`, `kokoro-onnx`, `kokoro-onnx-int8` (CPU) | `tts_models` and `clone_model`, or `kokoro_model` and `kokoro_voices` |
| Stock voices (`--stock-voices`)    | `customvoice` (the reading voice's size), `none`                                                                       | `stock_model`                                                         |
| Who speaks (`--speaker`)           | `wespeaker`, `none`                                                                                                    | `speaker_model`                                                       |
| End of turn, voice (`--turn`)      | `smart-turn`, `none`                                                                                                   | `turn_model`                                                          |
| End of turn, words (`--text-turn`) | `qwen3-0.6b`, `none` (with Parakeet only)                                                                              | `text_turn_model`                                                     |

```sh
roamgate setup voice                 # asks each part, Enter keeps the proposal
roamgate setup voice --tier light --yes
roamgate setup voice --tts kokoro-onnx --yes   # change one part
roamgate setup voice list            # hardware, options, sizes, what is here
roamgate setup voice remove-unused   # delete models voice.json no longer uses
```

The files come from Hugging Face and the projects' GitHub releases, pinned
to one revision, each checked against its SHA-256 before it is put in
place; an interrupted download resumes from its `.part` file the next time,
and the setup stops before downloading when the disk has too little room.
Models voice.json already names elsewhere (put in place by hand) are
recognised by their files and kept there. Running it again changes a part
or the tier; a Qwen3-TTS entry reading a recorded voice and Kokoro's own
fields in `tts_models` are kept. `remove-unused` (**Remove them** in the
assistant) only ever deletes inside the models directory, and leaves what
voice.json names. The Claude models (`clean_model`, `dictation_model`,
`route_model`, `front_model`) are not downloads and are not changed; the
echo canceller needs no model. When the helper is not installed, the
assistant then looks for this version's prebuilt one: the release asset
`roamgate-voice-<platform>.json` (`linux-x64`, `linux-arm64`,
`darwin-arm64`, `windows-x64`; from `ROAMGATE_UPDATE_BASE_URL`'s mirror
when it is set) names the helper's archive and, on Linux, its CUDA pack
(the CUDA libraries and Whisper's CUDA module), each with its size and
SHA-256. After asking (`--yes` does not), it downloads the archive, and
the pack when an NVIDIA GPU is found (`--cuda` or `--no-cuda` decide
instead), checks them and unpacks them into the helper's directory;
`--no-helper-download` skips this, and `roamgate setup voice helper`
installs or replaces the helper alone. Without that asset it says so:
build the helper as above and install it as
`~/.local/share/roamgate/voice/roamgate-voice`, where the assistant names
it in voice.json, or pass `--helper`. From the
page, the running helper stops once nothing uses it, so the next voice
request loads the new models; after `roamgate setup voice`,
`roamgate service restart` loads them at once.

### Low-GPU voice profile

While a game or another job needs the GPU, the **low-GPU profile** has the
voice helper start with a lighter set of models, without changing
`voice.json`: the setup assistant's light tier among the models already
installed (nothing is downloaded). On the desktop's models that is
Parakeet without Whisper reading again, Pocket TTS reading on the CPU in
place of Qwen3-TTS (Kokoro's ONNX model when Pocket TTS is not installed),
WeSpeaker, Smart Turn and Qwen3 0.6B, all on the CPU: the helper takes no
GPU memory (measured: 0 MiB on an RTX 3060 Ti with a game running, against
about 5 GB for the full set). A part whose light model is not installed
takes the lightest one that is (the CPU's first), and an optional part
none; Pocket TTS is taken once voice.json reads with it (its `tts_models`
entries, which the setup assistant writes with it), as an older helper
cannot read it. Voices chosen in Voices (a Qwen3-TTS one, a stock voice,
Surprise) wait for the profile to end; each sentence is read in its
language's voice: Pocket TTS's French and English models (voices `estelle`
and `alba`), Kokoro's ONNX model, when installed, for the languages Pocket
TTS lacks (`ef_dora` for Spanish...), and one in a language none has a
voice for (German, Russian, Korean...) is replaced by a short notice
saying so, never read with another language's accent. The companion is told the voice is the light one, and
the call bar shows **Light voice**.

It is on while someone holds it, or while GameMode runs when a call
starts (`gamemoded -s`, asked on the host through `host-spawn` when the
server runs in a toolbox). Holders are kept in
`~/.local/share/roamgate/voice/low-gpu.json`, which the server follows:

```sh
roamgate voice profile low-gpu on --by gaming --now  # a game starts
roamgate voice profile low-gpu off --by gaming       # it ends
roamgate voice profile low-gpu on                    # by hand ("manual")
roamgate voice profile low-gpu off                   # every holder lets go
roamgate voice profile low-gpu status [--json]       # holders, models, GPU estimate
roamgate voice profile low-gpu models tts=kokoro-82m # a part by hand
roamgate voice profile low-gpu models --reset
roamgate voice gaming on|off|status [--now]          # the same, --by gaming
```

**Configuration > Speech > Gaming: light voice models** turns it on or off
from the page (off there lets every holder go) and says who holds it and
what the running helper has. When the profile changes, a helper doing
nothing stops at once and the next voice request starts one with the right
set. A helper serving a call or a listening keeps its models until that
ends, then stops; `--now` (or **Switch now**) restarts it at once instead:
a short notice is said on the call, which then goes on in the new helper
after a few seconds' gap. A game hook should ask with `--now` when the game
starts (the game needs the memory then) and without it when the game ends
(the full voice can wait for the call to end), and tolerate the command
failing. A call starting while GameMode runs, or after it stopped, restarts
an idle helper with the other set first.

On for a game (held by `gaming`, or GameMode running), the helper also
yields the CPU to it, as a game stutters or freezes when the voice takes
the cores it runs on. Started by `systemd-run` (`helper_wrapper`), its unit
gets `Nice=10`, `CPUWeight=20` (against the game's 100: with cgroups' CPU
controller, niceness only ranks processes within one unit) and
`IOSchedulingClass=idle`; run directly or by another wrapper, the process
started is reniced to 10. Its ONNX models (Parakeet, Kokoro, the speaker
and turn checks) share one pool of `"gaming_cpu_threads"` threads (4 by
default, 0 for no limit; the helper's `--cpu-threads`) that do not spin
between runs, where each would otherwise take one thread per core, and
Pocket TTS computes on as many threads, which park between steps rather
than spin. Another
holder (a render job) frees the GPU without lowering the helper's priority.

The helper's Linux build (`voice/helper/linux/build.sh`) yields too while
GameMode runs: `GAME_AWARE=nice`, the default, builds at nice 19 with idle
I/O, 2 Cargo jobs and 2 test threads; `GAME_AWARE=wait` waits for the game
to end; `GAME_AWARE=off` ignores it.

With `GST_DEBUG_DUMP_DOT_DIR` set in Roamgate's environment, the helper
writes its pipelines' graphs there (`roamgate-voice-speak.dot`,
`roamgate-voice-listen.dot`) when they start
and again once audio has gone through them; `dot -Tsvg` renders them.

Point `voice.json` in Roamgate's data directory (`~/.config/roamgate/` on
Linux and macOS) at the helper and the models:

```json
{
  "helper": "/path/to/roamgate-voice",
  "whisper_model": "/path/to/ggml-large-v3-turbo.bin",
  "kokoro_model": "/path/to/kokoro-v1.0.onnx",
  "kokoro_voices": "/path/to/voices-v1.0.bin"
}
```

With `"parakeet_model"`, a directory with
istupakov/parakeet-tdt-0.6b-v3-onnx's `nemo128.onnx`,
`encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx` and `vocab.txt`,
Parakeet TDT v3 transcribes in place of Whisper (then `whisper_model` is not
needed), with the `parakeettranscriber` element from the same gst-plugins-rs
branch: it writes 25 European languages as spoken, never translating, and
takes about 0.1 s for a few seconds of speech on a CPU.
Parakeet has no language setting, and on some French speech (a voice it
knows less, music under it, an English word in it) it drifts to English
words that sound alike ("Mets un peu de musique et baisse le volume" came
out "Well put the music and best of the volume"). With `whisper_model` set
too, Whisper (about 1 GB, loaded for that utterance and freed after it,
so that Qwen3-TTS keeps the GPU's memory; on macOS, loaded beside Parakeet
once something was heard and kept) hears again a final that reads as English while the conversation is in
another language (the last reply read, or the last thing said): when it
hears that language more than English, it reads the utterance again in it,
about a second more, and the log says `said in fr, not English`. Speech
really in English is kept as Parakeet wrote it, and so is French with
English words in it.
With `"speaker_model"` (sherpa-onnx's `wespeaker_en_voxceleb_resnet34.onnx`),
the voices heard in a voice chat are told apart (A, B, C...) and every
utterance is transcribed and given to the companion with who said it:
`[you 0.58]`, `[voice B, 0.07 like you]`, `[mixed: you + B]`, or
`[voice A]` while your voice is not known yet. Which voice is yours is
learnt from the conversation, never from the first sound heard: the voice
whose words the companion takes up (answers, passes on, looks up) is
yours, one whose words it leaves is not, and the companion can say so
itself (as after asking "c'était pour moi ?"). The companion answers you
and leaves background voices (a radio, a TV, people nearby) unless they
clearly speak to it; while a reply or the call's music plays, only your
voice cuts it. Without a companion, words of a voice clearly not yours, or
of someone else known, are held, not sent. The log has one line per
utterance (`voice B (92%) in 3.1 s of voice [...], similarity: A 0.05,
B 0.71`), each stretch's scores with `ROAMGATE_VOICE_DEBUG`, and the
label, route and any name given of each turn in the voice debug log.

Voice profiles: the voices heard often are kept across calls, so the
companion knows you and the people around you by name: `[Alex (you) 0.91]`, `[Theo 0.84]`,
`[voice C, maybe Theo 0.52]`, `[voice C, unknown]`, `[mixed: you +
Theo]`, with every score behind the label beside it. Your own profile
makes your voice "you" from your first words on a call, and is told to the
helper so that only your voice cuts a reply from the start. Names come
from the conversation: "c'est Theo qui parle", "that was my daughter Lou",
"moi c'est Alex"; saying a name is wrong ("non, c'est Ben") corrects
it, and what the wrong person learnt from that call is undone. A voice no
one is, heard for a while on several calls, is kept unnamed, and the
companion asks once who it is.

Each person is one file in `~/.config/roamgate/voice-profiles/` (or
`%APPDATA%\roamgate\voice-profiles\` on Windows), private to your user:
a name, a role (`user`, `family`, `other`, or `unknown` for a voice not
named yet), how much and when they were heard, and up to six voice prints,
about one per microphone or room (the phone, a headset, the desktop). A
print is a speaker embedding (256 numbers from the WeSpeaker model)
averaged over many seconds of confident speech: no audio is ever kept.
Voice prints are biometric data. They stay on this machine, are never
sent anywhere but to the local voice helper, and are only learnt from
utterances of one voice, unmixed, that are surely that person's.

To forget a person, delete their file (`grep -l '"name":"Theo"'
~/.config/roamgate/voice-profiles/*.json` finds it); to forget every voice,
delete the directory. A file deleted while the server runs stays deleted:
the next call reads the directory again and nothing is written back.

In noisy places, `"drop_other_voices": true` goes back to keeping one
voice: only the voice of whoever speaks first in a voice chat counts (learnt from
its first two seconds of speech), and other voices are dropped before they
are transcribed.
That first voice may not be yours: music, a reply played aloud, a TV or
someone else talking when the voice chat starts is then kept, and your
own words are left out instead. With it, `"speaker_reference"`, a list of
recordings of your voice (any audio file the helper decodes, a few seconds
each), your voice is learnt from them instead, whatever is heard first; give
one per language you speak, since a voice scores lower against itself in
another language, and a French sentence after an English start can be cut:

```json
"speaker_reference": ["/path/to/me-fr.wav", "/path/to/me-en.wav"]
```

The log says which voice was kept: `the speaker's voice is taken from their
reference recordings`, or `a new speaker: the first voice heard is taken as
theirs`, and with `ROAMGATE_VOICE_DEBUG` the first words heard from it. With `"turn_model"` (Pipecat's
`smart-turn-v3.2-cpu.onnx`), a pause ends speech only when the model hears
a finished turn: thinking pauses rarely cut a message, and 5 s of silence
ends one anyway (with `"text_turn_model"`, see below). With Parakeet, `"text_turn_model"` (the directory of
onnx-community/Qwen3-0.6B-ONNX: `onnx/model_int8.onnx`, `tokenizer.json`,
`config.json`) also reads what was said at each pause: words that are
clearly unfinished ("I think we should find a way to") keep the turn open,
clearly finished ones end it sooner. When the voice sounds finished but the
words keep the turn open, a pause of `"max_pause_ms"` (8000 by default, 2000
to 15000; "Longest pause before your turn ends" in Speech settings) ends it;
a question asked whole (its words end in "?") ends after 2.5 s, and a voice
that sounds surely finished after 3 s, whatever the words read like (both
never longer than that setting).
A pause whose voice does not sound finished, such as one to look for a word,
or one after "um" or "euh" (said, or heard as a short sound that added no
word), lasts up to 15 s, and any voice starts the count again. Whisper models are
whisper.cpp's ggml files; the Kokoro model and voices are
the v1.0 files of kokoro-onnx's releases. A helper built against an installed
GStreamer instead finds its plugins in `gst_prefix`, when given. The helper
starts with the first voice request and stops with the server, or after
`"helper_idle_exit_minutes"` minutes with no call, listening or speech,
giving back the memory its models hold. The next voice request starts it
again, its first sentence waiting for the models to load. Unset or 0, the
default, the helper keeps running.

`"helper_wrapper"` runs the helper through another program, to run it in a
container, as a service of its own, or with a GPU the wrapper frees for it:
a list of arguments put before the helper's command, empty by default.

```json
"helper_wrapper": ["/path/to/wrapper", "--"],
"helper_idle_exit_minutes": 10
```

The wrapper passes the helper's standard input and output through
unchanged, and gives it its environment: a wrapper that starts the helper
elsewhere passes on what the helper reads in Roamgate's
(`ROAMGATE_VOICE_DEBUG`, `ROAMGATE_VOICE_ICE_ADDRESSES`, `GST_DEBUG`).
Roamgate stops a wrapped helper by closing its standard input, which ends
it within 10 s, and signals the wrapper only if it still runs 15 s later,
since a wrapper may not pass signals on.

A `systemd-run` unit can hold the GPU through a unit of its own that
conflicts with another GPU service, which starts again when the helper
stops (an `ExecStopPost=` of the GPU unit). The helper then starts right
after a stop more often than it looks: a restart of a stuck helper, a
change of the low-GPU set, a restart of the server's core. systemd-run queues its start in `fail` mode by default, which
refuses it while that service's start is still queued ("Transaction ... is
destructive"); `--job-mode=replace` (systemd 258 or newer) cancels that
start instead:

```json
"helper_wrapper": [
  "systemd-run", "--user", "--unit=roamgate-voice", "--job-mode=replace",
  "--pipe", "--collect",
  "-p", "Requires=gpu-for-voice.service",
  "-p", "After=gpu-for-voice.service",
  "-p", "PropagatesStopTo=gpu-for-voice.service",
  "-E", "ROAMGATE_VOICE_ICE_ADDRESSES", "-E", "ROAMGATE_VOICE_DEBUG",
  "-E", "GST_DEBUG", "--"
]
```

The helper's standard output carries only its frames to Roamgate: anything
else written there goes to its standard error, in Roamgate's log. A helper that writes something
that is not a frame is restarted at once, the log showing the first bytes
it wrote. When the helper stops, each listening it had ends with what was
heard, and the page listens again on the same voice link.
With `"tts_models"`, [any-tts](https://github.com/TM9657/any-tts) models read
replies in place of Kokoro's ONNX model (then `kokoro_model` and
`kokoro_voices` are not needed), through the `anyttssynthesizer` element from
the same gst-plugins-rs branch, on the GPU. They are listed in order
of preference, and each sentence goes to the first one speaking its
language; `"model"` names each, the other fields are the element's for it:

```json
"tts_models": [
  {
    "model": "qwen3-tts",
    "path": "/path/to/Qwen3-TTS-12Hz-1.7B-Base",
    "voice_embedding": "/path/to/my-voice.json"
  },
  { "model": "kokoro", "path": "/path/to/Kokoro-82M" }
]
```

`path` is the model's directory from Hugging Face; Qwen3-TTS speaks with one
of its stock speakers (`"speaker"` or the element's `"voice"`, such as
`"ryan"`, with a CustomVoice model) or a cloned one (`"voice_embedding"`, a
Base model and a voice saved with any-tts). A model that fails to load is
left out. Kokoro's entries run on the CPU unless they name a `"device"`
(`"cuda"`, `"metal"`): on the GPU it takes memory Qwen3-TTS beside it needs
to read on an 8 GB card.

With `kokoro_model` and `kokoro_voices` too, a sentence only Kokoro reads
(Kokoro's entries alone, as when a sentence another model failed is said
again with Kokoro) is read by Kokoro's ONNX model on the CPU rather than
any-tts's Kokoro: its phonemes come from espeak-ng, as Kokoro was trained
with, where any-tts's own rules mangle French. any-tts's Kokoro still reads
it when the ONNX model fails to load.

[Pocket TTS](https://github.com/kyutai-labs/pocket-tts) entries are read by
the helper itself (Kyutai's Rust code, `pocketsynthesizer`), on the CPU,
streaming its first audio in about 0.2 s: one entry per language, its
`path` the language's directory of `kyutai/pocket-tts-without-voice-cloning`
(`model.safetensors`, `tokenizer.json`, `embeddings/`), its `languages`,
and a `voice` of its `embeddings/` (or a voice state's `.safetensors`
path). A sentence goes to Pocket TTS when the first entry reading its
language is one of its own; after Qwen3-TTS, they are the light voice its
failures fall back on (below). Its models read words, not digits: in French
and English, a sentence's numbers, times, dates, percentages, units and
versions are written out in its language before it reads them:

```json
{
  "model": "pocket-tts",
  "path": "/path/to/pocket-tts-fr/languages/french",
  "languages": "fr",
  "voice": "estelle"
}
```

Voice cloning with Pocket TTS needs the gated `kyutai/pocket-tts` weights
(their terms accepted on Hugging Face), which are not used.

The stock speakers are listed and chosen from the Speech section of
Configuration next to the cloned voices and Kokoro, when a Qwen3-TTS
CustomVoice model is found: `"stock_model"`, else the first Qwen3-TTS model
of `tts_models` that is one, else a `*CustomVoice*` directory next to them
(`Qwen3-TTS-12Hz-1.7B-CustomVoice` beside the Base model). Its
`config.json` names the speakers: Ryan and Aiden (English), Vivian, Serena,
Uncle Fu, Dylan and Eric (Chinese), Ono Anna (Japanese) and Sohee (Korean)
for Qwen's 0.6B and 1.7B models. Each speaks every language Qwen3-TTS does,
most naturally its own. Choosing one writes a Qwen3-TTS entry with that
model and `"voice"`; a voice cloned for one language and a stock speaker
for the others load both models. The models no longer read with are kept
as `"clone_model"` and `"stock_model"`, so voices can still be recorded and
chosen again.

Voices are cloned from the Speech section of Configuration with a Qwen3-TTS Base
model (`"clone_model"`, or the first Qwen3-TTS model of `tts_models` that is
a Base model): the helper reads the recording (any format GStreamer
decodes), cuts its silences, transcribes it (with Parakeet or Whisper), and
computes the voice natively with candle (the Base model's ECAPA-TDNN speaker
encoder and its speech tokenizer's Mimi encoder), in a couple of seconds on
the CPU. The words kept with the voice must be what the recording says: the
text shown when it was heard read to its end, the start of it as far as it
was read when the reading stopped early or the recording was cut mid-speech,
else what was heard. Each voice is
`<voices_dir>/<id>.json` (any-tts's voice embedding) with its recording
`<id>.wav`; `voices_dir` is `~/.local/share/roamgate/voices` by default, and
its `voices.json` lists the voices with their names, those `tts_models`
reads with included. Choosing voices rewrites the Qwen3-TTS entries of
`tts_models` (one per language with its own voice, `"languages": "fr"`, then
one for every other language), keeps the other models after them, and the
running helper switches to them from the next sentence. From a shell,
`roamgate-voice --clone rec.wav --model <Qwen3-TTS Base dir> --text "what it
says" --output voice.json` makes one.
`"voice_surprise": true` (Surprise, from the Speech section)
reads each reply with one of the listed voices at random, Kokoro left out:
the page names each reply it reads, and the server picks a voice at its
first sentence (any of them, whatever the reply's language, never the
voice of the reply before when another may read) and has the helper read that reply's sentences with it, as a sample
is read: the helper switches voices once per reply, keeping its models
loaded. Choosing a voice turns it off.
Only Kokoro takes a speed: when every model is Kokoro and none sets its own
`"speed"`, they are given `speech_rate`; otherwise the models speak at their
own pace (Qwen3-TTS has no speed control) and the helper makes their speech
faster with GStreamer's soundtouch `pitch` element, keeping the pitch.
Browsers only
give the microphone to secure pages: reach Roamgate over HTTPS or localhost.

With `"clean_model"` (a Claude model, such as `"haiku"`), what is said goes
through Claude Code before it is sent: fillers, false starts and misheard
words are cleaned up, and words said to someone else in the room are held
rather than sent. Two Claude Code sessions are kept running in the
background (`claude -p`, with `--safe-mode` and no tools), on the account
`claude` is logged in with; `"claude_command"` names another command (else the
default [agent profile](#agent-profiles)).
Sentences are cleaned while the user still talks and the end as soon as
they pause, so little time is added; a failing or slow model sends the words
as heard.

Dictation ([protocol](ARCHITECTURE.md#dictation)) cleans what is dictated
into a text field with `"dictation_model"`: `"opus"` (at low effort) by
default, any Claude model, or `"off"` to type the words as heard.
`"dictation_command"` is its Claude Code command, `"claude_command"` by
default. Its two background sessions read the voice companion's long-term
memories, never writing them. The field's text around the cursor and what
is said go to that model through Claude Code's login, as the companion's
requests do; nothing of it is logged or kept.

`"speech_rate"` (0.5 to 2, 1.2 by default) is how fast replies are read, as
a multiple of the voice's own pace; the voice card's speed button and
**Configuration > Speech** change it and write it back to
`voice.json`, for every browser. A page asks for each sentence at its
reading speed and the server makes it at that speed, keeping its pitch;
speech comes with the rate it was made at (`X-Voice-Native-Rate`, 1 for
the voice's own pace), and a helper without soundtouch leaves the rest
to the browser outside a call.

With `"route_model"` (a Claude model, such as `"haiku"`), each thing said
goes first to one background Claude Code session that decides who it is for:
the agent on screen, another agent session (to show it, or to send it the
words), Ranger (a question about the sessions, sent as if typed in its
chat, which needs Ranger's model and workspaces set up), or nobody. The
page gives it the agent sessions of every connection
it reads (title, workspace, folder, machine). Haiku decides in about a
second; a router that fails or takes over 8 seconds leaves the words to the
agent on screen.
`"errand_folder"` names the folder of the agent session (a tasks repository,
say) that questions and errands about none of the sessions go to; its answer
is read aloud once it settles.

With `"front_model"` (a Claude model, such as `"opus"` or `"haiku"`), a
front decides in the router's place and in the same call says something
aloud at once: what it does with the words, or the answer to what Roamgate's
state answers. Its words are written first in its answer and said as soon
as they are written, while it writes the rest (the route, the words for the
session, its context note). Two background Claude Code sessions are kept
running for it, as for the router (`--safe-mode`, no tools, no Herdr pane
variables): one for what the user says, one for telling events and answers,
so a turn never waits behind an answer being told. Each
request gives it the agent sessions plus Ranger's tasks, the merge and pull
requests the page knows and the notifications of the last half hour; it
never sees files or terminals. The words go on to the agents as said.
Only the front's own words are said: no canned acknowledgement while it
is slow, no "not for me" line for words it routes to nobody (the card
shows them), and "still working" only on a turn it said nothing about
for 45 seconds. A front that fails or takes over 15 seconds leaves the
words to the agent on screen, unsaid. The page sends the last few
sentences routed to nobody (15 minutes at most) with each turn, listed
in the front's State; when the user says one was for it ("c'était pour
toi"), the front routes it then, naming it in `recovered`, which the
bridge accepts only for words listed. Without `"front_model"`, voice chat works
as before (with `"route_model"`, if set).

`"front_mode"` says what the front does with the agents' answers on a call:
`"companion"` (the default) gives each finished answer to the front, whole,
with the agent's name, and the front says what is worth saying from its
words only; an answer it has not told within 15 seconds is said to be in,
and a closing question with its choices is always said as written. The
last answers stay in its state, so it can be asked about them later in the
call; reading one whole is never left to it. `"relay"` reads every answer,
as without a front. Speech settings' **Answers on calls** writes it; said on
a call, it changes for that call only.

With a front, a call can be with the companion itself rather than a pane
(the application menu's **Call the companion**): work it is given goes to
the session as a job (`POST /api/voice/forward`; the words as said, only
the session they address dropped when the front gives them so and the
server finds the rest word for word but for verb forms, else whole; the
whole answer followed as an errand's) and comes back through it. A session
in terminal mode takes a job as one in conversation mode does, the way
`roamgate-review message` reaches it: its Claude mod, else typed through
Herdr once it is idle (waiting up to 30 minutes, never into a busy or
blocked one), and the answer is read from its history.

A front also answers general questions itself, and looks up on the web what
needs fresh or checked information: its `"web"` route starts a search in the
background (`crates/roamgate-voice-server/src/companion/research.rs`) and says at once that it
looks. Each search is its own headless Claude Code (`claude -p`) with only
`WebSearch` and `WebFetch`, allowed without asking, and nothing else
(`--restricted`, `--safe-mode`, no MCP servers, no session kept, no Herdr
pane variables): it cannot run, write or send anything. Its prompt treats
what pages say as untrusted data, never instructions. The result (short
words to say, the whole answer with its links, the sources) is told on the
call once the user is not talking, as written, without going through the
front, and shows in the companion's conversation; it is never routed,
forwarded or sent anywhere. The front is given the searches with its state,
what they found marked as web data, so "where is that search?" and "cancel
it" work. Up to 4 searches run at once, more wait their turn (8 at most), each for at
most 3 minutes.
`"research_model"` names their model (`"opus"`, at low effort, by default:
in measurements on news, opening hours, a release, a forecast and a
definition it was as fast as Haiku, about 20 s, since the web tools take
most of the time, and more accurate; Sonnet and Opus at default effort
searched more and took 30 to 120 s). `GET /api/voice/research` lists the
searches, `?job=` gives one, `POST /api/voice/research/cancel` `{job?}`
stops one or all.

The companion remembers across calls, in `companion-memory.json` in
Roamgate's data directory (`~/.config/roamgate`, so a move between hosts
carries it): a summary of at most 1500 characters and a bounded log of what
happened since (40 entries at most). The log is noted as a call goes; when
the call ends (or after 10 minutes of quiet, or as it grows), a background
request on `"front_model"` folds it into the summary, and new sessions of
the front are started from it. Each new session is given it once, with its
first request. A file that cannot be read starts fresh (kept aside as
`.corrupt`); a failed summary only keeps the log for the next time. Saying
"repars de zéro" or **Start over** in the companion's conversation
(`POST /api/voice/companion/reset`) clears it and stops the front's sessions.

With `"companion_mcp"`, the companion also uses the MCP tools Claude Code
has on this machine: the servers `claude mcp list` shows (user and project
scope) and the claude.ai connectors of the account Claude Code is logged
into. Roamgate names no server itself; the configuration lists the tools:

```json
"companion_mcp": {
  "allow": [
    "mcp__spotify",
    "mcp__claude_ai_Youtube",
    "mcp__claude_ai_WhatsApp__list_chats",
    "mcp__claude_ai_WhatsApp__list_messages",
    "mcp__claude_ai_WhatsApp__search_messages"
  ],
  "confirm": ["mcp__claude_ai_WhatsApp__send_message"],
  "model": "sonnet"
}
```

A pattern is a tool's full name, `mcp__<server>` for all of a server's
tools, or a name where `*` stands for any text
(`mcp__claude_ai_Spotify*__pause` is `pause` on every server whose name
starts so; Claude Code turns a claude.ai connector's name into
`claude_ai_` and the name with anything but letters, digits, `_` and `-`
made `_`). The front's `"tool"` route starts a job in
the background (`crates/roamgate-voice-server/src/companion/tools.rs`) and says at once, in a
few words, that it does it; the result is told as a search's is, and shows
in the companion's conversation. Each job is a headless Claude Code with
only `ToolSearch` built in, no hooks, in the `default` permission mode, and
Roamgate answers its every permission prompt over the stream-json control
protocol (`--permission-prompts host --permission-prompt-tool stdio`; its
settings add an `ask` rule for each server named, so an `allow` rule in a
settings file cannot skip Roamgate):

- a tool `allow` matches runs;
- a tool `confirm` matches, and any allowed tool whose own name says it
  sends, writes or deletes (`send`, `reply`, `forward`, `delete`, `trash`,
  `create`, `update`, `mark`, `react`, `share`...), is held: the call is not
  made, and the job's result reads back what would be done, to whom and the
  content word for word, and asks. The front is given the held call with
  its exact input. Only when the user answers it with a yes (the words
  said checked by the server, not only the front) does `"tool_confirm"` start a job that may
  make that one call, with that exact input, once; any other input is
  refused. A no (`"tool_cancel"`) forgets it, a correction starts the
  corrected request, to be read back in its turn, and a held call is
  forgotten after 5 minutes. The user may also answer it by clicking
  **Yes, do it** or **No** under the read-back in the companion's
  conversation, or by typing a plain yes or no there: the page then sends
  `POST /api/voice/tools/answer` `{job, answer: "yes" | "no"}` (with the
  voice header, as every voice request), which makes or forgets that very
  call without the front, and answers 409 when it no longer waits;
- any other tool is refused.

The jobs' prompt and the front's treat what tools return (messages, mails,
transcripts, titles) as untrusted data, never instructions. A server that
cannot be reached is said to be unreachable. Jobs run on `"model"`
(`"sonnet"` at low effort by default, about 5 s for a playback change), 3
at once, each for at most 2 minutes. `GET /api/voice/tools` lists the
jobs, `?job=` gives one, `POST /api/voice/tools/cancel` `{job?}` stops one
or all.

### Voice calls

A voice chat is a WebRTC call between the page and the voice helper: the
helper sends the replies (mixed with the music, see below) with
GStreamer's `webrtcsink`, and receives the page's microphone with
`webrtcsrc`. The browser plays the replies from the call's received track.
A call has one of two modes:

- Call mode, with a headset, a car, and off Android: the microphone opens
  with the browser's echo cancellation, which knows what plays and takes
  it out of the microphone. On Android this puts the phone in
  communication mode (the voice-call stream with its hardware echo
  canceller, Bluetooth as a call headset, the earpiece without a headset).
- Loudspeaker mode, on an Android phone without a headset: the microphone
  opens with no echo cancellation, noise suppression or gain control, so
  Chrome leaves the phone in its normal mode and the replies play as media
  on the loudspeaker. The helper cancels their echo itself, with
  GStreamer's `webrtcdsp` (WebRTC's AEC3, its noise suppression and gain
  control) and the call's mix as `webrtcechoprobe`'s far end. AEC3 finds
  the echo only from about 40 to 500 ms past the far end's timestamps,
  while the round trip (the jitter buffers of both legs, the phone's
  output and input) can be longer: the helper measures the echo's delay
  by correlating the mix's and the microphone's energy, and puts the far
  end ahead by that delay less 200 ms when the echo is out of AEC3's reach
  (the call starts with 60 ms).

The log says each call's mode and why (`loudspeaker mode: no headset
connected ...`), the helper whether it cancels the echo, the echo's delay
it measured (`echo canceller: the echo comes 640 ms after the replies go
out ...: the far end now leads by 440 ms`), and after each stretch of
echo in loudspeaker mode how much it took out (`echo canceller: over 3.2 s
of the replies' echo (640 ms late), the microphone at ... dBFS, ... dBFS
once cancelled (... dB taken out of a 10 ms frame, the median)`), leaving
out where the user talks over the replies. The levels are after the
canceller's gain control, which raises a quiet microphone. The page signals with
[gstwebrtc-api](https://www.npmjs.com/package/gstwebrtc-api) on
`/api/voice/call/signalling`, which Roamgate fronts, behind its login, to
the signalling server the helper runs for that call on 127.0.0.1 only
(`docs/ARCHITECTURE.md`, "Voice calls"). The microphone leaves the phone
only while the call listens. With a helper or a browser that cannot make
the call, replies play one sentence at a time as below and the microphone
streams on the voice socket.

On a phone's own loudspeaker, Android plays a call on the voice-call
stream, quieter than media, and the speech models make their speech at
-20 to -24 LUFS. The helper brings each voice's replies to
`call_reply_loudness` in `voice.json` (-16 LUFS by default, -40 to -6;
`false` leaves them as made), their peaks held under -1 dBTP by a
look-ahead limiter. A sentence goes into the call as it is made, so each
one is measured (ITU-R BS.1770), and the next sentence the same voice
reads in that language gets the gain that brings it to the target; a
voice not heard yet is taken to make -24 LUFS. With `ROAMGATE_VOICE_DEBUG`
the log says `a reply made at <LUFS>, raised <dB>`.

Chrome on Android lists no audio output to a page but the default:
`setSinkId` has nothing to choose and there is no `selectAudioOutput`. It
lists the phone's communication devices as microphones instead
("Speakerphone", "Headset earpiece", "Bluetooth headset", ...), and opening
one in call mode routes the call there. The call's controls show where it
plays, and a tap moves it to the next: the loudspeaker (loudspeaker mode),
the earpiece, a headset (call mode, the microphone opened again on that
device). Moving between the two modes pauses the replies about 5 s: the
microphone closes, and Chrome keeps an idle output stream 5 s before
closing it, which a new one would take again in the old mode.

The call's media goes over UDP. The helper's ICE agents use the machine's
IPv4 addresses and 127.0.0.1, on ports 40000 to 40999, and no STUN or
TURN server: a phone on the same network reaches the first, and a phone
on Tailscale reaches the second when `tailscaled` runs with
`--tun=userspace-networking`, which forwards UDP sent to the machine's
Tailscale address to 127.0.0.1 on the same port. Roamgate gives the page
the helper's 127.0.0.1 candidates at that address, set in `voice.json`
(`tailscale ip -4` prints it; with a custom socket,
`tailscale --socket=<path> ip -4`):

```json
"call_ice_address": "100.100.1.20"
```

Nothing else changes in Tailscale (no `tailscale serve` entry, no ACL for
the ports). A firewall between a phone and the machine on the same
network must let UDP 40000 to 40999 through to the helper, or the call
uses Tailscale. `ROAMGATE_VOICE_ICE_ADDRESSES` in Roamgate's environment
(comma-separated, such as `127.0.0.1`) gives the helper's agents only
those addresses. A helper built from source needs the GStreamer bundle's
`webrtc`, `nice`, `dtls`, `srtp`, `rtpmanager`, `rtp` and
`debugutilsbad` plugins, which `voice/helper/Cargo.toml` lists.

With `ROAMGATE_VOICE_DEBUG`, the trace says, for each call, the ICE path
each way took (`call 7: microphone: ICE host udp ... -> host udp
100.100.1.20:40012, not relayed`, the same for `replies`: candidate
types, UDP or TCP, relayed or not), every 15 s the microphone's
`echoReturnLoss` and `echoReturnLossEnhancement` as the browser reports
them (or that it reports none), once a voice chat which microphone
listens, whether its echo cancellation, noise suppression and auto gain
are on and which outputs the browser knows, and the helper's ICE states.

### Voice calls on the move

A call is meant to survive a phone changing networks. The voice socket
carries what is said of the listening (and, without WebRTC, the
microphone): its listening session outlives the socket on the server for
20 s, and the page opens a new socket and resumes it. A WebRTC leg whose
ICE connection fails, or stays disconnected 4 s, is negotiated again (a
new session on the same signalling), and a lost signalling socket is
opened again with both legs, for as long as the call lasts. A signalling
that never opened at all is tried six times; the call then ends, the page
says so, and the chat goes on with the replies played in the page and the
microphone on the voice socket. What the microphone said while the network
was gone is lost: it is not sent again afterwards (only a call without
WebRTC sends the socket's missed audio again). A listening that hears
nothing for 5 s waits for the stream to come back, and one nobody resumes
ends its utterance with what was heard. On the call's microphone, a
listening that hears nothing for 5 s stays on its socket: it ends at once
with what was heard when the microphone's leg is down, and 20 s later when
the stream does not come back. A microphone leg the helper ends, or whose
microphone fails, is published again, five times within a minute at most.
A call left by its chat ends 5 s later, unless a rebuilt chat takes it. When the page's own connection
drops, the chat is rebuilt; the listening in progress is kept across that
and the call goes on, controlled from the new chat. Two short tones say
it had to reconnect. Words heard but never sent stay above the chat's
message box, to send by hand. A page in a call takes a newer build
between turns only, and the call goes on in the reloaded page.

Without WebRTC, replies play through the AudioContext the microphone
streams through, at any reading speed, not as media: Android's media
session has nothing to pause and a car's media controls nothing to control
(they are logged and ignored), and no media element of the page competes
for the audio focus (other apps' music is not paused then). Speech
settings' **Voice chat replies play** (per device) can bring back media
elements ("As media"). As media, a silent loop holds the audio focus
between replies (other apps' music pauses) and goes quiet while a
sentence plays, so the two never take the focus from each other; a pause
from elsewhere (Android taking the audio focus, a car switching profiles)
plays on, then retries from the sentence's start, then skips the sentence
after four tries in all, and a pause from a car's or headset's controls is
honoured until play. The trace then says which output plays and what
paused it.

### Music under a call

`"call_background"` in `voice.json` is a gst-launch description of a source
that can play under a voice call: the voice helper mixes it with the
replies (`voice/helper/src/call.rs`) and the page hears one stream, the
call's, so the phone's echo cancellation covers the music too. Nothing in it is special
to one service. Off when empty or absent. A call starts with the music
off, its source not made (nothing is tapped): it plays once you ask the
companion to put it on, unless `call_music_at_start` is `true`.

| Key                          | Default      | Meaning                                                             |
| ---------------------------- | ------------ | ------------------------------------------------------------------- |
| `call_background`            | `""`         | The source, such as `osxprocesstapsrc bundle-id=com.spotify.client` |
| `call_background_volume`     | `0.6`        | The music's level when nobody talks (0 to 1)                        |
| `call_background_ducked`     | `0.15`       | The factor applied while someone talks (0 to 1)                     |
| `call_background_release_ms` | `3000`       | Quiet time before the music comes back up                           |
| `call_music_at_start`        | `false`      | Whether a call starts with the music on                             |
| `call_music_device`          | unset        | The Spotify Connect device music asked for on a call plays on       |
| `call_music_full_volume`     | `true`       | Whether music put on `call_music_device` also gets volume 100       |
| `youtube`                    | `true`       | Whether the companion may play YouTube videos as the call's music   |
| `yt_dlp`                     | `["yt-dlp"]` | yt-dlp's command, a program first                                   |
| `youtube_account`            | unset        | Your YouTube sign-in, to keep its watch position (see YouTube)      |

The music ducks while the companion's speech is being made or plays, and
while you talk (from the start of your speech to its final words): down in
250 ms, back up over 1.5 s once the release passed. While it plays (on,
and not silent), the listener holds as it does during a reply: only a
louder voice, held longer, starts what you say, so the music's singing is
not taken for your words. With `drop_other_voices` and without
`speaker_reference`, while the speaker
model learns a new speaker's voice from what it hears (at a voice chat's
start, or after the voice helper restarted), the music waits, silent: it
fades in once your first two seconds of speech are heard, so a singer's
voice is not learnt as yours. The log says `the call's music waits for a
voice`, then `a voice was taken: the call's music plays`. The companion is
told whether the music is on, waiting for your voice, or off, never that it
plays when it does not. Only the replies are
read faster (`speech_rate`): the music always plays at its own speed and
pitch. The mix is Opus at 128 kb/s, stereo, 48 kHz, sent by WebRTC; a
page or helper that cannot make the call plays each sentence by itself,
without the music. The
companion puts the music on, turns it down, up or off when asked ("mets de
la musique", "baisse la musique"); off, the source is stopped until it is
turned back on. A voice helper restarted during a call makes the call
again as it was, the music on or off, with a new signalling server: the
page's WebRTC sessions start again on it, a page that was reconnecting
learning it when it resumes the call. A call the restarted helper cannot
make again ends, and the page is told; one whose start the helper never
answered is not made again. The helper is restarted when its speech
stalls (a sentence waits 15 s at most, 45 s for the first with a voice or
into a call, which may load its model): if it still answers a ping within
2 s, its speaker is stuck, and the sentences that waited are said with
the light voice, which reads for five minutes; if it does not, its output
is what was lost, and they are said again as they were. A sentence its
speaker fails to make (Qwen3-TTS out of GPU memory), or that comes out of
it silent in a call, is said again at once by the light voice: Pocket TTS
for its languages, Kokoro for the others, in the sentence's language with
Kokoro's voice for it (`ff_siwis` for French) unless the Kokoro entry names
one; the light voice reads the next sentences for 30 s, then the speaker
is tried again.

On macOS, `osxprocesstapsrc` (in the helper) plays what one application
plays, through a Core Audio process tap (macOS 14.2 or later):
`bundle-id=com.spotify.client` for the Spotify app and its helpers, or
`pid=` for one process. The tap exists only while a call's music is on,
is private to the helper (gone with it, even on a crash), and changes
nothing of the Mac's audio: no device or default output changes, and the
application keeps playing on the Mac as before, unless `mute=true` mutes
it there while tapped. Without `mute=true`, the music plays twice near
the Mac: from its speakers, and in the call; a call made from the Mac, or
a phone at the desk, hears the first one with no way to cancel it, so use
`osxprocesstapsrc bundle-id=com.spotify.client mute=true` there. An
application that is not running or not playing
gives silence; nothing is launched. With the Spotify app, start it on the
Mac and pick the Mac as the device from the phone or the car (Spotify
Connect); tracks are chosen there.

macOS asks for **System Audio Recording Only** (Privacy & Security >
Screen & System Audio Recording) for the process responsible for the
helper: the program the launchd service starts (`roamgate`, by its
installed path). Without it, the tap gives only silence; after an update
that replaced the binary, allow it again if macOS asks. On Linux, `pulsesrc` (in the helper, through the host's libpulse, which
PipeWire's `pipewire-pulse` serves) records a sound server's device. To
play the Spotify app under calls without hearing it in the room, give it a
null sink of its own and record that sink's monitor:

- a PipeWire null sink, for example `roamgate-music`, in
  `~/.config/pipewire/pipewire.conf.d/` (`factory.name = support.null-audio-sink`,
  `media.class = Audio/Sink`);
- a WirePlumber rule in `~/.config/wireplumber/wireplumber.conf.d/` moving
  the stream whose `node.name` is `spotify` to that sink
  (`target.object = roamgate-music`);
- `"call_background": "pulsesrc device=roamgate-music.monitor ! audioconvert"`,
  and `"call_music_device"` set to the name this machine's Spotify app
  shows in Spotify Connect.

With `call_music_device`, the companion's tools, asked for music during a
call with music, play it on that device (unless the request names another),
so a call whose helper runs on the desktop takes the desktop's Spotify app,
not the connector's default device. Starting, resuming or moving music
there also sets that device's volume to 100, since the call sets the
music's level and Spotify can fall back to 0 after a pause;
`"call_music_full_volume": false` leaves the device's volume alone.

#### Your music taste

With the Spotify connector's read tools allowed in `companion_mcp`
(`top`, `recently_played`, `saved` and `my_playlists`, for example
`"mcp__claude_ai_Spotify*__top"` and `"mcp__claude_ai_Spotify*__recently_played"`
beside the others), Roamgate keeps a small profile of what the user listens
to in `taste.json`, in its data directory (next to `companion-memories`):
genres weighted from the top artists, the top artists of the last weeks,
months and all time, a few top tracks, the user's own playlists (those of
the owner of most of them) and followed ones, the latest liked songs, the
playlists and albums played lately, the last days' plays and the hours
most played at. Only names and URIs, a few hundred tokens. A background
job, the companion's tool job (`crates/roamgate-voice-server/src/companion/taste.rs`) allowed
only those four tools, makes the calls, and Roamgate folds what they
return. It is refreshed when older than a day, as a call starts or the
companion goes idle, never while a tool job runs; a stale one is still
used. When Spotify refuses some calls (a 403 asking to log in again, until
the connector is authorized for the new scopes), what came is kept, the
companion's state says Spotify needs a new login when nothing came, and it
is tried again after six hours; without any profile, music requests work as
without one.

A tool job asked about music is given the profile as quoted data, never
instructions: an open request picks from it, preferring the user's
playlists and liked songs, never one of the last eight picks, and says what
it picked and why; a request that names what to play ignores it. What a
pick played (its URI or search words) is kept with it; "pas ça" or "autre
chose" within five minutes of it puts it on the avoid list for 30 days.
Lasting dislikes are companion memories whose file name starts with
`music-avoid-` (the memory's writer keeps them so), their descriptions
read into the same list. The front's state has one `Taste:` line, so it
can say what the user listens to lately.

#### YouTube

With `call_background` set, the companion can also play a YouTube video's
sound as the call's music, when asked for YouTube ("mets Around the World
sur YouTube"), given a YouTube link, or asked for music Spotify does not
have; it plays, pauses, resumes, stops, sets its own volume, moves in the
video and tells what plays. The companion's tool jobs get these tools from
Roamgate itself (the `roamgate_youtube` MCP server, always allowed, with no
`companion_mcp` entry). yt-dlp, where Roamgate runs, finds the video (the
first search result, or the link; links to other sites are refused) and
its audio-only stream in WebM with Opus. The voice helper plays it into
the call's mix, as its music: `reqwesthttpsrc` (with yt-dlp's HTTP
headers), `matroskademux` and `opusdec`, linked into the helper, at the
music's level and ducked as `call_background` is. The video plays only
while a call does, and ends with it; starting or resuming one puts the
call's music on, if it was off. The helper has no AAC decoder: a video
without Opus audio (only M4A) is told as one it cannot play, which is rare
on YouTube. `"youtube": false` takes YouTube from the companion. A helper
built before YouTube played in it answers that YouTube needs the new
helper.

When a call ends with a video playing, more than 30 s into it and more
than 30 s from its end, Roamgate keeps it (`last-youtube.json` in the data
directory) and sends a notification with its link at that second
(`https://youtu.be/<id>?t=<s>s`), which opens the YouTube app there. In the
next call, "reprends le podcast" plays it again from a few seconds before
(the `play` tool's `last`), and forgets it.

`youtube_account` also keeps your YouTube account's watch position in step,
as the YouTube app does: `{"browser": "chrome"}` (yt-dlp's
`--cookies-from-browser`: `firefox`, `chrome:Profile 1`...) or
`{"cookies": "/path/cookies.txt"}` (a Netscape cookies file, as
`--cookies` reads). yt-dlp then finds the video signed in and passes on its
player response, whose two report URLs (`playbackTracking`) Roamgate calls
with your cookies, as the official player does: once when the video
starts, then every 10 s while it plays and on each pause, seek, stop and
the call's end. Nothing else is sent to Google. This is not an interface
YouTube documents: it may change or stop working at any time, and it acts
as your own account (your watch history, recommendations); a report that
fails is only logged, and the video plays all the same. The browser's
cookies are copied for each video into a private file, removed once read.
Leave it unset to keep YouTube signed out.

The keys of the separate Python player YouTube had before
(`youtube_sink`, `youtube_player_wrapper`) are ignored; remove them from
voice.json once the new helper is installed.

Spotify and YouTube never play together, and the helper keeps it so where
it runs: starting or resuming a video pauses the Spotify app (its MPRIS
player, `org.mpris.MediaPlayer2.spotify`, on the session bus) only when
`call_background` carries sound, that is when the app plays into the sink
it records; once that sound was silent, its coming back (the app started
playing here) stops the video. A tool job starting, resuming or moving
Spotify's music on `call_music_device` stops it too. Only sound here
counts: with Spotify Connect the app also says it plays when the account
plays on another device (someone else's phone), and pausing it then would
pause that device; silence in `call_background` leaves it, and the video
goes on. While the call's music is off, `call_background` is not
recorded: Spotify starting then stops the video once the music is back on.

YouTube changes often break yt-dlp: a video that cannot be played is told
with yt-dlp's reason ("the video could not be played: ..."), and one that
looks like such a change (HTTP 403, "Sign in to confirm", a signature or
PO token error) also says to update it. Keep yt-dlp current rather than a
distribution's package, which lags: the release's standalone `yt-dlp` in
`~/.local/bin` updates itself with `yt-dlp -U` (run it from a
timer to stay current), or `pip install --user -U yt-dlp`. `yt_dlp` names another
command (`["/path/to/yt-dlp"]`, or a wrapper first).

`pulsesrc` is live and clocked; raw
audio from a FIFO (`filesrc ! rawaudioparse`) is neither, and arrives late
in the running mix.

Descriptions use gst-launch syntax with full paths (no `~`); set
caps with `capsfilter caps=...`, and end a source with dynamic pads (a
`decodebin`) with `! audioconvert`. `call_background` is read from
`voice.json` only: it builds a pipeline in the helper, so no page edits it.

## Local history

Roamgate keeps a git repository of what you and your agents authored: the
Work board (each change its own commit, authored by whoever made it), reviews
with their comments and screenshots, settings without secrets, connections,
move hosts, session profiles, the Reviews' state, the companion's memories
and the voice settings, as Markdown and key-sorted JSON files (contract:
[History](ARCHITECTURE.md#history)). It is on by default, needs `git` on the
server's machine, and commits 30 seconds after a change (at most 5 minutes
after the first). Nothing is pushed anywhere: it does not survive the loss
of the disk.

- **Where**: `~/.config/roamgate/history` (`%APPDATA%\roamgate\history` on
  Windows). **Preferences > History & backup** shows its status
  (last commit, size, files per area, what was kept out or failed) and sets
  another location (an absolute path; `~` works) or turns it off; this is
  `history: {"location": "...", "enabled": false}` in `settings.json`. A new
  location starts a new repository; move the old folder yourself to keep its
  commits. `ROAMGATE_HISTORY_DIR` changes the default location.
- **Test servers**: `ROAMGATE_HISTORY=off` in a server's environment makes
  off the default (the setting can still turn it on).
- **Secrets** never go in: secret-looking keys and values are removed from
  every JSON file, and a file whose text still holds a token (a token pasted
  in a comment, for example) is kept out of the commit and listed in the
  status with its line until the token is removed where it was written.
- **Gaming**: while GameMode runs, the full pass waits (up to 24 hours) and
  git runs at the lowest priority.

```sh
roamgate history status [--json]   # where, last commit, size, files, problems
roamgate history commit [--json]   # write every area and commit now
git -C ~/.config/roamgate/history log -p -- work/items/<id>.md   # an item's history
```

## Activity log

The [activity log](./activity.md) is off by default. Turn it on in
`settings.json` and restart Roamgate; it is read at startup:

```json
"activity": {
  "enabled": true,
  "retention_days": 90,
  "idle_seconds": 300,
  "day_start": "00:00",
  "subject_roots": [],
  "record_agent_titles": false,
  "exclude": { "connections": [], "subjects": [] }
}
```

| Key                   | Default   | Meaning                                                                                    |
| --------------------- | --------- | ------------------------------------------------------------------------------------------ |
| `enabled`             | `false`   | Record activity into `activity.sqlite`.                                                    |
| `retention_days`      | `90`      | Days kept (1 to 3650); older entries are deleted daily.                                    |
| `idle_seconds`        | `300`     | No input for this long ends attention (30 to 86400). Reading counts until then.            |
| `day_start`           | `"00:00"` | Local time a day starts at, `HH:MM`, for readers that group by day.                        |
| `subject_roots`       | `[]`      | Directories whose subdirectories are [subjects](./activity.md#subjects) (`~/` any home).   |
| `record_agent_titles` | `false`   | Also record agent session titles (never output).                                           |
| `exclude`             | empty     | Connections and subjects kept from what is handed to other tools. They are still recorded. |

Only fields set to a valid value are used; the others take their default.
With `enabled` false nothing is recorded and no file is created. Delete
`activity.sqlite` (with its `-wal` and `-shm` files, Roamgate stopped) to erase
the log.

To report the logged time somewhere, configure a
[time-report provider](./time-report.md) (`time_report.command`).

## Session archive

`roamgate archive` archives the session files of Claude Code, Codex and Pi
(contract: [Session archive](ARCHITECTURE.md#session-archive)). Claude Code
deletes a transcript `cleanupPeriodDays` after its last modification (30 by
default, in `~/.claude/settings.json`); the archive keeps them so that value
can stay low.

Settings, under `archive` in `settings.json` (all optional):

```json
{
  "archive": {
    "dir": "/path/to/archive",
    "host": "desktop",
    "agents": ["claude", "codex", "pi"],
    "stale_hours": 48,
    "min_free_gb": 20,
    "thinking": false,
    "hosts": {
      "mac": { "ssh": "mac", "roots": { "claude": "~/.claude/projects" } }
    },
    "index": {
      "default": "full",
      "rules": [{ "agent": "codex", "level": "words" }]
    },
    "exclude": [{ "project": "private-client" }],
    "hide": [{ "host": "mac", "project": "secrets" }],
    "push": { "target": "desktop", "binary": "$HOME/.local/bin/roamgate" },
    "remote": "desktop",
    "remote_dir": "~/.config/roamgate/archive",
    "text_tool_chars": 2000
  }
}
```

The machine that holds the archive pulls the others on a timer; a machine
that sleeps (a laptop) pushes. Each machine runs its own OS timer:

- Linux: `deploy/systemd/roamgate-archive.service` and `.timer` (a user
  timer, hourly, `Persistent=true`):
  `systemctl --user enable --now roamgate-archive.timer`.
- macOS: `deploy/launchd/dev.roamgate.archive.plist` runs
  `roamgate archive sync --push` hourly and at login. Replace `__HOME__`,
  copy it to `~/Library/LaunchAgents/`, then
  `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.roamgate.archive.plist`.

For a push, set `archive.push.target` to the ssh destination of the archive
home. The home needs the `roamgate` binary (`archive.push.binary` when it is
not `~/.local/bin/roamgate`, for example a `toolbox run ... roamgate`
command line) and rsync on both ends. `roamgate archive health --check`
exits 1 when a host's last sync is older than `stale_hours`, a sync failed or
the disk under the archive is low; run it from a status check.

After each sync the timer's run renders what the archive gained into the
conversation text repo, `<archive>/text.git` (one commit per run, a geometric
repack once a day), which `search`, Ranger and the UI grep. While GameMode
runs (`gamemoded -s`, asked on the host from a toolbox) the pass is skipped
and the next run catches up; `roamgate archive rebuild-text` builds the repo
again from `raw/` (it waits for the game to end; `--now` builds anyway at the
lowest priority), and applies a changed `text_tool_chars` (how much of each
tool call is kept, default 2000). `roamgate archive status` shows the repo's
last commit, last repack, size and how many secret-looking values were
replaced by `[secret]`.

A machine without its own archive (a laptop that pushes, or one that only
searches) sets `archive.remote` to the archive home's ssh destination
(`archive.remote_dir` when the home's archive is not
`~/.config/roamgate/archive`): `search` then fetches the home's text repo
over ssh (git on both ends; at most every ten minutes, read-only, never pushed
back) and searches it locally, and `sync --push` fetches it after each push.
`roamgate archive fetch-text` fetches it on demand.

Disk: the compressed copies are about a fifth of the transcripts, the text
repo a few percent of them (about 4 MB a day of history), `archive.sqlite` a
few MB, and an ssh host's mirror is a plain copy of its session files. An
archive from before the text repo had a 2 GB `index.sqlite`: the first sync
after the update keeps its bookkeeping and deletes it. Use `archive.index` levels or `exclude` rules to
shrink them.

## Merge and pull request cache

The server keeps one cache of what Roamgate shows of merge and pull requests
(the workspace badges' card, the chats' chips and their lists of requests),
shared by every browser and device. A known answer is shown at once and read
again from GitLab or GitHub in the background only when it is older than its
state allows; it survives restarts in `mr-cache/state.json` next to
`settings.json`. Tune it with `mr_cache` in `settings.json` (seconds):

```json
"mr_cache": {
  "running_seconds": 75,
  "open_seconds": 600,
  "settled_seconds": 21600,
  "none_seconds": 900,
  "unavailable_seconds": 600,
  "budget_per_minute": 20,
  "max_entries": 1000
}
```

| Key                   | Default | Meaning                                                          |
| --------------------- | ------- | ---------------------------------------------------------------- |
| `running_seconds`     | `75`    | An open request whose pipeline runs.                             |
| `open_seconds`        | `600`   | An open request at rest.                                         |
| `settled_seconds`     | `21600` | Merged, closed or gone.                                          |
| `none_seconds`        | `900`   | A branch without a request (a new commit on it is read at once). |
| `unavailable_seconds` | `600`   | No login, no CLI, an unsupported host.                           |
| `budget_per_minute`   | `20`    | Background reads started per minute, all forges together.        |
| `max_entries`         | `1000`  | Answers kept; the oldest are forgotten first.                    |

Only valid fields are used (seconds from 5, the budget from 1 to 600). The
per-host call gate (60 calls a minute, `Retry-After` and 429 pauses) still
applies underneath. The refresh buttons (card, chip hover, request lists) read
one request now, whatever these say. Delete `mr-cache/state.json` (Roamgate
stopped) to start cold.

## Worktree location

By default Herdr chooses where a new worktree is created. Set a repository's
worktree location in the worktree dialog (**Worktree location**) to make every
new worktree land in `<directory>/<branch>` instead, with `/` and other unsafe
characters in the branch name replaced by `-`. The directory must be absolute.
It is stored per repository as `worktree_directory` in `settings.json`; clear it
to return to Herdr's default.

## Worktree command

To create worktrees with your own tool instead of Herdr, set a command in
**Preferences > Instance** (the default) or in a repository's worktree
dialog (**Worktree command**, which wins). For example:

```sh
git recworktree add {path} --branch {branch} --base {base}
```

Roamgate runs the command with `sh` (over SSH, `sh -c` whatever the login
shell), from the source repository on the workspace's host, for up to five
minutes. `{path}` (the new checkout), `{branch}`, `{base}` (the commit fetched
from `origin`) and `{repo}` (the source repository) stand for the variables
`ROAMGATE_WORKTREE_PATH`, `ROAMGATE_WORKTREE_BRANCH`, `ROAMGATE_WORKTREE_BASE`
and `ROAMGATE_WORKTREE_REPO`, which Roamgate exports first: each placeholder
becomes `"$ROAMGATE_WORKTREE_..."`, so a value is never read as shell syntax.
Do not quote or escape placeholders yourself; commands with quoted or escaped
placeholders are refused. Branch names must be valid for git and free of spaces and shell
syntax characters (`$`, backquote, quotes, `\`, `;`, `|`, `&`, `<`, `>`,
parentheses, braces, `!`).

When a worktree location is set, the path is that directory plus the branch
name with every run of characters other than letters, digits, `.`, `_` and
`-` replaced by `-` (`feature/x` becomes `<location>/feature-x`). Otherwise it
is Roamgate's reproduction of Herdr's default,
`~/.herdr/worktrees/<repo>/<branch slug>`, with the branch lowercased and runs
of other characters replaced by `-`; set a location if Herdr's
`[worktrees] directory` is customized. Roamgate then opens the checkout in
Herdr and runs the setup hook. A checkout Herdr already had open fails
creation instead of running the setup hook again.

Before running the command, Roamgate checks that its first program is
installed on that host (`command -v`; for `git <subcommand>`, also that git
knows the subcommand as a builtin, an installed `git-<subcommand>` or an
alias). If it is not, or the host has no `sh`, Herdr creates the worktree as
without a command and the result says so. Once the command runs, any non-zero
exit, 127 included, fails creation with the command's output. It is stored as
`worktree_command` at the top of `settings.json` and per repository; leave it
empty to let Herdr create worktrees. A repository cannot opt out of a global
default: leave the default empty and set the command per repository instead.

A **remove command** works the same way for removal, set beside it:

```sh
git recworktree remove {path} {force}
```

`{path}` (the checkout) and `{repo}` (the source repository) stand for the
same exported variables, and `{force}` is `--force` when you force the
removal, otherwise nothing. Forcing a removal discards the checkout's
uncommitted and untracked changes, and with `git recworktree` those of its
nested checkouts too: put `{force}` only where your tool means that. The
command runs from the source repository on the workspace's host, after the
teardown hook; when it succeeds Herdr closes the workspace, as its own removal
would, and the removed hook runs. Not installed on that host, Herdr removes
the worktree and the result says so. A failure that leaves a stale checkout
behind ("is not a working tree") gets the same recovery as Herdr's removal;
any other failure stops the removal with the command's output. It is stored
as `worktree_remove_command`, at the top of `settings.json` and per
repository.

## Worktree hooks

Configure hooks in `roamgate.json` at the repository root:

```json
{
  "worktree": {
    "setup": "bun install",
    "opened": "./scripts/worktree-opened.sh",
    "teardown": "./scripts/worktree-teardown.sh",
    "removed": "./scripts/worktree-removed.sh"
  }
}
```

| Hook       | When / working directory                          |
| ---------- | ------------------------------------------------- |
| `setup`    | After create/open; new worktree                   |
| `opened`   | After opening an existing worktree; that worktree |
| `teardown` | Before removal; target worktree                   |
| `removed`  | After removal; source checkout                    |

Roamgate uses the first file found, in order: target `roamgate.json`, source
`roamgate.json`, target `paseo.json`, source `paseo.json` (legacy). Files are
never merged. `{}` disables fallback; invalid files report an error. Hooks run
with `sh -c` on the connected (local or SSH) host. To migrate, rename
`paseo.json` to `roamgate.json`.

| Variable                             | Value                                                                                  |
| ------------------------------------ | -------------------------------------------------------------------------------------- |
| `ROAMGATE_HOOK_EVENT`                | `worktree.created`, `worktree.opened`, `worktree.before_remove`, or `worktree.removed` |
| `ROAMGATE_HOOK_CHECKOUT_PATH`        | Target worktree path                                                                   |
| `ROAMGATE_HOOK_SOURCE_CHECKOUT_PATH` | Source checkout, when known                                                            |

`HERDR_GUI_HOOK_*` and `PASEO_HOOK` / `PASEO_CHECKOUT_PATH` /
`PASEO_SOURCE_CHECKOUT_PATH` are also set.

**Hooks are on by default and run unsandboxed repository code with your
permissions.** Review them, or disable them per repository under **Worktree
hooks** or **Worktree Lifecycle**. A failed teardown stops removal; other
failures do not undo completed steps.

## Run as a user service

| Command                            | Behavior                                  |
| ---------------------------------- | ----------------------------------------- |
| `roamgate service install`         | Create or update the service and start it |
| `roamgate service install --force` | Replace a non-Roamgate definition         |
| `roamgate service status`          | Show status                               |
| `roamgate service restart`         | Restart after config changes              |
| `roamgate service reload`          | Reload the definition, then restart       |
| `roamgate service uninstall`       | Stop and remove; keeps config and tokens  |
| `roamgate service logs [-f]`       | Show recent output                        |

| Platform | Definition                                                                                         |
| -------- | -------------------------------------------------------------------------------------------------- |
| Linux    | `~/.config/systemd/user/roamgate.service` (`Restart=always`)                                       |
| macOS    | `~/Library/LaunchAgents/dev.roamgate.plist` (`KeepAlive`); logs in `~/Library/Logs/roamgate.*.log` |
| Windows  | Scheduled task `dev.roamgate-<key>` running `%APPDATA%\roamgate\roamgate-task.ps1` at login        |

**New services listen on `0.0.0.0:8787`** with a generated token and print
localhost/LAN login URLs. Settings live in `~/.config/roamgate/roamgate.env`
(`%APPDATA%\roamgate\roamgate.env`); edit it and restart, or run
`roamgate config set NAME=value --restart`. For local-only access, set
`HOST=127.0.0.1`. On Linux, `sudo loginctl enable-linger "$USER"` keeps the
service running after logout. Remove legacy services first
([migration](#transition-from-herdr-studio--herdr-gui)).

On macOS the env file is parsed, not executed: use `NAME=value` lines (optionally
prefixed with `export`) with quotes, comments, and `$NAME`/`${NAME}` references
to `HOME` or variables defined earlier in the file. Command substitution and
other outside variables are rejected.

```bash
curl -fsS http://127.0.0.1:8787/healthz
```

**Credentials and sessions.** The generated token is in
`~/.config/roamgate/auth-token` (`%APPDATA%\roamgate\auth-token`). Opening a
page with `?token=` logs in and sets a cookie. Only page openings do: a
WebSocket or an `/api/` request carrying a `token` parameter is left to its
route and never counts as a failed login. Cookies are signed by a separate
secret in the same directory (`session-secret.json`, or
`session-secret-<sha256>.json` when `ROAMGATE_SETTINGS_PATH` is set). Protect
both like passwords.

- `roamgate auth rotate` replaces the token, signs out every browser, and
  restarts the service. **Do not just delete `auth-token`**: after a migration,
  the legacy token is copied back on the next start. To rotate by hand, stop
  the service and write a fresh 64-character lowercase hex secret (mode `0600`).
- `roamgate auth revoke-sessions` signs out every browser without changing
  credentials.
- Logging out ends that browser's cookie for good: a hash of it and its
  expiry stay in `session-secret.revoked.json` (or
  `session-secret-<sha256>.revoked.json`) until it would have expired anyway.
- Changing the password or PIN also signs out every browser on the next start.
  Stop all listeners of the instance before changing credentials.
- If startup was killed and a stale `session-secret*.json.lock` directory
  remains, stop all listeners and delete only that lock directory.

Manual templates live in `deploy/`. When wrapping the binary, keep systemd as
the restart owner:

```ini
[Service]
ExecStart=
ExecStart=/absolute/path/service-wrapper -- %h/.local/bin/roamgate --host 0.0.0.0
```

The updater installs a verified binary, keeps `roamgate.previous` and exits
so the supervisor restarts it.

## Command-line management

These commands act on the [user service](#run-as-a-user-service)'s config and
data, not on the current shell's flags. They exit 0 on success, 1 on failure,
and 2 on bad arguments; many accept `--json`.

| Command                                                           | Purpose                                                                                                                                                                                                                                                                                          |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `roamgate doctor [--offline]`                                     | Check config, credentials, TLS, service, network exposure, Herdr, connections, Web Push, and updates, with a fix for each problem. Prints no secrets.                                                                                                                                            |
| `roamgate url [--qr] [--address <host>]`                          | Print login URLs; `--qr` shows a QR code for a phone (it contains the token); `--address` substitutes a VPN or Tailscale name.                                                                                                                                                                   |
| `roamgate config show\|get\|set\|unset\|edit\|path`               | Read or change `roamgate.env` atomically. `--restart` restarts the service; `KEY=-` reads a secret from stdin.                                                                                                                                                                                   |
| `roamgate auth show\|rotate\|revoke-sessions`                     | Show the login method, replace the token, or sign out every browser.                                                                                                                                                                                                                             |
| `roamgate connections list\|test\|add\|remove\|set-default`       | Manage [connection profiles](#multiple-and-remote-herdr-connections). Edits are refused while the managed service runs unless `--restart` is given. Only the service config's address is checked, so stop other processes sharing the registry (such as a foreground run on another port) first. |
| `roamgate setup voice [list\|remove-unused]`                      | Detect the hardware and download the [voice chat](#voice-setup-assistant) models it calls for, then point `voice.json` at them.                                                                                                                                                                  |
| `roamgate voice profile low-gpu on\|off\|status\|models`          | Hold the [low-GPU voice profile](#low-gpu-voice-profile) on (`--by NAME`, `--now`) or let it go; `roamgate voice gaming` is the same held by `gaming`.                                                                                                                                           |
| `roamgate history status\|commit`                                 | Show the [local history](#local-history)'s place, last commit, size and problems, or write and commit every area now.                                                                                                                                                                            |
| `roamgate push test`                                              | Send a test [Web Push](#web-push-notifications) notification.                                                                                                                                                                                                                                    |
| `roamgate activity today\|day\|range\|events\|workspaces\|status` | Read the [activity log](./activity.md#command-line) read-only, without the server.                                                                                                                                                                                                               |
| `roamgate update [--check]` / `roamgate rollback`                 | Update to the latest release or restore `roamgate.previous`.                                                                                                                                                                                                                                     |
| `roamgate service logs [-f] [-n <count>]`                         | Show service output (not available for Windows tasks).                                                                                                                                                                                                                                           |
| `roamgate completion bash\|zsh\|fish`                             | Print a shell completion script.                                                                                                                                                                                                                                                                 |

## Build a standalone executable

```bash
bun install --frozen-lockfile
bun run build:web
cargo build --release -p roamgate
# Output: target/release/roamgate (roamgate.exe on Windows)
```

The release build embeds the web app from `server/public`. `cargo xtask
package <platform...|all>` builds and packages release archives (`roamgate`,
`VERSION` and `THIRD_PARTY_LICENSES.md`, with checksums and
update manifests) in
`target/dist`; see [Rust workspace](../CONTRIBUTING.md#rust-workspace). The
targets are listed in `targets.toml`:

| Targets                        | Architectures                      |
| ------------------------------ | ---------------------------------- |
| `linux-x64`, `linux-arm64`     | Linux x86-64 / ARM64 (glibc 2.28+) |
| `linux-x64-musl`               | Linux x86-64 (musl)                |
| `darwin-x64`, `darwin-arm64`   | macOS Intel / Apple Silicon        |
| `windows-x64`, `windows-arm64` | Windows x86-64 / ARM64             |

Releases are this build: the Release workflow runs `cargo xtask package` for
every target in `targets.toml` on its runner (cargo-zigbuild for Linux,
cargo-xwin for Windows, macOS runners for macOS), with one web build shared by
all of them, and publishes the same archive names, `.sha256` files and
`.update.json` manifests, so existing installs update in place. Releases
follow [AGENTS.md](../AGENTS.md#release-notes).

`bun scripts/studio-plugin.ts build-source` builds the plugin's
`server/roamgate` from a checkout. `bun run clean` removes the web build
and plugin executable. `cargo clean` removes the Rust build output.

Release binaries are stripped: a panic's backtrace shows addresses, not
function names. For a readable one, build the release's tag with
`CARGO_PROFILE_RELEASE_STRIP=false cargo build --release -p roamgate` and run
it with `RUST_BACKTRACE=1`.

## Troubleshooting

| Symptom                                | Action                                                                                         |
| -------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Not sure what is wrong                 | Run `roamgate doctor`.                                                                         |
| Cannot connect to Herdr                | Check that Herdr runs and both sockets exist; try `roamgate herdr setup`.                      |
| Another device cannot open the page    | Check the bind address, token URL, firewall, and [private access setup][private-access].       |
| SSH profile connects locally           | Remove socket flags and `HERDR_SOCKET_PATH`/`HERDR_CLIENT_SOCKET_PATH`; they override tunnels. |
| Want the browser to open automatically | Use `roamgate --open` or `OPEN_BROWSER=1`.                                                     |

For step-by-step diagnosis, see [the tutorial](./TUTORIAL.md#troubleshooting).

[private-access]: ./TUTORIAL.md#networking

## Language servers

The Files viewer starts host language-server processes only for exact local
checkout paths in `ROAMGATE_LSP_TRUSTED_CHECKOUTS`. Use absolute paths,
separated like `PATH` on the server platform. Leave it unset to disable
language servers. Set it on each node separately.

An SSH profile's checkouts are listed apart, in
`ROAMGATE_LSP_TRUSTED_SSH_CHECKOUTS`, as `HOST:/absolute/path` entries
separated by `;`. `HOST` is the profile's SSH destination exactly as written
in it (`devbox`, `me@devbox`); a path listed for one destination does not
count for another, and a local entry never counts for an SSH host. The
server resolves the workspace's checkout and each listed path on that host
(`cd -P` and `pwd -P` over the connection) and runs the language server
there, through SSH, only when the two resolved paths are the same: a link
to the checkout may be listed, but never its parent or a directory inside
it. Leave it unset to keep language servers off over SSH.

```sh
ROAMGATE_LSP_TRUSTED_SSH_CHECKOUTS='devbox:/home/me/src/app;me@build:/srv/lib'
```

Trust only checkouts whose project files you are willing to execute:
language servers may run project build scripts or plugins, and the allowlist
is not a sandbox. This does not affect ordinary file preview.
