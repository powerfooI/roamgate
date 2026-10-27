# Architecture

Roamgate's system contracts. See [Features](../FEATURES.md) for UI behavior,
[Deployment](./DEPLOYMENT.md) for configuration, and [Security](../SECURITY.md)
for the trust model.

## System overview

```text
Browser (React + Vite)
   | same-origin HTTP / WebSocket
   v
Bridge (Bun + TypeScript) -- node:net --> Herdr sockets
```

Browsers cannot open Unix sockets or named pipes, so the bridge connects to
`herdr.sock` (NDJSON control) and `herdr-client.sock` (binary terminal traffic).
It also serves the frontend and owns authentication, local/SSH runtimes, host
operations, notifications, health, and updates. React owns presentation and
browser-local preferences; xterm displays output that Herdr renders.

Browser RPC sends `{ id, method, params }` and receives `{ id, result }` or
`{ id, error }`. Events arrive as `{ event: ... }`. Subscribing triggers a fresh
snapshot, and events during a refresh queue another refresh: this reconciles
missed changes but is not a replayable event log.

A request may add `lane: "background"` for work nobody is waiting on (PR/MR
badges). The browser sends at most four such calls per connection at once,
shares an identical call already in flight, and sends interactive calls at once
whatever the background queue holds. The bridge runs a background request's SSH
commands in the background lane (see [SSH transport](#ssh-transport)).

## Connection isolation

`ConnectionManager` owns the shared profiles and one `ConnectionRuntime` per
profile. Each runtime owns its transport, viewers, subscriptions, caches, and
reconnect lifecycle. Disconnecting stops the runtime and SSH tunnel, never Herdr.

- Every downstream request carries a connection ID and runtime generation and
  holds a lease on a ready runtime. Replies, events, and frames carry the same
  identity; mismatched or stale identities fail without fallback.
- When a runtime is replaced, old leases are retired first. Effects already
  sent may finish, but their results are discarded.
- Authentication, health, updates, and profile management are bridge-global and
  work regardless of runtime state. One failed runtime never blocks others.
- Browser caches, storage, and pending actions are scoped per connection.

`connections.agent_sessions` provides read-only workspace, tab, pane, and agent
summaries for all sidebar layouts across ready runtimes, without selecting or
starting connections. Worktree parent associations and Git status are preserved
per connection.
Summaries carry connection IDs and runtime generations; retired reads are
discarded and failures stay per connection. Opening a session uses the existing
connection-scoped navigation path.
Workspace and agent context menus retain their source identity. Other servers'
menus only navigate; workspace and pane mutations use the active scoped client.

## Instance naming

`/api/instance-settings` reads and writes `title_suffix` in the GUI settings
file. Writes need JSON plus the `x-roamgate-settings` header and reject
cross-site requests. The server derives the HTML title and the manifest `name`
and `short_name` from it; the manifest `id`, `start_url`, and `scope` never
change. HTML and manifest responses are not cached.

## Terminal endpoints

### Negotiation and transport

The backend is chosen from a verified protocol allowlist (see
[compatibility](./DEPLOYMENT.md#herdr-compatibility)). Herdr 0.9.x endpoints
require generation 1 and the exact codecs `shell.snapshot.v1`,
`shell.surface.v1`, `shell.input.semantic.v1`, and `shell.blob.v1`; anything
unknown fails closed. Each viewer crops its pane from the shared tab surface.

An endpoint stream whose last viewer detaches stays warm, even with no browser
connected, and replays its latest frame to a returning viewer. Each runtime keeps
the 20 most recently viewed, and closes any that nobody returns to within 10
minutes. Legacy direct attaches close immediately because they hold Herdr's
resize lock.

Capabilities are negotiated per terminal socket (again when a stream
reconnects) and rechecked at dispatch:

| Capability                       | Contract                                           |
| -------------------------------- | -------------------------------------------------- |
| `pane.focus`                     | Required to attach; no legacy fallback without it. |
| `pane.scroll`                    | Gates explicit history scrolling.                  |
| `tab.create`, `workspace.create` | Gate creation from the existing endpoint.          |
| `health_check`                   | Enables ping/pong.                                 |

`surface_delta` and `surface_reuse` are requested by default and stored per
connection (`settings.terminal_transport`). Changing them makes viewers reattach
with a fresh full frame. Invalid updates close the stream rather than show stale
output. These codecs reduce Herdr-to-bridge traffic; terminal messages of 1 KiB
or more are also WebSocket-compressed to the browser. Kitty graphics are not
shown.

### Geometry, input, and selection

`terminal.attach` sends the pane's `cols`/`rows` and optionally the tab's
`surface_cols`/`surface_rows`. Terminals cancel the UI's CSS zoom and scale the
xterm font instead, so mouse and IME coordinates stay correct.

- Input waits for readiness, revalidates its lease, and is never replayed into a
  replacement terminal.
- Endpoint keyboard input uses basic CSI-u for ambiguous modified keys
  (modified Enter, Backspace, Escape, Ctrl+/ vs Ctrl+_); Herdr re-encodes for
  the application. Legacy attachments send raw bytes.
- PageUp/PageDown are sent as semantic input; half-page history uses
  `pane.scroll`.
- Mouse cells are zero-based and pane-local; only a press inside the pane owns
  a drag.
- Selection freezes the displayed frame until cleared. Edge-drag reads history
  one viewport at a time and stops on release, blur, resize, or content change.

### Links

The browser detects URLs and file paths in soft-wrapped text, including
Windows paths. Inferred paths must resolve inside the pane's workspace.

Endpoint repaints carry a `link_frame` identity that changes with content,
scroll, or geometry. `terminal.link.resolve` checks ownership and frame
identity, then uses the frame's OSC 8 table or, on Herdr 0.9.1+,
`pane.link.resolve` to rebuild wrapped URLs. Coordinates are zero-based cropped
pane cells. Ambiguous viewport-clipped URLs are rejected, `pane.link.activate`
is never called, and only HTTP(S) and safe local `file://` targets open. Hover
never activates a link; touch requires an explicit **Open link** or **File
actions**.

## Browser navigation and creation

`browserNavigation.ts` keeps endpoint workspace/tab selection local to each
browser; snapshots provide topology but never override newer selections. Pane
focus within a tab stays shared and is sent through `pane.focus`.

Creation passes `focus: false` and adopts the returned IDs only if the
initiating selection is still current. Omitting cwd preserves Herdr's
`terminal.new_cwd`. `workspace.path` expands `~` on the connection's host,
validates the directory, and returns up to 50 suggestions; creation rechecks the
path before dispatch.

Only the first workspace in an empty session uses control-socket creation. A
20-second admission deadline covers readiness and validation: expired requests
never run, and dispatched timeouts are reported as uncertain.

## Workspace resource ownership

A **checkout** owns Files, Changes, and Commits. A workspace supplies routing, a
tab a return location, and a pane optional context. Changes and Last step
snapshots do not prove which agent made a change.

Git resource keys combine `worktree.gui_settings_key` with the normalized
checkout path, per connection. Workspaces on the same checkout may share caches.
Actions remember their originating checkout and never fall back to a sibling.
Terminals stay mounted while the Inspector changes. Whether the Inspector is
shown belongs to the workspace (`inspectorShown.v1`, per browser, connection and
workspace); its view, dock and expansion stay the checkout's.

Browser preferences live in namespaced `localStorage` and sync across tabs on the
same origin. Navigation, open files, live draft edits, and focus stay per tab.

Message and Agent History composers share drafts by connection destination,
pane, and terminal identity. Each edit saves text in `sessionStorage` for tab
reloads and `localStorage` for reopening the app; a new tab starts with the last
saved text, then edits independently. Connection generations still guard sends
and async uploads, but do not own the saved text. Recovery never sends a draft.
Sending, discarding, closing its pane through Roamgate, or logging out clears
the saved text. Storage events immediately clear live drafts and old session
copies on logout; a shared marker also invalidates copies in tabs that missed
the event. Authentication-loss redirects clear drafts too, including a direct
server redirect to login before the app loads. Successful closes and observed
pane removals delete saved draft entries, including the shared backup written
by another tab, and retire drafts from all connection generations. A fresh
topology also removes copies of closed-pane drafts from a reloaded tab. Failed
close requests preserve editable drafts.
Paths retained after a partial upload failure are saved with the original
destination's draft; reconnect callbacks append paths without replacing newer
edits or sending input. Unsent input may contain sensitive information and
remains in this browser until cleared. If browser storage is unavailable, only
in-memory reconnect recovery is available.

### Worktree Git status

`workspace.list` attaches each checkout's last known `worktree.git_status`
without waiting on Git, except that the first list to see a checkout waits up
to 300 ms for its first read; a slower read (such as a cold SSH login) leaves
that list without a status and arrives as a push. Entries older
than 20 seconds, or invalidated by Roamgate Git actions, auto-sync and finished
agent turns, refresh in the background: one refresh per runtime at a time, with
one batched SSH command on remote hosts and `GIT_OPTIONAL_LOCKS=0` so polling
never takes the user's `index.lock`. A transport failure keeps the previous
status until the next refresh 20 seconds later or an invalidation: SSH exiting
non-zero, a process that cannot start, and a Git or SSH read that exceeds its
timeout (8 seconds, longer for large remote batches) all count as one, so a hung
Git never replaces a known status with an error. A checkout with no previous
status shows the error instead. Stopping a runtime stops its refreshes.
Changed checkouts arrive as a `workspace.git_status` event whose `data.statuses`
holds `{ checkout_path, git_status }` entries; the browser patches matching
workspaces in place and reapplies pushes that overlap an in-flight refresh.

### Last step capture limits and ownership

Last step snapshots the checkout when the workspace goes from active to idle.
Captures include small untracked files and commits made during the turn, use raw
on-disk bytes (no Git filters), and never touch the user's index.

`workspace.last_step_completed` notifies browsers after snapshot finalization
settles, even when capture is unavailable, refused, or fails. It signals a
completed workspace activity period, not a new Git snapshot, so Files can
refresh independently of Last step availability.

A capture is refused entirely when a file exceeds 8 MiB, content exceeds 32 MiB
in total, or there are more than 10,000 files. It is also refused for symlinks,
special or unreadable files, newline/tab filenames, applicable `filter`
attributes, shared repositories (`core.sharedRepository` other than unset,
`false`, `0`, or `umask`), files on a different filesystem from the Git
directory, or after a 30-second capture timeout. A refusal is logged and the
previous Last step stays available. Snapshots are not atomic against concurrent
edits.

Work happens in an owner-only `roamgate-last-step-capture` directory inside the
checkout's Git directory. Only complete loose objects are hard-linked into Git's
object database; Roamgate never runs `git add`, GC, or deletes user objects.

On Unix, a local bridge timeout asks the capture shell to exit and remove the
quarantine after its foreground work finishes. Until then, new captures stay
blocked, and ordinary Git diffs still have their own 10-second timeout.

**Recovery:** a crash or forced kill can leave that directory behind, and later
captures then refuse to run. Stop captures for the checkout and make sure the
capture shell and its children have exited (reboot if unsure). Then remove only
`$(git rev-parse --absolute-git-dir)/roamgate-last-step-capture`. Never remove
anything from `objects`, `objects/pack`, or the index. Over SSH, a remote capture
may still finish after the local caller fails.

## Filesystem browsing

`file.list` is checkout-relative with realpath/symlink escape checks.
`scope: "filesystem"` with an absolute path enables read-only host browsing; it
is a view mode, not a stored permission. Upload, delete, `file.mkdir`, and
`file.move` are checkout-only and reject absolute paths. Moves use the host's
atomic no-replace rename (`renamex_np`, `renameat2`, or `MoveFileExW`), never
copy, and need Python 3 over SSH.

`file.reveal` runs a fixed per-platform command (`explorer.exe`, `open`,
`xdg-open`), never a shell. It needs `ROAMGATE_ALLOW_FILE_REVEAL=1`, a local
profile, and a loopback peer; loopback does not prove the browser is on the same
machine. See [host file reveal](DEPLOYMENT.md#host-file-reveal).

Previews are inert. SVG is never inserted into the app DOM and carries a
sandbox CSP. HTML previews render in an empty-sandbox iframe with an enforcing
CSP: workspace CSS, images, and fonts are inlined as data URLs; HTTPS
stylesheets load directly from the browser (exposing the viewer's IP); scripts,
forms, frames, and external images/fonts are blocked. Limits: 512 KiB per HTML
or stylesheet, 5 MiB per image/font, 64 resources and 10 MiB per preview
(HTTP 413 beyond that).

## Agent activity

`agent.list` adds `last_activity_at` from the session file's mtime, with a
1.5-second budget; missing data never hides an agent.
[History synchronization](./HISTORY.md) covers transcript projection and caching.

## Merge and pull requests in chats

Agent chats show merge and pull requests through two connection-scoped,
read-only methods, called in the background lane against the workspace's
checkout. `forge.status` reads one request (`{provider, host, project,
number}`, checked before anything runs). GitLab goes through `glab api` on
the checkout's host: a token goes only to glab's default host or to a host
glab has a login of its own for (with the environment's tokens removed); any
other host is refused before glab runs and answered `not_signed_in`. GitHub
goes through gh's own login for each host (`gh auth status --hostname`, then
one GraphQL query). Only the request's own https page is linked: a `web_url`
on another host, without https, or naming another request shows nothing.
`forge.session` gives the workspace's branch's request (the PR/MR badge's
lookup) and what `!N` and `#N` mean there. The server shares answers across
browsers (one request in flight per checkout host and request, kept 15 s;
sessions 5 minutes) and reads the requests of one forge host asked within
100 ms of each other, with those asked in the last 5 minutes, in one GraphQL
query (aliases per project and request; GitLab's REST reads when it answers
no data), keeping each answer 45 s while a pipeline runs, 2.5 minutes while
open and 30 minutes once merged or closed; a refresh click (`fresh`) asks
anyway. Browsers keep one cache entry per request and connection, ask only
while a chip, row or header showing it is on screen and the page is visible,
and refresh every 60 s while a pipeline runs, three minutes while open, six
hours once merged or closed, ten minutes when not signed in, with errors
backing off from 30 s to ten minutes. Chips are drawn into slots
put in the sanitized Markdown after it renders (never in code); what the
forge says is not selectable message text and never goes to an agent. The
history marks a `glab mr create` or `gh pr create` result with the URL it
printed (`created_request`), kept when the payload is redacted.

## Agent integrations

`integration.list` uses Herdr's RPC as the source of truth. Missing versions are
filled from read-only `herdr integration status` on the same host (over SSH for
remote connections), only when the CLI version matches the running server. CLI
failures leave versions unknown without failing the list.

## Ranger

The bridge runs one Pi Durable assistant service, independent of the selected
connection and shared by all authenticated browsers through bridge-global
`bridge.assistant.*` RPC and revisioned snapshot pushes. Reconnecting fetches
state; sends are never replayed.

- **Drivers:** `ranger-driver.ts` sends the Claude Code provider's turns to
  `claude-driver.ts` and every other provider's to Pi. A Claude Code turn is
  one `claude -p` run resumed from the session the last turn saved, with
  built-in tools, other MCP servers, skills and hooks off. Ranger's tools
  reach it over MCP (`claude-mcp.ts`): plain HTTP on 127.0.0.1, with a bearer
  token valid only while the turn runs, read from a temporary mode-0600 config
  file rather than process arguments. MCP tool calls run serially. Interrupted
  Claude Code turns are stopped without replay and their CLI context is cleared,
  because a session pointer cannot prove whether an MCP operation completed.
  The user reviews action receipts before sending a new question.
  A chat that changes driver starts
  afresh, and input sent during a Claude Code turn waits as a follow-up.
- **Tools** are defined in `server/src/assistant/tools.ts` and run through
  `callWorkspaceTool` against the turn's approved scope. Pi's built-in tools,
  extensions, skills, and project instructions are disabled, and workspace
  evidence is treated as untrusted.
- **Scope:** no workspaces are allowed by default. Each turn captures concrete
  connection/workspace pairs (at most 512) and rechecks runtime leases around
  every read. Only the dedicated confirmation can enable high-permission mode
  (`approval_mode: "auto"` with `workspace_scope: "all"`, "Full access"); its
  turns also reach workspaces created after they started, which join the turn
  (`extendScope`) when a tool names one or lists the scope. A workspace Ranger
  creates (a `created` action result) joins the running turn at once and the
  chat's later turns (`created_workspaces` in the chat's saved state), without
  changing the settings' grant; tasks, which outlive the chat, count only the
  grant. Like a grant, it is dropped once a complete listing no longer has it.
- **Actions:** a proposal pins its runtime lease and target, and
  `action.confirm` accepts only the proposal ID. A receipt is saved before
  dispatch, one action runs at a time, and failed or uncertain actions are never
  retried. Pane/agent closes are refused in multi-pane worktree-root workspaces
  because Herdr cannot prevent an implicit group close.
- **Busy turns:** a `send` with `when_busy` is accepted while a turn runs
  (at most 8 waiting messages). `steer` goes to Pi's inbox and joins the turn
  after its current tool round, within the turn's admitted scope; its output
  starts a new reply after the steer. `queue` waits in the snapshot `queue`
  until the turn answers, then is admitted like a new question. A follow-up
  also waits while an action or task preview awaits review. Steers that miss
  the turn, or need a workspace it did not admit, become follow-ups, and later
  steers of that turn follow them. Stop, a failed turn, or a chat switch holds
  the queue (`queue_held`) until `queue.resume` or the next send;
  `queue.remove` drops a follow-up. One worker runs steering, removal and
  sending in queue order, and a single check after every published change or
  request decides when the next follow-up goes.
- **Persistence:** conversations and execution checkpoints live in the assistant
  directory; one bridge process must own it. After a restart, a turn resumes
  only after its endpoints, Herdr boot IDs, and workspaces are re-verified;
  Claude Code turns instead stop without replay as described above.
- **Tasks** live in `tasks.sqlite`, at `user_version` 3: later additions
  (`tasks.all_workspaces`, the `run_notices` table) are made in place, so an
  older bridge, which refuses other versions, still opens it after a rollback.
  Each state change commits before it is
  published. One scheduled run executes at a time, overdue occurrences are
  combined, and runs re-verify identities and permissions. Run results emit an
  `assistant_notification` push; custom notices are deduplicated by event key.
- **Task runs over fixed workspaces** leave out the workspaces closed since the
  task was saved and name them in the run's notice (a workspace reopened under
  a new id is named, not used); a run fails when none is left, or when one
  still open is no longer allowed. After a connection's Herdr restarted (new
  boot ID), an interrupted run does not resume; a new run reads its workspaces
  again, keeps one whose ID still holds the same path and checkout under the
  new boot ID, and skips and names one whose ID now holds another workspace.
  Each saved workspace is compared with the boot ID of now, so a task can keep
  workspaces of one connection checked on two boots.
- **Unreachable connections:** a new run (scheduled or Run now) waits up to
  five minutes, woken by connection state changes, for a connection that is
  connecting, reconnecting, or failed and retrying; one the user disconnected
  is not waited for. It then runs without the workspaces of a connection still
  down and names it with its state in the notice, or fails naming the
  connections when nothing can be reached. An interrupted run resumes only
  over all of its workspaces. A run that cannot start names the workspace,
  connection, provider or step that failed; messages that may carry transport
  or credential details stay masked.

## Reviews

Review sessions and their threads live in `reviews.sqlite` in the data
directory (`ROAMGATE_REVIEW_DIR` overrides), written through on every change
and pushed to every browser as `review` messages; browsers call
connection-scoped `review.*` methods and always write as the user. Browsers
drop a malformed pushed or listed review, and keep comment text not yet saved
per review in `localStorage` (20 per review, 200k characters in all). A diff is
one shell script on the checkout host. A local review (a range or the
working tree) never shows merge request content; GitLab is the separate
review of the merge request (target `mr`, opened from the local review by
`review.gitlab.open`). There the user's review comments and overall comment
are GitLab draft notes read and written through `glab api` on the checkout
host, and nothing of them is kept locally. Review comments written in a
local review of the same checkout on the merge request's branch, and
agents' draft replies, are shown there as pending and sent by
`review.gitlab.push`. A local review comment records the merge request found
for its branch when it is written (`pendingFor`), so a later checkout of
another branch does not move it; one written before any merge request was
found follows its review's branch, checked again before sending. Local from
the merge request's review returns to a local review of that branch
(`review.gitlab.find` with `local`), else opens one. Before `glab api`
asks a merge request's host, glab on the checkout host is asked which host
is its default and whether it has a login of its own for that host:
environment tokens (`GITLAB_TOKEN`, `GITLAB_ACCESS_TOKEN`, `OAUTH_TOKEN`) and
host-less config tokens go only to the default host, another logged-in host
is asked with them removed, and any other host is refused. Agents are kept
from a merge request's review unless GitLab has named a project that is not
a security one (fail closed: before GitLab answers, after a failed refresh,
or for a numeric project id), and such reviews are left out of a
workspace's `watch`, handoffs and the agent's review list. A shown merge
request review polls `review.gitlab.refresh` every minute while the page is
visible (not again within 30 s when shown again); a poll reads the merge
request alone and keeps its threads while its `updated_at` and head are
unchanged, reading them again at least every 5 minutes.

Review diffs run git with the settings that change a patch's shape pinned
(`core.quotePath`, `diff.noprefix`, `diff.mnemonicPrefix`,
`diff.suppressBlankEmpty`, external diff and textconv drivers off), Git Bash
on a Windows server. Context read from the working tree must be a regular
file inside the checkout, links resolved. Images pasted into comments are
stored under `<review dir>/images/<review id>/` and served to signed-in
browsers by `/api/review/image`; a discarded review keeps them until the
bridge restarts, so its undo brings them back. A review restored by that
undo is rebuilt field by field: its id must be a review id, and a thread id
another review uses is replaced.

Agents reach the bridge through one unix socket per connection in
`<review dir>/agent/`, served as HTTP with JSON (requests up to 1 MiB, at
most 8 watches at once per review). Local panes find it through the
`~/.cache/roamgate/review.sock` link, which the bridge replaces in one step
when it starts (not on a Windows server) and removes on exit while it still
points there. A local pane whose `HERDR_SOCKET_PATH` names a Herdr server
Roamgate is not connected to is refused, so its pane ids never reach another
server's panes. On an SSH host, each time the connection's command master is
ready the bridge installs the client and adds
`ssh -O forward -R ~/.cache/roamgate/review.sock:<socket>` on that master, so
agents there use the existing login and no port listens. On each machine
the client's skill (`SKILL.md`, the manual agents read when it triggers)
is installed beside it and linked into `~/.claude/skills` and
`~/.codex/skills`, where Claude Code and Codex look, when those folders
exist and the name is free. An agent signs with
a plain name, can edit only its own comments and cannot post on GitLab. Its
reply to a thread whose last comment is already its own is refused (409),
pointing at `review_edit` (the client's `edit`) on that comment: it
corrects its answer instead of answering itself. The
user's discussion comments reach a review's agent as a prompt typed into its
Herdr pane (`agent.prompt`), a few seconds after they are written: a burst
goes as one prompt, one delivery at a time per review, without control
characters and cut at 16,000 characters. Only connections whose host has
the client get them (local connections once it is installed, SSH hosts once
the setup above succeeded); elsewhere the review says why. So does a
review whose agent has no known pane: the overlay attaches the workspace's
agent pane it shows the review as live with, and **Retry** on an
undelivered comment attaches it or sends again. A busy agent is
tried again up to 10 times, 15 s apart at first and doubling up to 10
minutes. `watch`, a long poll on the service, is for agents without a pane.

Comments follow the agent's session, not a pane. When a review binds an agent
pane, the service records the session Herdr reports there (`agent.sessionId`);
a chat's threads (target `chat`) follow the chat's own session. Each delivery
looks the session up (`agent.list`): the pane reporting it, else the pane
reporting the session a Claude session went on in after a resume or /clear
(its successor transcript, see `session-resolver.ts`). That pane becomes the
review's pane. A review whose session is not found tries the pane it was bound
to, and forgets a pane with no agent left, so the overlay attaches the
workspace's agent pane in its place; a chat's threads never go to a pane
running another session. When the session runs in no pane, the review says so
in plain words ("Claude for this chat is not running in any pane") and the
comments wait: the service looks for the session every 20 s (and again after a
restart, for a review that still has an error and comments waiting) and sends
them once it runs again, as does the next comment or **Retry** in a chat's
threads (`review.retry`). A user comment answered in its thread counts as
delivered, however it got there (`unheardComments` in `shared/review.ts`): only
newer ones and edits made after the answer are sent.

## Voice helper

The bridge runs the voice helper (`voice/helper`) as a child process and
talks to it in frames (`voice/helper/src/frames.rs`,
`server/src/voice/voice-helper.ts`): a little-endian u32 length, a kind
byte (0 for JSON, 1 for a listening session's audio), then the payload,
16 MiB at most. A length of 0 or past 16 MiB, or another kind, is output
that is not frames: the bridge logs its first 200 bytes, escaped, and
restarts the helper at once.

Each listening session lives in one helper process. When that process
stops, each of its sessions gets an `error` event with its `session` and
`recoverable: true`, and is over: the voice socket passes it on and drops
the session (never finishing it in another process), and the page ends
that listening with what it heard so far and listens again on the same
link. An `error` without a session (the channel's own), or one for the
listening that is not recoverable, fails the link; one for another
session is not this listening's.

The page streams its microphone on the voice socket as 16 kHz mono
S16LE, through a windowed-sinc low-pass from the browser's rate, so what
lies above 8 kHz does not fold back into the speech band. With a speaker
model, the helper's listener keeps one voice: from the speaker's reference
recordings (`speaker_reference`), heard first in a session of their own
that is stopped at once, or else from the first 2 s of voice it hears
after a `new_speaker` listening (or after its first listening, when it
knows no voice yet). The helper logs which, so a voice taken from music or
someone else shows. The listener counts the voice the gate's speaker check
takes in, as the gate does, so it knows when a learnt voice is taken.

The listener's final is Parakeet's text, except when the helper also has
Whisper's model: a final that reads as English at least as much as in the
conversation's language (Lingua's confidence), when that language is
another one (the language of the last sentence spoken, or of the last
final), is heard by Whisper's language identification, on the audio the
transcriber got; when Whisper hears the conversation's language more than
English, its reading in that language is the final (`reread.rs`).
Parakeet drifts to English on some speech in other languages, never the
other way.

## Task notifications

With the default `herdr` source, each runtime keeps one passive endpoint shell
(`surface_active: false`) that receives Herdr's `SemanticNotification` (tag 14)
after Herdr applies its own policy. Finished maps to completed and
needs-attention to blocked. The bridge relays these to Web Push and browsers
(`roamgate.task_notification`) and advertises `herdr_task_notifications` so pages
skip their own tracking. Servers without endpoint support fall back to the
`status` tracker, which watches agent transitions (initial state is silent).

Web Push stores private VAPID keys and subscriptions, sends to an allowlist of
push providers with a 10-second deadline, 4 concurrent requests, and a
256-message memory queue. Failures are logged, not replayed. See
[delivery limits](./DEPLOYMENT.md#web-push-notifications).

## SSH transport

Unix SSH runtimes run one OpenSSH process forwarding both sockets into a private
temporary directory. Readiness needs a control `ping` and render handshake.

The control socket is reached through a relay the tunnel runs as its remote
command (`python3`, inline, see `server/src/bridge/herdr-relay.ts`). Herdr
reads a new control connection without blocking and sleeps 100 ms when the
request is not there yet; through a plain `-L` forward it never is, since sshd
connects when the channel opens and the request follows a round trip later.
The relay listens on `~/.cache/roamgate/herdr-relay-<token>.sock`, reads the
request line, then connects to Herdr and writes it, so calls answer in a few
milliseconds instead of 100. It prints a ready line before the tunnel counts as
ready and exits with the session. A host where it does not start (no
`python3`, ssh connected but the command failed) gets the direct forward for
the rest of the runtime; `ROAMGATE_DISABLE_HERDR_RELAY=1` always forwards
directly.
Transient failures retry six times with backoff up to 30 seconds;
authentication, host-key, and protocol failures do not.

Windows-host profiles instead listen on two local Unix sockets; each connection
spawns an OpenSSH stdio process running Herdr's `remote-api-bridge` or
`remote-client-bridge` through PowerShell. A capability probe rejects missing or
old binaries and stopped sessions.

Destinations must be an OpenSSH alias or `user@host`, passed after `--`.
Host-key checks stay on and authentication is non-interactive. Owned paths are
removed only after the child process exits. Roamgate never installs remote
software. See [connection setup](./DEPLOYMENT.md#multiple-and-remote-herdr-connections).

Each Unix-host SSH profile runtime owns two OpenSSH connections. Connection A is
the tunnel above and carries only Herdr's control and render sockets. Connection
B is a command master (`ssh -M -S <runtime dir>/m.ctl -N`) started alongside the
tunnel, kept across tunnel reconnects, and stopped before the runtime directory
is removed. Stopping sends `-O stop`, so new commands log in on their own, and
gives commands in flight over the master up to ten seconds before killing it.
A master that exits after it was ready is started again ten seconds
later, or at the next tunnel start if that comes first, each time it exits. A
master that never became ready is not retried before the next tunnel start.
`ROAMGATE_DISABLE_SSH_MASTER=1` turns connection B off; the legacy CLI
connection and Windows-host profiles never have one, and the Windows stdio
bridges keep one connection each outside the session limit.

Host commands built by `sshCommandArgv` (Git, files, search, worktrees, hooks,
uploads, the remote HOME probe) add `-S <socket>` while the master of a runtime
reaching that destination listens. `-S` overrides the fixed `ControlPath=none`,
which a later `-o ControlPath=` cannot, and `ControlMaster=no` keeps commands
clients: no user `ssh_config` socket is ever used, and OpenSSH itself falls back
to a cold login when the socket is missing, stale, or refuses a session. The
masters are registered per runtime, so stopping one profile never stops another
profile's master on the same host. The shared process helpers, file search
and uploads allow eight concurrent sessions per destination, multiplexed or
cold, below sshd's default `MaxSessions 10`. Further commands queue, at most 64
per destination; the wait counts against the command's own timeout (60 seconds
without one) and ends when an upload's request is aborted. A multiplexed
command that exits 255 after its master died (`-O check` fails) may still be
running remotely, so only read-only commands built with `sshReadCommandArgv`
and run through the process helpers (Git status, file listing and reads, agent
session reads, workspace path checks, the HOME probe) are rerun once cold. File search streams its
output itself and is not rerun. Every other command, including worktree, hook,
upload, write, delete, and Git actions, reports that failure instead of risking
a second run. A 255 from a live master is the remote command's status.

sshd counts a session until the remote command ends, a moment after its
client exits (and longer when a command killed here on a timeout still runs
there), so the host may refuse a session (`Session open refused by peer`)
below eight. The process helpers run retry-safe multiplexed commands with
`-o ProxyCommand=false` ahead of the user's config, so OpenSSH cannot fall
back to a login of its own. A refusal triggers retries over the master after
0.2, 0.5, 1 and 2 seconds, keeping the slot, followed by a cold connection.
For five seconds after a refusal the destination gives no new slot past the
ones then in use, less one. When the socket is gone, reads go directly to the
cold path. Writes and callers that spawn the argv themselves keep OpenSSH's
own pre-execution fallback. The bridge never replays a write based on its
exit code or stderr, which could contain the same diagnostics after it ran.

A host can also keep a connection's sessions taken for good: macOS's sshd
has been seen to stop reaping its session processes, which stay zombies,
so every session of that connection stays counted while new connections
are served. When the master's host refuses eight sessions in a row over at
least fifteen seconds, none served in between, new commands go straight to
their own connection. After the active commands finish, the old master is
closed and restarted immediately, at most once a minute.

A command run with a deadline (the `*Timeout` process helpers) ends on the
host as well as here. sshd keeps a session until its command exits, and a
command waiting on nothing it reads (a locked macOS keychain under
`glab auth status`, a stalled network call) never notices its client is
gone, so each one killed here used to hold one of the host's MaxSessions
for good. The remote line runs the command under `/bin/sh`, which the
commands sent to hosts are written for (`$SHELL` may name a shell, such as
fish, that sshd does not run them in), with a watchdog that kills the
session's process group (sshd gives each session its own) two seconds past
the deadline, and goes away when the command ends; PowerShell commands for
Windows hosts run as they are. A client killed here frees its slot at once,
but the host's session is still counted against the destination's slots
until that remote deadline.

Port forwards (the Herdr tunnel) are not sessions. One master per runtime is
kept: a second would add a login and its lifecycle for sessions that the
retry already covers.

Commands run in one of two lanes. Interactive work, the default, is what the
user waits on. Background work (the Git status refresh, and requests the
browser marks background) holds at most five of the eight sessions, so three
always stay free for the user, and waits behind every queued interactive
command: a freed session goes to the oldest interactive waiter first. Its own
queue holds at most 64 commands; past that a background command is shed at
once. The RPC log treats that error as expected, a shed Git status read keeps
the previous status like any transport failure, and the next round asks again.

At startup, orphaned command masters are stopped only in private, user-owned
runtime directories whose recorded Roamgate owner process is gone. A failed
exit request retains the directory and socket for a later cleanup attempt.

## Distribution model

Production builds embed the frontend and Bun into one executable. Release
binaries, archives, checksums, and update manifests all use the `roamgate` name;
missing or legacy manifests fail closed. Publishing needs all six platform
asset sets. Old clients need [manual migration](./DEPLOYMENT.md#transition-from-herdr-studio--herdr-gui).

## Trust boundary

Roamgate is trusted single-user administration; authentication grants full
authority (see [Security](../SECURITY.md#trust-model)). The browser accepts one
bridge hello before other messages; message kinds are validated and downstream
events cannot inject bridge fields. NDJSON lines are size-bounded, and malformed
terminal frames are dropped.

State-changing HTTP endpoints need authentication plus a marker header; the
push and settings endpoints also reject cross-site requests:

| Endpoint               | Required header                                                                          |
| ---------------------- | ---------------------------------------------------------------------------------------- |
| Updates                | `x-roamgate-update: 1` (legacy `x-herdr-gui-update: 1` is accepted; the new header wins) |
| Web Push subscriptions | `x-roamgate-push: 1`, JSON body                                                          |
| Instance settings      | `x-roamgate-settings`, JSON body                                                         |

Login bodies are limited to 16 KiB (`413`). Headers never replace login.
