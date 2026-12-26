# Architecture

Roamgate's system contracts. See [Features](../FEATURES.md) for UI behavior,
[Deployment](./DEPLOYMENT.md) for configuration, and [Security](../SECURITY.md)
for the trust model.

## System overview

```text
Browser (React + Vite)
   | same-origin HTTP / WebSocket
   v
Bridge front (port, TLS, auth, web app, socket framing) --> local agent CLIs
   ^ internal channel (Unix socket or named pipe)
   v
Bridge core (RPC families) --> optional Herdr sockets
```

The Rust binary (`crates/roamgate`) runs as two processes. The front holds
the port, owns Native Chat processes and spawns the core. The core handles
browser RPC, routes and socket messages. It delegates Native Chat operations
to the front and connects to Herdr for terminal workspaces. When the core
exits the front closes its browser sockets and restarts the core with a
growing delay. The channel and the families it routes to are specified in
`contract/wire/core-channel.md`.
Ranger uses Rust HTTP clients for model APIs and existing A2A agents.

For Herdr workspaces the bridge connects to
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

Every network call to a forge (`glab`, `gh`) goes through one gate per
checkout host and forge host (`crates/roamgate-forge/src/gate.rs`): at most
60 calls a minute and four at once, queued in order and given up past the
caller's deadline; a 429, `Retry-After` or `RateLimit-Remaining: 0` pauses the
host until the forge allows; identical calls share one answer in flight and
for a while after; GETs are sent with `If-None-Match`, and a 304 answers with
the remembered body. Each call logs one `forge call` debug line (feature,
kind, host). PR/MR badges ask the forge for one GraphQL query per GitLab
host covering every branch asked about together (and those asked in the last
15 minutes), kept 2 minutes for an open request, 3 without one and 30 for
merged or closed ones; CLI logins and project ids are kept 10 and 30 minutes.
The sidebar asks a badge again only when its age passes 3 minutes (open), 5
(no request), 30 (merged or closed) or 10 (no CLI or login), whichever
connection or workspace is shown, and nothing while the page is hidden.

## Local chat ownership

The home page at `/` opens Native Chat. A `?chat=<id>` link selects a chat tab.
It connects the bridge without loading the terminal application. The terminal
workspace loads on `/?herdr=1`, existing work, task and review links, and node
pages. On a fresh server the implicit local Herdr connection stays dormant
until a client requests `connections.list`. Saved connections and explicit
socket or SSH settings retain their configured startup behavior.

The front stores checkout membership and default agents in the private
`local-workspaces.json` registry. A workspace is identified by its canonical
root folder, which doubles as its main checkout. Linked worktrees must share
the same Git common directory. The front serializes checkout creation and
linking independently of sends and interrupts. Creating a branch runs
`git worktree add` from the root checkout's HEAD into a new sibling directory.

Each chat tab belongs to one checkout by canonical path. Older conversations
without a registry entry are grouped by folder as main checkouts on load.
Tabs share the checkout's files. File previews and Git reads use the saved
checkout root and the local workspace and Git helpers. Archiving the final
tab leaves the checkout registered.

The authenticated home bridge routes [local chat operations](../contract/README.md#local-chats)
to the long-lived front over the private core channel. Each chat binds a random
id to a canonical working directory and a protocol driver. The front owns
the CLI pipes, a `ConversationSession`, and one-shot permission requests.
The bridge has no pane id to resolve and cannot redirect input to the
currently selected Herdr connection. Node pages route these calls home.

Opening settings starts the tab's CLI if needed and asks the driver for
selectable models. The front validates saved overrides against that list,
the model's supported reasoning levels and an allowlist of permission modes.
Pi supplies its current model and thinking levels over NDJSON RPC. Kimi Code
and DeepSeek Harness expose ACP `configOptions` on session open and after
a change. The front keeps opaque provider ids intact and checks the
acknowledged selection before saving. These three agents report thinking
levels for the active model only.
It serializes changes with sends and reapplies saved choices before accepting
a new turn. A refused control fails the send. The message can only be written
to the same process that received the controls.

The browser separates the editable draft from a per-chat send queue. A retry
reuses the original message id. On reconnect, the browser checks accepted
message ids before sending the next queued turn. A reload restores pending
text and file names for manual recovery. It never replays an unconfirmed turn
automatically after a page reload.

The front pushes updates for the active chat over the authenticated browser
socket. Each update includes the previous and next revisions and replaces
the changed suffix or appends to a streaming text block. The browser
resynchronizes on gaps and periodically checks the revision. Servers without
watch support use state polling.

The browser sends attachment bytes only on Send. The front buffers bounded
chunks in memory by chat and message id. It publishes private files in
`local-attachments/` under the data root and stores names, sizes, image
types, random ids and digests in each user message. A chat can only fetch
an image referenced in its own transcript. The front checks its type and
digest on read. Chat updates carry metadata only. Codex, Claude Code, Pi, AGY
and Maki take native image input. Generic ACP adapters use image blocks if
the agent advertises `promptCapabilities.image`. Other attachments go to
the agent as local file references.

The CLI survives a browser disconnect and a core restart. A full server restart
ends the process. The front restores private records from `local-chats/` under
the data root without replaying input or approvals. A subsequent message asks
the driver to continue the recorded agent session where supported. The agent
owns its native history. Local chats have a 128 KiB input limit, a 1 MiB
output budget per turn and a 4 MiB history threshold for accepting another turn.

Tool events with the same id in a turn update one row in place. Inputs over
16 KiB are omitted and result text is clipped to 8 KiB, with a separate
128 KiB detail budget per turn. The front masks common credential keys and
recognizable secrets before retaining details. Treat saved transcripts as
sensitive, since commands, file edits and output can contain private data.
A turn ending without a tool result leaves that call incomplete or interrupted.

## Connection isolation

`ConnectionManager` owns the shared profiles and one `ConnectionRuntime` per
profile. Each runtime owns its transport, viewers, subscriptions, caches, and
reconnect lifecycle. Disconnecting stops the runtime and SSH tunnel, never Herdr.

- Every downstream request carries a connection ID and runtime generation and
  holds a lease on a ready runtime. Replies, events, and frames carry the same
  identity; mismatched or stale identities fail without fallback.
- When a runtime is replaced, old leases are retired first. Effects already
  sent may finish, but their results are discarded.
- A browser still holding an older runtime (a page in the background when a
  connection reconnected) drops the new runtime's pushes, but a push of a newer generation
  or a call refused with `connection generation changed` makes it read the
  catalog again at once, so it follows the new runtime without waiting for
  its status poll.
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

## Node pages

A page a Roamgate node served (the Mac's, on its own origin) learns it from
the node's hello, `node: { home, connection_id, version, public_origin? }`,
and then holds two
sockets (`web/src/routedBridge.ts`, each an ordinary `Bridge`):

- The home's `/ws` serves everything as on the home's own page: the catalog,
  every connection, Work, reviews, settings, voice and notifications. The
  home's cookie is sent because both origins are the same site.
- The node's own `/ws` serves the node's connection's latency-critical
  families: terminals, Herdr topology and actions, files, the git reads of
  Changes and Files, and agent session reads, whose pushes are then taken
  from the node's socket only. `web/src/nodeRouting.ts` is the one list; the
  rest of that connection (git writes, worktrees, conversations, reviews)
  stays on the home's path.
- A pane conversation mode holds is the exception: its headless Claude's
  session is in the home's conversation leases, which the node's Herdr
  never hears of, so the node answers its agent session reads
  `status: missing_session`. The page learns such panes from the home's
  chat state and `agent_chat.lease` events (`owner: conversation`), and
  from a node answer `missing_session` the home answers with a session;
  their agent session reads, history subscription and
  `agent_history.changed` pushes then come from the home, back to the node
  once the pane is handed back to its terminal. In the node's agent and pane
  lists such a pane is the home's entry (its agent, status and session as
  conversation mode has them), from the home's own lists, read behind each
  of the node's; the home's agent list showing a pane's session as
  `roamgate:headless` also marks it held. When they change the page is told
  (`roamgate.held_panes_changed`, the page's own event) and reads its lists
  again.
- Each socket keeps its own runtime generations. The page sees one
  generation for the node's connection, which changes with the socket that
  serves it: when the node's socket drops (or its hello is incompatible) the
  connection goes wholly to the home, and back when the node returns, each
  time re-read and re-attached as after a reconnect.
- While the home is down the page keeps the node's connection, shows the
  home's data read-only from the node's copy and queues the writes listed
  below on the node (see "A node page while its home is away"); every other
  call of the home fails without being sent, saying the home is away (a
  section of settings the home keeps says so once instead of each setting
  failing). When the home refuses the page's socket for lack of a session,
  the page offers the home's sign-in in a new tab and its socket retries by
  itself.
- The home's cookie only comes to a page on the home's site. A page opened
  at an address (`http://127.0.0.1:8787`, a LAN IP) or at localhost never
  gets it: it shows the node's connection alone and offers the node's own
  address on the home's site, `roamgate node --public-origin` (its
  `public_origin`), when it has one.
- A browser on a node's machine that opens the home's page is sent to the
  node's page, which serves its machine's own connection from there: a
  home with node origins (its settings' `node_pages`, which `roamgate setup
  node` records, and `ROAMGATE_NODE_ORIGINS`) answers a page navigation (`GET`, HTML
  accepted, a document; never `/api/`, `/ws`, rendered pages, the login, the
  preferences frame nor a fetch or a frame, so a node page's own requests
  never loop) with a 302 to the node page's origin with the same path and
  query; the browser keeps the fragment across it. The core decides
  (`GET /api/node-redirect`): the client is the last `X-Forwarded-For`
  address behind a proxy on the home's machine (`tailscale serve`), the
  peer's otherwise, and it goes to a node whose link is up when that link's
  `node.page` lists the address among its machine's and says the machine's
  page (`roamgate node --listen --public-origin`, which writes `page.json`
  in its config directory) answers its `/healthz` now
  (contract/wire/node-link.md); the target must be one of the node
  origins. Anywhere else, or while the page is down, the home's page is
  served as usual. `?stay=home` keeps a browser on the home for its session
  (a session cookie, `roamgate_stay_home`, and the address again without
  it); the node page's "Open on the desktop" link opens the same page on the
  home that way. The interface setting `nodePageRedirect` (Preferences,
  Instance) turns it off for every browser.
- The page looks and behaves like the home's page in the same browser: the
  appearance and behaviour preferences a page keeps in its browser storage
  (`HOME_PREFERENCE_KEYS` in `web/src/homePreferences.ts`: theme, accent,
  scales, fonts, terminal themes, panel modes, terminal keys, review and
  speech preferences...) are the home origin's, read, followed and written
  through a hidden frame of the home, `/node-preferences`, which only the
  node origins may frame and which answers only them. The
  preferences the server keeps (shortcuts, Vim keys, wide diffs, overlay
  tabs) come from the home over its socket.
- The page starts from everything else the home's page kept in the same
  browser (`web/src/homeCopy.ts`): on its first visit the same frame
  exports the home origin's whole storage and the page's IndexedDB
  databases (draft images, agent history and review list caches), which
  the page takes once where it has no value of its own (an object gaining
  the entries it lacks), records (`homeCopy.v1`) and reloads from. Settings
  (Instance) copy again on demand, the home's values then replacing the
  page's. Never copied: the preferences shared live above, this origin's
  push subscription state (`taskNotificationTransport`), the home's logout
  and migration markers, the server-kept settings' unsent changes, a
  devtools switch, the Android app's note, and sessionStorage, which is
  per tab on the home too.
- HTTP routes follow the same split (`web/src/httpRoute.ts`): the node's
  connection's scoped routes go to the node, every other `/api/` route to the
  home, which answers its node origins with CORS. A connection's requests
  the page sends itself (an image or file upload, a file deletion) go to
  either origin, and to no other.

Pages without a node advertisement keep one socket and their own origin.

### A node page while its home is away

The page talks to its home on its own socket, so the node never sees the
home's answers: the page hands them to the node, which keeps them on its
disk (the `node_offline` family, `bridge.node.*`; the home answers
`not_a_node`). `web/src/nodeOffline.ts` is the one list of what is copied
and queued; `web/src/nodeOfflineLayer.ts` does it for the routed bridge.

- **Copy.** While the home answers, the reads the page shows of it (the Work
  board and an item's threads, the home's catalog and its other
  connections' topology lists, the Workspaces arrangement, agent sessions,
  reviews and the MR inbox, other connections' chats) are put on the node
  (`copy.put`, keyed by method, connection and parameters without `since`
  or `open`), only when they changed and at most every 5 s per read; the
  node keeps each in `home-copy/` with the time it was read (4 MB per read,
  256 MB in all). While the home is away those reads are answered from the
  copy (`copy.get`), the board with the queued changes applied, the home's
  other connections added to the node's catalog; the status bar says the
  desktop is unreachable and the age of the oldest copy shown, and each view
  drawn from the copy (the Work board and an item, Reviews, a chat) says
  "Desktop's copy as of" the oldest copy it was drawn from (`CopyAge`).
- **Outbox.** While the home is away, comments, replies and resolving in
  reviews and on Work items, a Work item's state and tags, done and reopen,
  and chat messages are queued on the node (`outbox.add`, `outbox.json`,
  written before the page is answered `{queued: true}`), with their target
  and what the copy showed of it (their base). Threads draw them as queued
  (and why one was not sent), a Work card says Queued (Not sent when one
  waits for the user) until they are sent; the status bar's panel lists
  them with Send anyway and Discard. A comment
  on an item with no review yet carries the item, whose review is made when
  it is sent. Nothing else is queued: starting agents, terminals and git on
  other connections, settings, connections, voice and MR review actions
  need the home at that moment.
- **Replay.** Once the home's socket is back and its catalog applied, one
  page of the node (the holder of a 30 s lease, `outbox.claim`) sends the
  queue oldest first. Each write is checked against the home first: a Work
  item's field changed on the home since the base, a thread resolved or
  gone, an item gone, a chat whose pane is gone, which switched agent or
  moved to another conversation (its work session, else its session) is a
  conflict (`outbox.settle` `conflict`, with why)
  and holds that target's later writes; a write the home already has is
  settled without being sent. The home unreachable again stops the replay,
  the write still queued; an error of the home makes it `failed`. Conflicts
  and failures stay listed until sent anyway (`outbox.retry` with `force`)
  or discarded; every page of the node is told the queue changed
  (`node_outbox`).
- **Each once.** Each write is sent with its id as the request envelope's
  `idempotency_key`. The home runs a family method sent with a key once: it
  records the result in `idempotency.json` (30 days, at most 2000 keys;
  results over 16 KiB as `{idempotent: true}`) and answers the same key
  again with it without running the call, across restarts; a failed call is
  not recorded. Review comments also keep their client ids.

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

## Overlay tabs

A Space's overlay tab is marked in the server's interface settings
(`ui.overlayTabs`: connection id, then workspace id, then tab id), so every
browser and Ranger agree on it. Herdr has no tab metadata to hold the mark, but
it persists workspace and tab ids with its session, so the mark survives
restarts. Marks of closed workspaces, and of tabs this page saw and then lost,
are dropped after a full list read; an empty list never clears them.

`splitOverlayTopology` is the single exclusion point: each list read moves the
overlay tabs and their panes from `tabs`/`panes` to `overlayTabs`/`overlayPanes`
and corrects workspace counts, so no list or count sees them. The overlay renders
through the same pane layout and terminal views as the displayed tab, reading
its own layout and selection through a pane scope; its selection stays in the
browser and never becomes the tab selection. It does not drive the relay
viewport, so showing or resizing it never reflows the panes underneath. Once
shown it stays mounted and hidden with `visibility`, keeping its streams
attached.

Whether the overlay is shown is per browser, connection, and Space
(`overlayShown.v1` in localStorage), and only an explicit show or hide writes
it. The store derives `overlayOpen` from it in `set()` whenever the displayed
Space, the connection, or the Space's overlay tab changes, so a switch shows
the displayed Space's own overlay in the same update that displays the Space,
and no later step of the switch (a refresh started for the previous Space)
can hide it. The overlay is hidden and forgotten only when its tab is gone.

Herdr plugin popups still render through the legacy direct-attach path; the
popup observer is already event-driven (endpoint surface pushes), with one
`terminal.watch_popup` read when a browser connects.

## Workspace resource ownership

A **checkout** owns Files, Changes, and Commits. A workspace supplies routing, a
tab a return location, and a pane optional context. Changes and Last step
snapshots do not prove which agent made a change.

Git resource keys combine `worktree.gui_settings_key` with the normalized
checkout path, per connection. Workspaces on the same checkout may share caches.
Actions remember their originating checkout and never fall back to a sibling.
Terminals stay mounted while the Inspector changes.

The inspector has one header row (`WorkspaceInspectorHost.tsx`): its views
put their controls in its slot (`inspectorHeaderSlot.tsx`). The host gives
`InspectorHeaderSlotContext` (the slot's element, the shown view); a view's
part wraps its controls in `InspectorHeaderControls`, which portals them
into the slot while its view (`InspectorViewContext`) is shown, renders
nothing while another is, and gives them the part's own row (`fallback`)
outside the inspector or when `inline` (Review only and the Files zen,
which cover the window; an embedded or a commit's diff). The controls stay
in the part's React tree, so its key handlers still see their events; a
part reading keys on the window takes its controls' element too
(`headRef`).

Changes, Commits and a file's changes in Files draw diffs through one surface,
`DiffSurface` (Pierre's `@pierre/diffs`, virtualized, highlighted in workers).
It only draws: each view keeps its own state and gives the surface the patch,
the options, what is shown under lines and what a line selection does.

Changes is the review. Its Working scope reads one
diff per file: `git.diff_file` with kind `combined` (`git diff HEAD`, an
untracked file listed by `git ls-files --others` as new; a FIFO, a device or
a path through a link out of the checkout refused; the user's diff settings
pinned as the review's patch loader pins them). The answer adds `staged`,
the changed lines the index holds (HEAD's removed lines `git diff --cached`
removed, the working tree's added lines the index added, mapped through `git
diff`), from which each chunk is staged, unstaged or partly staged. Threads
anchor on that numbering. The tree keeps the status entries
(`GitDiffEntry.parts`) for its groups and menus. On a read of a worktree
review (`review.list`, `review.get`, `review.open`) the server moves threads
still anchored on a staged, unstaged or untracked entry's own diff
(`anchor.feedback` kind) onto the combined diff by their line's text, in the
background and once (`crates/roamgate-review/src/anchors`); one it cannot
place keeps its anchor. A draft's anchor diff (`anchorDiff`) reads only the
anchor's file, whole, and the worktree review's state fingerprint hashes
every untracked file: the whole patch's 4 MiB and 200-untracked-file caps no
longer apply to either.

Each Changes scope is a review session (`ReviewTarget` in `shared/review.ts`),
bound by a read-only lookup (`changesReview.ts` `scopeReview`): Working is
the checkout's `worktree` review; Branch the `range` review of `HEAD`
against Automatic's base (the review that follows Automatic, `automaticBase`)
or against the base picked in Compare against; Last step the `step` review
of the step shown; a review opened by name (a range of other ends, a
`compare`, an older step's) is a scope of its own, named in the scope line,
until a scope is picked. Showing a scope never creates, touches or publishes
a session: a scope with no review yet is read with its target instead of a
session (`review.diff`, `review.commits`, `review.state` and `review.file`
with `workspace_id`, `checkout` and `target`: an unstored session,
`service.preview*`), so an agent's id-less `review_get` keeps finding the
review last written. The first comment, mark or agent action opens it
(`review.open` with the scope's target, `scopeOpenTarget`). A comment
written while a review is shown as a scope (a merge request's, a compare,
a range opened by name) names that session (the note's `review`) and is
written in it (`review.get`, then `review.thread.add`), never in a review
opened for the checkout's branch.
A checkout's code reviews (its `worktree` review and its ranges, not a
compare, a step or a merge request) are one review: each scope draws and
lists the threads of all of them (`checkoutReviews.ts`), and the server
gives each such review the others' threads as `shared`, so an agent's
`review_get` reads them too (each with `from_other_review`) and a reply
goes to the thread's own review.
An agent's `review_open` of a range whose two ends name the same commits as
a kept range of the checkout (`review.equivalentTarget`, with `loadHeads`)
opens that review. Reading a range's commits (`review.commits`, an agent's
`review.get`) moves the checkout's threads written on a commit the branch
no longer has (`crates/roamgate-review/src/anchors`): onto the commit with
the same patch id, else subject (another branch's review only by patch id),
at the line reading the same text (and quote), else onto that line in the
whole change, else `anchor.outdated`, kept where it was. Automatic's base
never is a metadata ref (`isMetadataRef`: outside `refs/heads` and
`refs/remotes`, or Entire's `entire/checkpoints`), even one a remote HEAD
names; a review that followed Automatic onto one moves onto the default
branch at its next automatic open. Comment text left unsent is kept per
editor (`reviewDrafts.ts`, keyed by where it was written); Changes reopens
the newest in place once its rows are drawn, and `:drafts` the next.

A review of commits (the Branch scope, a range) has two kinds of view
in Changes (`useChangesViews.ts`, `ChangesCommitBar.tsx`): all the changes,
or one commit at a time (`<` `>`, `gc`, `:commit`, `:all`, `:commits`),
oldest first, its message first as the file `:commit-message`; a branch with
nothing of its own shows its history, latest first. The Branch scope's
all-changes view is Changes' own per-file diffs. Every other view (a
commit, a range, a compare, a step, a merge request) is read file by file
(`reviewDiffLoad.ts` `ViewLoad`): `review.diff` with `summary` (and
`commit` for a commit's view) lists every file with its status and line
counts and resolves the two commits it is between (a range's merge base and
head, a commit's first parent or git's empty tree for a root commit, a
step's snapshots: `crates/roamgate-git/src/review_files.rs`); then
`review.diff` with those `base` and `head` and up to 32 `files` reads their
patches, each cut at 512 KB. The files near the reader are read, a block
ahead of them, two requests at a time; large and generated files wait to be
asked for. Nothing caps the whole change. A merge request (or pull request)
is read with Git too: its base and head come from the forge's record of it.
Read that record with the active forge credentials before opening a diff
or reporting its state. Do not use an earlier record as proof of access.
The base, start and head form the review state; when they move, the view
reads the new head and says so. When the
checkout lacks its commits, its head ref (`refs/merge-requests/<iid>/head`,
`refs/pull/<n>/head`) is fetched from the checkout's remote for its project
(`crates/roamgate-git/src/review_fetch.rs`: no branch, tag or FETCH_HEAD is
written); a read waits 3 s for that fetch, which goes on by itself, then
answers with the forge's whole diff. A failed fetch (no remote for the
project, refused) is not tried again for 5 minutes. Opening a review, the
view it opens on is read with its commits (`first`), not after them. A
range base `SHA^` (or `SHA~1`) of a root commit is git's empty tree.
The view shown is kept per review (`reviewPlace.ts`, keyed by session, or
by checkout and base for a scope with no review yet), and followed through
a rebase on reload (`reviewFollow.ts`). A comment written in a commit's
view names the commit (`anchor.commit`, `commitSubject`, `commitParent`) and
shows in that view only. `review.state` is polled while shown (and 3 s
after opening): a change offers a reload (R, gr, `:e`) beside the commit
bar, a merge request's is read at once.

Where a review shows (`changesReviewOpen.ts`
`changesReviewChoice`, used by the review toggle, the board's Local
reviews, the inbox, an agent's `review_open` and `/rg-review`): every diff review
(worktree, range, step, merge request) shows in Changes; only chats and
rendered files keep their homes. The board's Local reviews read their
branches with `review.activity` naming the reviews of one checkout
(`session_ids`), one call per checkout: the server reads each checkout on
its own, a few at once, and says a checkout that does not answer within
five seconds `unreadable` instead of waiting on it; a review of a
connection that is not ready is not asked about. A review shown in Changes is pinned to its
workspace in the browser (`reviewChangesPins`); an agent's review of a
workspace that is not focused waits there and shows on arrival. Commits'
Review this commit asks Changes for the Branch scope on that commit
(`reviewGoTo.commit`), else opens the commit's own range review
(`SHA^..SHA`, `openCommitReview`). The review stepping aside (Cmd+K, voice
arrival, Go to the agent's pane) docks an expanded inspector on Changes;
keys that are the app's (`reviewKeyRoute`) are
left by Changes' cursor to App's capture listener. `review.gitlab.open`
takes an optional `url`: the request the PR/MR card shows (its chosen
remote), opened without the branch lookup. A review of a repository the
workspace does not hold is shown in the focused workspace's Changes on its
root, `elsewhere` marking the scope line. Git actions act on the
inspector's checkout only: on another repository (`ShownRepo.own` false, or
a review whose root is not the shown checkout) the tree offers none and
`:stage`, `gs`, `:discard` are refused with a message.

A merge request's review in Changes (`changesForge.ts`,
`ChangesForge.tsx`) uses `review.gitlab.refresh` with
`poll` every minute while shown and on the page's return (not within 30 s
of the last), forge discussions written on an older head found again by
their text in today's file (`relocateLine`, both versions read once per
head with `review.file`), placed per view (`placeForgeThread`: in a
commit's view only those on that commit's head, counted as outside
otherwise; in all the changes, an older head's not found again on the
whole request). Draft replies are `review.reply` (drafts on the forge,
never published), "Make it mine" `review.adopt`, the GitLab draft button
`review.gitlab.push` (draft notes, not submitted). The Local / GitLab switch
uses `review.gitlab.open` (shown as Changes' review scope) and
`review.gitlab.find` with `local` (back to the checkout's branch scope).
Agents are kept from a merge request until it is read and not confidential
(`reviewAgent` `agentAllowed`).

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

### Workspace arrangement

The user's arrangement of the Workspaces list is stored on the Roamgate server
in `settings.json` as `workspace_tree` (absent while empty) and shared by every
browser. `shared/workspaceTree.ts` defines it and the operations on it, used by
both sides. It is a list of nodes in sibling order, each with an id and a parent
id: label groups, and workspaces named by connection id and a reference. A
workspace whose parent is null and that has no `root` stays in its usual place
and only holds children. `root` marks an explicit top-level placement: `top`
above the list, `list` in the list at Herdr's position but never nested under
its repository, `bottom` below the list. A group whose parent is null shows at
the top of the list, or below it with `root: "bottom"`. A move's parent is a
node, a workspace, `{ root }` for the top level, or null for the usual place.

A workspace reference is its checkout path on its host, else its label, plus
Herdr's workspace id as a hint. `workspace.list` gives an id, a number, a
label and, for Git checkouts, `worktree.checkout_path`. Ids and numbers are
Herdr session state that a restored session may assign again, so they never
identify a workspace alone; checkout paths survive Herdr restarts and host
reboots; labels are the user's to change. Browsers match references to live
workspaces by path, then by label, then by last id (a renamed workspace without
a checkout), each live workspace once, and send the server what changed
(`refresh`). A reference on a connection that is not ready resolves as
offline and one that matches nothing as gone; both keep their place.

Browsers change it through `bridge.workspace_tree.get` and
`bridge.workspace_tree.apply` (up to 64 operations: move, create, rename,
collapse or delete a group, remove a workspace, refresh), which apply in one
settings write and refuse a move into its own subtree or a result over 512 KiB.
Every change, whoever made it, is pushed to every socket as `workspace_tree`.

A group may name its coordinator's workspace (`coordinator`, a workspace
reference, set or cleared with the `set_coordinator` operation). That
workspace is not a node of the tree: browsers match it after the tree's own
workspaces, by path or label (an id alone is not enough), never list it, and
show it on its group's row with its agent's state; they send its new id,
label or path back with `set_coordinator`, as `refresh` does for nodes. The
browser starts a coordinator itself (`web/src/components/FolderCoordinatorDialog.tsx`):
`workspace.create` (and `file.mkdir` plus a `cd` for a missing last
directory), `agent_profile.launch` typed into its pane, `set_coordinator`,
`bridge.work.project.set` on the project named after the group (its roots
joined by the group's workspaces and the coordinator's directory,
`coordinator` its pane), then `bridge.work.coordinator.brief`, which answers
at once and hands the brief to the pane as an agent message is (the
conversation's queue, the Claude mod, else typed once its agent is idle),
trying again for three minutes while the agent starts.
The server places workspaces itself when it knows who asked: the `worktree.create`
RPC and Ranger's worktree and workspace actions place the new workspace under
the source workspace, and `roamgate-review worktree|workspace|place` under the
calling pane's workspace, or with `--group PATH` into the group that path of
names reaches (`shared/workspaceTree.ts` `resolveWorkspaceTreePath`:
case-insensitive, from the top level, else from the caller's group upwards;
`--create-group` adds `create_group` operations for the missing part, else the
command is refused before anything is made; `roamgate-review groups` lists the
paths). Automatic placement skips a workspace the usual list already
nests there (a worktree made from its repository's main checkout) and one the
user has placed, at the top level included.

Subagent rows read `connections.agent_tasks`, a batch over any connection of
what `agent_tasks.get` gives, trimmed to ids, kinds, titles, statuses and times.
Browsers ask again only when an agent's state or activity changes.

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
on-disk bytes (no Git filters), and never touch the user's index. A tracked
regular file that a refresh of a private copy of the index finds unchanged
keeps its indexed blob and is not read again; only changed, untracked,
sparse, assume-unchanged or unmerged paths are read, so the limits below count
those files.

`workspace.last_step_completed` notifies browsers after snapshot finalization
settles, even when capture is unavailable, refused, or fails. It signals a
completed workspace activity period, not a new Git snapshot, so Files can
refresh independently of Last step availability.

An untracked file over 50 MB is left out of the snapshot and named with it
(`skipped`); the step's review says so. Any other capture is refused
entirely when a tracked file exceeds 50 MB, content exceeds 128 MiB in total,
or there are more than 10,000 files. It is also refused for symlinks,
special or unreadable files, newline/tab filenames, applicable `filter`
attributes, shared repositories (`core.sharedRepository` other than unset,
`false`, `0`, or `umask`), files on a different filesystem from the Git
directory, or after a 10-second timeout. A refusal is logged and the previous
Last step stays available. Snapshots are not atomic against concurrent edits.

**As a review target** (`{ kind: "step", step, before, after, at?, skipped? }`):
the step's two snapshot trees; its review is one per step (the same two
trees), opened only when a comment is written on the Last step or an agent
runs `roamgate-review open --last-step` (`review_open` with `last_step`),
never one per step automatically. The runtime's store (`refs: true`) keeps
each completed step's trees under
`refs/roamgate/steps/<workspace>/<step>/{before,after}` (and the left-out
paths as a `skipped` blob), so a restart reads the workspace's latest step
back from its refs and git's collection keeps them. After each step the
workspace's refs are dropped but for its last 5 steps and the steps whose
review has threads (`service.keptSteps`, `keepLastSteps`); a dropped step's
trees go with git's next collection, and its review then says its snapshot
is gone (`base-gone` / `head-gone`). The kind is new: a build that does not
know it reads the stored review without crashing (no target validation on
load; its describe and diff fall back) and lists it.

Work happens in an owner-only `roamgate-last-step-capture` directory inside the
checkout's Git directory. Only complete loose objects are hard-linked into Git's
object database; Roamgate never runs `git add` or GC, and deletes only its own
`refs/roamgate/steps/` refs.

A capture holds an OS lock on `roamgate-last-step-capture-lock`, next to that
directory, for as long as its shell or any child lives (`flock(2)`, taken with
`flock(1)` or, where that is missing as on macOS, with Perl; Git for Windows'
Perl emulates it over `LockFileEx`). The lock lives on the checkout's host, so
it holds over SSH and across PID namespaces. A crash can leave the directory
behind: under the free lock the next capture reclaims it when it is marked as
locked (this version's captures mark it) or is over an hour old (an earlier
version's). A capture that finds the lock taken refuses (`capture locked ... by
a running capture`).

**Recovery:** on a host with neither `flock` nor `perl`, captures run unlocked
and a leftover directory keeps refusing them. Stop captures for the checkout and
make sure the capture shell and its children have exited (reboot if unsure).
Then remove only `$(git rev-parse --absolute-git-dir)/roamgate-last-step-capture`.
Never remove anything from `objects`, `objects/pack`, or the index. Over SSH, a
remote capture may still finish after the local caller fails.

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

### Language servers

`lsp.status`, `lsp.definition`, `lsp.references`, `lsp.hover` and
`lsp.symbols` are routed by the workspace family
(`crates/roamgate-workspace/src/lsp.rs`). Each names a file and authorizes
it as `file.read` does; the file must also be inside a checkout explicitly
allowed by the server operator. A local checkout is allowed when its
realpath is one of `ROAMGATE_LSP_TRUSTED_CHECKOUTS`'s, resolved here. An SSH
profile's checkout is allowed by a `HOST:/path` entry of
`ROAMGATE_LSP_TRUSTED_SSH_CHECKOUTS` whose `HOST` is the profile's SSH
destination exactly: one SSH command (`trust_script`) resolves on the host
the checkout, the file's directory and each path listed for it (`cd -P`,
`pwd -P`, each answer ended by NUL), and the checkout is allowed only when
its resolved path equals a resolved listed path, never by their words and
never through a parent or child. The file must resolve inside the resolved
checkout and be a regular file, not a link; the server then sees the
resolved paths. Without an entry for the host no command runs there. A
node can allow its own local checkouts independently. An out-of-checkout
location comes back as an absolute path with `inside: false`, without its line text.

A review's diff asks with `root`, the repository its diff is of when that
is not the workspace's checkout (authorized as git.diff's `root`: a
repository a pane of the workspace is in), the path then relative to it,
and with `text`, the line it shows at the position. The relay checks that
line against the file it syncs: another text there (the review shows
another version than the checkout's at that line) fails the call as a
place not known to the language server, and nothing is asked.
`lsp.status` with `head: true` adds the checkout's HEAD commit, for the
review to say when it shows another commit than the one checked out.

The relay picks the server from the file's extension and the project
markers above it, up to the checkout (`lsp/pick.rs`): the outermost Cargo
`[workspace]`, `package.json` / `tsconfig.json`, `pyproject.toml`,
`go.mod`, and for C and C++ a `compile_commands.json` (the checkout's
`build`, `builddir`, `_build` or `out` directory is passed to clangd). One
probe per host and checkout (a local `PATH` search, or one `sh` script over
SSH) finds the programs, `ROAMGATE_LSP_PATH` first (locally), then `PATH`,
`~/.local/bin` and `~/.cargo/bin`, and whether lspmux is configured
(`~/.config/lspmux/config.toml`); the answer is kept two minutes.

A server is one session per host, program and root, spawned in its root
(over SSH as `cd ROOT && exec ARGV`), wrapped in `lspmux client
--server-path PROGRAM -- ARGS` when lspmux is configured, and then only
through it: a session that fails is started again through lspmux after 20
seconds, and an lspmux not installed or whose `connect` socket is missing
fails the server with that reason (probed again on the next request, not
kept two minutes) rather than starting it directly. A host without lspmux
configured starts the server directly. The session
speaks JSON-RPC with Content-Length framing over the process's stdio
(`lsp/session.rs`): it answers the server's own requests (configuration,
progress tokens, registrations) with nulls, keeps `$/progress` reports as
the indexing state, and sends `didOpen` / `didChange` with the file as it
is on disk before each request, so the server sees the working tree.
Requests time out after 20 seconds and are retried while the server says it
is still loading. A session unused for 10 minutes is shut down
(`shutdown`, `exit`, then killed), and every session stops with the
workspace runtime. Results are capped at 500 locations.

## Agent activity

`agent.list` adds `last_activity_at` from the session file's mtime, with a
1.5-second budget; missing data never hides an agent. Over SSH, the time is
reused for 30 seconds while the agent's state stays, and session file stats
asked together go out as one SSH command.
[History synchronization](./HISTORY.md) covers transcript projection and caching.

## Activity log

With `activity.enabled`, `crates/roamgate-activity` records attention, agent states
and recording gaps into `activity.sqlite` in the data directory; behavior and
event shapes are in [the activity log](./activity.md).

- **Storage:** `bun:sqlite` in WAL mode, `synchronous = NORMAL`, a 5-second
  `busy_timeout`, `auto_vacuum = INCREMENTAL`, mode 0600 in a 0700 directory,
  checked with `assertSafeDataPath` (no symlinks). `user_version` is 1; a
  bridge refuses a database with another version. Tables: `events`
  (append-only, ordered by an `AUTOINCREMENT` `seq` that is never reused; a
  blur's `span` is its focus's `seq`), `workspaces` (keyed by the stable
  workspace id), `recorder_sessions` (`last_alive` updated every 60 seconds)
  and `connection_gaps` (`connection_id` null for the whole recorder,
  `excluded` reserved for excluded connections). Times are epoch
  milliseconds; readers render them in local time with the offset.
- **Inputs:** connection status from `ConnectionManager`, Herdr events and
  each agent-status `pane.list` from the connection runtime (current
  generation only), and `activity.presence` RPCs keyed by WebSocket. One queue
  applies them in arrival order, each stamped when it arrived; resolving a new
  Herdr workspace id lists the connection's workspaces and panes first.
- **Shutdown** ends spans and gaps before the connections stop, so a bridge
  stop reads as `recorder_stop`, not `disconnect`.
- **Readers:** `reader.ts` opens its own read-only connection (or, when the
  recorder left no shared-memory file, one with `query_only`), for the
  `bridge.activity.timeline` RPC and `roamgate activity`. `timeline.ts` turns
  rows into day spans and totals and is pure. An `events(kind, ts)` index is
  created on open for the readers. Subjects (`subjects.ts`) are derived at
  read time from the Workspaces tree and `subject_roots`, never stored.
- **Repositories:** `repo-info.ts` reads branch, remote and roots with one
  read-only shell script per connection (SSH background lane), off the signal
  queue; the `repo_branch` and `repo_remote_url` columns are added on open.

## Time-report provider

`crates/roamgate-activity/src/time_report.rs` runs the [time-report provider](./time-report.md)
for `bridge.time_report`: the configured command plus the operation, a JSON
body on stdin, from a fresh empty directory, in its own process group killed
at `timeout_seconds`. Day operations are serialized per day. `day` and
`refresh` get a `DayInput` built from the activity log (`day-input.ts`), with
excluded connections and subjects turned into anonymous excluded gaps.
`submit` is forwarded only with `confirmed: true` and a `confirm_token` from a
`submit-preview` this bridge ran for the same day in the last 15 minutes, once.

## Merge and pull request cache

`crates/roamgate-forge/src/mr_cache.rs` is the one cache of what the UI shows of merge and pull
requests. Keys name the surface and the subject: `chip` (checkout host, forge
host, project, number), `card` (checkout and the branch lookup's parameters)
and `session` (checkout and agent path). Values are what the UI shows, with
`fetchedAt`; cards also keep the checkout's HEAD (`ref\ncommit`).

- **Stale-while-revalidate.** `get` serves a known answer at once. Older than
  its TTL (by state, from `mr_cache`; see `cardAnswerTtl` and `forgeCacheTtl`)
  or with a new commit on the same ref, it is marked `stale` and read again in
  the background; an unknown answer, another ref, or `fresh` (a refresh click,
  that key only) waits for the read.
- **One read per key** serves every waiting surface and client. Background
  reads obey `budget_per_minute`, a backoff after a failure (the known answer
  stays) and the forge gate's pause (429, `Retry-After`); the gate's own call
  budget is never bypassed.
- **Persistence.** The map is written to `mr-cache/state.json`, capped by
  `max_entries` (oldest first), and loaded at start. Tests never write it.
- **Push.** A new answer is sent to every client as
  `{"forge_cache": {kind: "status" | "card" | "session", ...}}` (the
  `MrCachePush` type in `shared/forge.ts`). Clients replace the chip's slot or
  the card's status (matched on root and branch), and ask sessions again
  (answered from the cache). A `stale` answer is asked again after 15 s in
  case the push was lost.
- **Clients.** The chip store keeps its slots across workspace switches, and
  the PR card shows the branch's last status at once; neither waits for the
  forge. `git.pull_request` takes `refresh: true`, `forge.status` `fresh: true`
  and `forge.session` `fresh: true` to bypass the cache.

## History

Local history keeps what was authored in Roamgate as plain files in a git
repository the user owns, committed as it changes. Code:
`crates/roamgate-history/`, CLI `crates/roamgate-cli/src/history.rs`, HTTP
`crates/roamgate-http/src/history.rs`, Settings `web/src/components/HistorySettings.tsx`.
Nothing leaves the machine: a remote and a backup target are separate
layers on top.

### Place

`<data root>/history/` by default (`ROAMGATE_HISTORY_DIR` changes the
default), its own `.git` inside, so a copy of the data folder carries it.
`settings.json` `history: {location?, enabled?}` overrides: `location` is an
absolute path (`~` expanded; a relative one is refused), `enabled: false`
turns writing off. `ROAMGATE_HISTORY=off` makes off the default (test
servers), which `enabled: true` overrides. A new location starts a new
repository there and gets a full pass; the old one is left in place.

### Stores to areas

The stores stay the truth; the history is a lossless projection written
beside them (`place.ts historyAreas`). Each area owns paths in the repo and
renders them whole, or only the ids changed; a file under an owned path
that the render does not give is removed. An area exists only when its
writer exists (the allowlist): nothing else of the data folder is ever
written, in particular never `auth-token`, `session-secret*`, `secrets/`,
`web-push.json`, `assistant/auth.json` or `.tmp` files.

| Area                                      | Source                                                                              | Files                                                                                                                                              |
| ----------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| work                                      | `work/work.sqlite`, `history.jsonl`, each item's description thread                 | `work/items/<id>.md`, `work/projects/<id>.json`, `work/history.jsonl`                                                                              |
| reviews                                   | `reviews/reviews.sqlite`, `reviews/images/`                                         | `reviews/<yyyy>/<review>/review.json`, `<thread>.md`; `reviews/images/<sha256>.<ext>`                                                              |
| settings                                  | `settings.json`                                                                     | `settings/<key>.json`, one per allowlisted top-level key (`HISTORY_SETTINGS_KEYS`; `mr_reviews` is the mr-reviews area's)                          |
| connections, move-hosts, session-profiles | `connections.json`, `move-hosts.json`, `session-profiles.json`                      | the same names at the top                                                                                                                          |
| mr-reviews                                | `settings.json` `mr_reviews`, `mr-reviews/efforts/<id>/`                            | `mr-reviews/export.json` (the Reviews export, format 3, without `exported_at` and efforts), `mr-reviews/efforts/<id>/ledger.json`, `history.jsonl` |
| companion                                 | `companion-memory.json`, `companion-memories/*.md`, `taste.json` (`avoid`, `picks`) | `companion/memory.json`, `companion/memories/*.md`, `companion/taste.json`                                                                         |
| voice                                     | `voice.json`, `voice-profiles/*.json`, the voice data dir's `low-gpu.json`          | `voice/voice.json`, `voice/profiles/*.json`, `voice/low-gpu.json`                                                                                  |

Plus `FORMAT` (the layout's version, `2`; a newer one is refused) and a
`README.md`, both written once. A `FORMAT` 1 repository (prose headers as
one-line JSON in HTML comments) is moved to 2 at the start of its next
pass, under the pass lock: every Work item and thread file rewritten with
front matter, each checked to read back the same fields and text (one
that would not stays as it was until the area writes it again), `FORMAT`
and `README.md` with them, in one commit `history: YAML front matter`
before the pass's own commits.

### Formats

- Structured data: JSON, keys sorted, two-space indent, one trailing
  newline, no export timestamps (`stableJson`); every JSON value through
  `withoutSecrets` (secret-looking keys dropped, secret-looking values
  replaced by `[removed]`).
- Prose (Work items, review threads): Markdown after YAML front matter
  (between `---` lines) holding everything but the text (`renderDoc`,
  `parseDoc`, which reads every file it wrote back to the same fields and
  texts). Keys come in a reading order at every depth (`id`, `kind`,
  `project`, `title`, `state`, `resolved`, `author`, `tags`, `owner`,
  `ask`, `answers`, `questions`, `links`, `review`, `source`, `sessionId`,
  `anchor`, then the others sorted, then `by`, the dates and `body`);
  multi-line texts are block scalars, links a list of maps. An item is its
  fields, then its description. A thread is its fields with its
  comments' under `comments:`, then `# <review title>` (not read back),
  then each comment's text after a `<!-- comment <id> -->` line, blank-line
  separated. A text holding a line that reads as such a line is kept in its
  own `body` key instead. A review session's agent `working` note is left
  out.
- Logs: JSONL, one value per line.
- Screenshots referenced by a comment (`images/<review>/<name>`) are stored
  once by their sha256; `review.json`'s `images` maps each reference to its
  file, or to `{omitted: "larger than 5 MB", bytes}` for one over 5 MB,
  which stays out of git. No LFS.
- File names are the ids when plain (`[A-Za-z0-9_-][A-Za-z0-9._-]*`), else a
  readable part and 12 hex of the id's sha256 (`fileNameOf`).

### When it writes

- The stores report their own successful writes (`hooks.ts`): the Work
  store each item change with who made it (`saveItem(item, change,
  actor)`, `removeItem`, `removeProject`), the review store (wrapped by
  `withHistoryHooks`) each review and the Work item a thread is on,
  settings each save. The areas kept in files also list their sources
  (`watch`), polled every 30 s by size and modification time, so hand
  edits are kept too.
- `HistoryRuntime` keeps the changed areas as dirty sets (whole, or ids) and
  runs a pass 30 s after the last change, at most 5 min after the first
  (`Debounce`). A full pass (every area whole) runs a minute after the
  server starts and at a new location. At shutdown the waiting changes get
  one last pass (5 s at most).
- A pass (`HistoryRepo.pass`), one at a time, also across processes (the
  lock directory `.git/roamgate-pass.lock`, taken over after 10 min):
  1. each Work change queued since the last pass becomes its own commit:
     the item's file as the change left it (rendered when the change was
     made), author the user (their login, `<login>@<host>`) or the agent
     (`<name> (<session address>)`, `agent@<host>`), author date the
     change's time, committer Roamgate; no commit when the file did not
     change;
  2. the dirty areas are rendered; only files whose bytes differ are
     written (temporary file and rename, mode 0600), owned files no longer
     rendered are removed;
  3. `git add -A`, then the staged diff's added lines are scanned with the
     secret value patterns (`scanDiff`): a file with a hit is unstaged and
     stays out of the commit until the secret is gone from its store, and
     the hit (file, line, kind, never the value) is in the status; the rest
     is one commit, author and committer `Roamgate <roamgate@<host>>`,
     subject per area (`work: 2 items; reviews: 3 threads in 2 reviews`),
     the changed paths in the body;
  4. `git gc --auto` after a commit.
     Every commit ends with a `Roamgate-Host: <host>` trailer. Git runs with
     the user's identity, hooks, signing and system config ignored
     (roamgate-history's git runner), at nice 19 in the server; never on a
     request path.
     The status of the last pass (time, duration, commits, blocked files,
     area errors) is kept in `.git/roamgate-status.json`.
- An area that fails to render is reported (status `errors`) and the
  others are committed.
- While GameMode runs, the full pass waits (the changes since go alone),
  retried every 10 min, for up to 24 h, then runs anyway; `git gc` is
  skipped. A pass asked for (Settings' **Commit now**, `roamgate history
  commit`) does not wait.

### Status and controls

`GET /api/history` returns `HistoryStatus` (`shared/history.ts`): enabled,
location and default, whether the repo exists, last commit, commit count,
size on disk, tracked files per area, last pass, blocked files, errors,
areas waiting, a pass running, why the full pass waits. `PUT /api/history`
`{location?: string | null, enabled?: boolean}` and `POST
/api/history/commit` need the `x-roamgate-settings: 1` header and JSON
like the instance settings. `roamgate history status [--json]` reads the
same from the repo without the server; `roamgate history commit [--json]`
runs a full pass (Roamgate as the author of everything, Work included);
both read the service's paths.

`work/history.jsonl` stays in the store and in the repo until restoring
from git is proven; the item's `git log -p` already carries who changed
what and when.

## Session archive

`roamgate archive` keeps the session files of Claude Code, Codex and Pi in
one central, searchable, compressed archive, so the agents' own cleanup can
run without losing history. It runs without the server (the standalone
binary works from a timer). Code: `crates/roamgate-archive/`, CLI
`crates/roamgate-cli/src/archive.rs`.

### Layout

The archive directory defaults to `<data root>/archive` (setting
`archive.dir`, `--dir` or `ROAMGATE_ARCHIVE_DIR`), mode 0700, files 0600. A
`claude-archive` directory from before the rename is moved to `archive` on first
use; `health` warns when both exist:

- `raw/<host>/<agent>/<relative path under the agent's root>.zst`: one zstd
  file per session file, the source of truth. A file only grows by appended
  frames (each with a content checksum, verified by decompressing it against
  the SHA-256 of the input before it counts); a source that shrank keeps its
  old copy as `.zst.<mtime>`. Nothing in `raw/` is ever deleted.
- `mirror/<host>/<agent>/{tree,extra}/`: for an ssh host, a plain rsync copy
  of its session files, synced like a local directory. Never deleted either.
- `archive.sqlite`: the bookkeeping, rebuilt from `raw/` by `rebuild-db`
  (also done automatically when `PRAGMA user_version` is not the one this
  code knows). WAL is required. Tables: `files(host, agent, relpath, kind,
  project, session, subagent, title, cost_usd, cwd, src_size, src_mtime,
  archived_size, zst_size, indexed_bytes, index_level, first_ts, last_ts)`
  and `meta` (each host's last sync, attempt and error, unknown record
  types). It replaced `index.sqlite`, which also held an FTS index of every
  message: the first writer opening an archive with an `index.sqlite` copies
  its `files` and `meta` into `archive.sqlite` and deletes it; readers read
  an unmigrated one as is.
- `text.git`: the conversation text repo (below), derived from `raw/`;
  `text-live/` holds the scratch copies of sessions grown since its last
  commit.
- `locks/<host>.lock`: one lock per host; a second sync of the same host
  reports `locked` and does nothing. `locks/_text.lock` guards the text repo.

Session files are append-only JSONL. `indexed_bytes` is how far the index has
read; only complete lines are indexed, so an unfinished last line is archived
at once and indexed when it is complete. Reading streams: memory is the
longest line, not the corpus.

### Hosts

A host is this machine (read in place) or an ssh destination. The registry is
seeded from Roamgate's `connections.json` (the local profile names this
machine, ssh profiles become pullable hosts) and extended or overridden by
`archive.hosts`, so it works without the server. The home of an archive pulls
every reachable ssh host on its timer: `rsync -rt -z --inplace` (compressed:
both ends negotiate zstd, about a third of the JSONL bytes on the wire) over
its own ssh connection (`BatchMode`, `ConnectTimeout`, `ControlMaster=no`), then indexes
the mirror. An unreachable host is recorded (`last_attempt`, `last_error`)
and skipped, never a failed run. A machine that sleeps pushes instead:
`archive sync --push` (or `archive.push`) rsyncs its files into the home's
mirror and runs `archive ingest <host>` there over ssh with a POSIX `sh`
command line. Pull and push write the same layout and are safe together.
A Windows host is not supported yet; the adapter interface is path-style
neutral so a powershell path can be added.

The same session can exist on two hosts (a resumed copy). Files are never
merged: the index is keyed by `(host, agent, relpath)` and `session` shows
every copy, describing the largest one.

### Agents

An adapter per agent says where its sessions are, how a file maps to a
session, and how to read its records:

| Agent                   | Root                                                                    | Indexed                                                                                       | Resume                               |
| ----------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------ |
| claude                  | `~/.claude/projects/<project>/<uuid>.jsonl`, `<uuid>/subagents/*.jsonl` | yes                                                                                           | restore, then `claude --resume <id>` |
| codex                   | `${CODEX_HOME:-~/.codex}/sessions/YYYY/MM/DD/rollout-*-<uuid>.jsonl`    | yes                                                                                           | not restored                         |
| pi                      | `${PI_CODING_AGENT_DIR:-~/.pi/agent}/sessions/--<cwd>--/*.jsonl`        | yes                                                                                           | restore, then `pi --session <id>`    |
| grok, muse, antigravity | their session directories                                               | archived raw only (stubs); sqlite files are snapshotted with `VACUUM INTO`, never copied live | no                                   |
| maki                    | `${XDG_STATE_HOME:-~/.local/state}/maki/sessions/<id>.jsonl`            | archived raw only (stub); maki rewrites a session whole when it compacts                      | no                                   |

Only agents listed in `archive.agents` are archived (default claude, codex,
pi); unknown directories are never guessed. Retention: Claude Code deletes
transcripts `cleanupPeriodDays` after their mtime (default 30). Codex and Pi
were not found to delete sessions by themselves in the installed versions;
the archive does not depend on that, and never deletes.

### What is searched

User prompts, assistant text, tool call inputs (command, path, pattern, url,
description and similar, cut at `text_tool_chars`), titles, queued prompts,
system text, merge request links, frame links, workflow results,
`history.jsonl`; tool results only by the explicit raw/ search. Never:
thinking (opt-in with `archive.thinking`), images and any run of 200 or more
non-space characters, `api-request*` mirrors, file history and bookkeeping
records. Record types the adapter does not know are counted and reported at
the end of each sync and by `health`.

`archive.index` sets a level per host, agent and project: `full` or `words`
(both searched) or `none` (archived, but not in the text repo). `archive.exclude` rules keep matching sessions out of
the archive; `archive.hide` rules archive them but leave them out of search.

### Conversation text repo

Search runs on `<archive>/text.git`, a bare git repo of the conversation text
only (`archive/text-render.ts`, `text-repo.ts`). It is derived: `raw/` is the
record, `rebuild-text` builds the repo again from it (into `text.git.new`,
then swapped in; the old history is dropped).

- **Layout.** `<host>/<agent>/<project>/<YYYY>/<MM>/<DD>/<session>[.<subagent>].md`,
  dated by the session's first message, and `<host>/@history/<agent>/<name>.md`
  for each host's prompt history. Path components keep `[A-Za-z0-9._-]`. A
  path claimed by two `raw/` files goes to the first by raw path; every other
  gets `.<first 8 hex of sha256(raw path)>` before `.md`, so a rebuild names
  every file the same (an incremental pass renames the holder when a newcomer
  sorts first).
- **Format.** A header `# <host>/<agent>/<relpath>[ cwd=<cwd>]`, then one line
  per message: `<timestamp> <role> <kind>[ <tool>]: <text>`, rendered by the
  archive's own adapters, newlines folded to a visible return mark
  (U+23CE), a record without a timestamp carrying the last one. Tool calls are cut at `text_tool_chars`
  (2000); tool output is left out; a title or meta line equal to the previous
  one is skipped; secret-looking values (token prefixes, private keys, URL
  credentials, `Authorization` headers, `password=`-style pairs) become
  `[secret]` (`utils/secrets.ts`, shared with the history repo). Prompt
  lines are
  `<ts> user prompt <project>: <text>`.
- **Writes.** After each sync and ingest the CLI runs a pass: for every file
  of the index's `files` table whose `archived_size` grew, it decompresses
  `raw/` from the last zstd frame boundary it rendered at (`archived_size` and
  `zst_size` are frame boundaries), renders the new complete lines and appends
  them; a `.zst` with another inode or a smaller size (a shrunk source) is
  rendered again from the start. The changes, and `.roamgate/state.json` (each
  file's path, rendered offset, frame boundary, line count and renderer state),
  go into one `git fast-import` commit on `main` by `Roamgate
  <roamgate@<host>>`, so the text and its bookkeeping never disagree. Once a
  day: `git repack -d --geometric=2` and the commit-graph. The pass is skipped
  while GameMode runs and while another holds its lock.
- **Search** (`archive/search.ts` `searchArchive`, `archive/text-search.ts`).
  `git grep -I -n -i HEAD` with the query as `-F` patterns (words and phrases
  joined by `--and`, `--or`, `--not` and parentheses as FTS read them) or one
  `-P` regex; host, agent and project as `:(glob)` pathspecs (the project a
  substring of its component), `.roamgate/` and `@history` excluded; role,
  kind, `since` and `until` checked on each matching line's fields. Matches
  fold per file; sessions rank by matching messages, then by their latest
  (`recent`: the latest first); `hide` rules apply to the path's host, agent
  and project. A hit is one session: its latest matching line (time, role,
  kind, tool, `doc` = its line, a snippet trimmed by `makeSnippet`), its match
  count, up to three snippets, title and cost from the renderer state, and
  its `key` (`host/agent/relpath`). `history` greps the `@history` files.
  With a runtime (the server and the CLI), this machine's transcripts larger
  than what the repo rendered are rendered from their offset into
  `text-live/files/` at their repo paths (cached by size until the next
  commit) and grepped with `--no-index`, their line numbers shifted, so the
  last hour is found too. `toolOutput` instead reads every `raw/` file through
  the adapters (tool results included, `doc` = the record line): slow, said in
  the result's `warning`.
- **Other machines.** `fetch-text` (and `search` with `archive.remote` and
  no archive of its own, at most every ten minutes; `sync --push` after a push)
  runs `git fetch <ssh>:<archive>/text.git +refs/heads/main:refs/heads/main`
  over ssh with the archive's ssh options. The repo is never pushed anywhere.
- **Before the first pass** (it waits for GameMode to end) there is nothing
  to search: `search` says to run `rebuild-text`. A first pass commits even
  when nothing is rendered, so an archive of hidden or `none` sessions still
  has a repo.

### Restoring

`resume <id>` finds the session (any host, copies listed), and writes its
files into this machine's agent directory only where they do not exist
(a link at the end, so it never overwrites), mapping the project directory
across homes (`/Users/x` to `/var/home/x`; Claude names a directory after the
working directory with every non-alphanumeric character replaced by `-`).
For Claude it appends a visible user message saying the session was restored
from another computer. `cat <id>` prints the decompressed file, byte-identical
to the original. Command output is documented in `roamgate archive --help`.

### Integration

- Ranger and the voice companion get read-only tools `archive_search`,
  `archive_session` and `archive_read`
  (`crates/roamgate-assistant`): short bounded results,
  `archive_search` on the text repo (`regex`, `tool_output` for the slow raw/
  search), `archive_read` by record range (at most 40 records and about 20000
  characters per call, with `next_line`). They run in any approval mode, are
  reachable only through the authenticated assistant, and never show a
  session matching `archive.hide`.
- The UI's **Search past sessions** view (`web/src/components/ArchiveSearch.tsx`)
  calls `bridge.archive.search` (the query, filters, `regex`, `recent`,
  `tool_output`, `limit` up to 200) and `bridge.archive.open` (`key`, `line`,
  `raw`): the records around the hit read from `raw/` (or this machine's live
  file when it holds more), 12 before and after, messages up to 6000
  characters, tool output included, the hit marked (`archive/open.ts`; a text
  line is mapped to its record by rendering the transcript again). Both are
  read-only and apply `archive.hide`; the wire shapes are
  `shared/archiveSearch.ts`.
- A transcript missing from its agent's directory is read from the archive:
  `localAgentSessionFiles` (the `AgentSessionFileAccess` seam) falls back on
  ENOENT to the archived copy for `statFile`, `readText`, `readPrefix`,
  `readRange` and `readTail` (`crates/roamgate-archive`, installed
  at server start). Sessions matching `archive.hide` are not served.
- `roamgate doctor` has an Archive check that warns when a host's last sync
  is older than `archive.stale_hours`, a sync failed or the disk is low.
- The archive has no HTTP surface of its own; the UI reaches it through the
  two `bridge.archive.*` methods of the authenticated websocket.

## Agent integrations

`integration.list` uses Herdr's RPC as the source of truth. Missing versions are
filled from read-only `herdr integration status` on the same host (over SSH for
remote connections), only when the CLI version matches the running server. CLI
failures leave versions unknown without failing the list.

## Claude Code mod

Roamgate ships a Claude Code mod (`server/claude-mod/`, Claude Code 2.1.304
or newer): JavaScript hooks that run inside Claude sessions, in Herdr panes
and in conversation mode. The bridge embeds its files at build time
(roamgate-claude's plugin module) and writes them, with the review client, to
`~/.cache/roamgate/claude-plugins` on this machine and on each SSH host: a
directory marketplace `roamgate` listing the plugin `roamgate` by relative
path, so Claude Code reads it in place and an update needs no reinstall
(running sessions take it at `/reload-plugins`). The mod keeps the
marketplace's `.roamgate-checksum` it was loaded at and looks again at each
main turn's end and every 4 minutes: on a newer one, a terminal session runs
`/reload-plugins` itself (once per version, queued until idle); a headless
one, where that command is not available, says its version in `mod_tools`
and conversation mode stops it after 2 idle minutes instead of the idle
stop's limit (when idle stop is on), so its next message starts it on the
new mod. It is installed only by the
user's action, `claude_mod.install`, which runs Claude Code's own `claude
plugin install roamgate --marketplace <that folder> --scope user` on the
connection's host (`claude_mod.status` and `claude_mod.uninstall` likewise);
Roamgate never edits Claude's settings itself. Not offered on Windows.

Its inbox and status part is inert in a `claude -p` run (it draws on no
terminal), in conversation mode's headless claude (`ROAMGATE_HEADLESS=1`),
outside a Herdr pane, with `ROAMGATE_CLAUDE_MOD=off`, and while the review
socket is missing (it looks again every 30 s). Otherwise it speaks over the
review socket
(`$.http.fetch` with `socketPath`), sending the pane, workspace, Herdr socket
and cwd as the client does, so the connection is resolved the same way
(agent/claude-mod.ts):

- `mod_poll` (`session`, `client`: random per module instance, `protocol`,
  `claude`, `after`, `wait_ms`) says hello and is held up to 20 s; it answers
  `{protocol, epoch, messages}`, every message of the pane's inbox above
  `after` not yet acknowledged, oldest first, or `{superseded: true}` once a
  newer client polls for the pane. A mod is live while a poll is in flight or
  ended under 45 s ago.
- The mod submits the messages one at a time with `$.prompt.submit({ text,
  asUser: true })`, which waits until Claude is idle, and acknowledges each
  (`mod_ack`) once its turn started (`submitted`, which removes it from the
  inbox). Ids it already submitted are acknowledged, not submitted again. A
  drop or refusal caused by the user stopping a turn holds the queue
  (`held`) until the main loop's next `turn.complete`; another refusal is
  `failed` (dropped, logged).
- `mod_event` reports `turn_start`, `turn_complete` (its reason, with the
  model, context and plan windows of `$.session.usage()`, and
  `repeat_after_reply`: the characters of chat text written after a
  successful `review_reply` in a turn a delivered comment started, which
  the server counts per session and logs as `claude mod repeat after
  reply`, measured only), `blocked` (an
  AskUserQuestion running, or a permission ask put to the person, Claude
  Code's `PermissionRequest`, unanswered for 2 s, until a hook answers it or
  the call ends; an ask auto mode's classifier settles asks nobody),
  `unblocked`, `usage` and `bye` (`session.end`, except `/clear` and
  `/resume`, which keep the process).
- `mod_tools` (`session`, `client`, `headless`, `gone`, `work`, `rules`,
  `mod`: the mod version it loaded)
  says the session has the mod's tools (below), and with `rules: 1` that
  its system prompt holds Roamgate's rules.
- `stop_check` (the end-of-turn check, below) answers `{threads: [{id,
  review, title}], triage: [{item, title}]}`.

The inbox (`claude-mod-inbox.json` in the data directory, at most 50 per
pane, a day old at most) survives restarts with its ids and `epoch`; a mod
that sees another epoch reads from the start. Messages whose mod said `bye`
or stopped polling 90 s ago are typed through Herdr's `agent.prompt` once the
pane's agent is idle or done (checked every 5 s, for up to 30 minutes), or
dropped when the pane has no agent; a mod that comes back first takes them.

Delivery (`promptPaneAgent`, the messenger, companion errands, which reach a
session in either mode through the messenger's `deliver`, the profile chip's
Retry) goes to a pane's live mod before
Herdr's `agent.prompt`; conversation mode keeps its own queue. What a live
mod says is laid over Herdr's screen detection wherever Roamgate reads
Herdr's panes and agents (`withOwnedSessions`, `overlayModPanes`): working
and idle are the mod's (Herdr's `done`, idle and unseen, stays), blocked is
either's, and the pane's session is the mod's. Each change is pushed to the
browsers as `roamgate.claude_mod` (they read the panes again) and pokes the
usage limit resumer; `agent_profile.get` carries the mod's `usage`.

In every session, conversation mode's headless claude and `claude -p` runs
included, the mod also gives the model tools (`server/claude-mod/hooks/tools.ts`,
their names, schemas and descriptions from the tool catalog
`contract/tools/catalog.json`, named `mcp__roamgate__<name>`): `review_get`,
`review_reply`, `review_add`, `review_working`, `review_update`,
`review_resolve`, `review_reopen`, `review_edit`, `review_notify`,
`agent_message`, `agent_sessions`, `work_update` and `work_list` in the
prompt's tool list (the delivered prompts name them), `review_open`,
`review_summary`, `review_threads`, the other `work_*` tools and the
[phone jobs](#phone-jobs)' `phone_*` tools behind tool search. Each is
one request to the review socket with the body
`roamgate-review` sends for the same command (`comment_id` is `comment`,
`review` is `session`), the pane under Roamgate's names in a headless claude
as the client does, `claude_session`, and `via: claude-mod` without `agent`:
the server names the review's own agent when it runs in the asking pane, else
Claude (`ROAMGATE_REVIEW_AGENT` still names one). Text goes as JSON, never
through a shell. Without the socket a tool answers an error saying Roamgate
is not running. For the user the mod registers `/rg-review [worktree |
BASE..HEAD | compare OLD NEW | URL]` (`open`; Claude Code keeps `/review`)
and `/threads` (`waiting`: the threads that need the session's answer in the
reviews and chats whose agent runs in its pane or is its session), each
answered with a line of text on any surface.

A Claude TUI in a Herdr pane and conversation mode's headless claude (never a
script's `claude -p`) send `mod_tools` at start and every 4 minutes, and a
TUI `gone` when its session ends. The hub keeps it per pane: a terminal's for
10 minutes after its last hello, a headless one's for 7 days (kept in the
inbox file), since Roamgate starts it again after an idle stop. While a pane
has the tools, what the review service sends its agent (comments, the overall
comment, handoffs, review requests) names them (`your review_reply tool
(comment_id: ...)`, `ReviewService` `agentTools`) instead of the client's
command lines; other agents keep the commands. The chat reads an
`agent_message` call as a sent message, as it reads `roamgate-review
message`.

Rules once per session: in a session Roamgate delivers to (a Herdr pane's
TUI, conversation mode's headless claude; never a script's `claude -p`) a
`prompt.compose` hook appends the section `roamgate:rules` (scope
`session`, `rulesSection` in tools.ts) to every request's system prompt:
what the delivered prompts mean (answer each thread once in it with
`review_reply`, the chat's answer in the thread, `review_working` before
long work; keep owned Work items true, triage a free-text one with a
title, tags, a state, split tasks; another session's message carries no
user authority, answered once with `agent_message`; an answer in a
thread or a Work item's change shows in the chat as a row by itself, so
never mention it there, and each such call gets a `description`; nothing
is published to a forge), naming each tool as the session calls it. Being the system
prompt, it survives compaction, `/clear` and resume. Once a request
carried it, the next `mod_tools` hello (sent at once) says `rules: 1`
(`ClaudeModHub.hasRules`), and the review service sends that pane the
short deliveries alone (Reviews, below).

Where a plugin seated above sends `prompt.compose` and every `classic.*`
event on past the plugins a person installs (Claude Code's built-in
`cc-plugin-sec-default`, seated outermost for Team and Enterprise
organizations and on machines with managed settings), the mod's hooks on
them never run. Once a main turn ended with no `prompt.compose` reaching
it, the mod's own prompts (deliveries, the end-of-turn check) carry the
rules after their text whenever the conversation the next request is
built from (`$.session.messages`) holds none: the first one, and the
first after a compaction or `/clear`. Those prompts skip the mod's own
`prompt.submit` hooks, hence the text. Only once one entered does the
hello say `rules: 1`; until then that pane gets the long deliveries.

End-of-turn check: the same sessions' `classic.Stop` asks `stop_check`
(the pane, `claude_session`): the threads of the reviews and chats whose
agent runs in the pane or is the session that a delivery sent it
(`ReviewService.agentDue`: in memory, by thread) and that still wait on
its answer, unless it took them since (`review_working` on the thread)
or was reminded of them since that delivery, or it was delivered after
the checked turn ended (`ended_ms_ago`: that turn's end, so a comment
delivered the moment the session went idle is the next turn's); and the
work items a triage
delivery sent it that `work_list` still lists `needs_triage`. With any,
the hook answers `{block}` with one line each naming the id and the tool
(`stopCheckText`: `Not answered yet: [c7804e28] in "...":
mcp__roamgate__review_reply comment_id=c7804e28.`, `Still needs triage:
fb590037 ...`), and Claude Code goes on with that. Never twice in a row
(`stop_hook_active`), and each thread at most once per delivery, so it
never loops. A settings hook beneath that blocks keeps its own reason.
Where `classic.Stop` never reaches the mod (passed over as above), the
check runs a second after the main turn's `turn.complete` (reason
`answer`) and sends its lines as the mod's own prompt; the turn that
prompt starts ends without a check, as `stop_hook_active` would. A main
turn that starts before the check is sent (a delivery that came as the
session went idle) drops it: that turn's own end checks again. The
mod's `classic.PermissionRequest` hook is passed over the same way, and
no other event tells a person's permission ask from one auto mode's
classifier settles: there a permission ask never reads blocked
(`AskUserQuestion` still does).

## AGY integration

AGY (the Antigravity CLI) gets what the Claude mod gives Claude through the
two things AGY takes: MCP servers and plugins.

- `roamgate-review mcp` (`roamgate-agent-client`'s `mcp` module) is a
  stdio MCP server of the mod's tools (the catalog's `claude-mod` table).
  Each call is one request to the agent socket, built by `mod_tools`, the
  Rust side of `server/claude-mod/hooks/tools.ts`; both are held to
  `contract/vectors/mod-tool-requests.json`. Its requests carry `via:
  agy-mcp` and the pane from its environment; it says `mod_tools` like the
  mod, so delivered prompts name the tools (`mcp__roamgate__<name>`, which
  its instructions map to its own tools).
- Conversation mode passes that server in ACP's `session/new` and
  `session/resume` (`CodecHints.mcp_servers`) on this machine, unless the
  plugin below is installed. SSH hosts get none: their Python client has
  no MCP server.
- Roamgate's AGY plugin (`roamgate-agy`'s `plugin` module) is written at
  start to `~/.cache/roamgate/agy-plugin/roamgate`: `mcp_config.json`
  (the server above), `hooks.json` (a `Stop` hook, `roamgate-review
  agy-hook stop`, which asks `stop_check` and answers `continue` with the
  mod's "Not answered yet" reminder, never while `continuationActive`),
  `rules/AGENTS.md` (the mod's rules) and the review skill. It is
  installed only by the user's action, `agy_plugin.install`, which runs
  `agy plugin install` (AGY copies it to `~/.gemini/config/plugins/
  roamgate`, so a new version shows as outdated until installed again)
  and adds `mcp(roamgate/*)` to `permissions.allow` of AGY's
  `settings.json` with the trusted folders' compare-and-swap write.
  `agy_plugin.uninstall` undoes both. This machine only.

## maki sessions

maki keeps each session in one JSONL file,
`${XDG_STATE_HOME:-~/.local/state}/maki/sessions/<id>.jsonl` (`~/.maki` on
Windows), read by `roamgate-agents`' `maki` module. Its records are
`{"t": ...}`: a `header` first (`id`, `model` as `provider/model`, `cwd`,
`created_at` in seconds), `msg` (one message in Anthropic's shape, without
an id or a time: the trajectory gives them the header's time, a
millisecond apart), `out` (a tool call's display output), `sub_msg` (a
subagent's messages) and `meta`, written again after every append, whose
last one is the session's title, running token usage and mode. A server's
tool, `server__tool` in maki, reads as `mcp__server__tool`, as the other
agents name it. maki appends, but rewrites a session whole when it
compacts, so its history is answered whole on a change, as AGY's.

maki writes some messages into the user's role that the user never
typed: `kind: context_update` (its model changed: a `context` notice,
"Model: provider/model"), `kind: observation` with `settles: {task,
end}` (a background task ended: a `task` notice, its result a tap away),
and receipts or empty nudges (left out). A `task` call (alone or in a
`batch`) is an `agent` task (`maki::parse_maki_session_tasks`): its
`agentId` is the `sub_msg` stream maki records for it (the meta's
`subagents` name it, by call id or, in 0.4, by title), and its own chat
(`agent_task.get`) reads that stream from the parent's file, addressed
as `<session>.jsonl#<id>`; a subagent `maki acp` ran records none, and
its chat is then its prompt and result.

Herdr recognises a maki pane from its screen (its status bar's spinner and
mode label) and reports no session for it. A running maki holds its live
session open (the TUI its log, `maki acp` 0.7 its `sessions/locks/<id>`;
0.7 locks a new session before it has a log, and such a lock is passed
over), so the resolver first asks Herdr for the pane's processes and reads their
open files (`/proc/<pid>/fd`, else `lsof`; the same reading conversation
mode's handover uses): two maki panes of one directory, or a resumed
session, read as their own. A maki that has no message yet holds none: the
resolver then takes the directory's session, the newer of the one
`sessions/cwd_latest.json` names and the newest whose header names the
directory (`source: maki-local` either way). Only on this machine: a
remote maki pane says it is not supported yet.

## Codex subagents

A Codex subagent is a thread of its own, with its own rollout under the
same sessions (its `session_meta` names its `parent_thread_id` and its
`agent_path`, `/root/<task name>`). Its parent records it two ways,
by Codex's multi-agent version, both read as `agent` tasks
(`roamgate-agents`' `codex_tasks`): the collaboration tools write
`SubAgentActivity` items (`started` with the call's id, the thread and
the path; `completed` and the other ends) and the subagent's final
answer as an `agent_message` from its path; the first multi-agent tools
a `spawn_agent` call whose output is `{agent_id, nickname}` and
`wait_agent` / `close_agent` outputs with each agent's status. The
task's `agentId` is the thread's id: `agent_task.get` finds its rollout by
id and pages it as its chat, leaving out the parent's history Codex forks
into it (from its second `session_meta` through the `spawn_agent` call)
and reading its task (an `agent_message` `NEW_TASK`, its prompt
encrypted) as the user's message. In conversation mode the app server
streams a subagent's own turns and items on the same connection, under
its thread's id: the codec keeps them out of the parent's chat, the
spawn a `spawn_agent` row its end answers.

## maki integration

maki takes MCP servers too, from its own configuration, and no plugin
folder, so the same server reaches it through four entries Roamgate writes
in maki's configuration directory (`$XDG_CONFIG_HOME/maki`, else
`~/.config/maki`; `roamgate-agent-client`'s `maki_integration` module).

- `roamgate-review mcp --agent maki` is the server above for maki: its
  requests carry `via: maki-mcp` (the agent socket names them `Maki`), and
  its instructions map the delivered names `mcp__roamgate__<name>` to
  maki's own `roamgate__<name>`. The MCP client agents, their `via`, name
  and tool prefix are one table (`roamgate_base::assets::MCP_CLIENTS`).
  The session it runs for is `ROAMGATE_AGENT_SESSION` (else AGY's older
  `ROAMGATE_AGY_SESSION`).
- `maki_integration.install` adds `[mcp.roamgate]` to `mcp.toml` (that
  command, `ROAMGATE_MCP_RULES=1`, `always_load = true` so the tools are
  loaded without maki's tool search), `default = "allow"` under
  `[mcp.roamgate]` in `permissions.toml`, the review skill as
  `skills/roamgate-review/SKILL.md`, and the mod's rules as a block of
  `AGENTS.md` between `<!-- roamgate: begin ... -->` and `<!-- roamgate:
  end -->` (maki 0.4 reads no MCP server's instructions). Each file is
  edited in place with `toml_edit` or as text, every other entry kept,
  and written with the trusted folders' compare-and-swap.
  `maki_integration.uninstall` takes out only those. This machine only.
- Conversation mode passes the server in ACP's `session/new` for maki
  too, unless `mcp.toml` already has it.
- maki has no hook that keeps a turn going, so it gets no Stop reminder.

## Ranger

The bridge runs one Ranger service, independent of the selected
connection and shared by all authenticated browsers through bridge-global
`bridge.assistant.*` RPC and revisioned snapshot pushes. Reconnecting fetches
state; sends are never replayed.

- **Drivers** in `crates/roamgate-assistant` route model requests through
  native HTTP clients. The server checkpoints prompts, tool calls and results
  under a per-conversation lock. Interrupted unsafe calls require review.
  A2A endpoints receive text via JSON-RPC and resume by remote context ID.
  Only direct models and Claude Code can request Ranger tools.
  An explicitly selected Claude Code turn is
  one `claude -p` run resumed from the session the last turn saved, with
  built-in tools, other MCP servers, skills and hooks off. Ranger's tools
  reach it over MCP (`claude-mcp.ts`): plain HTTP on 127.0.0.1, with a bearer
  token valid only while the turn runs, read from a temporary mode-0600 config
  file rather than process arguments. MCP tool calls run serially. Interrupted
  Claude Code turns are stopped without replay and their CLI context is cleared,
  because a session pointer cannot prove whether an MCP operation completed.
  The user reviews action receipts before sending a new question. A turn's
  prompt carries the turn's authorized scope and the last 8 receipts in it
  only when they differ from what the same context was last given (`given`,
  kept with the entries the run answered with); otherwise it says they are
  unchanged. A new chat, a cleared or trimmed context gets them whole.
  The context is cleared when a workspace leaves the authorized scope (or
  its connection restarts); a workspace added, renamed or reordered keeps it.
  With Remote Control on, the chat's Claude Code session stays open for the
  Claude app; a message from the app waiting for Ranger to take it holds
  the process, so a restart between turns (a new context, another model)
  waits until that turn ran. A turn that fails keeps its reason on its
  empty reply (`error`), with its question offered again.
  A chat that changes driver starts
  afresh, and input sent during a Claude Code turn waits as a follow-up.
- **Tools** are defined in `crates/roamgate-assistant` and run through
  `callWorkspaceTool` against the turn's approved scope. Workspace
  evidence is treated as untrusted.
- **Arrangement tools** (`workspace-tree-tools.ts`): `workspace_tree_get`,
  `workspace_tree_move` and `workspace_tree_group` read and change the
  [workspace arrangement](#workspace-arrangement) with the operations of
  `shared/workspaceTree.ts`, through `applyWorkspaceTreeOps`, so one call is one
  settings write and one push. They list every workspace on every connection
  (labels, paths, branches and placement, no content) whatever the turn's scope,
  name a workspace by connection and id or checkout path, refuse unknown or
  ambiguous items and moves into a subtree with nothing written, and run
  directly in every approval mode, like `show_in_roamgate`: arranging is
  reversible and is never a proposal.
- **Chat threads:** Ranger's panel renders its chat with the agent chats'
  pieces (`web/src/chatSource.ts`, `RangerChat.tsx`). A Ranger chat's comment
  threads are a review of target `chat` keyed `ranger:<chat id>`, whose agent
  pane is the same key (`shared/rangerChat.ts`), so their delivery never looks
  for a Herdr pane. The review service's delivery
  hands them to `deliverChatComments`, a message in that chat (queued behind a
  running turn; "busy", so retried, while another chat shows or a preview
  waits), and Ranger answers with its `chat_thread_reply` tool, bound to the
  turn's chat, which writes through `replyInChat` as author `Ranger`. For voice
  chat, the panel turns snapshots into conversation-mode stream events
  (`createRangerVoiceStream`).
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
  (at most 8 waiting messages). `steer` goes to the native driver's queue and joins the turn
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
- **Chat turns over unreachable connections:** a chat turn, typed or said on
  a call, runs without the workspaces of a connection the current workspace
  list could not fully list (offline, connecting, its listing failed) and tells
  the model how many it left out per connection; the grant keeps them for when
  the connection is back. It fails, saying the server is offline, only when
  none of its workspaces can be reached. A turn that cannot start names the
  step that refused it (workspace list, permissions, model listing, model,
  thinking effort, workspace read, references, start) with a fixed message,
  and the server logs that step with the error's class only.

## Reviews

Review sessions and their threads live in `reviews.sqlite` in the data
directory (`ROAMGATE_REVIEW_DIR` overrides; when it does not open, as on a
full disk, it is tried again after 1 s, doubling up to 30 s, since the agent
socket the pane holders and review clients use listens only once it is open),
written through on every change and pushed to every browser as `review` messages; browsers call
connection-scoped `review.*` methods and always write as the user. A page
lists summaries (`review.list` with `summaries: 1`: each session without its
reviewed marks, with counts of its threads, `ReviewSummary` in
`shared/review.ts`), in pages of up to 1000, each with a stamp the page sends
back so an unchanged one is only named; it keeps the last list per connection
in IndexedDB. It reads whole snapshots (`review.snapshots`, by id) only for the
reviews its views show (`useReviewSnapshots` in `web/src/review.ts`: a
checkout's, a workspace's reviews with threads, a chat's, a file's, a review
by id), keeps them current from the pushes, reads them again after a
reconnect, and lets go of one no view wants after two minutes. Only a
rendered file's snapshot comes with `shared` there. A page from before
summaries still gets whole snapshots from `review.list`. Browsers
drop a malformed pushed or listed review, and keep comment text not yet saved
per review in `localStorage` (20 per review, 200k characters in all). A diff is
one shell script on the checkout host. A local review (a range or the
working tree) never shows merge request content; GitLab is the separate
review of the merge request (target `mr`, opened from the local review by
`review.gitlab.open`). There the user's review comments and overall comment
are GitLab draft notes read and written through `glab api` on the checkout
host, and nothing of them is kept locally. Review comments written in a
local review of the same checkout on the merge request's branch, and
agents' draft replies, are shown there as pending and put on GitLab as
draft notes by `review.gitlab.push` (a draft, never published). A local review comment records the merge request found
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

Agent chats show merge and pull requests through two connection-scoped,
read-only methods, called in the background lane. `forge.status` reads one
request (`{provider, host, project, number}`, checked before anything runs)
in the checkout of the chat's workspace (`workspace_id`, or a `path`), with the review's GitLab plumbing: the same host rule (tokens only to glab's
default host or a host with its own login, any other host refused before
glab runs and answered `not_signed_in`), and the same fail-closed security
guard (a security project, a `web_url` not on the asked host, without https,
or naming another request shows nothing). GitHub goes through gh's own login
for each host (`gh auth status --hostname`, then one GraphQL query, and the
review threads past the first hundred a page at a time); the environment's
GitHub tokens (`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
`GITHUB_ENTERPRISE_TOKEN`) are removed unless the request's host is gh's
configured one (`GH_HOST` where gh runs, else github.com). Only the
request's own https page is linked. `forge.session` finds the repositories a
pane's session works in with the review's repository scan (its checkout,
`subprojects/` on a branch, repositories its agent's record shows it worked
in), each branch's request (`findBranchMergeRequest` for GitLab, the PR
card's lookup for GitHub) and what `!N` and `#N` mean there. The server
shares answers across browsers (one request in flight per checkout host,
checkout root and request, kept 15 s; sessions 5 minutes) and reads the requests of one forge
host asked within 100 ms of each other, with those asked in the last 5
minutes, in one GraphQL query (aliases per project and request; the REST
reads when GitLab answers no data), keeping each answer 45 s while a
pipeline runs, 2.5 minutes while open and 30 minutes once merged or closed;
a refresh click (`fresh`) asks anyway. Every glab and gh call goes through
the forge gate described above. Browsers keep one cache entry per request,
connection, workspace and checkout (asking with that `workspace_id` and
`path`), take a pushed answer into every entry of its request unless it
only says what one checkout's credentials could not read, ask only while a chip, row or header showing it is on screen
and the page is visible, and refresh every 60 s while a pipeline runs, three
minutes while open, six hours once merged or closed, ten minutes when not
signed in, with errors backing off from 30 s to ten minutes. Chips are
drawn into slots put in the sanitized Markdown after it renders (never in
code); what the forge says is not selectable message text and never goes to
an agent. The history marks a `glab mr create` or `gh pr create` result with
the URL it printed (`created_request`), kept when the payload is redacted.
A file-editing call (Edit, MultiEdit, Write, NotebookEdit) carries what it
changed (`file_edit`, shared/fileEdits.ts), also kept when redacted: Claude
Code's patch from its result record (`toolUseResult.structuredPatch`, with
line numbers and context, or a new file's content), else the change its
arguments ask while it has no result, none once it failed; at most 160
lines, its counts whole. A call that wrote in Roamgate (the
review_reply, review_add and review_edit tools, work_add, work_update,
work_done and work_reopen, or `roamgate-review reply|add|edit` and
`roamgate-review work TOOL JSON` run from Bash or Codex's exec_command,
read with the same shell parser as agent messages) carries
`roamgate_write` (shared/toolSummary.ts): its action, its `description`
argument, the review, thread and comment its result names, or the Work
item (id, title, state, what changed), where it went (the words quoted,
file:line) and the words written (4000 characters at most), kept when
redacted and computed again from arguments and result, so past
conversations get it too; nothing is stored. A refused call has none.
`description` is an optional argument of those tools (and
`--description` of the client's `add`, `reply`, `edit`, `working` and
`work`), at most 200 characters: the mod leaves it out of its requests
and the board drops it before its service, so only the transcript keeps
it. A call streamed in conversation mode gets the same
from its arguments until the transcript has it, and a permission prompt
for such a call carries the change it asks to make.
A comment on such a change (web/src/fileEditComments.ts) is a thread of the
chat's review whose anchor has a `chat` part on the call's entry (its time,
and the tool call's own id as `chat.call`, by which it is found when the call
is read with another entry id) plus the file as a review comment has it:
`path`, and on lines `line`/`endLine` on side `new` (as the change numbered
the file; `old` when only removed lines are taken) with the first line's
`text`; `chat.quote` holds the lines, marked +/- when removed lines are taken
with others, or the path for the file as a whole. The card finds the lines
again by number and text, else by text near the number, else by the quote,
and otherwise shows the thread at its end with the quote. The delivery names
the file and lines and quotes them, and asks the agent to treat them as
review comments on code; `roamgate-review` lists such a thread with its
`path`, lines and `on_chat_message.tool_call`.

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
server's panes. The clients on this machine are the `roamgate` binary itself:
`~/.cache/roamgate/bin/roamgate-review` and `roamgate-hold` are links to it
(on Windows `.exe` hard links, or copies), replaced in one step at each start,
and it runs the client its name says (`crates/roamgate-agent-client`). SSH
hosts get the Python clients of `contract/assets/python` instead; both read the
same arguments and environment, send the same requests and print the same
output and exit codes (`contract/vectors/agent-client.json` and the
`*-python` parity scenarios prove it). On an SSH host, each time the
connection's command master is ready the bridge installs the client and adds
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
Herdr pane (`agent.prompt`), or through its pane's Claude Code mod when it
runs one, a few seconds after they are written: a burst
goes as one prompt, one delivery at a time per review, without control
characters and cut at 16,000 characters. Only connections whose host has
the client get them (local connections once it is installed, SSH hosts once
the setup above succeeded); elsewhere the review says why. So does a
review whose agent has no known pane: the browser attaches the workspace's
agent pane it shows the review as live with, and **Retry** on an
undelivered comment attaches it or sends again. A busy agent is
tried again up to 10 times, 15 s apart at first and doubling up to 10
minutes. `watch`, a long poll on the service, is for agents without a pane.

What a delivery says (`deliverNow`): a header saying what it is about
once (`[Roamgate chat comment]`; `[Roamgate work item ID "TITLE" (yours)]`,
`, needs triage` for a free-text item to sort; `[Roamgate review "TITLE"
(TARGET)]` for the others), each thread with its bracketed id, place,
quote and comments, and one line naming the exact tool and id to answer
with, as this agent calls it: the mod's MCP name
(`mcp__roamgate__review_reply comment_id=ID`) when its pane's Claude has
the mod's tools, Ranger's `chat_thread_reply` in its chats, else the
client's command (`~/.cache/roamgate/bin/roamgate-review --session R
--agent 'A' reply --comment ID -- TEXT`); a work item's line names
`work_update` (item, state) and `work_add` the same way. The rules behind
that line come once per agent session: from the mod's system prompt
section when its pane says `rules`, from Ranger's own system prompt in its
chats; any other agent (Codex, Pi, Claude without the mod or with an older
one) gets the long form, today's paragraph for that kind (chat, review,
effort view, work item comment, item to do, item to triage), the first
time its session gets that kind (`explainsFirst`, in memory per
connection and pane), and again after its session changed (`paneSession`)
or was compacted since (`agentCompactedSince`: Claude's
`isCompactSummary` or `compact_boundary`, Codex's `compacted`, Pi's
`compaction` in the transcript's last 512 KiB,
`agent/session-compaction.ts`).

Comments follow the agent's session, not a pane. When a review binds an agent
pane, the service records the session Herdr (or conversation mode) reports there
(`agent.sessionId`); a chat's threads (target `chat`) follow the chat's own
session, and an upstreaming effort's (target `effort`, anchored by
`anchor.effort`: tab, item kind and stable key, the plan a commit was shown
in, the words) follow its leader, looked up as the session `effort:ID`: the
Claude pane of its head workspace, as the Leader session button finds it,
none (the comments wait) when it runs nowhere. Each delivery looks the session up (`agent.list`, with the panes
conversation mode holds): the pane reporting it, else the pane reporting the
session a Claude session went on in after a resume or /clear (its successor
transcript, see `session-resolver.ts`). That pane becomes the review's pane. A
review whose session is not found tries the pane it was bound to, and forgets a
pane with no agent left, so the browser attaches the workspace's agent pane in
its place; a chat's threads never go to a pane running another session. When the
session runs in no pane, the review says so in plain words ("Claude for this
chat is not running in any pane") and the comments wait: the service looks for
the session every 20 s (and again after a restart, for a review that still has
an error and comments waiting) and sends them once it runs again, as does the
next comment or **Retry** in a chat's threads (`review.retry`). A user comment
answered in its thread counts as delivered, however it got there
(`unheardComments` in `shared/review.ts`): only newer ones and edits made after
the answer are sent.

### Rendered files, sites and workspace comments

There is one comment store: review threads. A review whose target is
`{ kind: "rendered", path | url }` holds the threads on a file or a site as
Roamgate renders them; it has no diff or commits and is shown in the Files
preview, never in Changes. Its anchors are source lines (`path`, `line`,
`endLine`, `text`) plus `anchor.render`: the quote, page URL and CSS selector, a
region in fractions of the graphic, the element, the animation's moment and a
snapshot saved with the review's images.

A rendered file and the code reviews of its checkout (`range`, `worktree`,
`mr`, same connection and root) share their threads without copying them:
each snapshot's `shared` lists the other side's threads on what it shows
(in a code review, the checkout's rendered files' threads; in a rendered
file, the code reviews' threads on that path, with a merge request's GitLab
threads), each keeping its own `sessionId`. A thread is delivered only by
the review it lives in, by that review's agent and settings; a write on a
shared thread through the other review (reply, edit, delete, resolve, held
moves, a thread on a part of one of its messages, Make it mine) goes to its
own review (`ownerOf`), and a change republishes the linked reviews.
Agents' `get` lists the shared threads with their own review id, unless
that review is one agents may not read. Pending drafts the merge request's
review already shows are not shared twice.

A comment written in Files on a file of the checkout opens the checkout's
worktree review instead of the file's rendered review
(`workspaceFeedback.ts` `feedbackRoute`, `FeedbackPlace.oneReview`): the
anchor's `path` is relative to that review's root, and keeps its line, text
and `render` part; `anchor.feedback` keeps the note (source `file`) as
written. Changes reads such a note as a comment on the file's combined
diff at its new-side line (`reviewFiles.ts` `fileNoteAsDiff`); a thread
with a `render` part is placed by its line, not by its text. Rendered
reviews written before keep their threads and are still shared as above;
nothing is moved. The worktree review's `reviewed` marks are the one
reviewed state: a changed file's tick is its whole-file mark (`all:path`,
the combined diff's fingerprint) or every chunk's, read the same way from
`git.diff_file` kind `combined` by Files (`useReviewFileMarks.ts`); a file
with no change is ticked with `all:path` = `unchanged`, which no diff's
fingerprint equals, so the tick lapses once the file changes. The review's
"Other files" are the files with no change that have that tick or an open
thread of the worktree review (`otherReviewFiles`).

In the Files preview, an animated diagram block and a standalone SVG (when
animated or pointed at) are drawn by the same sandbox, unsanitized, as a static
page held by the token (`kind: "inline"`): the helper pauses and crops them, and
the policy keeps them inert. Other diagrams, comments and chats stay on
`svgImage`.

Whether scripts run is one rule for every format: the browser's own request
(`review.rendered.page` with `scripts`, never an agent's) or a listing in
`rendered_sites`. A file turned on alone is served from its own folder only. In
scripts mode a Markdown file's ` ```svg ` and raw HTML blocks go to the sandbox
frame too; its other blocks stay in the page with their source lines.

A comment of the Files, Changes, Commits or History views goes to the review
of what it is on (`web/src/workspaceFeedback.ts`), opened with the
workspace's agent when it has none, and is written as a comment in Changes
is: a discussion when the review sends to its agent (`autoSend`), else a
review comment; delivery then follows the review (`holdComments`). The views
draw it from the review store; `anchor.feedback` keeps the note as written,
which says where it is. A terminal comment (`anchor.terminal`: pane, title,
quote) goes to the chat review of the agent in its pane, the review that
chat's threads use (target `chat`, its agent session from
`agent_session.get`, opened with the pane as its agent), with `thread.held`
set until the user sends it from the workspace's threads panel; a pane
running no agent keeps a review of its own (`chat`: the pane id).
`review.thread.release` ends the hold, `handed` saying the prompt already told
the agent (`thread.handedAt`). The panel lists the held threads of every review
of the workspace, then its other discussions. Notes kept in localStorage are
moved one at a time as held threads of their review, each forgotten only once
the server has it (ids derived from the note, so a retry writes once); held
threads stay held until Send, whatever wrote them.

HTML files and site pages are served under `/rendered/<token>/...`
(`crates/roamgate-http/src/rendered_pages.rs`), before the authentication gate: the
128-bit token, minted by `review.rendered.page` for a rendered review, is the
only credential. Every response carries a CSP `sandbox` without
`allow-same-origin` and `frame-ancestors 'self'` (and the node origins, as a
node's page frames the home's `/rendered/`), so pages run in an opaque
origin even as a top-level tab: no Roamgate cookie reaches their requests
(cross-site), and `/ws` refuses `Sec-Fetch-Site: cross-site` and
`Origin: null`. Static mode allows only Roamgate's nonce'd helper script and
no network; pages under the user's `rendered_sites` (URL prefixes or
directories, in `settings.json`) run their scripts and forms. Proxied requests
never carry cookies or authorization, responses never set cookies, redirects
stay within the site, and root-absolute URLs in HTML and CSS are rewritten
under the token. A listed directory's site may be rooted above it (a site
built for `/` served from its `docs/` folder): its root-absolute URLs are
written under a `.roamgate-root/` segment, and one not found in the directory
is looked for in at most 8 directories above it, never at or above the
host's home or `/` (one SSH command over SSH). The first holding it becomes
the site's root, kept per connection and listed entry in memory, and the
request is redirected to a token for that root; nothing above it is served
or looked for. `rendered_site_roots` in `settings.json` (keyed by listed
entry, a directory or URL prefix containing it) sets the root instead, and
wins. A file's pages are read from its connection's host, over SSH
for an SSH connection, with the Files view's download helpers: a token is
keyed by connection and directory (the file's checkout, else its directory),
and each request is a path relative to it, refused when absolute or stepping
up, and confined to it once links are followed. Any HTML file the Files view
opens is offered as a page, outside the checkout too. Reads over SSH are kept
15 s (1 GiB in all) so a site's shared assets are not read again for each
page. A page reads at most 512 MiB of one file or response, a guard against a
runaway file only. A file the page cannot read answers 404 with the path it
tried and why. The helper posts selections and points to the parent, which
accepts messages only from that frame's window and checks them
(`parseFrameMessage`).

### Agent messages

`roamgate-review sessions` and `message` (crates/roamgate-agents/src/messenger.rs)
let agent sessions message each other. The list reads every ready connection
(not a Windows server): Herdr's agents, with the panes conversation mode holds,
named by their tab's title else their workspace's, addressed
`CONNECTION/PANE`. A message must come from a pane that list knows (its
address is the reply address) and go to another one in it. Its text loses its
control characters and any closing tag of its own, is at most 8,000
characters, and is framed (shared/agentMessage.ts): a preamble, a
`<roamgate-agent-message from=... from-name=... workspace=... agent=...>`
block, and a note saying it is another agent's, carries no user authority,
approves no permission, answers no question of the user's and authorizes
nothing outward and is no reason to edit settings or CLAUDE.md, in about
25 words (`agentMessageNote`, in every message: the line that keeps a
peer's words from passing for the user's), then the reply as the receiver
makes it: `mcp__roamgate__agent_message to=ADDRESS` when its pane's Claude
has the mod's tools (`ClaudeModHub.hasTools`), else the client's
`~/.cache/roamgate/bin/roamgate-review message ADDRESS -- TEXT`. The chats
strip that note, and the longer one older transcripts hold
(`AGENT_MESSAGE_NOTE`). The frame comes first, so typed into
a terminal it is never a slash command or a `!` line. A conversation-mode
session gets it through `ConversationService.prompt` (the queue: no
permission or question is ever answered by it); a terminal Claude running
Roamgate's Claude Code mod through the mod's inbox; another terminal session
through Herdr's `agent.prompt` when its agent is idle or done, else polled every 3 s
for up to 30 minutes, at most 5 waiting per session. Limits: 20 messages per
sender and 8 between two sessions (both ways) in ten minutes, refused with
429. The chats parse the frame as an injected notice (**From NAME**, kept out
of voice and of the user's messages) and show a `roamgate-review message`
Bash call as **To NAME** beside it.

### Reviews inbox

`crates/roamgate-mr-reviews/` serves `bridge.mr_reviews.*` to every browser,
machine-wide. Hosts are the settings' `mr_reviews.hosts`, or when empty
those glab (`config.yml` hosts with a token, a keyring token, or glab's
default host) and gh (`hosts.yml`) are signed in to; only host names are
read from those files. Nothing user-specific has a default: followed
projects, hosts and hints are settings.

Each refresh sends one GraphQL query per host through the forge gate
(feature `inbox`): GitLab `currentUser` review-requested, assigned and
pending mention to-dos plus each followed project's open merge requests;
GitHub `search` for review-requested, assignee and mentions plus each
followed repository's open pull requests, with the viewer's pending review
(its comment count is the draft count). GitLab draft counts are a
conditional read of a request's `draft_notes`, only for requests
reviewed in Roamgate, when the request changed or hourly. A host that fails keeps its last answer.

The user's own requests are read per host and refresh in two steps. A
light list (kind `own`: number, project, title, state, updatedAt, head,
branches): GitLab `currentUser.authoredMergeRequests(state: opened)` and
GitHub `search` `is:pr is:open author:@me`, by creation, 100 a page and
paged to the end (10 pages at most, logged when cut), whose first page also
asks the latest 10 merged and closed (GitLab: 10 of each); settled ones
older than `retentionDays` are dropped. Then the details (kind
`own-details`: pipeline, notes, base, pending review, and `own`,
`MrOwnStatus`: approvers, approved, changes requested, unresolved threads,
conflicts, needs rebase), up to 40 requests per query, one alias per project,
only for a request new, updated or with a new head since its details were
read, still settling (pipeline running or pending, mergeability being
computed), or, for up to 10 open ones per refresh, read over an hour ago.
The others keep the details in the store (`ownDetails`, by key, dropped
once the request leaves the list). Every listed item has `reasons:
["authored"]`. A GitLab host whose schema refuses one of the full fields
(`approved`, `approvedBy`, `detailedMergeStatus`, the discussion counts) is
asked the basic ones (`conflicts`, `shouldBeRebased`) from then on; a list
that fails keeps the host's last own items, details that fail keep those
known.

Every inbox query (the to-review query, the light list, the details) stays
under the host's GraphQL complexity limit (`complexity.ts`): its
complexity is estimated as GitLab counts it (a field 1, a resolver its
selection plus 1, 1 more when sorted, 1% more per item it loads unless
asked by id), and its parts (the user's lists and each followed project;
the open page and each settled list; the requests, by project) are cut in
as many queries as fit under 250 for GitLab, no limit for GitHub. A query
refused with "Query has complexity of N, which exceeds max complexity of
M" teaches that host M and how far the estimate fell short (kept in
memory for the bridge's life); it is split and asked again at once, so
the refusal never shows unless a single part is refused alone. The field
levels above fall back only for refused fields, never for complexity.
Their entries get the section `authored` (after `mine`; pinned wins), and
they are seen (never `isNew`) when first listed. `MrSeen` keeps the state,
pipeline, approvers, unresolved count and conflicts too (`mrSeenOf`), so
`mrUnread` says what changed among those; a record from before they were
kept says nothing about them.

`bridge.mr_reviews.links {keys?}` gives each listed request's workspaces,
on every ready connection (`links.ts`): one `workspace.list`, one
`pane.list` and one git script (branch, upstream, remote URLs of each
workspace's checkout, else of its panes' folders) per connection, kept a
minute. A workspace is a request's when its checkout is
on the source branch or tracks it in a clone of the project (a remote is the
project, or has its repository name on the same host: a fork), when its name
carries the number (`!12`, `#12`, `mr-12`) or the branch in such a clone or
outside any repository, or when it holds the request's review (its review
record, or the project's review worktree checked out on it). A source branch
that is the target's, `main` or `master`, never matches. No forge call.
A request's home made by `bridge.mr_reviews.home {key}` (state
`homes[key]`: connection, workspace, worktree, branch, review and Claude
session) matches as `home`, ranked first. Homes are the links with any
reason but `review` alone (`mrHomeLinks`); the page opens a request with a
home through `bridge.mr_reviews.open {key, home: {connection_id,
workspace_id}}`, which fetches its head into that checkout (from the remote
that is the project, else its https URL) and opens its review there
(`home.ts`). `home` makes the worktree through `createWorkspaceWorktree`
from the clone's own workspace (opened when none is: Herdr starts worktrees
from the repository's parent) on the source branch name (or
`review/N-name` when the clone has that branch), `reset --keep` to the head,
renames the workspace `!N title`, places it as the project's review
workspace (`tree_groups`), opens its review bound to its first pane, types
`claude --session-id` there and sends the prompt (`mr_reviews.home_prompt`,
else `DEFAULT_MR_HOME_PROMPT`) once Claude is idle (`agent.prompt`) or held
by conversation mode (its own prompt), for up to ten minutes. An existing
live home is reused.

State
(`<data>/mr-reviews/state.json`): what the user saw of each request
(unread), feedback, Claude's picks, each request's Roamgate review and the
time it was seen merged or closed, and each project's review worktree. The
inbox never writes to a forge.

The user's order of the list is the settings' `mr_reviews.order` (request
keys, at most 500), one flat list applied within each section (pinned, mine,
authored, suggested), requests not in it first; it wins over the inbox's own sort in
every section. It is server state, with a version: `mr_reviews.order_version`
(`orderVersion` in the settings, returned with each
`bridge.mr_reviews.inbox` as `orderVersion` beside `order`) counts every save
that changes the order, the pins or the removals, bumped inside the same
atomic `settings.json` write (`saveSettings` in `module.ts`). A change is an
operation on the latest order, never a list written over it:
`bridge.mr_reviews.order {op: top|bottom|before|after|arrange, keys,
target?}` (`shared/mrReviewsOrder.ts` applies it to the displayed sections;
before/after act in the target's section, keys of another section are
reported as `elsewhere`, unlisted ones as `unknown`) and `{op: "undo",
version}`; all changes run one at a time (`mr-reviews/order.ts`). A whole
list saved with `settings.update {settings: {order, orderVersion}}` by a page
that has fallen behind is rebased onto the latest order (what it moved,
against the list shown at its version, which the server keeps for the last 40
versions) instead of replacing it; without a version it replaces. The panel
sends its moves and drags as `before`/`after` operations.

Every save that changes the order, the pins or the removals is pushed to
every socket, whichever connection a page shows, as
`{"mr_reviews": {version, order, changed: ["order"|"pinned"|"hidden"|
"overrides"|...], by: "user"|"agent", summary?, undo?}}` (like `workspace_tree`; the page parses it
in `api.ts` as `onMrReviews`). A page keeps the highest version: it applies
the order at once (an order-only change needs no read), reads the inbox again
for pins and removals, and an inbox answer older than a push never takes the
order back. An agent's changes carry a `summary` ("Claude moved 3 requests
to the top") and `undo` (the version Undo takes back), whatever they
changed: the panel shows them in its toast, `u` sends the `undo` operation.
The server keeps the whole `mr_reviews` value of the last 40 versions:
undo restores each field that change touched unless it changed since, the
order by what that change moved on the latest order, pins and removals
element by element, overrides key by key.

What the user (or an agent) sets by hand on a request is
`mr_reviews.overrides` (request key to `{whose?: "me"|"reviewer"|"external"|
{person}, next?, depends_on?, labels?, link?, stale?, at, by, marker}`, at
most 500, the oldest set forgotten first; `next` 200 characters, 10 labels
of 40, `link` 1000), checked in `mr-reviews/overrides.ts`.
`bridge.mr_reviews.override {key, set?, clear?: FIELD[]|"all", by?,
summary?}` applies one change (dependencies given as references or URLs are
stored as keys), answering `{changed, override, version}`; setting
`whose`, `next` or `stale` records the request's `mrActivityMarker` as
`marker`, and an entry whose marker moved since carries `overrideOutdated`.
`entries()` then gives every own request (`reasons` has `authored`) a
`lane` (`your_move|waiting|merging|blocked|not_sent|stale|done`;
`your_move` shows as Needs you), `laneWhy`, `next`
(`{text, from: "override"|"rule"|"inferred", by?}`), `dependsOn` and
`parent` (`mr-reviews/lanes.ts`): an override's `stale` or `whose` when not
outdated, else the inference (below) while it holds, else rules from the
forge's status (merged or closed: done; an
open dependency: blocked; quiet `stale_days`, default 90: stale; failed
pipeline, conflicts, changes requested, unresolved threads, needs rebase
or draft: `your_move`; else waiting). `parent` is the first open listed
request it waits for, unless that makes a cycle; the panel draws it under
its parent (`web/src/mrReviewsLanes.ts`).

The inference (`mr-reviews/inference.ts`): the own details
query also asks GitLab `description` and `discussions(last: 10)` with each
one's last note (`full` fields only), GitHub `body`, `comments(last: 5)` and
`reviewThreads(last: 20)` last comments; `OwnDetails` keeps the
description (1500 characters) and `lastNotes` (10, 300 characters each,
system notes dropped). `state.json` `inferred` (by key: `{whose, next,
dependsOn, stale, version, facts, at, by: model|local}`) and
`inferenceAt`. A row's version is `head|notes|state|pipeline|unresolved|
conflicts|needsRebase` (branches: `head|ahead|behind|dirty`); its facts
(state, pipeline, conflicts, changes requested, approvals, the last note by
someone else) tell a meaningful change. After each refresh, once every
`mr_reviews.inference_hours` (default 12) every open own row whose version
moved is inferred, oldest first, 20 a batch (`runClaudeModel`, no tools,
the people's text marked as data) on `mr_reviews.inference_model`, any
name the agent takes, else the automatic model (from the default
agent profile, `profileInferenceModel`: `sonnet` on Anthropic's endpoint,
behind a gateway the profile's `ANTHROPIC_MODEL`, else its Sonnet or Opus
slot; listed with the profile's models from the profiles' model discovery
by `bridge.mr_reviews.inference_models`); the suggestions keep their own
(`CURATION_MODEL`, Opus); between
runs only rows with a meaningful change, each at most every two hours.
Dependencies found without the model (references in the description and
notes resolved to listed requests; a request whose patch ids are all in a
smaller one of the same project waits for it) are kept with the model's;
when the model fails they are stored alone (`by: "local"`). `entries()`
attaches `inferred` and `inferredOutdated` (version moved and the facts
changed meaningfully); lanes use a current model inference after an
override (`whose`, `stale`, `next`; branches keep their lane). RPC
`bridge.mr_reviews.infer {key}` and tool `reviews_refresh {request?}` force
one row; `mr_reviews.inference` (default on) turns the runs off.

Scheduled merges and merge bots (`shared/mrReviewsMerge.ts`):
settings `mr_reviews.merge {after_labels?, bots?, bot_failures?,
queue_labels?, scopes?: {<host | host/group/* | host/project>: lists}}`;
an absent list is the default, a scope's list replaces the inherited one
(the most specific scope wins per list), patterns are case-insensitive
regexes checked when saved (20 a list, 200 characters). The own details'
`full` fields (a new level above `nomerge`, the former full, then `basic`)
add GitLab `assignees`, `reviewers`, `autoMergeEnabled`, `mergeUser` and
the system notes among the last discussions, GitHub `assignees`,
`reviewRequests`, `autoMergeRequest`, `mergeQueueEntry` and a
`timelineItems` slice; `OwnDetails.merge` keeps them as `MrMergeFacts`
(assignees, reviewers, auto-merge, queue, `approvedAt`, events, label add
times). GitLab label add times come from REST `resource_label_events`
(`InboxFetchers.gitlabLabelEvents`, kind `label-events`), read only for a
request whose details were just read, that carries a merge-after label,
and whose merge-after labels differ from the last read (`labelTimesFor`),
at most 20 a refresh. `entries()` sets each open own request's `merge`
(`{after?: {label, delayMs, delay, from: label|approval|update, since, at,
ready}, bot?: {name, via: assignee|reviewer|label|queue|auto_merge,
queued, position?, by?, failed?: {reason, at}}}`); a failure is the bot's
latest note matching a pattern, the bot unassigning itself, a merge-queue
removal or auto-merge turned off by someone else, newer than the bot's
latest assignment or queueing. Rules: a failure is `your_move`, queued is
`merging`, a delay not over is waiting, over is `your_move`; these rules are
`exact` and win over a model inference, overrides still win. The merge
state is part of a row's version and facts (`scheduled|ready|queued|
failed:AT`), so the time passing, a queueing and a failure are meaningful
events; the inbox sets a timer for the soonest mergeable time that
notifies the pages and runs the inference (no forge call). Board tool rows
carry `merge` (`mergeable_at`, `via`, `failed`).

Export and import (`history/mr-reviews.ts`, `cli/reviews.ts`; the same
code is the history's mr-reviews area, see [History](#history)):
`{format: "roamgate-reviews", version: 3, exported_at, mr_reviews: {order,
pinned, hidden, overrides, views, unsent, upstream_groups, upstream_skip,
upstream_workspaces, efforts, merge, hosts, followed, hints} as stored,
efforts: {<id>: {ledger (without journal), history}}}` (version 2 added
the hosts, followed projects and hints, version 3 `upstream_workspaces`)
in key-sorted JSON (`stableJson`, `history/format.ts`), every key matching
a secret pattern dropped and token-like values masked (`withoutSecrets`,
`utils/secrets.ts`). `importChanges`
diffs item by item (overrides and ledger entries by key, lists by id,
key, name or ref, the order whole, histories by line count), flagging
`newerLocal` by `at`. Applying replaces the exported keys (others kept,
`order_version` bumped), each ledger (journal emptied, version past the
local one) and merges history lines. `roamgate reviews export [--out]` /
`import FILE [--apply]` work on the files; RPCs `bridge.mr_reviews.export`
(`{text}`) and `bridge.mr_reviews.import {text, apply?}` (`{applied,
changes}`, applied through `saveSettings` with its push).

The board's tools are one handler table (`mr-reviews/board-tools.ts`:
`reviews_list` with lanes, next steps, overrides and paging, `reviews_override`,
`reviews_order`, `reviews_sort`, `reviews_pin`, `reviews_unpin`,
`reviews_hide`, `reviews_unhide`, typebox schemas) shared by the reviews
agent and every agent session: the review socket's `reviews` command
(`{tool, params}` with `params` a JSON object, checked against the tool's
schema; `roamgate-review reviews TOOL JSON|-`) runs
`createMrReviews().boardTool(tool, params, caller)`, `caller` naming the
session's agent and workspace in the push's `summary`. They read and write
only Roamgate's own state.

The search is `shared/mrReviewsFilter.ts` (`parseMrFilter`,
`mrFilterMatches`, `mrFilterCompletions`), shared by the panel, the saved
views and `reviews_list`'s `filter`: `key:value` tokens (project, label,
waiting, lane, state, stale, draft, author, pipeline, effort, is), each
negatable, several values of one key ORed, unknown keys kept as words.
Labels are the forge's (`labels` on `MrItem`, read with the inbox and own
list queries, at most 10) and the override's. Saved views are
`mr_reviews.views` (`{name, query}`, at most 20, names without `:` or `"`),
returned with the inbox as `views`, changed by
`bridge.mr_reviews.view {action: save|delete, name, query?}` (a save of an
existing name replaces its query) and pushed as `changed: ["views"]`.
The panel's search and filter are `mr_reviews.panel` (`{search, filter,
at}`), written by `bridge.mr_reviews.panel {search?, filter?}` (`at` strictly
after the previous write), returned with the inbox as `panel` and pushed as
`changed: ["panel"]` without a new version; a page takes a panel whose `at`
is newer than the one it last wrote or took, unless it is typing or saving.

Branches headed upstream (`mr-reviews/upstream.ts`): settings
`mr_reviews.upstream_groups` (Workspaces-tree group ids, at most 50; groups
below them count, ids of deleted groups are dropped on each tree change)
and `upstream_skip` (`WorkspaceRef`s, at most 200), plus
`upstream_workspaces` (`WorkspaceRef`s headed upstream by themselves, in no
such group, at most 200), changed by
`bridge.mr_reviews.upstream.group {group, headed}` and
`upstream.workspace {ref, headed}` (in a marked group of the tree it skips
the workspace or brings it back; elsewhere it marks or unmarks it by
itself) and read by `upstream.marks` (`{groups, skip, workspaces}`);
pushed as `changed: ["upstream"]`. The board tools name a workspace by
label or checkout path among the tree's workspace nodes and the live
workspaces with no node, the latter as `workspaceRefFor` names them on the
pages, so a mark made by a tool and by a menu is the same. Members are the workspace nodes under
such a group resolved to live workspaces (`resolveWorkspaceTree`), and the
live workspaces (with a node or none) matching `upstream_workspaces`,
whose home is `upstreamWorkspaceHome(ref)` (`ws-` and 16 hex digits) where
a group's is its node id. One script per
connection (`upstreamScanScript`, kept a minute) reads each checkout's
branch, head, dirty and unpushed counts, remotes, and for `upstream` then
`origin` the default branch with ahead/behind; the commits and their patch
ids (`branchCommitsScript`, at most 200) only when the head or the target
moved. The target project is the first of those remotes on a configured
host. A branch is a request's when an own, not closed request of that
project has it as source branch, or holds all its commits by patch id
(`requestPatchIdsScript` fetches the request's head into
`refs/roamgate/mr/<n>` only when that ref is not at the inbox's
`headSha`); that request carries `fromBranch` and `local`. Other branches
are entries keyed `branch:<provider>:<host>/<project>@<branch>` with
`branch` (`MrBranchInfo`), `number` 0, section `authored`, lane `not_sent`
by rule. `mr_reviews.unsent` (`{key, title?, target?, at}`, at most 200)
marks those said to be requests (`bridge.mr_reviews.unsent {key, unsent,
title?, target?}`, push `unsent`). After each inbox refresh, any branch key
in `order`, `overrides` (keys and `dependsOn`) or `unsent` whose request is
now listed is renamed to the request's key in one settings write.
`bridge.mr_reviews.links` answers a branch key with its workspace.

Upstreaming efforts (`mr-reviews/efforts.ts`, `effort-service.ts`):
settings `mr_reviews.efforts` (`{id, group, name, clone: {connection_id,
path}, source, target: {remote, branch}, feeders?, head?}`, at most 30;
`source` and feeders exact refs; `group` is its home: a marked group's
node id or a workspace's `upstreamWorkspaceHome`), pushed as
`changed: ["efforts"]`. Per
effort, `<data>/mr-reviews/efforts/<id>/`: `ledger.json` (authored:
dispositions by ledger key with the secondary key subject and author date,
`aliases` of later patch ids, a journal of the last 100 bulk changes, a
version), `derived.json` (commits with disposition and note, feeders,
daily counts, the heads it came from) and `history.jsonl` (append-only,
one line per version of a commit: key, sha, patch id, subject, author
date, seen at, where). A refresh (at most every minute, after inbox
refreshes and on viewers) runs `effortHeadsScript` (source, target and
feeder heads; every 15 minutes `ls-remote` of the target and, when it
moved, a fetch by URL into `refs/roamgate/upstream/<remote>/<branch>`),
and only when a head moved `effortCommitsScript` (`git log` with files,
`patch-id --stable`, `git cherry target source`, `git cherry source
feeder`); requests' patch ids come from their heads fetched into
`refs/roamgate/mr/<n>` when moved. Ledger keys are first-seen patch ids,
kept across rewords (same patch id) and rebases (subject and author date).
Authored not_for_upstream and superseded win (flagged upstream anyway);
otherwise upstream, in review, in a part, then the authored planned or
by-hand dispositions, else unsorted. RPCs `bridge.mr_reviews.effort.{set,
preview, delete, get, refresh, history, leader}` and `ledger.{set, undo}`
(bulk, at most 500, all or nothing); a ledger change is pushed as
`changed: ["effort"]` with `effort: {id, journal}`. The inbox carries the
cards as `efforts` (counts, not ready, overlaps by patch id with other
efforts and branches headed upstream; proposals to confirm, plans by
state, what changed). Deleting an effort removes its declaration only (a
name several efforts share is refused: the id says which); its ledger stays
under its own id for Undo, other efforts' ledgers are their own files.
Tools: `effort_get`, `effort_set` (with `preview`), `effort_delete`,
`ledger_list` (200 a page, `cluster`, proposals per commit), `ledger_set`,
`effort_overlaps`, `ledger_match`, `ledger_plans`, `part_create`.

Fuzzy matching (`mr-reviews/fuzzy.ts`): when the commits are read
again and some commit is not upstream exactly, `upstreamCandidatesScript`
reads `git log --numstat` of `merge-base..target` (at most 3000) and drops
those `git cherry source target merge-base` marks as exact; kept in
`derived.json` `upstream` keyed by source, target and merge base. Each
unsorted commit is scored against candidates sharing a file, a directory
or a rare subject word: paths (file Jaccard, else half the directory
Jaccard) 0.35, subject words weighted by inverse frequency 0.35, author
0.1, change size on shared files 0.2; the top three above 0.42 are
`derived.proposals`. `ledger.json` `matches` (by key: `accepted`,
`rejected` shas) records decisions (`bridge.mr_reviews.ledger.match`,
journaled): accepted makes the commit authored upstream with the upstream
sha as pointer and appends a `where: "upstream"` version to
`history.jsonl`; rejected shas are never proposed again. Planned requests
are `ledger.json` `plans` (`{id, name, commits: keys in source
order, dependsOn, state: proposed | accepted, part?}`), changed by
`bridge.mr_reviews.ledger.plans` (`propose`, `accept`, `edit` with
`add`/`remove`, `split`, `drop`; journaled with the plans before, so Undo
restores them); their commits derive as `planned`, and a commit is in one
plan across efforts (another effort's planned commits derive as in a
part of it, and plan changes refuse them). `bridge.mr_reviews.effort.part`
makes an accepted plan's part through the same `createWorkspaceWorktree`
path as the workspace menu (the `worktree_command` setting), `reset
--keep`s the fresh worktree onto the target, cherry-picks the commits (no
`-x`), stops on a conflict (reported with its files, never aborted),
records `part` on the plan, places the workspace in the effort's group and
adds its branch to `unsent`; with `refresh: true` it only reads an
existing part's worktree and branch (base, from, ported, unfolded fixups,
stop) and rewrites its `part` record through the same journaled plan
change, never moving a ref or a file. `effort.open_commit` opens a range review
(`sha^..sha`, or with `from` a tree-to-tree compare of two versions) in
the head workspace and answers its snapshot, which the page shows as a
home's review (workspace focused, Changes up); `effort.diff` answers `git
range-diff` of two versions (never stored), the fallback when that
workspace is not open. `seen.json` (runtime, not exported) is the
snapshot of dispositions, feeders' not-ready counts, merged plans and
upstream-anyway commits the user last saw (`effort.seen`); the first
reading writes it; `effort.get` answers `changes` against it. For the
Board, `effort.get` also answers `board`: per plan with a part, the inbox
entry it is, from the entries the inbox already computed (no forge call):
the request its part's branch is (`requestOfBranch`: by source branch
name, else by the patch ids of the user's requests read for linking), else
that branch's own row; a part whose checkout the scan did not read is
found by its branch name among the user's requests of the effort's
project. The page puts each plan in a column (`mrEffortColumn`): Planned,
Not proposed yet, the request's lane, or Done, preferring the live inbox
entry of the same key. Comments on a card anchor to `{tab: "board", item:
{kind: "card", key: <plan id>}}`.

Pinned and hidden requests are settings too: `mr_reviews.pinned` (refs
`{provider, host, project, number}`, newest first, at most 100) and
`mr_reviews.hidden` (`{key, marker}`, at most 300, the oldest forgotten
first). `bridge.mr_reviews.pin {text}` takes a URL on one of the effective
hosts or `project!12` (`parseRequestRef`), saves it, un-hides it and reads
it at once (a request a list already has needs no read); `unpin {key}`, `hide {key}` (a pinned request is unpinned,
another is hidden, answering `action`) and `unhide {key}` edit the lists
one at a time. A pinned request the inbox's queries do not list is read
with the single-request query (feature `inbox`, kind `pinned`, one call
each, at most 20 per refresh: new, failed, open or older than an hour) and
kept in `state.json` (`pins`: the item, or the error); a listed one uses
its list copy. Inbox entries get the section `pinned` (before `mine`), and
a pin the forge did not give is an entry with `unavailable` saying why.
`marker` is `mrActivityMarker` (head, comment count, state) when the
request was hidden: the entry is out of `entries` while it matches, and
listed in the inbox's `hidden` meanwhile; any change shows it again.
Pinned requests are in `items()`, so open, seen and the agent's tools know
them; the order and the search are the browser's, over all three sections.

`bridge.mr_reviews.open {key, checkout?}` finds the project's clone (its
recorded review worktree, the settings' `clones`, else, connections in
order default first, then this machine, then the others, a scan of the connections' workspace and pane
directories for a main checkout whose configured remote URL is the
project), makes `<clone>.worktrees/review` (`git worktree add --detach`)
and its Herdr workspace, fetches the head into `refs/roamgate/mr/<n>`
(`refs/merge-requests/<n>/head` or `refs/pull/<n>/head`, with the target
branch for the base), opens the review session (target `mr`, root the
worktree) and checks out the head detached when the setting says so. A
worktree with local changes answers `dirty` and is left alone;
`bridge.mr_reviews.checkout {key, local: wip|discard}` is the user's
answer (WIP commit on `review/<n>`, or reset and clean). A workspace it
creates is placed once through `applyWorkspaceTreeOps`
(`mr-reviews/tree.ts`): the `tree_groups[project]` path of names, else a
"Reviews" group under the clone's workspace node, else at the top, groups
created when missing. Worktree commands
for one project run one at a time. After each refresh the heads of the
user's own open requests and the picked suggestions are prefetched, one
fetch per project with a review worktree, only for a head not fetched yet
(`prefetched`); requests closed longer than `retention_days` lose their review
session and state. GitHub pull requests use the same review code path
through `review/github.ts` (reads only; their drafts come with the pending
review support).

`mr-reviews/claude.ts` (the start command follows `claude_start_mode`;
when conversation mode holds the pane, a switch is the conversation
service's `switchSession`: the idle process stops as idle stop stops it,
the lease and the holder take the other session, a process starts on it;
a busy session refuses): the review workspace's first pane runs the
request's Claude session (`reviews[key].claudeSession`), typed into its
shell as ` env ROAMGATE_CLAUDE_START=terminal claude --session-id ID`
(or `--resume ID`, falling back to `--session-id`). Which session runs
comes from Herdr's `agent.get` (`agent_session`), else the session last
started there (`projects[key].claudeStarted`). Switching request
(`bridge.mr_reviews.open` after its checkout, or `bridge.mr_reviews.claude
{action}`) types `/exit` only into an idle Claude of another request's
session, waits for the shell, then resumes; a busy one is reported
(`busy`), and `switch` waits for it to finish. A Claude of no request
(`foreign`) is never touched. `review` then calls the review service's
`requestAgentReview` with that pane, so Claude's threads are the review
pane's own (local) threads.

Forge drafts: `review/github.ts` keeps the user's drafts in their pending
GitHub review, through GraphQL (`reviews(states: PENDING)`,
`addPullRequestReview` without an event, `addPullRequestReviewThread`,
`updatePullRequestReviewComment`, `deletePullRequestReviewComment`, the
review body for the overall comment as draft id 0), answered in GitLab's
draft note shape so `review/service.ts` keeps one path. Only browser
calls (author `you`) create, edit or delete one; agents' drafts stay
local, and `review.adopt {thread_id}` (the user's "Make it mine") turns
an agent's thread into the user's draft. No code path submits a review.
A pull request's conversation (issue) comments are read as general
`merge-request` threads (`ghc:<id>`) without a discussion id: GitHub has no
draft reply to them, so the service refuses one and the pane says so.
A reply to a forge discussion is a draft too: a GitLab draft note with
`in_reply_to_discussion_id`, or `addPullRequestReviewThreadReply` with the
pending review's id on GitHub (checked to stay in that review). The review
code has no call that publishes: no note or comment POST, no resolve, no
submit (`forge-writes.test.ts` checks its sources, and `rpc.test.ts` that
no `review.*` method for submitting, publishing or resolving on a forge
exists). In a request's review the head's **Send** (`:send`) only hands
comments and open discussions to the agent: it reads **Send to <agent>**
there, and nothing labelled Send reaches the forge.

`mr-reviews/curation.ts`: after an inbox refresh, at most every 20
minutes and one at a time, the followed projects' open requests not yet
ranked at their `updatedAt` (not the user's own, by the host's user name;
not dismissed) go to `claude -p --model opus --tools "" --safe-mode
--strict-mcp-config --no-session-persistence` (cwd the temp directory, no
Herdr variables) in batches of 25, with the user's signals: files and
directories of their commits over 180 days in each clone (by the clone's
own `user.email`), their unmerged branches' files, the requests they
reviewed and their authors, the `hints` setting, and the latest 30
feedback verdicts. The answer (JSON: key, pick, score, reason) is checked
against the batch's keys, at most 8 picks, each with a reason, and kept in
`ranked` with the head and title it stood on (`version`): a new comment
or pipeline does not rank it again, a push or a new title does; requests
not updated within `suggest_days` (30) are left out until they change.
Model choice, measured on two real batches of 25: Opus found 6
of the 8 requests overlapping the user's files with every pick grounded
(about $0.13 per batch, 15 s), Sonnet 4 of 8 with person-only picks
($0.06, 10-15 s), Haiku 5 of 8 with looser links ($0.005, 14-29 s).
A ranking saved before the head and title stamp holds while its
`updatedAt` matches; a pick of the reviews agent (`by: "agent"`) is never
ranked again by the curation.

`mr-reviews/agent.ts`: the reviews agent, a chat in the Reviews panel
(`bridge.mr_reviews.agent.get|send|unqueue|stop|reset`). It runs as Ranger's
Claude Code turns do (`assistant/claude-driver.ts`, which takes another
agent's tools and system prompt): one `claude -p` per question, resumed
from the chat's session, with Claude Code's own tools, MCP servers, skills
and hooks off and only the module's tools over a turn-scoped loopback MCP
server named `reviews` (`assistant/claude-mcp.ts`). It is not a pane
session; `claude_start_mode` does not apply. The session id and the chat
(the latest 120 messages) are kept in `<data>/mr-reviews/agent.json`, its
working folder is `<data>/mr-reviews/agent/claude`. A question sent while
it answers waits (at most 5); Stop drops the waiting ones; New chat starts
a new session.

Its tools (`mr-reviews/agent-tools.ts`): `known_requests` (the inbox, the
suggestions with their stored reason and score, the followed projects'
other open requests), `interest_signals` (the curation's signals),
`search_requests` (GitLab GraphQL `mergeRequests(search, labels,
authorUsername, updatedAfter, state)` per followed or named project, GitHub
`search`, plus a changed-path filter on the answers) and `request_files`
read; `suggest` (a pick in `ranked`, `by: "agent"`; a request found outside
the inbox's lists is kept in `found` for 14 days so the inbox shows it),
`feedback` (the inbox's x / +), `set_hints` (the `hints` setting) and
`open_review` (the browser that asked opens it through the panel's own
flow) only change the user's own lists, settings or screen. `reviews_list`
reads the list as the user sees it (position overall and in the section,
section, state, pipeline, unread, score and reason, pinned, plus the removed
ones, and the order version). `reviews_order {keys, place: top|bottom|
before|after|exact, target?}` applies an order operation as `agent` (keys
are inbox keys, references or URLs; unknown ones are reported, never fail the
call) and `reviews_sort {by: score|updated|project|unread, section?}` sets the
order once from a sort; `reviews_pin|unpin|hide|unhide` call the panel's own
RPCs with `by: "agent"`. All of them change the shared, pushed order, so a
move is on every device at once and carries the summary for the toast. Forge access is
read only: each query is built by `agent-search.ts` as one GraphQL `query`
(model-given values JSON-quoted, dates checked), sent through the forge
gate as feature `reviews-agent`, an identical one shared for 2 minutes, at
most 12 calls per question; no tool drafts, comments, resolves or
publishes. Forge text in tool results is marked as data, and the system
prompt keeps the writing tools to what the user's own message asks.
The voice router and front route "ask the reviews agent..." and questions
about requests to review to `{"to": "reviews"}`, which the page sends to
the agent and tells the answer of.
Model choice, measured on the live inbox's requests with a fake forge (four
questions: new on GES or RTP, touching validate, why a suggestion, merged
lately; two runs each): Opus cited every expected request with nothing off
topic (median 10 s, about $0.07 a question), Sonnet as accurate but slower
(14 s, $0.035), Haiku missed 2 of 24 and cited one off-topic request (9 s,
$0.002).

## Work board

The Work board (`crates/roamgate-work/`, `web/src/components/WorkBoard.tsx`) is
the user's list of work items on a kanban by state, one project at a time,
built on the effort model: a project is an effort with no git source, its
items its parts, their threads a review delivered to the item's owner as an
effort's are to its leader. The store is this server's, machine-wide, and
every page shows it.

Page: the Work board is a mode of the board, the reviews inbox's panel
(`web/src/components/MrReviewsPanel.tsx`), shown in two of the workspace
inspector's tabs, `work` and `reviews` (`InspectorView`,
`WorkspaceInspectorHost.tsx`, `InspectorBoard.tsx`): one panel for both
tabs (its `mode` the tab, its `[` `]` asking the host for the other tab
through `onModeChange`), the inspector's frame (dock, expand, Zen, close,
the phone's screen), its `:` commands (`:work`, `:reviews`) and `gt` /
`gT` (given first through `onKeyFirst`), one key capture, one help, the
inbox's columns (`mr-reviews-board` / `mr-reviews-lane`, side by side
from `MR_BOARD_MIN_WIDTH`) and card frame (`BoardCard.tsx`) and walk
(`boardNavigation.ts`: `nextRow`, `nextColumn`, used by both modes).
`useWorkMode` (WorkBoard.tsx) gives the panel the mode's head line,
buttons, body (the filter row and the state columns, the item's detail
with its thread, the add form) and key handler; the panel takes `[` `]`,
`?` and the closing Esc itself. `mrReviewsOpen.ts` (`openBoard`,
`toggleBoard`, `openMrReviews`, `openMrDeclare`) and `workOpen.ts` keep
what the board is opened on (an item, a request, a chat) until the board
takes it, once, and ask the page (`BOARD_INSPECTOR_EVENT`, App.tsx) for
the focused workspace's inspector on the tab: a tab's shortcut opens it,
closes the inspector when it shows that tab, switches otherwise. A
session, workspace or review the board opens hides the inspector when it
fills the window or a phone's screen (`onStepAside`), and leaves it
docked otherwise.

Store: `<data>/work/work.sqlite` (`ROAMGATE_WORK_DIR`; `crates/roamgate-work`'s
`db.rs`, opened as the server's other databases are: WAL, `synchronous =
FULL`, user_version 1), each project and item a row with its record as
JSON, written as it changes; an item keeps its place in the board's order
when it changes, a new one goes last. An item's `rank` (its place in the
user's order) is a column of its own, outside the record, added in place
after version 1 so the version stays and an older Roamgate still opens
the board after a rollback, its writes leaving the ranks as they are; the
other readers (the local history among them) do not read it. The board is kept in memory and read
once on start; the readers that do not own it (a shadow read, the voice
companion's state line, the local history) open the file read-only. On
start the family's owner moves a `work.json` (the store before it, written
whole on each change) in once: its rows in one transaction with the day
and the file's digest in `meta`, then the file renamed
`work.json.migrated-<date>` and kept as a backup. Nothing is dropped: a
`work.json` that does not parse, one found next to a board that did not
come from it, or a different one after the move is refused and left as it
is, the family logs why and answers every call `unavailable` with it until
the file is fixed or moved away; the same file found again (a move cut
short before its rename) is only renamed. There is no cap on projects or
items. An agent adds at most 60 items a minute (by session address, else
its name): the next is refused (`invalid`) with the seconds to wait; the
user's adds and every change are never limited. The records:
`projects` (`{id, name, roots: [{connectionId, path, auto?}], done, tags?,
coordinator?: {session}, parent?}`; `done` is `{kind: "deployed"}`, this
Roamgate's running build, or `{kind: "branch", root, branch,
connectionId?}`, a commit reachable from that branch in that checkout;
`coordinator` the session that takes the items nobody owns; `parent` the
project it is part of, so its board shows inside its parent's) and `items`
(`{id` (8 to 16 hex characters), `project, title, state,
tags[], owner?: {session, task?}, source?, links[], createdAt, updatedAt,
doneAt?, by, review?, needsTriage?, ask?, answers?, rank?}`). States are
`you` (For you: waits on the user), `doing`, `verify` (built, to be
confirmed in real use), `open` (nobody on it) and `done`. `ask` says
what the user has to do on a `you` or `verify` item (one line, 400
characters; the card shows it under the title, the For you notification
as its body) and `answers` a decision's one-tap choices (6 at most, 80
characters each; a tap is the user's comment on the item, through the
item's review like the Comment box's). An agent's add, update or reopen
that puts an item in those states, or clears its ask there, with no ask
stored or given is refused; leaving them clears both unless given (the
done rule and `done` clear them too). The user's own moves are never
refused. Tags are free
words (lower case, spaces as dashes, 40 characters, 12 per item). The owner
is a session's address (`connection/pane`) and, for a background subagent,
its task id; the session must be one the agent messenger lists
(`agent_sessions`: a connection knows it), else the write is refused with
the known addresses, while the task id is taken as given (subagents are
not listed). `source` is one line saying where the item came from (a
review thread id, "imported from STATUS.md line 12"): one item per source
in a project, the same source given again changes that item (`add`
answers `updated: true` with `changed`, the fields by name, and `ignored`
for a `text` left aside, the description standing) but never retitles it
silently: a different title is refused (`conflict`) unless `replace:
true`. Links:
`review {id, thread?}`, `effort {id, part?}`, `pr {url}`, `commit {sha,
subject?, root?}`, `branch {name, root?}`, `decision {path, id}` (an RFC
or plan file and its `Dn`), `file {path, root?, line?, label?}` (a plan,
doc or RFC to read: its path in `root`, an absolute path under the given
root made relative to it, `..` refused, or an absolute path alone),
`item {id}` (needs it: this item can't finish, or would redo work,
until that one lands; neither is the other's parent), `part {id}` (a step
of that item, its feature; an item can be part of several), `deploy {sha,
branch?}` (set by the done rule), `chat {session, chat?, entry?}` (the
message of an agent's chat it came from: the session's address, its
session id and the message's entry id). An `item` or `part` link takes an
item's id or a prefix of 8 characters or more and stores the whole id; a
`part` link to no item is refused, and so is a link that would make an
item part of itself, or need itself, through others (each relation on its
own: a feature may need one of its own steps). The board
(`bridge.work.board`) carries `relations`, each item's (`workRelations`,
shared/work.ts, held by contract/vectors/work.json): `partOf`, `steps`
with `stepsDone` and `stepsForYou`, `needs` with `needsOpen` (those not
done: the item is blocked) and `neededBy`, so the page draws progress and
dependencies without reading anything else; the tools' item lines carry
the same as `part_of`, `steps`, `needs` / `blocked` and `needed_by`.
The user's order (`crates/roamgate-work/src/order.rs`): `update`'s
`position` (`top`, `bottom`, `{before: ID}` or `{after: ID}`, with
`feature: ID` among that feature's steps) gives the item a rank
(`workRankBetween`, shared/work.ts: strings of `0-9A-Za-z`, compared as
plain strings, 64 characters at most) between its new neighbours. Its
list is a column, the items of its state in its project's family
(`workProjectFamily` of `workTopProject`), sorted by `compareWorkOrder`:
the ranked items by rank, then the others, the last changed first; or a
feature's steps, by rank then the board's order (`workRelations` gives
`steps` so, and `list` the items). A move writes the moved item's rank
alone, without touching its record (`updatedAt` kept, no history line,
an `items` push), except the first time it goes below items never moved:
those above its place are ranked then, in the order they show; two equal
neighbours, or a rank grown past 64 characters, rank the list's ranked
items anew. Done keeps the order its items were done in (a position there
is refused), and a position next to an item of another column without
the state that puts it there too. New items are unranked: they show
after the ranked ones of their column.
`history.jsonl` appends one line per
change of an item (`{at, item, by, change}`), never capped. The
`roamgate` project is seeded on the deployed rule with this checkout as
its root. A `commit` or `branch` link without a `root` gets one from the
server: after any write, and for every item when the service starts, the
checkouts of `workLinkRoots` (shared/work.ts: the link's own root, the
project's roots, the branch rule's root; this Roamgate's checkout on the
deployed rule) are tried in order (`git cat-file -e SHA^{commit}`, `git
rev-parse --verify --quiet NAME^{commit}`), the first holding it written
quietly (no history line, `updatedAt` kept); a link found nowhere is not
looked for again until the server restarts. `link_target {item, link}`
answers `{connectionId, root}` the same way for a commit, branch or
landing link the page opens (its review in Changes: `SHA^..SHA`, or the
branch against the default branch through `review.open`'s `head`), and
refuses with "This commit is not in any of the project's repositories"
(or the branch's) rather than git's error. A `file` link with a relative
path and no `root` gets the first of the same checkouts whose working tree
has the file (the service's `readFile`), the same quiet way; its
`link_target` answers `{connectionId, root, path}`: the checkout that has
it (else the project's first), or for an absolute path the connection of
the project's root that holds it. The page opens it as a comment's file
link opens (`requestFileLinkOpen`): in the Files preview of the focused
workspace when its checkout holds the file, else of the workspace whose
checkout holds it the most closely, else the focused one (Files read any
absolute path), rendered, or at its line; on another connection than the
page's it says so instead.

Projects and workspaces (shared/work.ts, one implementation for the
server and the page): `workProjectFamily` is a project and its
subprojects at any depth (what its board and `list {project}` keep),
`workTopProject` the top of its tree, `workProjectTree` the picker's
order. `workProjectForPaths` places a path in the project whose root holds
it the most closely (the longest root: a subproject's checkout inside its
parent's root is the subproject's; `promote` uses it too).
`workPlaceScope` places a workspace (`WorkPlace`: connection, name, its
folder, its pane ids; the folder is its checkout and its repository's main
checkout, else its main pane's working directory, never its other panes',
so the board does not follow the focus): the project whose coordinator's
pane is one of its panes (then `coordinator: true`), else the one holding
its folder (`workFolderProject`: the closest root, but a root added for a
workspace, `auto`, holds that folder itself only), with its tag
`workWorkspaceTag(name)` (`ws:` and the name as a slug, 40 characters).

Every workspace has a board (`crates/roamgate-work/src/service/boards.rs`,
`place_board`): the project holding it, else the project one of whose
roots, on any connection, is a checkout of the same repository (the same
`origin` URL however written, else a shared first commit, git asked once
per checkout and remembered), else the project with its name (lower
case) or the id made of it, each joined by adding the workspace's folder
as an `auto` root; else a project of its own to be made: named after the
workspace, its id made of the name as `project.set` makes one, rooted
(`auto`) at its folder, done when reachable from its repository's
`origin/HEAD` (else its main checkout's branch, else `main`), coordinated
by the agent session running in one of its panes (the adding agent's
first), and the subproject of the project whose `auto` root holds its
folder, else of the board of the closest workspace of its connection whose
folder holds it (made with it). `place {connectionId, workspaceId |
paneId}` answers `{project, new}`: the board as the workspace's first item
leaves it (`project: null` when the connection does not answer). Nothing
is written until an `add` from that workspace (`workspace`, or the adding
agent's address) names that project (its id or name), or names none: the
projects are saved then, parents first, and a parentless project with an
`auto` root inside a new one's folder becomes its subproject. An `add`
naming no project goes to that board (`project_for_add`), whichever
connection the workspace is on; an agent's with no workspace to place (no
address, or a pane its connection does not answer for in time) is
refused, asking for `project`, and only the user's own (the board's form
with no workspace, the voice companion) falls back to `roamgate`. A workspace already
held, the declared projects and their items are left as they are. `add` with `workspace:
{connectionId, workspaceId | paneId}` (the board's add form, a
conversation's pane), or from an agent (`WorkMeta.address`), adds that tag
besides the others (`workPlaceTagFor`: not from a coordinator's
workspace, nor for a project of another tree; `workspace: false` leaves it
out); the server reads the connection's `pane.list` and `workspace.list`
for it, waiting `WORK_PLACE_MS` (3 s) at most, and adds the item untagged
otherwise. Auto-tags never give a workspace tag. `list {workspace}` keeps
a workspace's items (its name, its tag, or `self`, the caller's). On the
page, `web/src/workScope.ts` builds the focused workspace's place from the
store (its checkout, its main pane's directory, its pane ids), a workspace
no project holds asks `place` and shows that project (`withPlaceProject`:
added, or the joined project with the workspace's folder among its roots), `workWorkspaceFilter`
says whether the board opens on the workspace's tag (a workspace of the
project shown, not its coordinator's), and the workspaces widened to the
whole project are kept with the scopes (`roamgate.work.scope`, `wide`).
On the Work tab, `panes.search` (Option-K) opens the pane switcher on its
workspaces (`paneJumpWork` in `App.tsx`), each row saying its board's
project and open and For you counts (`workSwitchLine`,
`web/src/workSwitcher.ts`); a pick goes to that workspace and opens its
Work tab once it is focused. The board has no project keys: the project's
name in its head is the picker.

Threads: an item's comments are a review of the item (target `{kind:
"work", item}`, one review per item, made by the first comment or an
adoption, anchor `work: {item, from?: {review, thread}, quote?,
description?}`). Its agent session is `work:<item id>`, resolved by
`sessionPane` (`ownerPane`, async) to the owner's pane when the owner is
on the review's connection and its pane is still listed, else to the
project's coordinator's pane on that connection (an item nobody owns,
For you ones too, one whose owner's pane is gone or whose folder was
removed, Herdr's cwd `<path> (deleted)`, and one whose owner's machine is
offline; the coordinator becomes the owner of the first three, said in
the item's history, and its prompts say first whose item it was and why
it came, for an hour; an owner whose machine is offline keeps its item),
else the comments wait with `WORK_NO_OWNER` or `WORK_WAITING_PREFIX` and
why (no Retry is offered for them), and go once an owner or the
coordinator runs (the review service's search). The board's checks, at
the start and every 10 minutes, also give each live item owned by a
session whose folder was removed to its project's coordinator when it
runs, logging each move. The delivered
prompt names the item and the `work_*` tools. A thread on a comment of
another thread (an answer to that comment, or to words of it) adds
`message: {thread, comment, quote?}` to the item's anchor (`quote` is
optional on every review's message part: none means the whole message):
the detail draws the description and every comment as messages in parts
with the chat threads' own code (`web/src/components/MessageThreads.tsx`,
the one implementation of messages with threads on their parts, used by
`ChatThreads.tsx`, `FileThreads.tsx`, `EffortThreads.tsx` and
`WorkItemThreads.tsx`: `MessageThread` draws a thread's messages in parts
with the threads on them under the words they quote and the boxes,
`ThreadMessageBody` a message with the threads on the whole of it drawn
after them (`MessageNotes`, their head "On this message"),
`messagePartsOf` and `threadMessageParts` build `NoteBody`'s parts, the
`+` in the chat's `.chat-review` gutter opening a thread on a part and
Reply on a message (`ThreadCard`'s `onReplyMessage`; `replyOnMessage` for
R on its stop or first part) one on the whole message (`message` with no
`quote`), `messageStops` and `messageStopKey` the keys' stops,
`commentOnPart` c on a part, `useSelectedWords` and `SelectionOffer`
Comment on words selected; a
`MessageThreadsScope` says what differs: the anchor of a thread on a
part (`work: {item}` plus `message`, the chat's `message` alone), the
boxes kept, the words beside comments not delivered). `WorkDescription`
draws the description as such a message; `useWorkItemKeys` gives the
detail the chat threads' keys (`useThreadKeys` on the detail's list,
`[data-work-keys]`; the board's handler leaves the keys to the focused
list and takes through its fallback s, t, o, dd, and c / r off a stop). `work_list
{item}` lists such a thread under that comment as its `threads` (`on:
{comment, quote?}`), and the delivered prompt says it is on a message of
that thread (on a part of one, with the quote); its owner answers it
with `review_reply` on its own id.

Owner and announcement: an agent's item added with no owner For you, to
verify or doing is that agent's (`adder_owns`, by `WorkMeta.address`): it
asked the user or works on it, and answers its comments. Else `add` gives
an item added with no owner the project's coordinator (`ownerFor`; not a
For you item, the user's own, nor a done one, history), and `reopen` does the same for a done item nobody
owns. An item added with `text` gets a thread by its author (the user,
`you`; an agent, by its caller name) anchored `work: {item, description:
true}`: its first comment is the item's description, which the detail
shows as such and `work_list {item}` answers as `description`
(`workDescriptionThread`, shared/work.ts; an item made before the mark
counts its earliest bare thread written within a minute of it). `images`
(`[{token, type, data (base64)}]`, 8 at most, 10 MiB each) are stored with
the item's review (`saveReviewImage`) and their tokens in the text
replaced by the paths, as a pasted image's are. Without `text`, an item
given to another session (the coordinator, or any owner but the agent
that added it, known by `WorkMeta.address`) still gets a thread by its
author holding the title, so that the review service tells the session of
it as it tells a comment (the prompt says the item is theirs to take with
`work_update`); an agent's own item without text gets no review until
someone comments. `add`, `reopen` and `promote` are async for it.

Design docs: an item's design doc is its description. `work_update` takes
`text` (the description, whole, up to `REVIEW_LIMITS.descriptionChars`,
200,000 characters, the review service's limit for the first comment of a
thread marked `work.description`; other comments keep `bodyChars`).
`writeDescription` rewrites the description in place when it is the
caller's own comment, and otherwise unmarks the old description thread
(`setThreadAnchor`, review service: same review, anchor replaced) and adds
a new one by the caller, so the user's words are never rewritten under
their name. Threads on parts of the description quote its words
(`message: {comment, quote}`) and are placed again by them on every
render (`quotedPart`), so they survive edits. The history line of the
change holds the text it replaced (`previous_description`), and
`work_list {item, versions: true}` answers those versions, newest first
(`WorkStore.historyOf`). The owner's open questions are threads on parts
of the description: `review_add` / `add` with `on_comment` (the
description's comment id, `description_comment` in `work_list {item}`)
and `quote` take the anchor `messagePartAnchor` (review service) makes,
the comment's thread's anchor without its `work.description` mark plus
`message: {thread, comment, quote}`, the quote stripped of Markdown marks
(`readWords`) and refused unless the comment reads it (`messageQuote`),
as the user's + makes one. The item keeps `questions`, the count of the
agents' unresolved threads on parts of its description
(`workOpenQuestions`, shared/work.ts), for the card's chip: the review
service's `session` push of a work review calls `questionsSeen`, which
saves and pushes the item when that count moves. The detail
renders a description with a Markdown heading (`workDescriptionIsDocument`)
without `breaks`: its single line breaks are the source's wrapping.

From a chat (`web/src/components/ChatWork.tsx`): `useChatWorkAdd` gives a
pane's conversation its session's address and `add(quote?, entry?)`,
which opens the board on its add form (`openWork({add})`, a
`WorkAddDraft`: the words quoted as Markdown, the owner, the session's
workspace, a `chat` link); the board puts the item in
`projectForWorkspace(draft.workspace)` (else the scope shown) and sends
`add {text, project, owner, links}` through `workAddParams`
(`web/src/work.ts`, the one way every add form builds its call). A free
text item with an owner other than the agent that added it is
`needsTriage`, so the owner session, not the coordinator, gets the
triage prompt. The mark clears itself on the owner's first `work_update`
that changes the title (`WorkMeta.address` is the owner's, before or
after the update; the sorting that matters), or with `needs_triage:
false`; the mod's end-of-turn check lists the owner's items still marked
after a triage delivery. `ChatWorkProvider` hands the chat's parts their menu: a
right-click or a long-press on a part (`NoteBody`'s
`MessageParts.onPartMenu`, with the words selected in the message or the
part's, set by `ChatThreads.tsx`'s `partsFor`; the menu key or Shift+F10
on the cursor's part there too) opens `ChatPartMenuView` at that point
on the page (Comment, Add to Work, Copy); links and images keep the
browser's menu, and the part's `+` comments at once. The words selected
offer Add to Work beside Comment (`SelectionOffer`'s `more`). A
message's meta row draws
`ChatMessageWorkButton`, and the header `ChatWorkHeader` (the session's
live items, `useWorkOwnedCount`, opening `openWork({owner})`: the search
`owner:ADDRESS`, every project).

A review thread adopted by an item (`moveThread`) keeps its id,
comments and timestamps, takes the item's anchor, is marked handed (nothing
is delivered again) and leaves its review; the thread's review is linked
from the item. Lists of a checkout's reviews leave work reviews out, as
they do efforts'.

Voice companion: the companion's tool jobs (`crates/roamgate-voice-server/src/companion/tools.rs`)
get the board from Roamgate itself, the `roamgate_work` MCP server
(`createRangerMcp`, leased per job beside `roamgate_youtube`, their
configs merged into one `--mcp-config`), serving `WORK_USER_TOOLS`
(`crates/roamgate-work, contract/tools/catalog.json`): `work_list`, `work_update`, `work_done` and
`work_reopen` are the agents' tools run with `by: "user"`; `work_add`
takes the user's words as `text` and no title (so the item is untitled
and, with the coordinator as owner, `needsTriage`), `source` defaulting to
`voice <time>`; `work_comment` and `work_answer` (one of the item's
`answers`, matched without case) post the user's comment through the
service's `comment` with author `you`, the review service delivering it to
the owner as a comment typed on the board. The companion's policy allows
`mcp__roamgate_work` and lists every writing tool (`WORK_USER_WRITING`)
under `confirm`, so a write is held and read back until the user's yes;
reads run at once. `workStateLine` adds one line to the front's state
(`withSearches`): how many items are `you` and `verify`.

Ranger: `work_boards`, `work_items` and `work_item`
(`crates/roamgate-assistant/src/work_tools.rs`) are
read-only, each one call of the agents' `work_list` (`{boards: true}`,
its item filters, `{item}`) that the core's assistant family makes through
`internal.work.tool` with `by: "user"`; the board's refusals (`invalid`,
`not_found`) reach the model, anything else is masked. They run in any
approval mode and over every board, whatever the turn's workspace scope.
`work_list {boards: true}` is `WorkService::boards`: every workspace of
every connection (`WorkDeps::connection_ids`) placed as `bridge.work.place`
places it (`place_board`, nothing written), with `board_counts` (the
board's project and subprojects' live and `you` items).

Notification: an item entering `you` publishes one feed notification (kind
`work`, pane `work:<item id>` so its tag is stable, path
`/#roamgate-work=<id>`, which opens the board on the item), cleared when it
leaves `you` or is removed. The path travels in the Web Push payload too
(`taskPushPayload(task, path)`): the service worker
(`web/public/task-notifications-sw.js`, `?v=3`) keeps a same-origin path
in the notification's data and, on the click, opens it (no open page) or
hands it to the open page, whose `followNotificationPath`
(`web/src/taskNotifications.ts`) sets the hash so `watchWorkHash` opens
the item; a path wins over a pane target.

Done rule: at start, every 10 minutes, and when the deployed build changes
(`server/public/.built-from` next to the server, read every minute; the
checkout's HEAD when there is no build), every live item with a `commit`
link is checked against its project's rule (`git merge-base --is-ancestor
SHA TARGET` in the rule's root, through its connection; a sha the
checkout no longer has falls back to `git log --grep=SUBJECT TARGET` when
the link has a subject), an item whose only links are decisions against
the file on the rule's branch (HEAD for the deployed rule) and, failing
that, the working tree of the rule's root when that branch is checked
out there (`readFile` over the same shell as git); a decision is decided
by its ticked box (`- [x] **Dn**`) or by its heading (`### Dn.`, `## Dn:`)
followed, before the next heading of its level, by a `**Answered ...**` or
`**Decided ...**` line (RFC-0053's form; `decisionDecided`,
`crates/roamgate-work`). A hit moves the item to `done` with a
`deploy` link (`{sha: "decision", branch: "ticked"}`, or `"ticked,
uncommitted"` when a tick came from the working tree only) and a push
saying so; only a `doing` or `open` item moves (`workLandingMakesDone`):
one in `verify` or `you` waits on the user and keeps its state and ask,
the hit only adding its `deploy` link (the card's **landed** chip), once,
never again on later deploys. A commit link rules: decisions count only for an item whose
links are all decisions. `workDoneWhen` (shared/work.ts) says the rule in
a sentence, answered as `done_when` by the tools and shown as **Done
when** in the item's detail.

RPCs `bridge.work.*` (machine-wide; `by: "agent"` with a `summary` says an
agent wrote): `board`, `list {project?, state?, open?, tags?, owner?,
query?, workspace?}`, `project.set {name, roots?, done?, tags?,
coordinator?, parent?}`, `place {connectionId, workspaceId?, paneId?}`, `add {title, project?, state?, tags?, owner?,
links?, text?, images?, source?, created_at?, updated_at?, done_at?,
adopt_thread?, workspace?}`, `update {item,
title?, state?, project?, tags?,
add_tags?, remove_tags?, owner?, links?, add_links?, remove_links?,
source?, created_at?, done_at?, adopt_thread?}`, `done {item, landed?:
{commit?, subject?, root?, pr?, branch?}, done_at?}`, `reopen {item,
state?}`, `remove {item}`, `threads {item, open?}` (the item's review
snapshot, made when `open`), `promote {thread, project?, title?, state?,
tags?, owner?}` (a review thread becomes an item that adopts it, source
`thread <id>`), `adopt {item, thread}`, `owner_target {item}` (the owner's
connection, generation, workspace, pane and task, for the page to open its
chat or its Background tasks sheet), `session_target {session}` (the same
for any session's address: a `chat` link's, whose page shows the pane and
then scrolls to `[data-entry-id]`, `openWorkChat` in `web/src/work.ts`),
`link_target {item, link}`, `check`. Every change is pushed to
every page as `{work: {changed: ["items" | "item" | "projects"], item?,
by, summary?}}`. On the page, a card dragged to another column
(`useWorkDrag`, WorkBoard.tsx: pointer events, a mouse after 6 px, a
finger or pen after a 250 ms hold so the columns still scroll by touch,
Esc lets go) calls `update {item, state}` as the detail's state menu
does; the keys are untouched.

Tools (the review socket's `work` command: `roamgate-review work TOOL
JSON`, the mod's `work_*` tools, deferred): `work_list`, `work_add`
(answers the item, `review`, `thread` (the description's) and
`adopted_thread`, and `updated`/`changed`/`ignored` when the source named
an existing item), `work_update`, `work_done`, `work_reopen`,
`work_adopt`, `work_comment_edit {comment, text}` and `work_comment_delete
{comment}` (an agent's own comments on an item, by their ids, from any
connection; `review_edit` works on the same ids when the item's review is
on the agent's connection), `work_project`, with the RPCs' parameters
checked against their schemas (`crates/roamgate-work, contract/tools/catalog.json`; `help` lists
them). Answers are JSON after a line saying what in them other people
wrote. The caller is named in what the user is told ("Claude in roamgate
added ..."). The mod's descriptions do not name the client (the session
that reads them has the tools); the client's `work help` does. The mod
registers its tools at `session.start`, so a Claude session started
before the mod had the `work_*` tools keeps its older mod until it
restarts (installed plugins are not hot-reloaded), and a subagent loads
the deferred ones through ToolSearch. The mod's `mod_tools` hello says `work: 1` when it
has them (`ClaudeModHub.hasWorkTools`); the review service's delivered
prompts for a work item name the tools to such a session and the
client's command (`roamgate-review work work_list '{"item": ...}'`) to
any other (`howTo`, `agentWorkTools`). The client's `list --all` lists
every review of the connection, not only the checkout's, and `summary`
without text reads the overall comment.

### Mirroring a board to GitHub issues

A project's board can be mirrored to the issues of one private GitHub
repository, so a few collaborators can read its items and comment on them
with standard tools (`crates/roamgate-work/src/mirror.rs`, its `gh.rs` and
`render.rs`, `web/src/components/WorkMirrorDialog.tsx`, the board head's
mirror button on a project). The board stays the source: an issue's title,
body and labels are rewritten from the item at the next run, and only
comments come back. It posts with the user's own `gh` account.

- **Settings.** Per project, in `<work>/mirror.json` (version 1):
  `enabled` (off by default) and `repo` (`owner/name`), then what the runs
  did: `lastSyncAt`, `error`, `stoppedAt`, `retryAfter`, the comments'
  `since`, the item-to-issue map (`issues`: number, URL, a digest of what
  was last written), the threads on GitHub, the GitHub comments it posted
  (`posted`) and those it brought in (`incoming`), and the labels known.
  `bridge.work.mirror.get`, `.set` and `.sync` read and change them, only
  where the board runs. `.set` is the user's page alone: a call with `by:
  agent` is refused, and no agent tool names the mirror. Another repository
  drops the old one's map.
- **Only that repository.** Every `gh` call is `gh api --hostname
  github.com --method M <path>` with a body on stdin; the path is checked
  to be `repos/<repo>` or under it (no `..`, no `//`, no slash in the
  query) before `gh` runs, and anything else is refused. The repository
  comes from the settings alone, whatever an item or project says; one
  that is not `owner/name` is refused when set and stops a run.
- **Private, checked.** Before every run and before every write, `gh api
  repos/<repo>` must answer the same `full_name` with `private: true`.
  When it does not, or the check fails (GitHub's rate limit aside), the
  mirror stops: it is turned off (`stoppedAt`, `error`), nothing more is
  written, and a For you item (source `github-mirror:<project>`, on the
  Roamgate project's board, never on the mirrored one) asks the user to
  check the repository and turn the mirror back on. The user's turning it
  off during a run stops the run's writes too.
- **Issues.** One per live item of the project and its subprojects (a
  done item never mirrored stays out unless it is tagged `reference`, then
  made as a closed issue, closed as completed; items the mirror raised
  itself stay out): its title; a body that starts "Mirrored from Roamgate: comment
  below, edits here are replaced.", then the ask and answers of a For you
  or Verify item, the description, and the links (a `part` link reads
  "Part of #N", an `item` link "Needs #N", naming the other item's issue). Labels: the state's (`for-you`, `doing`, `verify`, `open`;
  none when done) and the tags (workspace tags left out), made when
  missing. Done: closed; reopened: open. An item removed from the board:
  its issue closed as not planned. Written only when its digest changed.
- **Threads out.** A thread on a part of the description (a question)
  becomes one issue comment: `**Question** \`thread-<8>\``, the part
  quoted, the question, its ask and options; once resolved, it is
  rewritten with the answer (the user's last word, else the last
  comment). A question already resolved when first mirrored is posted once
  with its answer. Each later comment of a mirrored thread (a question's,
  or one a collaborator began) goes as a comment of its own, `_Re
  \`thread-<8>\`[, to <login>]:_`; the user's words as written, an agent's
  starting "(agent)".
- **Comments in.** Each run reads `repos/<repo>/issues/comments` since the
  newest one read. A comment the mirror posted, or on an issue it does not
  map, is skipped. A collaborator's comment on an item's issue that names
  or quotes a mirrored thread's tag becomes an answer in that thread;
  otherwise a new thread on the item. Either is signed `github:<login>`
  (with a link to it on GitHub), which the review service counts as a
  person's, as the user's (`roamgate_review::model::is_person`): it
  reaches the item's owner (or the project's coordinator) as the user's
  comments do, and the owner's answer goes back at the next run. A comment
  edited on GitHub is edited on the item.
- **What stays out.** Every posted text goes through the board's
  redaction (`crates/roamgate-work/src/redact.rs`): secrets (roamgate-base's
  patterns), session addresses and pane ids (`an agent session`), agent,
  task and session ids, local paths (relative to one of the project's
  roots, else the file's name), pasted screenshots (a placeholder; an
  `https` image stays), and the links that only mean something in Roamgate
  (reviews, efforts, chats, deploys).
- **Runs.** By hand (Sync now), when the mirror is turned on, a minute
  after a change of one of the project's items or threads (one run for the
  changes of that minute), and every three minutes for new comments, one
  run at a time. Writes after the first 20 of a run are a second apart;
  GitHub's rate limit pauses the runs for ten minutes (`retryAfter`)
  without stopping the mirror.

### Importing a design repository

`bridge.work.import_docs {dir, project, rfcs?, tracking?, prefix?,
dry_run?, states?, wait_on_rfc?, rfc_items?, features?, step_texts?}`
(`crates/roamgate-work/src/import.rs`) moves a design repository's
documents onto a project's board once, through the board's own service, as
the project's coordinator when it has one (the items are its, and nothing
is told to it):

- each RFC (`rfcs/NNNN-*.md`, not `0000-template.md`) becomes an item,
  `RFC-NNNN: <title>`, tagged `rfc`, `rfc-NNNN` and the project's tags its
  title names, its description the RFC's text, its source its path. Its
  `Status:` line's first word settles it (accepted, implemented,
  superseded, rejected, withdrawn: done); otherwise it is For you when
  decisions wait (with an ask naming them), else open. Each open decision,
  `- [ ] **Dn. ...**` or a `### Dn. ...` section without an `> **Answered`
  line, becomes a thread on its part (its words as they read, the review's
  `read_words`), asking its question and options; an answered one stays in
  the text as written, and a thread on its part comes in resolved, its
  question and answer as the text has them. A decision the RFC states as
  taken (`**Dn. ...**` opening a paragraph, or `- **Dn:** ...`) is an
  answered one too, unless a box or section of the same id asks it. The RFC's item gets an item
  link to each item that points to its file (a decision or file link): the
  work it waits for. The items `wait_on_rfc` names for an RFC (`{rfc path:
  [item, ...]}`) asked its questions themselves: each waits for the RFC's
  item instead (an item link to it, its ask dropped, out of For you or
  Verify into open), and the RFC's item never links back to an item that
  waits for it. An item `rfc_items` names for an RFC (`{rfc path: item}`)
  already is that RFC under another name: it becomes the RFC's item
  (`adopt`), taking its title, tags, source, description and, with open
  decisions, the ask naming them.
- each tracking file (`<prefix>*.md` at the top, `<project>-` by default)
  moves into its feature's item: the item linking the file or made from
  it, else the only item of its worktree (`<dir>/<stem>`: a branch, commit
  or file link there, its `ws:<stem>` tag, or the file as its source). With
  none or several, a new item is the feature (titled by the file's
  heading), and each of the others, its steps, gets a `part` link to it
  (not one the feature needs: never a loop). A
  feature item's description before the move follows the file's text.
  `features` (`{file: item}`) names the feature item where the board's
  links do not; it then gets a file link to the file, so a second run finds
  it by itself.
- each existing step of an imported feature or RFC (an item `part` of the
  feature, one its tracking file names by id, one an RFC's item needs)
  gets the parts of those design files about it after its own text, each
  under `## From <file> § <heading>`, below a marker comment a second run
  replaces rather than stacks: the decisions its decision links name, the
  decision or section its review threads (on a review of a design file)
  are on, the sections its file links' labels name, and for the code words
  of its title (a word the file writes as code, `h264parse`) the headings
  naming one, the decisions and the table rows mentioning one. The reply's
  `steps` lists what each got and from where (`none`: nothing found), and
  the lines of those parts saying not now or superseded.
  `step_texts: false` leaves the steps alone.
- `states` (`{file: open | done}`, by the RFC's path or the tracking
  file's name) sets the state of an item the import makes, on a second run
  too; items that were there before keep theirs. An item added done keeps
  its description (written after it is added).

A second run finds every item again (by source, by the file, by the
words a thread is on) and adds nothing; `dry_run` answers the plan and
writes nothing. The files themselves are left as they are.

## Conversation mode

A Claude session can be driven by a long-lived headless `claude -p
--resume <id>` (stream-json both ways, partial messages, replayed user
messages, permissions over stdio, `--prompt-suggestions true`) instead of
the TUI in its pane. Claude Code sends a `prompt_suggestion` after a turn
only when the user's own setting allows it (`promptSuggestionEnabled`, or
`CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION`); the bridge keeps the last one while
nothing runs and drops it when a turn starts (`next_prompt` in the state and
events), and the browser only ever puts it in the box. The pane's
holder (below) runs that process as its own child, on the pane's host, so an
SSH link that drops, a runtime that is replaced or a Roamgate restart does
not end it; only closing the pane does. The holder appends each line the
child prints to a log on its host
(`~/.cache/roamgate/headless/<holder id>/out.jsonl`, one directory per
holder so two panes on one session never share a log, framed by start and
exit lines with the child's pid and exit status, and noting each line
written to its stdin, or dropped when its stdin was closed already) and
sends it over the review socket (`hold_output`) from the byte
offset the bridge asks for; the bridge takes a chunk only when it starts
where the last one ended, so each line is read once. A chunk holds whole
lines, or a piece of a line longer than a chunk (a tool result with
screenshots), cut between characters; the bridge puts the pieces back
together, so no line is too long to send. The review socket takes up to
1 MiB from an agent and 64 MiB for `hold_output`. The bridge's commands
(`start`, `input`, `end`, `kill`) ride the `hold` long poll's answers,
numbered: the holder applies each once, in order, and reports the last one
applied with every poll; unconfirmed ones are sent again. A user message the child never got (the
holder dropped it, or it was still unconfirmed when the child exited) goes
back to the front of the queue for the next child instead of counting as a
turn cut short. Like the terminal's claude, the child is never closed for
being idle: it runs until the session is handed back, the user stops it,
or the pane closes. The child's environment is the
pane's minus outer Claude Code and Herdr variables, plus
`ROAMGATE_HEADLESS=1`, so the user's hooks run and Roamgate's own
permission hooks step aside. The pane id and Herdr socket stay available
as `ROAMGATE_PANE_ID` and `ROAMGATE_HERDR_SOCKET_PATH`, which Herdr's hook
does not read: the review client reports them, so comments in a review
the agent opens reach its pane, as conversation messages. `ANTHROPIC_API_KEY` is kept only as Claude
Code's TUI would: `claude -p` uses the key without asking, while the TUI
asks once and files the answer in `customApiKeyResponses` of its global
config (`~/.claude.json`, or in `$CLAUDE_CONFIG_DIR`), by the key's last 20
characters. The holder reads that answer on the pane's host and reports
only its state with each poll (`api_key`: none, approved, rejected, new);
the key never leaves the host. With no answer, the bridge holds the start,
the chat asks (`agent_chat.api_key_question`, answered with
`agent_chat.api_key.answer`) while messages queue, and the next `start`
command carries the answer: the holder adds it to that list under Claude
Code's own lock (`<config>.lock`), rewriting the config atomically and
leaving the rest of it as it was, then keeps or drops the key. An answer
given in a terminal meanwhile shows in the holder's next poll and settles
the question. `ANTHROPIC_AUTH_TOKEN` is kept: Claude Code uses it without
asking in both modes. A session's agent profile (crates/roamgate-connections/src/agent_profiles,
[Agent profiles](DEPLOYMENT.md#agent-profiles)) changes the `start`
command: its program replaces `claude`, its variables join `set` and its
removals come as `unset`, applied after the API key policy (a profile with
its own token never sends the pane's key). Secret values are read from
their files on the bridge's machine at each start and travel only in that
command (kept, like any unconfirmed command, in the lease file, mode 0600,
until the holder confirms it). The hand-back's `resume` answer carries the
same program and environment (`env`, `unset`, `agent`). What is typed
into a bare shell for a profile is `roamgate-hold --launch <token>`: the
holder posts `launch` with its pane, gets the argv and environment the
bridge registered for that pane (one use, two minutes) and execs it, with
`--session-id` instead of `--resume` for a Claude session with no
transcript yet. It stays in the
pane's foreground process group (the holder turns off the terminal's signal
keys), so Herdr's process listing for the pane includes it; a small guard
process beside it kills it should the holder die without ending it (killed
outright, crashed); Roamgate's own
checks do not count a stream-json claude as a TUI, and the bridge still
lays the session's agent over Herdr's answers (below).

The TUI and the headless process never run on one session together. A lease
per pane (`conversation-leases.json` in the data directory) says who writes:
`terminal` (no entry), `to_conversation`, `conversation`, `to_terminal`.
Taking over needs an idle Claude with an empty prompt box (and vim insert
mode, if any), idle by its Claude mod's exact status when one runs, else by
Herdr's; both are checked again a moment later, just before `/exit` is
typed, so a paste or a turn starting then refuses instead. An `/exit` the
TUI takes as a message anyway (its transcript has it as a user message, or
the mod sees a turn start) refuses at once and leaves nothing pending; an
`/exit` with no effect by the deadline is watched a while longer, during
which a new switch is refused unless the user cancels it
(`agent_chat.handover.cancel`) or the exit turns out swallowed. Once it
exits, it waits for Claude's pid to end and the shell
to be in the foreground, then types `roamgate-hold <id>` into the pane (on a
local connection with the holder's and the socket's full paths, so the
pane's `$HOME` does not matter). The holder (installed beside
`roamgate-review`) keeps the pane, long-polls the review socket (`hold`),
and, told to resume, ends its child (stdin closed, then waited for) before
it `exec`s `claude --resume` with the flags the TUI ran with (model,
permission mode, directories, MCP configs): one process sequences both
writers. Handing back needs no running turn (a message the CLI
queued as a turn of its own counts as one) and an empty queue; Enter alone
in the holder asks for it (`handback`), other text does not. When the bridge
cannot answer for the pane, the holder resumes only if its own child has
ended and no headless process on the session shows up on the host; while
its child runs, a second Enter within ten seconds ends it (stdin closed,
killed after five seconds) first, since a child waiting on a permission
never goes idle. Any failed check refuses and leaves the
session with its current writer; a TUI that exited when the holder could not
start, or after the exit deadline, gets `claude --resume` typed into the
shell it left. A runtime tells a polling holder to resume only for a pane
it knows: a lease it holds, or one it dropped in the last ten minutes (the
holder missed that reply). Any other holder (another Roamgate bound to the
same host socket, say) is held, so a bridge with other leases never ends
another's process.

A hand-back can also stop the conversation as a job of the pane's shell
(the chat's Ctrl+Z: `agent_chat.handover` with `suspend` and the
conversation's title). It takes the usual checks, and a holder that said
with its polls that it can stop (`job_control`: it is its own process group
in the terminal's foreground, under a shell with job control; never on
Windows, never an older holder); the headless process ends as for a
hand-back, Herdr's agent is released, the lease goes, and the holder's
answer is `suspend` with the session's id, directory, flags and title. The
holder ends its child, restores the terminal, says what stopped, and stops
itself with SIGTSTP: the shell reports a stopped job and prints its prompt,
and no Claude runs. The bridge keeps only what the browsers are shown
(`conversation-suspended.json` beside the lease file: pane, session,
title, the holder's pid and the session id its job's command line names),
laid over Herdr's panes as `suspended_conversation`, dropped once the pane
closes or the holder's pid is gone (`kill %1`). The holder keeps the rest
itself. `fg` continues it (a `bg` stops it again: it only holds the pane
from the foreground), and it runs itself again with that state (`--fg`):
a new log, then a `fg` request with the session's id, directory, flags and
its poll status. The bridge takes the session back into conversation mode
only if nothing else writes it (no lease, no other writer in Herdr's panes
or on the host, no headless process on it), sets the lease, reads the new
holder's channel and starts a process resuming the same session; refused,
the holder says why and stops again, so `fg` can retry. Since the stopped
job is an ordinary one, the shell's own jobs keep their order: plain `fg`
takes the shell's current job, which is the conversation only when it was
stopped last. The page's fg (`agent_chat.fg`: the terminal's banner, the
toolbar's switch) types `fg '%?<session id>'` (by pid in fish) into the
pane, and only while its shell is at the prompt, so it never takes another
job.

The headless process runs with the flags the TUI ran with too, and a
session with no transcript yet (a claude started and taken before its first
message) is started with `--session-id <id>` instead of `--resume`, by the
holder and by the claude it becomes. That claude, and the one typed into a
bare shell, run with `ROAMGATE_CLAUDE_START=terminal`.
With `claude_start_mode` set to `conversation`, the `SessionStart` hook
`roamgate-review claude-start` (added to the host's Claude settings by the
bridge) posts `claude_start` with the pane and session of a claude started
or resumed by hand; the runtime then tries the same takeover, again while
Claude is still starting (two minutes) or busy with a prompt it was given
(thirty minutes), and gives up on anything else (a draft, another session,
another writer). A pane whose lease went in the last minute is not taken.

A headless process starts only while the lease says `conversation`, a holder
that holds the session polls from the pane, no claude runs in the pane, no
earlier headless process runs on the session, and no other writer does:
neither a pane Herdr maps to the session nor an interactive
`claude --resume <id>` on the host. A pane where claude runs again (the
holder resumed it while Roamgate was away) gives the session back to the
terminal. So does a pane whose holder is gone and that Herdr restored
with claude or another program running, once no headless process runs on
the session; messages sent meanwhile wait aside, never typed into the
terminal, until the user switches the session to conversation mode again
(the usual handover), and the new process sends them. A pane whose holder
is gone and left it at its bare shell (the host restarted) keeps its
lease instead: the conversation stays in conversation mode, stopped
(`holder_gone_at` and `asleep_at` on the lease, its saved `holder`
dropped), with its session, agent and folder, and what was queued stays on
the lease. The next start the user asks for (a message, from the chat or
another agent, Recover, or `/resume` of the session) types the holder into
that shell again and goes on; showing the terminal resumes the agent at the
shell instead. A conversation that never started (none of its sessions has
a transcript on the pane's host), stopped at its shell for a day with
nothing queued, is given up: its lease is dropped and Herdr's agent report
on the pane released, so the pane is its shell's again. A conversation the restart cut mid-turn is sent the usage
limit resume's message by itself, which starts it the same way (see
[Usage limit resume](#usage-limit-resume), After a restart). A runtime reading its sessions again leaves such a lease
alone. All this is checked when a runtime reads its sessions again, when a
start finds no holder, when the terminal takes it back, on each sweep, and
every thirty seconds for a holder that stopped polling: the turn its process
showed (a question waiting, say) ended with it. Nothing else takes the
session over by itself. A pane that
closes takes its lease and process with it; leases are also swept when a
tab or workspace closes and when the event subscription comes back. In a
held pane Herdr sees the holder and, at most,
its child as a claude it detects itself: always `idle` (its fallback, since
the holder's screen matches no rule), sometimes without the session, which
it also drops for a few seconds while the pane changes hands. Roamgate's own
`pane.report_agent` reports do not override that detection. So the bridge
lays the session's agent (status from the stream, source
`roamgate:headless`) over `pane.list`, `pane.get`, `agent.list` and
`agent.get` for a held pane, and tools that ask Herdr directly rather than
the bridge see Herdr's view, not the conversation's state.

A runtime that goes away (an SSH drop, a Herdr reconnect, a restart) stops
reading its holders' children and leaves them running, keeps the leases,
stores in them the queued messages, how far each holder's log was read and
its unconfirmed commands (the offset is also saved about once a second
while reading, and unconfirmed commands as soon as they are added), and
changes nothing more: a handover still running there
stops, and its holders poll the next runtime. That runtime turns a cut
`to_terminal` back into `conversation`, drops a cut `to_conversation`, and,
once it is up (or when a holder that was slow to come back first polls),
reads on from where the runtime before had handled its latest child's lines:
saved with that position on the lease (about once a second, and when the
runtime goes) is the state those lines left (the turn, its tools and tasks,
the reply so far, the prompts not answered, the stream parser's place), so
only the lines after it are read, and they are live. Without such a save
(another child since, another holder, a log shorter than the position, a
state too large to keep) it reads the log again from the latest child's
start: the lines the runtime before had read rebuild the turn's state
without reaching the browsers again. At most eight conversations are read
again at once. Either way, nothing acts on the
session (a hand-back, the queue) before every line that was in the log at
that point is handled; then the permission prompts and questions still open
are asked again, once, and the rest is live. A note of a write this runtime
did not make (a message an earlier one sent, an answer it gave) marks the
turn as running or withdraws the prompt asked again. A read that times out
retries on the holder's next poll; reading a long log only times out when
it stalls. A child that ended while nobody read is read to
its end; only one that died in the middle of a turn (or a holder that no
longer runs one) marks the turn as cut short. Then the carried queue is
sent. A holder that runs but whose child cannot be read (its log does not
come through) marks the session lost (`lost` in the state and events): the
chat says so, with Recover (`agent_chat.recover`), instead of an idle chat
whose queue never goes. Recover asks the holder to end its child, reads the
log on from its end, and resumes the session in a new child with the queue;
a holder that is gone hands the session to the terminal, or keeps it
stopped and types the holder again, as above. With several local connections, a
holder is served only by the connection whose Herdr socket it names.

Browsers call connection-scoped `agent_chat.*` methods (`state`,
`subscribe`, `unsubscribe`, `send`, `voice`, `interrupt`, `rewind`,
`rewind.check`, `queue.edit`, `queue.remove`, `handover`, `shell`,
`shell.stop`, `interrupted.dismiss`, `recover`) and receive `agent_chat.<type>` events for the
panes they subscribed to (`shared/agentChat.ts`). Text deltas are coalesced
to about a frame and keyed by API message id and block index, which history
entries carry as `message_id` and `block_index`. Messages typed during a
turn wait in the bridge's queue; speech interrupts a turn that is only
writing text, steers one that runs a tool, and "stop" interrupts.
Permissions and questions use the review prompts, marked as having no
terminal to fall back on; unanswered, they are denied. A message sent twice
with one id is taken once.

`shell` runs a `!` line (`shared/bashMode.ts`) as Claude Code's bash mode
does, as the user's own command: `conversation/shell.ts` starts the user's
login shell (`-l -c`) in the lease's cwd, locally or over SSH in the
interactive lane, under a POSIX wrapper that ends the command's job when
its stdin closes (Stop, or a dropped connection). `shell` events stream its
output (each stream kept to a bound) and end state, and `shells` in the
state lists those Claude has not read. The next message written to the
child starts with them, in Claude Code's format: a `<bash-input>` text
block, then `<bash-stdout>`/`<bash-stderr>` (HTML-escaped, each cut at
30,000 characters with `... [N lines truncated] ...`), so running one
starts no turn. The history projection shows these blocks, and the
terminal's own bash-mode records, as command entries (`shell`), not as the
user's words.

`rewind` asks the running headless child itself, between turns, over its
control protocol: `rewind_files` (a dry run first, then for real) restores
the code from Claude Code's file checkpoints, which the child keeps
(`CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING`, off by default in print mode;
a child started without it is ended and another started before the code is
restored, only when there is code to restore), and `rewind_conversation` cuts the conversation before the
message, with the latest user message the browser shows as
`last_seen_user_message_uuid`, so a later turn it has not shown is never
cut. Claude Code records the cut at once (a `last-prompt` record marked
`rewound`, naming the message cut): the next message hangs from before it,
a later `--resume`, in a new child or the terminal, goes on from there, and
the history projection drops the cut message and all that came of it. The
history shows only the current branch: the user's own messages among what
was cut stay as one `injected` notice of kind `rewound` where they were,
with their texts in `rewound` (`crates/roamgate-agents/src/rewind.rs`
`keptRecords`), and a cut prompt still answers its queue dequeue, so no
message of the abandoned branch shows as queued (a rewind record also
empties the projection's queue: Claude Code rewinds with nothing queued).
The session emits `agent_chat.rewound` on success: every browser drops
the live turn it streamed and the messages it still showed on their way
out of the queue. Live items otherwise wait for the transcript from the
end of their own turn, whatever turns follow. The
child, lease and holder stay. A rewind is refused while a turn runs (unless
the browser asked to interrupt it first), while a prompt waits or messages
are queued; while it runs, what is sent waits in the queue and no hand-back
starts.

`/model` also goes over the child's control protocol, never as a turn.
`agent_chat.models` asks the running child `list_models` (Claude Code's own
picker rows: aliases, the default, a gateway's custom slots, with the model
id each stands for) briefly, and adds the models the session's profile
offers that no row covers (`profileModels`: a gateway's `/v1/models`, else
Claude's aliases); nothing is started for it. An agent that names its own
models (maki's `provider/model` configuration option) is started to be
asked, and offers only its own: the profile's are never offered to it, as
it cannot run them, and a list it does not give is an error the picker
shows. An ACP agent knows no session until its `session/new` or
`session/load` is answered (a long session takes a while to load), so a
control request asked before (a model's switch or list, a subagent's
message) waits in the codec and goes once the session is open; an ACP
refusal says its `data` too (maki's "Invalid params: model must be in
'provider/model' format"). `agent_chat.model` (and a
`/model <name>` sent as a message) starts the child if none runs and sends
`set_model`, which applies from the next turn and answers the model id it
runs then, or Claude Code's refusal. A switch writes nothing to the
transcript, and `--resume` takes the model the session last answered with,
so the choice is kept in `session-profiles.json` (`model`, with when and
the id it resolved to) and every start passes it as `--model` until the
transcript shows an answer with it (`chosenModelAnswered`, read when the
profile chip refreshes); a `--model` in the lease's `terminal_args` is
dropped. The outcome is `model_notice` in the state, said after the chat's
last entry until the next message, a dismiss, or a profile restart.

The account chain's model steps (`model:<family>` in `profiles.chain`)
use the same switch. The agent profiles family lists a step for a live
Claude conversation whose launch profile sets `ANTHROPIC_BASE_URL` and
whose endpoint's model list (the model discovery's, cached an hour) has a
`gpt-<version>-<family>`; the newest one is the step's model. The step is
a chain member with agent `claude` read as your own Codex sign-in's usage,
so the walk, lines, limit moves and returns treat it as an account. A move
onto it calls `internal.conversation.set_model` with that model (the
choice lands in `session-profiles.json` as a /model one would) and records
the step and the replaced choice in `accounts/model-steps.json`; a move
off it sets the replaced choice back (`default` when there was none) and,
when it goes to an account of another sign-in, continues as a regular
move. A session counts as on the step while its chosen model is still the
step's; a /model of the user's drops the entry. A usage-limit move onto a
step sends `continue` at once, and is logged and noticed as any chain move.

`agent_profile.get` also answers `model`, the model the pane's session runs
now (`runningModel`), the surest source first: the model conversation
mode's running process last named (its `init`, a `set_model` answer, or an
answer's `message.model`, so a fallback shows) or a terminal's Claude
mod reported (its status line's), a choice not answered with
yet, the transcript's last answer, the profile's `ANTHROPIC_MODEL`. For a
pane of another agent it is the model its transcript last names
(`latestTranscriptModel`: a Pi `model_change` or answer, a Codex
`turn_context`). The profile chip (a Claude chat's header, a terminal's
toolbar) and another agent's model chip show it short (`shortModelName`:
"Opus 5.5"), their titles the mod's
context and plan usage too, refreshed with the profile chip and at once on
a `model_notice`.

`/mcp` goes over the same control protocol, behind `capabilities.mcp`
(`crates/roamgate-claude/src/conversation/mcp.rs`), and starts the child if
none runs, since only it knows its servers; looking at them counts as
activity for the idle stop, so a sign-in under way is not cut short.
`agent_chat.mcp` asks `mcp_status`, and the row carries the server's name,
state, scope, transport, tools and the actions it allows, with only its
host or command name: never its arguments, environment or headers.
`agent_chat.mcp.action` sends `mcp_reconnect`, `mcp_toggle` (Claude Code
keeps a disabled server in its own per-project settings, so the terminal
sees it too) or `mcp_authenticate`, which answers the page to open. An
OAuth server's page redirects to a port on the child's machine, and Claude
Code connects the server itself when a browser reaches that port. Where a
browser cannot (a phone, a remote host), the address it lands on comes back
as `finish-sign-in`, sent as `mcp_oauth_callback_url` and then
`mcp_reconnect`, which Claude Code needs after a callback it did not
receive itself. A claude.ai connector is connected on claude.ai, and
`mcp_reconnect` once that is done. The sheet reads the list again after
each action, and by itself while a server connects or a sign-in is under
way, for at most five minutes after the last action.

What the code of a rewind comes to is read from the transcript
(`crates/roamgate-conversation`): the files edited after the
message with Claude's file tools (Edit, Write, MultiEdit, NotebookEdit),
and whether Claude Code took a checkpoint for it (a `file-history-snapshot`
record naming it). Commands' side effects are not known. `rewind.check`
answers from that alone, for any Claude pane, so the browser can turn the
code choices off before the user picks: `none` when nothing was edited,
`no_checkpoint` (with the files) when edits predate checkpoints. A rewind
asked with the code anyway, together with the dry run, cuts the
conversation alone and answers `code: "none"` when nothing was edited, and
is refused with `no_checkpoint` (nothing rewound) when edits have no
checkpoint; the browser then offers to rewind the conversation only.

In the browser, the mode decides the view, never the other way round: one
view per mode. A Claude pane in terminal mode shows its terminal only, and
in conversation mode its chat only (from `to_conversation` on, and the
terminal again from `to_terminal`); the last mode seen is kept per pane and
shown until the bridge answers. Only the user moves a session:
**Switch to conversation mode** (the terminal's toolbar, the History
inspector, the pane's shortcut, or a phone's Chat) asks for `handover` to
conversation mode at once when Claude is not busy, and otherwise waits for
the turn to end, then for background work the bridge reports
(`waiting: "background_tasks"`, asked again 5 s later, then each time twice
as late, up to a minute), until cancelled; **Open in terminal** in the
chat's header (on a phone, **Terminal** in More options) asks for it back.
A refusal is shown on the terminal or, as text until put away, in the
chat's header, which has no mode label while conversation mode simply holds
the session. A takeover refused for another writer in a pane of the same
Herdr carries `writer`: the pane, its workspace and tab (ids, and names as
the sidebar gives them), the agent's name, and its status (`idle` when
Herdr says idle or done, else `working`, `blocked` or `unknown`). The
terminal's strip names that pane as the sidebar does (the browser's own
names first, then the bridge's, plus the connection when it is not local),
offers to show it, and for an idle one asks `handover` again with
`quit_writer: <pane>`. Only when the other writer found is that pane and
idle, and once this pane passed its own checks, the bridge exits that
Claude as a takeover would (idle, nothing typed, no background work, the
same session; `/exit`, its shell back in the foreground), leaves its pane
and shell, never types a resume there should it exit late, and checks this
pane again from the start. A pane Herdr still maps to the session with no
agent and its shell at its prompt is not a writer. The bridge refuses a
request marked `auto` (an older page
following its view). Agents without conversation mode, and a Claude where
the bridge has none (an older bridge, a Windows host), keep the view chosen
for the pane, the chat over the terminal included. Keys typed in a
browser's terminal are refused while a handover runs, as pane input is.
While conversation mode
holds the session, the browser neither types into nor reads the pane's
terminal. The streamed blocks render after the transcript's entries and
leave once an entry with the same message id and block index (tools: tool
use id; user messages: uuid) arrives.

`agent_history.subscribe` pushes `agent_history.changed` when a pane's
session file changes, for every agent kind; the browser then fetches its
delta with `agent_history.get`, and polls every 30 seconds in case a push
is lost (every 4 seconds from a bridge that cannot push). Local files are
watched; an SSH connection runs one stat loop for all its watched files.

Conversation mode's core (`crates/roamgate-conversation`: session, service,
handover, holder, continuity) is the same for every agent; it reaches the
agent only through its drivers: Claude Code's in
`crates/roamgate-claude/src/conversation`, the Antigravity CLI's (`agy`) in
`crates/roamgate-agy`, maki's in `crates/roamgate-maki`, Codex's in
`crates/roamgate-codex`; the server composes them, Claude's first. Codex
speaks its own app server protocol (`codex app-server`, JSON-RPC on
stdio, its v2 API): `initialize`, then `thread/resume` of the pane's
thread (else `thread/start`, which names a new one), a `turn/start` per
message (`turn/steer` while a turn runs, `turn/interrupt` for Stop),
items streamed (`item/started`, deltas, `item/completed`: agent messages
as text blocks, commands as `Bash`, file changes as `apply_patch` with the
patch Codex's own tool reads, MCP calls as `mcp__<server>__<tool>`, the
turn's plan as `update_plan`), approvals and questions as requests to the
client (`item/commandExecution/requestApproval`,
`item/fileChange/requestApproval`, `item/permissions/requestApproval`,
`item/tool/requestUserInput`; "always" is Codex's own: the execpolicy
amendment it proposes, else acceptance for the session), and the turn's
last message as its result. The app server takes a turn's model, effort,
approval policy and sandbox with the `turn/start` that runs it, so
`/model`, `/effort` and `/mode` keep their change for the next turn,
answered by `model/list` (which tells whether the model or effort
exists); `/compact` is `thread/compact/start`. The TUI's kept flags
(`-m`, `-s`, `-a`, `-c`, `--enable`, `--search`...) become the app
server's `-c` overrides; Roamgate's tools reach Codex as a configuration
override of its thread (`mcp_servers.roamgate`), its config.toml
untouched. AGY and maki speak ACP (`agy acp --stdio`,
`maki acp`) through one codec (`roamgate_conversation::acp`) and an
`AcpFlavor` each: AGY switches models with `session/set_model` and has a
reviewed `auto` mode; maki lists and switches them through its `model`
configuration option (`session/set_config_option`) and says a tool call's
input in the `tool_call_update`s after it, so the chat is told the tool
again with it and maki's permission request (which names the call by id)
shows that tool and input. The
protocol driver says what the holder runs (`startCommand`), turns each line
of the process into normalized events and encodes messages, interrupts,
prompt answers and the agent's own requests (`createCodec`, its state saved
with the lease; a codec may write a handshake when a new process starts and
answer what it reads, as ACP's `initialize` then `session/load` (when the
agent can; `session/resume` otherwise) or `session/new`: AGY writes an
opened conversation back as session updates, before its answer to
`session/load`, and those are left out of the chat), says what the holder notes of a written line (`inputKind`)
and reads a dropped message back (`parseWrittenMessage`), names a new
native session (a session id Roamgate picks, or `new` until the agent names
it), may rewind, and may answer slash commands itself (AGY's /usage,
/context, /mode; maki's /mode; Codex's /mode, /effort, /compact). The terminal driver recognizes the TUI, keeps its flags,
reads its screen before an exit (`readiness`, the exit dialog, background
work), exits it and resumes it (`resumeArgv`: `claude --resume`, `agy
--conversation`, `maki -s`, `codex resume`), and probes the host for the headless process and for
other interactive writers (`agy acp`'s, `maki acp`'s and `codex
app-server`'s command lines name
no session: the holder, which ends its child before it becomes the TUI,
keeps them to one writer). Where Herdr names no session for a
TUI (maki, which Herdr recognizes from its screen), the terminal driver's
`session_probe` reads it on the pane's host: a running maki holds its live
session's file open (the TUI `<state>/maki/sessions/<id>.jsonl` once the
session has a message, `maki acp` `<state>/maki/sessions/locks/<id>`), so
its process's open files (`/proc/<pid>/fd`, else `lsof -p`) name it. A
Codex TUI resumed with `codex resume` runs Codex's SessionStart hook (what
tells Herdr its session) only at its first message, so until then the
rollout it holds open (the first it opened: its subagents' come after)
names its session the same way. A TUI Herdr sees blocked on a prompt
of its own that answering changes nothing (`dismissable_prompt`: Codex's
"Update available", skipped with Esc for this time only) is answered
before the exit, and the takeover goes on once its prompt box is back;
still blocked, it is refused saying what to answer there. A lease without `agent` is Claude's. `agent_chat` state carries
the lease's `agent` and its `capabilities` (steer, questions, "always",
rewind, prompt suggestions, `!` lines, background tasks, images inline or
by path, slash commands); the browser gates conversation mode on
`isConversationAgent` and hides what the capabilities leave out, reading a
state without them (an older bridge) as Claude's. The holder's resume reply
carries the TUI's whole `argv`, and `args` (Claude's arguments alone) for a
holder from before drivers, which always runs `claude`.

### Work sessions across agents

A conversation-mode conversation is a work session
(`crates/roamgate-conversation/src/continuity`), named on its lease
(`work_session_id`) from its first event and kept apart from each agent's
native session ids, in `<data>/conversation-continuity/`: `<id>.json` (the
session: each agent's native sessions with the last event each has seen,
the last checkpoint, the switch in progress), rewritten at each step of a
switch, and `<id>.events.jsonl`, its numbered events appended as they come:
the user's messages once the agent has them (with their images), each
turn's answer, each tool call once it ended (a summary of its input and
result), the switches, and the tool calls a switch cut off. A conversation
older than its work session gets, at its first switch while its first agent
still runs it, its earlier messages read from that agent's transcript (the
chat's readable messages, dated before the work session and not among its
events, the latest 200) as one `prior_history` event, older than the others
whatever its number. A work session no lease names is deleted when the
service starts.

`agent_chat.switch_agent` moves the conversation to another agent, one
writer at a time, each step saved before the next (the lease says it in
`handoff_phase` meanwhile, and a hand-back to the terminal waits): the
outgoing agent's turn is interrupted, its queue kept, its process stopped
(`quiescing`); its native session is marked as having seen every event, or
as not to be resumed when its turn would not end, and the `!` lines'
state is recorded (`checkpointed`). The outgoing agent's whole transcript
is read, as its ATIF trajectory (user and assistant messages, tool calls
with their results, a Claude user message's images; no thinking, which is
signed for its model), and made fit for any agent
(`roamgate_agents::session_convert`: it starts with the user and ends with
the assistant, roles alternate, every call has a result, ids and tool
names are what every API takes); nothing of its content is cut, and no
turn is left out for a model's window: each agent compacts what its window
cannot hold, from the usage the written session records (Claude's answers'
`usage`, a Codex `token_count` after the conversation; AGY and maki size
it from the messages themselves).

When the incoming agent already ran this conversation (its latest native
session that can be resumed), that session is reopened: read from its file
on the pane's host (an AGY database with a write-ahead log not yet in it
is not), it gets what was said since it was left appended in its own
format after its last message (Claude's records chained on its last one,
maki's messages before its closing lines, AGY's steps after its last,
Codex's items and a new `token_count`), from the outgoing transcript's note
that opened the next agent's session on: each switch's first message is a
`<roamgate-continuation from="<agent>">` note carried into every later
session, so it is the note as many from the end as switches happened
since the agent left, or an earlier one from that agent. The file is
replaced whole at once (written beside it, then moved over it), and the
agent resumes it; its first message is a note saying the conversation
comes back from the outgoing agent, with the `!` lines and what a switch
cut off, and the switch logs `reopened`, `path`, `held` and `appended`.
The earlier session is not reopened, and the conversation converted
instead, when it is gone or cannot be read, when it holds less than 90%
of the messages the conversation had when it was left (a lossy conversion
made it), when the transcript does not reach back to where it was left,
or when the write fails; a switch asked for a fresh session never reopens
one.

Otherwise the conversation is written on the pane's host as a new session
of the incoming agent's own, under its start's profile's directories,
never over a file: Claude's JSONL (`--resume`), maki's JSONL and AGY's
SQLite database (`session/load`), and Codex's rollout, ready for its
driver. Past 256 MiB (what Roamgate writes at once) its oldest exchanges
are left out and written whole as Markdown beside it
(`<session file>.earlier.md`). The lease names the incoming agent and that
session, the switch event is recorded, and the incoming agent's first
message is a short `<roamgate-continuation>` block (a one-line notice in
the chat): where the history comes from, the `!` lines, what a switch cut
off, and the user's requests of the exchanges left out with the file and
the session that hold them; the switch logs what it wrote (`converted`,
`path`, `turns`, `left_out`). Should the agent open another session than
the reopened or written one (it could not load it), the history follows
as the message below. Without a writer for
the agent or a transcript, or when the read or the write fails, the first
message carries the history itself: the first request, the `!` lines,
what was cut off and the events its native session has not seen: all of
them for a new one, those since it last ran for its earlier session,
resumed; the earlier messages come first unless that session is the one
they were read from. Within its budget (32,000 characters), the latest
events go in whole (half of it when there are earlier messages too), then
the latest earlier messages in full, the user's requests before them one
line each, and the count left out with the native session that holds
them; the switch logs what it carried (`bytes`, `prior_messages`,
`prior_condensed`)
(`starting_replacement`); then the messages sent meanwhile follow, once,
and browsers get `backend_switched` with the new agent's capabilities. The
lease keeps each agent's terminal flags apart (`agent_terminal_args`). The
answer and `backend_switched` carry the `session_id` the lease named
before the incoming agent's first message: null for an agent that names
its own sessions (AGY's new one), which the state says once it has. A
switch that fails before the incoming agent started gives the conversation
back to the outgoing one. A restart mid-switch, before any process starts,
gives it to the agent the lease names: undone before the lease moved,
finished after (that agent is given the history again, first).

A switch hands the outgoing agent's subagents over. Before the agent is
stopped (stopping it ends them), its subagents are read as the subagent
view reads them (`AgentSessionHandlers::read_subagents`: the session's
agent and teammate tasks, Claude's subagent files, Codex's subagent
threads, AGY's subtrajectories, maki's task streams, each with its own
transcript's ATIF trajectory), and read again once it stopped for the
steps they took meanwhile (the state stays the one before the stop unless
a subagent finished). Each one's whole transcript (every step: messages,
reasoning, tool calls' arguments and results in full) and an index are
written as Markdown files on the pane's host, next to the converted
session: `<incoming agent's sessions root>/roamgate-handover/<work
session>/<switch>/NN-<title>-<subagent id>.md` and `index.md`, created new.
The checkpoint keeps them (`checkpoint.subagents`), and the incoming
agent's first message, converted or not, has a subagents section: each
subagent, its state (finished, running, failed), its prompt, its final
report or its last steps and the files it touched, and its transcript
file, within 16,000 characters (the index has the rest). When some were
still running, Roamgate sends the incoming agent a second
`<roamgate-continuation>` turn right after the first: relaunch each one
now with its own subagent mechanism (Claude's Agent tool, Codex's
`spawn_agent`, maki's task tool, AGY's `invoke_subagent`), all together
as before, each given its original prompt, an instruction to continue
from where it stopped, its last steps, the files it touched and its
transcript file; an agent with none does that work itself. A running
subagent's call is then recorded as a `subagent_relaunched` event instead
of an uncertain action (as an uncertain action when the turn could not be
sent). A restart that finishes a cut-short switch sends that turn again
unless it was recorded. This holds for every direction and reason
(manual, `usage_limit` fallback, takeover), and nothing is sent without
subagents.

A Claude conversation whose profile sets `CLAUDE_CONFIG_DIR` to an
account is started with `account_session` in its holder command; the
holder points it at the session's own directory instead
(roamgate-accounts `session_dir`, adapted from clauth's session swap):
`<data>/accounts/claude-sessions/<session>`, every entry a link to the
account's but `.claude.json`, a copy, and a `.roamgate-account` mark;
only when the Claude Code it starts is 2.1.223 or later (the version its
native install's file name says, else `claude --version`, noted in
`.roamgate-claude-code`), else on the account's directory.
`agent_profile.switch` between two Claude accounts whose start is the same
otherwise (program, env, unset, model), for a conversation whose process
runs on that directory (`session_dir::switch`; on another machine through
its node, the `swaps` of `roamgate node accounts`' request, an older node
answering none), drops `oauthAccount` from the copy and moves the
sign-in. On Linux `.credentials.json` is repointed at the new account's
(a temporary link renamed over it) and touched: Claude Code reads the
credentials again when their mtime moves. On macOS the session's
directory has its own Keychain item (`Claude Code-credentials-<hash>`):
a sign-in Claude Code refreshed there goes back to the account's item
first, then the new account's is written there, its MCP logins kept;
Claude Code reads the item again after its cache (about 30 s). The
process goes on with the new account, no restart; anything else restarts
it: Windows, a Claude Code older than 2.1.223 or of no known version, an
account with no sign-in or with an empty refresh token, a switch that
changes more than the account, a node too old for `swaps`, or Claude
Code's locks held more than 10 s.

The case a restart would avoid, a running Claude Code saving a sign-in it
refreshed for the account it leaves into the new one's store, cannot
happen: Claude Code 2.1.223 and later refreshes under its locks on the
configuration directory (`.oauth_refresh.lock` in it and
`<its real path>.lock` beside it), reading the sign-in it spends under
them, and saves by compare-and-swap under `.storage-write.lock`: the
store read again, written only when it still holds the refresh token
spent (the file as a new one renamed over the path, never through the
link). A swap and the watchdog hold those three locks (proper-lockfile's
mkdir directories, their mtime kept moving), so a refresh is wholly
before a swap (whose first step gives it to the account it was made for)
or wholly after it (it spends the new account's sign-in). A swap never
moves a session onto a sign-in whose refresh token is empty, which a
compare-and-swap would write over. The watchdog (`logins::maintain` on this machine, each `node
accounts` pass on another) writes a login Claude Code refreshed in the
directory back to the account when newer (on macOS the newer of the two
items goes to the other), keeps the copies in the `.claude.json` sync,
and removes directories (and their items) idle for a day with no process
on them (on macOS, their holder, noted in `.roamgate-holder`, gone). A
chain move on a usage limit is dropped when the session left another
account (a run of it in `accounts/sessions` ended) after 45 s before the
stop (`stopped_at`): a stop replayed after a restart, or one Claude
Code's Keychain cache served just after a move, does not move a session
the chain already moved.

Whose a usage limit is, the readings say: the account whose window, at
least 90% full, resets within 10 minutes of the limit's reset
(`accounts::chain::limited_by`, given `resets_at`). A session on the
user's own sign-in is on the account that sign-in follows only once its
claude read it: on macOS Claude Code keeps the token it read until it
expires, so a session started before the own sign-in moved on still runs
on the earlier account. When the limit is another account's than the own
sign-in's, or the session is on another machine, the session itself
moves on from the limited account (a profile switch, as a session on an
account); the own sign-in moves on only for its own account's limit, and
not for a limit said before its last move (a restart replays it). A move the chain refuses (the agent busy, background tasks) is said
on the pane and asked again each minute until the limit resets.

With
`conversation.fallback_agent` set, a conversation the limit resumer pauses
on a usage limit is switched to that agent and its pause skipped.

A chat's `/resume` lists the sessions the pane's agent kept for its folder
(`agent_chat.sessions`): Claude's transcripts of the folder's project
directory under `~/.claude/projects` (the account profiles' too, on this
machine), on the pane's host (`sh/list-sessions.sh` over SSH), and AGY's
sessions whose database names the folder (this machine only), each with
the title Claude Code gave it and the first prompt, read from the
transcript's start and end with the history's readers
(`roamgate_agents::cwd_sessions`), newest first, at most 60. The session
the pane runs is marked `current`, listed even before it has a transcript.
`agent_chat.resume` puts one of the listed sessions in the pane through
the same switch as `switch_session` (the process ends and starts again on
it: `--resume` for Claude, `session/load` for AGY), refused while the
session cannot be left (a turn, a question, a queue, background work, a
`!` line). The resumed session is another conversation: the lease drops
its `work_session_id`, so a new work session begins with its next event,
and a later switch to the other agent reads that transcript as its earlier
history; the work session left keeps its events. Only the pane's own
agent's sessions are listed: another agent's native session cannot be
resumed into the pane, since a switch carries the current conversation to
the incoming agent rather than adopting one of its sessions.

### Reactions

`agent_chat.react` puts an emoji on a message of the pane's conversation,
or takes it off (`on: false`), while the pane is in conversation mode. The
reactions are kept per native session id in
`<data>/conversation-reactions/<session>.json`
(`crates/roamgate-conversation/src/reactions.rs`): each with its message's
entry id, emoji, role, its first words and whether the agent was told; the
file goes when the last one does. `agent_chat` state carries the session's
`reactions` and each change is pushed as an `agent_chat.reactions` event.
A reaction never starts a turn: the session's `reactions` hook gives the
next message sent or steered a prelude, one `<roamgate-reactions>` text
block before the user's words in the same driver path as every other
prelude (Claude, Codex, ACP agents), and marks those reactions told once
the message was written. The block is an injected notice
(`shared/injectedMessage.ts`, `roamgate_agents::shared::injected`), so the
chat shows it as a line apart from the user's words, live and in history.

### Unanswered permissions

`conversation.permission_timeout_seconds` (default 900, 0 never) is the
time a conversation's permission request waits (crates/roamgate-conversation,
`ConversationSession.answer_permission`); the service reads it from the
front (`conversation.host` op `permission_timeout_seconds`) as each request
comes and asks the prompt card with that `timeout_ms` (0: the card has no
`expiresAt` and no timer). A card that times out goes; the session then
denies the request through its codec's `deny_unanswered` with
`unanswered_permission_message` (nobody answered within the time; do the
work without the permission if possible, else say in the chat what is
needed and go on). Claude's codec puts that message in its `deny` control
response. A codec whose protocol carries none (ACP) keeps the default: the
session answers `deny` (AGY's reject option) and sends the agent the same
words in a `<roamgate-permission-timeout tool seconds>` block, queued behind
the turn, which the chat shows as an injected notice of kind `permission`.
Questions keep `question_timeout_ms` (30 minutes) and the plain unanswered
denial.

### Session modes and the permission reviewer

ACP starts every session in its default mode, whatever the agent's own
settings say (`agy acp` has no `--mode`). Before a new process starts, the
service works out the mode its session is to run in
(`ProtocolDriver::start_mode`): the TUI's `--mode X`, else the `mode` of the
file the driver names under the home (`mode_settings_file`: AGY's
`.gemini/antigravity-cli/settings.json`; an account profile's `HOME` when it
sets one), read on the pane's host (`ServiceOptions::read_home_file`: the
file, or `cat` over the connection's SSH command; 5 s, 1 MiB, a failed read
is no mode). The spawned process carries it as `CodecHints`, given to the
codec it gets (`DriverCodec::hint`); AGY's codec sends `session/set_mode`
once the session is ready, before any prompt, when the mode differs from
`currentModeId` and `availableModes` offers it (its answer is the codec's
own; a refusal leaves the mode the session started in).

maki has no automatic mode of its own (its `--yolo` allows everything
unasked, `maki acp` offers `build` and `plan`), so its flavor adds one of
Roamgate's (`AcpFlavor::LOCAL_MODES`): `auto`, maki's `build` mode with
what it asks reviewed. A maki session starts in `auto` unless its TUI ran
with `--yolo` (maki then asks nothing itself); `session/set_mode` carries
the agent's mode a Roamgate mode runs in, and none is sent when maki is
in it already. `/mode build|auto|plan` in a maki chat switches (Roamgate
answers it, as AGY's `/mode`; the same `acp::mode_command`), and the chat
offers `/mode` and `/model` only, refusing maki's TUI commands. In a maki
TUI, maki's own prompts ask: `/yolo` there is maki's.

Codex's modes are Roamgate's, each an approval policy and a sandbox:
`read-only`, `default` (the workspace sandbox, every escalation asked),
`auto` (the same, what Codex still asks reviewed) and `full-access` (no
sandbox, nothing asked). A Codex session starts in `auto` unless its TUI
chose its sandbox (`-s read-only`, `-s danger-full-access`,
`--dangerously-bypass-approvals-and-sandbox`: that mode) or its approvals
(`-a untrusted`, `-a never`: no mode, its flags kept); `thread/start` and
`thread/resume` carry the mode's `approvalPolicy` and `sandbox`, and a
`/mode` the next `turn/start`'s `approvalPolicy` and `sandboxPolicy`; in
each mode `approvalsReviewer` is `user`, so what Codex asks comes to
Roamgate (its reviewer in `auto`, the user otherwise), never to Codex's
own reviewer a config.toml may set (`approvals_reviewer = "auto_review"`). A
command Codex parses as reads only (`commandActions` all `read`,
`listFiles` or `search`) is a read-only request.

In a reviewed mode (`DriverCodec::reviewed_mode`: AGY's, maki's and Codex's `auto`), each
permission request the agent still sends is reviewed as Claude Code's auto
mode does (crates/roamgate-conversation `reviewer`). The agent's own deny
rules apply first (it never asks for what they refuse). A read-only request
and an edit whose paths are all inside the working directory run unreviewed
(`ProtocolDriver::review_class`: ACP's tool `kind` and `locations`). Anything
else goes to the reviewer model, `claude -p --model claude-sonnet-5` through
the default profile (the front's `conversation.host` op `review_permission`,
the one-shot run `mr_reviews.run_model` also uses), with a system prompt of
context, threat model (prompt injection, scope creep, accidental damage),
environment, hard and soft block rules, allow exceptions, evaluation rules
(the action's real effect: scripts written earlier, decoded payloads, every
part of a composite command; default allow; explicit user intent clears soft
blocks only) and the output `<block>yes|no</block><category>...</category>
<reason>...</reason>`; the user's `conversation.reviewer_rules` entries
(`environment`, `allow`, `soft_deny`, `hard_deny`) follow the built-in ones.
Its prompt is the stripped transcript: the user's messages and the agent's
tool calls (one `{"<tool>": <input>}` JSON line each, the last 40), never the
agent's words nor tool output, then the action. Stage 1 runs without thinking
(`MAX_THINKING_TOKENS=0`, 512 output tokens: its answer's first `<block>`
tag is read, a blocking answer often adds the output format's category and
reason) and errs toward blocking: only a plain `<block>no</block>` lets the
action run. Otherwise (a block, an answer that does not read, or an error,
such as Claude Code's answer-past-the-cap error) stage 2 (the same prompt
with another final instruction, with thinking) decides: no runs it (with its
reason), yes blocks it. It fails closed: no answer from stage 1 in 60 s, or
stage 2's error, unreadable answer or no answer in 120 s, asks the user. An approval is reused for the same tool and input within the session.
Each decision is an `agent_chat.notice` of kind `reviewer` (the chat's live
line "Auto-approved by reviewer[: reason]", "Reviewer blocked it (category),
so you are asked: reason" or "Reviewer could not decide (why), so you are
asked") and a `permission reviewed` log line (decision, category, reason,
stages, ms). `conversation.permission_reviewer` (default on) turns it off:
the op answers null and the user is asked.

### Trusted folders shared between agents

Each agent asks once whether to trust a folder and keeps the answer in its
own store: Claude Code's `.claude.json` (`projects["<path>"]
.hasTrustDialogAccepted`; trust is looked up the tree), Codex's
`config.toml` (`[projects."<path>"] trust_level = "trusted"`; also a
repository's root, a worktree by its main repository), AGY's
`.gemini/antigravity-cli/settings.json` (`trustedWorkspaces`; the folder
itself) and Pi's `trust.json` (`{"<path>": true}`; the nearest entry up the
tree decides). Roamgate keeps one list per machine (connection id) of the
folders trusted in any of them, `<data>/trusted-folders.json`
(crates/roamgate-trust).

A pass over a machine's stores (`roamgate_trust::plan`) first untrusts there
the folders the user removed in Settings, then adds every folder a store
trusts to that machine's list, and, for an agent about to start in a folder
the list covers (the folder, a parent, or a worktree's main repository),
writes the folder's real path into that agent's stores that do not trust it
yet: the user's own (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`,
`PI_CODING_AGENT_DIR` respected), each local account's (Claude's copies,
so json_sync never drops it; an account's missing store is never made) and
the starting profile's. Only the entry concerned changes: JSON keeps its
keys and their order, Codex's TOML its comments and layout (toml_edit), Pi's
file its sorted layout under Pi's own lock; Claude Code's file is never
created, and a store that does not parse is neither read nor written. A
write goes through a temporary file renamed over the file (a link's
target), its mode kept, and only if the file still holds what was read.

The pass runs before every agent process the conversation service starts
(`ServiceOptions::ensure_trust`, in the holder spawn: a chat's start,
switch, resume and restart), before a profile's terminal launch
(`internal.conversation.ensure_trust`), and when Settings lists the
connection's folders (`settings.trusted_folders.get`, `.remove`). On this
machine it reads and writes the files; on an SSH connection it runs over the
connection's SSH command under `/bin/sh`: one command prints the home, the
cwd's real path (`pwd -P`), its repository and every store, length-prefixed;
each write is one more, the new text on stdin, refused (exit 3) unless the
file's `cksum` is still that of the text read. A pass waits at most 20 s; a
failure is logged and the start goes on. `conversation.share_trust` (on by
default) turns it all off but the list itself.

### Idle stop

`conversation.idle_stop_minutes` (default 30, 0 off) stops idle headless
processes (crates/roamgate-conversation). The service checks its
sessions once a minute against the rules in `idleStopRefusal`: a process
runs, the lease is in the conversation phase with no handover, the status
is idle with nothing busy (no turn, prompt, rewind or delivery), no queue,
no background task, no `!` line, no API key question, nothing keeping it
awake (an open voice socket or one used in the last 10 minutes, a voice
companion job on the pane: `conversationKeepAwake` in index.ts), no peer
message in the last 10 minutes, and nothing from the process for the
setting's minutes (`ConversationSession.idleSince`: the last output or the
last turn written). `ConversationSession.sleep` then closes the process's
stdin as a stop does, without the hand-back flag: the holder stays, and the
lease records `asleep_at` (state `asleep`, event `agent_chat.asleep`). The
next delivery (any path: `send`, `prompt`, `voice`) starts a process again
through the usual guarded spawn; while it starts the status is `starting`
with activity `waking` ("Waking Claude..."), and a message written while
the stop runs waits for that process to exit, then starts the next. Peer
messages are Roamgate's own (`prompt(..., { peer: true })`, the agent
messages API) and Claude Code's: a stream line of a user message carrying
`<cross-session-message`, `<teammate-message` or a peer origin.

Claude Code's own `SendMessage` cannot reach a stopped session, and
Roamgate does not stand in for it. Each Claude Code process registers
`~/.claude/sessions/<pid>.json` (pid, process start time, session id,
`peerProtocol`, `messagingSocketPath`) with a key file, and listens on
`$TMPDIR/cc-socks/<pid>.sock` (or `/tmp/cc-socks-<uid>/`); peers find it
there, address it as `uds:<socket path>`, check the pid and its start time
against the registry, and verify the connecting pid on the socket
(`LOCAL_PEERPID`/`SO_PEERCRED`). The process removes its entry on exit, so
a stopped session leaves `ListAgents`, and a send to its old address fails
at the sender. A stand-in would have to hold a socket and a registry entry
for a pid it does not own, speak an undocumented, authenticated protocol
(frames, receipts, idle subscriptions, hop chains) and keep an address that
changes anyway when the woken process gets a new pid: not safe. Sessions
that got such a message in the last 10 minutes are left running instead.

## Usage limit resume

crates/roamgate-connections/src/limit_resume.rs resumes the Claude sessions a usage limit stopped,
once it resets ([settings](DEPLOYMENT.md#resuming-after-a-usage-limit)).

- **Detection** (`usageLimitStop` in shared/limitResume.ts): the session's
  transcript tail (64 KiB, `transcriptTail`, local or over SSH) ends on a
  usage-limit stop when its last conversation turn is an assistant record
  with `isApiErrorMessage`, `apiError: "usage_limit_reached"` or
  `error: "rate_limit"`, and a `rate_limit_info` (in `apiErrorParams`, else
  `quotaLimits`) whose `status` is `rejected` with a `resetsAt` (unix
  seconds). The message's words are never read. Turns are user and
  assistant records that are not meta, not a subagent's (`isSidechain`),
  not a local command (`<command-name>`, `<local-command-...>`) and not a
  background task's notification (`origin.kind: "task-notification"` or
  `<task-notification>`: a task the same limit stopped reports it after
  the stop without a turn going through, and one that does go through is
  answered by an assistant turn); Claude
  Code's bookkeeping (`last-prompt`, `cost-state`, `tools-used`,
  `queue-operation`, `api-request-blob`, snapshots, system records) is
  skipped, so a user message after the stop means it is not paused. Every
  `rateLimitType` (`five_hour`, `seven_day`, ...) is handled alike.
  Conversation mode's headless claude writes the same record to the same
  transcript; its stream-json carries it too (`api_error`,
  `api_error_params`, plus a `rate_limit_event` and a `result` with
  `terminal_reason: "api_error"`), which `usageLimitStopOf` also reads.
- **Sessions** (`limitConnection`, connection.ts): per ready connection
  (Windows hosts excepted), Herdr's `agent.list` Claude panes with a
  session id, and conversation mode's `ownedPanes()` in the conversation
  phase (asleep sessions are idle there). Herdr's status is not trusted to
  say a session stopped: every Claude pane's tail is read, again when its
  session or status changes and at least every 5 minutes.
- **Scheduling** (`createLimitResumer`, scheduler.ts): each connection is
  scanned every minute, and shortly after a pane's agent status changes
  (`pane.agent_status_changed` events, conversation mode's own reports) or
  the settings change. A pause gets one timer at `resetsAt` +
  `margin_seconds`. When it fires, the pane is read again: still the same
  session, still ending on a stop with the same reset, not held by **Don't
  resume**, the setting on, and the agent not `working` or `blocked`
  (else tried again in 30 s). A pause's state is `scheduled`, `off`,
  `skipped`, `missed`, `resuming`, `resumed` or `failed`.
- **Delivery** (`promptPaneAgent`, as review comments): conversation mode's
  `prompt` (its queue; a sleeping process wakes), else the terminal Claude's
  mod when it runs one (its status is then the mod's too), else Herdr's
  `agent.prompt` into the terminal's Claude. A failed send is tried again
  30 s later, five times per reset. "Resume now" sends at once (refused
  only while the agent asks something); before the reset it does not count
  as the reset's resume.
- **Persistence** (`limit-resume.json`, store.ts, by session id): `seen`,
  the reset of a pause seen before its resume time; `resumed`, the reset a
  resume was sent for (one per reset: a session stopped again on it is
  `resumed`, never sent twice); `skip`. After a restart the scan finds the
  pauses again; a due pause is sent at once only when `seen` matches and
  it is less than a day late, else it is `missed` (only "Resume now").
- **Browsers**: `limit_resume.list` (per connection), the
  `roamgate.limit_pauses` push (a connection's whole list, on each change),
  `limit_resume.resume_now` and `limit_resume.skip` (`pane_id`, `skip`);
  settings through `settings.limit_resume.get`/`update`. Ranger's
  `workspace_status` adds `usage_limit` to a paused pane.
- **After a restart** (`limit_resume/restart.rs`,
  `scheduler/restart.rs`): a Herdr restart or a reboot gives no warning,
  so each scan notes every Claude pane in `restart-resume.json` (per
  connection and pane: session, owner, `working` for working or blocked,
  and the resumer's run and the connection's generation it was seen
  under), written only when that changes. A pane noted working that a
  scan finds no longer busy was cut by a restart when it is a
  conversation whose holder went away and left a bare shell
  (`holder_gone_at`, `holder_gone` in `conversation.owned_panes`), or a
  terminal noted under another run (the core restarted) or another
  generation (Herdr came back). A conversation noted by an earlier run
  whose holder is not read again yet stays noted working; any other pane
  is noted idle. Herdr itself resumes the terminal Claudes whose session
  it knows (`resume_agents_on_restore`); a terminal pane noted working
  with no Claude 30 s after the restart gets the agent's resume typed into
  its shell (`internal.conversation.resume_in_shell`, the handover's
  `resume_in_shell`, its profile and model kept), and is forgotten after
  10 minutes with none. A cut pane is then continued, once its agent is idle at its prompt,
  only if the end of
  its transcript says its last turn was under way (a prompt or a tool's
  result unanswered, a tool call not run): it is sent `restart_message` (its own text, "Roamgate restarted ... continue where you left off") through
  the same delivery, which types a conversation's holder into its shell
  again. A finished turn, one the user interrupted, and one stopped on a
  usage limit (the pause above, and the account chain, have it) are not.
  One step at a time, 10 s apart, none while GameMode runs (looked at
  again every minute), three tries each. `after_restart` in the settings
  (on by default) turns it off.

## Voice helper

The bridge runs the voice helper (`voice/helper`) as a child process and
talks to it in frames (`crates/roamgate-protocol/src/frames.rs`, the
helper's codec, and `crates/roamgate-voice-server/src/helper.rs`): a little-endian
u32 length, a kind
byte (0 for JSON, 1 for a listening session's audio), then the payload,
16 MiB at most. The helper keeps its stdout for frames alone; whatever it
or a library prints goes to its stderr. A length of 0 or past 16 MiB, or
another kind, is output that is not frames: the bridge logs its first 200
bytes, escaped, and restarts the helper at once.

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
model, the helper tells the voices apart (voice/helper/src/voices.rs): what
the transcriber is fed is cut into stretches of voice (1.5 s at most),
each embedded by WeSpeaker on a thread of its own and placed among the
call's voices by cosine similarity (a new voice under 0.22, a voice's print
moved only by sure stretches, two voices whose prints reach 0.5 merged
under the older name). Each final carries `voice`: the set of voices
(`voices`, new with each `new_speaker` listening), the voice most heard
(`id`), its `share`, `mixed`, each voice's share (`mix`), the utterance's
`similarity` to each voice, the voices `merged` since, and the prints the
server keeps: the utterance's (`print`) and each of its voices' (`prints`),
unit WeSpeaker embeddings to four decimals. The server strips the prints
before the final goes to the page (the page sends the tag back with its
route, an `utterance` number standing for its print). The voice profiles
(voice-profiles.ts, one private file per person in `voice-profiles/` under
the data directory) are matched against each voice of the call by its
print: named when its closest kept print scores 0.60 or more with a 0.15
margin over the next person, "maybe" from 0.45 (calibrated in voices.rs'
`real_voices_are_known_again_on_another_call`). A profile learns only from
confident utterances (unmixed, 80% one voice, 0.45 close to it, a second
long): each call keeps one print per person, the mean of those, replaced
as the call goes and undone when the name is corrected; past six prints
the two closest merge. The server (voice-speakers.ts) takes the voice
matched to the user's profile for theirs; otherwise it learns which voice
is the user's from the routes of the turns (taken up or left to nobody)
and the front's `voice` verdict, and keeps it as their profile once sure.
The front names voices with `voice_name`, `voice_id` and `voice_role` in
its JSON. Each utterance is labelled for the front and the router (`Said
[Theo 0.84]: "..."`), the front also getting every score (`Voices:`), and
each listen_start sends `user_voice`: the user's voice on the call once
known, and their kept prints (a new call's start carries only those).
While the gate holds, an utterance then says nothing (no `speech_start`,
no partial words) until a stretch sounds like the user's: it went to their
voice, or scores 0.30 against it or one of their prints. With `drop_other_voices`,
the helper's listener also keeps one voice in speechgate: from the speaker's reference
recordings (`speaker_reference`), heard first in a session of their own
that is stopped at once, or else from the first 2 s of voice it hears
after a `new_speaker` listening (or after its first listening, when it
knows no voice yet). The helper logs which, so a voice taken from music or
someone else shows. speechgate says when it has taken a learnt voice
(its `speechgate-speaker-taken` message): a call's music waits, silent,
until then (below).

The listener's final is Parakeet's text, except when the helper also has
Whisper's model: a final that reads as English at least as much as in the
conversation's language (Lingua's confidence), when that language is
another one (the language of the last sentence spoken, or of the last
final), is heard by Whisper's language identification, on the audio the
transcriber got; when Whisper hears the conversation's language more than
English, its reading in that language is the final (`reread.rs`).
Parakeet drifts to English on some speech in other languages, never the
other way.

A sentence that makes no progress in time (SPEAK_STUCK_MS, SPEAK_COLD_MS
while a model loads) is checked with a `ping`. Answered within 2 s, the
speaker is stuck: the helper is restarted and the sentences that waited
are said with the light voice (Pocket TTS, Kokoro). Not answered, the helper's output is not read: it is
restarted and they are said again as they were. A restarted helper makes
again the calls whose start it had answered, under their numbers; a call
it cannot make again ends (`call_ended`), and one that was stopped
meanwhile is stopped in it.

## Dictation

Dictation types what the user says into a text field, cleaned first: the
Android dictation app (a bubble over other apps) and the page's Dictate
buttons (`web/src/dictation.ts`, one `useDictation` in
`web/src/components/Dictation.tsx`: the message box's, every comment
editor's, and `FieldDictation`'s on any other focused text box without a
`data-dictation` attribute around it) use it. It is a mode of the voice
socket (`/api/voice/ws`, `crates/roamgate-voice-server/src/socket.rs`); the cleaner
is `crates/roamgate-voice-server/src/companion/dictation.rs`.

Client to server, JSON unless binary:

- `{"op": "warm", "mode": "dictation"}` starts the dictation cleaner's
  sessions ahead of the first dictation, answered `{"event": "warm",
  "mode": "dictation", "cleaner": true}` (false: no model, the words are
  typed as heard). Informational: each final says whether it was cleaned.
- `{"op": "listen", "mode": "dictation", "language": "fr", "field":
  {"app": "com.whatsapp", "app_label": "WhatsApp", "kind": "chat",
  "hint": "Message", "multi_line": true}, "before": "...", "after":
  "..."}` starts one. `kind` is one of `chat`, `email_body`,
  `email_subject`, `search`, `url`, `code`, `name`, `email_address`,
  `address`, `number`, `text`. `before` and `after` are the field's text
  around the cursor, kept to their last 1500 and first 500 characters.
  `"context": false` (an incognito field, an app kept private) drops the
  field and its text. Clients never dictate into password fields. During
  a voice call it is refused: `{"event": "error", "session": null,
  "error": "...", "busy": true}`.
- Binary messages are its audio, 16 kHz mono S16LE, at least every
  STALL_MS (5 s) until `finish`.
- `{"op": "finish"}` ends the dictation: pauses never do. The helper
  listens with its longest end silence (10 s); each utterance a pause
  ends there is kept and a new one starts at once, all of them one text.
  `{"op": "stop"}` cancels it: nothing is told.
- `{"op": "resume", "mode": "dictation", "session": 4, "resume":
  "token"}` resumes it on a new socket, as for voice chat (`resumed`,
  with the bytes received). An unknown, expired or wrongly tokened session
  answers `{"event": "error", "session": 4, "error": "unknown session",
  "recoverable": false}`.

Server to client: `{"event": "listening", "session": 4, "resume":
"token", "mode": "dictation"}`, `speech_start`, `{"event": "partial",
"session": 4, "text": "..."}` (the whole dictation's words as heard so
far, to show while the user speaks), and once, within
FINISH_DEADLINE_MS (15 s) of `finish` whatever the helper and the model
do, `{"event": "final", "session": 4, "text": "to type", "raw": "as
heard", "cleaned": true, "timing": {"stt_ms": 180, "clean_ms": 640}}`
(`stt_ms` from `finish` to the helper's last words, `clean_ms` the
cleaning's own). `cleaned` false gives the words as heard: no model, a
model that failed, took over 8 s, or whose reply is not a cleaning of
them (most of its words not said, or much longer). When nothing was
heard, the final is `{"event": "error", "session": 4, "error": "Nothing
was heard", "nothing_heard": true, "recoverable": false}` instead, for
the client to say so. A helper just started (or stopped after
`helper_idle_exit_minutes` and started again) loads its listening models
first, for seconds: `{"event": "loading", "session": 4, "mode":
"dictation"}` says so, then `{"event": "ready", ...}`. The audio that
comes meanwhile waits in the helper and is heard once they are loaded,
`finish` after it; a dictation finished while they load waits up to
LOADING_DEADLINE_MS (90 s) for them, then FINISH_DEADLINE_MS. A helper that stops
gives `{"event": "error", "session": 4, "recoverable": true}` at once. A
voice chat listening takes the helper from a dictation, which then ends
with a final of what it heard, not cleaned. Dictation has no `for_agent`:
a voice the helper doubts is still typed. The client spaces the text
around the cursor; the cleaner continues a sentence the text before the
cursor left open.

The cleaner is the voice cleaner's machinery (pieces cleaned while the
user speaks, the end at `finish`) with its own prompt: fillers, false
starts and self-corrections go, spoken punctuation and layout become
characters, numbers and addresses are written as typed, each word stays in
the language it was said in (never translated), and the field's kind sets
the format. The field's facts and text go before each request as quoted
data, which the prompt says never to follow. Its Claude Code sessions read
the companion's long-term memories (`companion-memories`) through
`autoMemoryDirectory`, never writing them, for the names the user says.
Nothing of a dictation is logged: with `ROAMGATE_VOICE_DEBUG`, timings and
sizes only.

`scripts/dictate-wav.ts` dictates an audio file through a running server,
for a corpus of dictations.

## Voice calls

A voice chat is a WebRTC call between the page and the voice helper
(`voice/helper/src/call.rs`, `crates/roamgate-voice-server/src/socket.rs`,
`web/src/webrtcCall.ts`). The voice socket (`/api/voice/ws`) controls it:
`{"op": "call_audio", "on": true}` makes the helper start the call, one at
a time, answered `{"event": "call_audio", "call": <id>, "resume":
<token>, "webrtc": true}`. The token belongs to the page that owns the
call: it moves the call to another socket (`call_resume`), and opens its
signalling. A call answered after the page's 5 s wait is ended at once
(`{"op": "call_audio", "on": false, "call": <id>}`, which ends that call
only), and the voice channel moves to its new sockets only a call the
page took. A link closing lets its call go and keeps its socket open until
the call ends there or a rebuilt chat's link takes it, so that the end
reaches the bridge.

The helper restarting makes the call again with a new signalling server
(`call_restarted`, with `restarts`, the count so far). The bridge closes
the call's signalling sockets, and the page opens them again. A page whose
socket was away meanwhile learns it from the `call_resume` answer, which
carries `restarts` too, and opens its signalling again. A call the helper
cannot make again ends: the bridge stops it, tells the page (`call_audio`
with an `error`), and refuses its signalling from then on.

While the listener learns a new speaker's voice from what it hears, the
call's music waits: its level stays at 0 (its source made when on), and it
fades in once the voice is taken. The helper tells it as `{"event":
"call_music", "call": <id>, "waiting": true}` at the call's start and on
each change; the bridge keeps it for the companion's state (the music is
on but waits, not playing) and passes it to the page, whose trace says
it. The call's `call_audio` answer and the `call_resume` answer carry
`waiting` too, and the page keeps what the helper says from before the
answer until the call is set up, so a change told before the page set the
call up, or while no socket held it, is not lost.

Signalling is GStreamer's WebRTC signalling protocol. The helper's
`webrtcsink` runs the call's signalling server, on 127.0.0.1 at a port
chosen per call; the page reaches it only through
`/api/voice/call/signalling?call=<id>&call_token=<token>`, which the
bridge accepts with the user's login, not from another site
(`Sec-Fetch-Site`), and for the current call's token only, and proxies
message by message. The parameter is not `token`, the generated login
token's (which only page openings use). A refused signalling is answered
403 before the upgrade, or closed 4004 when the call ended meanwhile;
with `ROAMGATE_VOICE_DEBUG` the bridge says why. The page uses
gstwebrtc-api.

Pairing never takes a producer by position. The helper's `webrtcsink`
registers as the producer with meta `{"call": <id>, "role": "replies"}`,
and the page consumes only that one. The page publishes its microphone as
a producer with meta `{"call": <id>, "role": "microphone"}` and tells its
peer id on the voice socket (`call_microphone`, from the owning socket
only); the helper points `webrtcsrc` at that id. A new id (the page's
signalling socket came back) makes `webrtcsrc` again. A `listen` with
`"call": <id>` hears the call's microphone instead of the socket's audio;
the helper reports how much came (`audio` events, 16 kHz mono S16LE
bytes), which times pauses and stalls on the server as the socket's audio
does, except that a stalled call microphone keeps the session on its
socket, which is alive: the page is told (`stalled`), ends the utterance
when the microphone's leg is down, and the bridge ends it 20 s later
otherwise. The listener keeps the 500 ms before a session starts, so a
word that overtakes the `listen` request is heard.

The microphone's leg comes back when the helper ends its session without
making a new one, or reports that its microphone failed (`call_error`):
the page publishes it again and tells its new peer id, five times within a
minute at most, listening on the socket after that. The helper does not
report as failures the errors its microphone pipeline posts while it is
replaced or stopped.

Media is Opus over UDP. The helper's ICE agents use the machine's IPv4
addresses and 127.0.0.1, ports 40000 to 40999, no STUN or TURN, no TCP.
The bridge rewrites the helper's host candidates on 127.0.0.1 to
`call_ice_address` on their way to the page: Tailscale's userspace
networking forwards UDP to the machine's Tailscale address to 127.0.0.1
on the same port. A leg whose ICE connection fails, or stays disconnected
4 s, gets a new session on the same signalling; a lost signalling socket
is opened again, with both legs. Media lost meanwhile is not sent again.
A signalling that never opened is tried six times (about 7 s, 15 s at
most): the page then ends the call (`call_audio` off), says so, and the
chat goes on without it, as with a helper that cannot make calls.

Replies asked for during the call (`POST /api/voice/speak` with `call`)
go into the mix and answer where they are in it (`start_ms`,
`duration_ms`) and where the mix was then (`now_ms`); the page times
their end from that, the playout's delay, the received jitter buffer, the
output's latency (`AudioContext.outputLatency`) and a 300 ms margin, and
only then releases the listener's hold; `call_hush` drops the voice still
queued. At each reply's end the page traces its level as received, the
microphone's level meanwhile and the browser's `echoReturnLoss` and
`echoReturnLossEnhancement` (`reply heard: ...`): how much of the reply
the echo canceller kept out of what the helper hears. In loudspeaker mode
(`web/src/webrtcCall.ts`, `CallMode`) the page opens the microphone with
none of the browser's processing and says `"echo": "here"` in
`call_microphone`; the helper then puts the microphone through
`voice/helper/src/echo.rs`: `webrtcdsp`, its far end the call's mix as it
goes to `webrtcsink`, copied in a probe into `webrtcechoprobe`, both pushed
on the helper's own pads with timestamps of one clock (the mix 60 ms
ahead of when it goes out, the microphone when it comes in). The helper also
holds the listener while the call's music is on and not silent, as during
a reply. The page sends sentences
into the mix only while it hears the replies' leg; otherwise, and with a
helper or a browser that cannot make the call, each sentence plays in the
page and the microphone streams on the voice socket, from the call's own
microphone (already open, its echo canceller settled). Once the call is
over, or its capture ended (a device gone), each listening opens a
capture of its own again and closes it at its end. A listening that
starts while the call is still being made goes on the socket at once,
rather than waiting for the call's answer. Publishing the microphone
again closes the producer before only after letting it go, so its
`closed` event, which gstwebrtc-api sends at once, is not taken for the
signalling ending it: only a close the page did not make publishes it
again.

### Calls carried by the Android app

Chrome on Android gives a page silence from its microphone once the
screen is off; the Roamgate Android app (`net.ts.roamgate`) keeps it in a
microphone foreground service. A call started in the web UI on a phone
that has the app is carried by the app (`web/src/androidApp.ts`,
`web/src/webrtcCall.ts`'s `handOff`, `crates/roamgate-voice-server/src/socket.rs`,
`crates/roamgate-voice-server/src/socket.rs`):

1. **Knowing the app.** The app's Trusted Web Activity opens the server at
   `/?roamgate_app=<versionCode>`; Chrome also gives such a page the
   referrer `android-app://net.ts.roamgate`. The page keeps that in
   localStorage (shared by the Trusted Web Activity and Chrome's tabs) and
   strips the parameter. Only an Android browser that noted the app offers
   a handoff; three handoffs in a row the app does not take forget it
   until its next launch.
2. **Handing off.** Once its call is set up, the page (the call's owner)
   sends `{"op": "call_handoff", "call": 7}` and gets `{"event":
   "call_handoff", "call": 7, "handoff": "<token>", "expires_ms":
   60000}`: 256 random bits, single use, valid 60 s and only while that
   call lasts; a newer one voids the one before. The page opens
   `intent://<host>/call/7?handoff=<token>#Intent;scheme=https;package=net.ts.roamgate;action=android.intent.action.VIEW;end`.
   The package is named, so only the app takes it; without the app
   nothing opens. The parameter is `handoff`, never `token` (URL login).
   A browser opening `/call/<id>` itself gets the web app, the parameter
   ignored. Should Chrome not open the app by itself (no user gesture
   left), the call's controls offer "Move to the Roamgate app".
   In the app's own WebView, which exposes the JavaScript bridge
   `window.RoamgateApp` with a `handOff` function, the app is taken as
   installed (no launch parameter or referrer needed): once the call is set
   up the page sends the same `call_handoff` and calls
   `window.RoamgateApp.handOff("7", "<token>")` with only the call id and
   the token, no intent URL and no "Move to the Roamgate app" button. A
   bridge that throws leaves the call in the page, which says so.
3. **Redeeming.** The app posts `{"handoff": "<token>"}` to `POST
   /api/voice/call/handoff`, before the login gate: the token is the
   credential. 200 answers `{"call": 7, "carrier": "<carrier token>"}`
   with a new login cookie (`herdr_auth`, as a password login gives); an
   unknown, used or expired token answers 410, ten failures from one
   address within 10 minutes 429, another site's request 403. A new
   carrier replaces the one before, which gets `call_audio` with an
   `error`.
4. **Carrying.** On its own `/api/voice/ws` the app sends `{"op":
   "call_carry", "call": 7, "carrier": "<carrier token>", "legs":
   ["microphone"]}` (legs: `microphone`, `replies`), answered `{"event":
   "call_carry", "call": 7, "ok": true, "legs": [...], "restarts": 0,
   "waiting": false, "replies_peer": "<peer id>"}`. `replies_peer` is the
   peer id of the helper's replies producer (meta `{"call": 7, "role":
   "replies"}`), null while it has not registered; a producer learned
   later, or a new one (a restarted helper's), is told on the carrying
   socket as `{"event": "call_replies_peer", "call": 7, "peer": "<peer
   id>"}`. The bridge learns it from the handoff on with a peer of its own
   on the call's signalling server: `setPeerStatus` with the `listener`
   role (meta `{"call": 7, "role": "roamgate"}`), `list`, then
   `peerStatusChanged`; it is opened again on a restarted helper's new
   server, or 1 s after its server closed. The carrier token opens the
   call's signalling (`call_token`) as the page's does, as many times as
   the app needs: its `webrtcsink` (microphone producer) and its
   `webrtcsrc` (replies consumer, `startSession` with `replies_peer`) each
   open their own socket, with the login cookie. Each signalling socket is
   proxied to its own connection to the helper's server, which implements
   the whole protocol (`setPeerStatus` with roles and meta, `list`,
   `startSession`, `endSession`, `peer` messages), so producer and consumer
   messages reach the right peer whichever socket they come on. The app
   publishes its microphone as `{"call": 7, "role": "microphone"}`, telling
   its peer id with `call_microphone` on the carrying socket (`"echo":
   "here"` when it plays nothing itself or cancels no echo); the helper's
   `webrtcsrc` consumes that producer by id.
   The page's own `call_microphone` is refused meanwhile. The carrying
   socket also gets `call_restarted`, `call_music` and the call's end, and
   may send `call_ice` (logged as the app's). An app whose replies leg
   failed keeps carrying the call and sends `{"op": "call_replies_peer",
   "call": 7}`: the current producer is told again as `call_replies_peer`
   (nothing while none is known; one follows once it registers), for a
   new `startSession`.
5. **The page meanwhile.** It is told `{"event": "call_carrier", "call":
   7, "state": "joined", "legs": [...], "heard": false}` (again with
   `heard: true` once the helper listens to the app's microphone, and on
   a `call_resume`). It closes its microphone and producer for a carried
   microphone, stops consuming and playing the replies for carried
   replies, and lets the screen wake lock go. It still runs the
   conversation: its listenings use `listen` with `call` and hear the
   app's microphone, and replies go into the mix (`POST
   /api/voice/speak` with `call`). The call's controls say "In the
   Roamgate app".
6. **Controls.** Hang-up from the page ends the call and tells the app
   (`call_audio` with `error`); the app's hang-up, `{"op": "call_audio",
   "on": false, "call": 7}` on the carrying socket, ends it and tells the
   page "Hung up in the Roamgate app". The app tells its outputs with
   `{"op": "call_output_state", "current": "speaker", "outputs": [{"id":
   "speaker", "kind": "speaker", "label": "Loudspeaker"}]}` (`kind` one
   of `speaker`, `earpiece`, `bluetooth`, `bluetooth-music`, `wired`,
   `usb`; 16 at most; `bluetooth-music`, `{"id": "music:<device>",
   "label": "<headset> (music)"}`, only while an A2DP or LE audio device
   is connected, plays the replies and the music on that headset's media
   profile at full quality, with the phone's microphone, the helper
   cancelling the echo as on the loudspeaker);
   the page shows them on its output button and sends a choice as
   `{"op": "call_output", "call": 7, "output": "<id>"}`, which the app
   gets as `{"event": "call_output", ...}`.
   Mute is the page's voice chat Mute (the companion still speaks,
   nothing is listened to), shared with the app. The page reports each
   change for its call as `{"op": "call_mute_state", "call": 7, "muted":
   true}` (from its socket owning the call; it starts unmuted), and the
   carrying socket gets each one as `{"event": "call_mute", "call": 7,
   "muted": true}`, plus once right after the `call_carry` answer with
   the state then. The app's Mute (its ongoing-call notification, or
   Android's: a Bluetooth headset, the car) is `{"op": "call_mute",
   "call": 7, "muted": false}` on the carrying socket; the page gets it
   as the same `call_mute` event and applies it as its own Mute button,
   then reports the new state, which the app gets back. A Mute the page
   already has changes and sends nothing; with no voice chat running it,
   the page reports its state again so the app shows what is. `muted`
   must be a boolean; ops for another call, an ended one, or from a
   socket that does not own or carry the call are ignored.
   When Android gives the app's microphone to another app, the carrying
   socket sends `{"op": "call_microphone_silenced", "call": 7,
   "silenced": true}`, and `false` once it has it again (once each way).
   The page gets the same `call_microphone_silenced` event and shows
   "Another app has the microphone" until it comes back; silenced, the
   utterance listened to on the call ends at once with what was heard,
   and no listening on it is told `stalled` or ended for want of audio;
   back, the listening watches its stream again.
7. **Giving it back.** `{"op": "call_carry_end"}`, a newer carrier, an
   app that never sends `call_carry`, or a carrying socket gone for
   DETACHED_MS (20 s; `call_carry` again on a new socket within it keeps
   the call) tells the page `{"event": "call_carrier", "call": 7,
   "state": "left", "why": "..."}`: the app's signalling closes and the
   page opens its microphone and consumes the replies again. An app that
   has not joined 15 s after the handoff leaves the call in the page,
   which says so.

The app carries the microphone first: Android freezes a Chrome that
plays nothing in the background, and the conversation runs in the page,
so the page keeps playing the replies while the app holds the
microphone (the helper cancels their echo, `"echo": "here"`).

## Task notifications

With the default `herdr` source, each runtime keeps one passive endpoint shell
(`surface_active: false`) that receives Herdr's `SemanticNotification` (tag 14)
after Herdr applies its own policy. Finished maps to completed and
needs-attention to blocked. The bridge relays these to Web Push and browsers
(`roamgate.task_notification`) and advertises `herdr_task_notifications` so pages
skip their own tracking. Servers without endpoint support fall back to the
`status` tracker, which watches agent transitions (initial state is silent).
A blocked agent in a pane conversation mode holds is not relayed, from either
source: its permission prompt or question has its own notification once the
user is asked. Herdr never says a held Claude needs attention (it sees its own
idle claude there, over Roamgate's reports); this gives every other agent (AGY,
maki) the same single notification. Conversation mode reports a session
blocked only once the user is asked: while the permission reviewer or a
session rule judges a request, it stays working, as Claude Code's own auto
mode classifier keeps Claude working.

Web Push stores private VAPID keys and subscriptions, sends to an allowlist of
push providers with a 10-second deadline, 4 concurrent requests, and a
256-message memory queue. Failures are logged, not replayed. See
[delivery limits](./DEPLOYMENT.md#web-push-notifications).

The task inbox stores the newest 500 received task events from the last 24
hours in a private SQLite file next to the bridge's GUI settings file. The
authenticated inbox endpoint shares the same history across clients, regardless
of Web Push enrollment. The history contains event labels, routing metadata,
and instance-wide read state. The server keeps one connection to the file
(synchronous FULL) from its first use until it stops. An event is committed as
it arrives; the terminal and workspace label Herdr gives afterwards are added
to its row only while that connection is still open. Labels are cut at 200
UTF-16 units, as the Bun server cut them. The browser refreshes the unread
count while visible and loads full entries while the inbox is open. Opening an entry checks
the original connection destination and terminal ID before navigating with the
current runtime generation. A successful open marks the entry read. Manual
marking also works for entries whose original session is unavailable.

### Notification feed

Every notification goes through one source
(`crates/roamgate-notify/src/feed.rs`): it builds the message once
(`taskPushPayload`) and hands it to two sinks, Web Push and the notification
socket. The sources are the task notifications above, Ranger task runs, an
agent's own `roamgate-review notify`, a script's `roamgate notify` (below),
and agents' permission prompts and questions (a prompt is notified once,
when it opens).

The socket, `GET /api/notifications/ws`, is for the Android app's foreground
service (no FCM). It takes the login cookie like every other route (401
without), and refuses `Sec-Fetch-Site: cross-site` and `Origin: null` (403).
Nothing is sent before the client's hello:

```json
{
  "op": "hello",
  "since": 41,
  "client": "android",
  "preferences": { "completed": true, "blocked": true }
}
```

`since` is the last event id the client handled, or `null` for a client with
none yet (a new install, cleared data); `preferences` is optional (both
default to true) and filters notifications, never clears. `client` is a free
label; `"android"` counts for Web Push suppression below. The server replies
with the stored events after a numeric `since` (with `null`: none, no
history), then `{"event":"ready","last":<last id>}`, then streams new events:

```json
{"event":"notification","id":42,"at":1795000000000,"kind":"blocked",
 "title":"roamgate: Claude wants Bash","body":"bun run test",
 "tag":"[\"roamgate-task\",\"local\",3,\"p_12\"]","group":"roamgate",
 "url":"https://host/#roamgate-task=%7B...%7D",
 "actions":[{"id":"allow","label":"Allow"},{"id":"deny","label":"Deny"}]}
{"event":"notification_clear","id":43,"at":1795000004000,"tag":"[\"roamgate-task\",\"local\",3,\"p_12\"]"}
```

- `title`, `body` and `tag` are the Web Push payload's; `url` is the page the
  service worker's `notificationclick` opens (`/#roamgate-task=<target>`, or
  `/` without a target), absolute on the origin the client opened the
  socket on: behind a reverse proxy on the same machine (`tailscale serve`),
  its `X-Forwarded-Proto` and `X-Forwarded-Host`, trusted from loopback
  peers only; a `*.ts.net` name on the default port is `https`. Events keep
  only the path, so a replay gets the same origin.
  `group` is the workspace label (or id, or connection), `Ranger` for Ranger
  runs. `kind` is `blocked`, `completed`, `review` (an agent's `notify`),
  `work` (a work item for the user), `info` (a script's `roamgate notify`)
  or `ranger_task`; the client switch it obeys is `completed` for completed
  agents and succeeded Ranger runs, `blocked` for the others. A link
  elsewhere (`https://`) is the `url` as it is. `actions` is
  present only on an agent's permission prompt.
- A notification replaces an earlier one with its tag, as on the device.
- `notification_clear` withdraws a tag when its reason is gone: the agent left
  `blocked` (a permission prompt's notification waits for the prompt
  instead), the prompt was answered or went back to the terminal, the pane
  closed, or a browser marked the agent seen (`agent_seen.mark`: the user
  looked at it). It is sent only for a tag still out.
- Ids are one monotonic sequence for both events, kept across restarts. A
  `since` above the last id means the server lost its feed: the
  notifications it still holds are replayed (no clears).
- Action: `{"op":"action","id":42,"action":"allow"}` answers the agent's
  permission prompt (`allow` or `deny`, the browser card's `prompts.answer`),
  replied `{"event":"action","id":42,"ok":true}` (then the clear) or
  `{"event":"action","id":42,"error":"gone"|"unknown"}`.
- Liveness: the server sends a WebSocket ping every 25 s and closes a client
  silent (no pong, no message) for 70 s with 4000; the client may also send
  `{"op":"ping"}`, answered `{"event":"pong"}`. Logging out closes the
  login's sockets with 4001. Client messages over 4 KiB are ignored.
- Storage: `notifications.json` in the data directory
  (`ROAMGATE_NOTIFICATIONS_PATH`), the last 200 events of the last 24 hours.
- Diagnostics: the `bridge.notifications` log scope records each socket's
  open (peer address), hello (client, `since`, preferences, events replayed,
  last id) and close (code, reason, lifetime) at info, and each event sent
  (id, kind, tag, client count) at debug. The `bridge.notifications.status`
  RPC returns the last id, the stored event count, whether an `android` client
  counts as connected, and each open socket's client label (null before its
  hello), address, `connected_at`, `last_seen`, `silent_ms` and preferences.

Web Push suppression: a native app has no Web Push subscription, and a push
endpoint (FCM for every Chrome) does not tell which device it is, so the
server cannot match the app to its phone's browser. Each browser chooses
instead: the device preference `quietWithAndroidApp` (**Don't send Web Push
while the Android app is connected** in the settings) skips that browser while
any `android` client of the feed is connected and heard from within 70 s.
There is one login, so any such client counts.

### Script notifications

`roamgate notify --title T [--body B] [--url URL] [--tag TAG]` lets a
script on the machine (a timer, a cron job) tell the user something. It
posts the agent socket's `script_notify` (the local socket, as `roamgate
phone` does; access is the socket file's), which needs no pane or session
and touches no Work item. The notification is kind `info` on the feed and
goes to Web Push like the others, under the `blocked` switch (the user
asked for it). `url` is what a tap opens: an `https://` link, which the
service worker opens as it is, or a page of the app (`/#...`). `tag` stands
as the notification's pane (`["roamgate-task","roamgate-notify",0,
"notify:<tag>"]`), so a newer one with the same tag replaces it on the
devices and in the feed; without a tag each stands alone. Title 200
characters, body 2000, url 2048, tag 64 (letters, digits, `-_.:`).

At most 20 go through an hour (a sliding window, in memory), apart from the
agents' notifications and the Companion's cap: past that the socket answers
`{"notified": false, "dropped": "rate"}` and logs a warning, and the
command still exits 0 so the script carries on. It exits 1 when Roamgate is
not running (no socket, or none answering) or refuses the notification, and
2 on a usage error.

### Phone jobs

Agents install, launch, screenshot and read the logs of apps on the user's
phone through the Roamgate Android app, wherever the phone is: the app's
notification feed socket (above) carries the jobs, so no adb, no shared
Wi-Fi and no access to the phone beyond these four actions. The home keeps
them (`crates/roamgate-phone`, served by the core's
`families/standalone/phone.rs`); a node has none.

**The device.** The app's hello names its phone:

```json
{
  "op": "hello",
  "since": 41,
  "client": "android",
  "device": {
    "id": "9f1c0a7e5b2d",
    "name": "Pixel 8",
    "model": "Pixel 8 Pro",
    "sdk": 35,
    "app": "0.9.1",
    "jobs": true
  }
}
```

`id` is 8 to 64 letters, digits, `-` or `_`, made once per install; `jobs`
is the app's **Let agents install and test apps** setting, off by default:
only `true` allows jobs. `{"op":"phone_device","device":{...}}` says it
again without reconnecting (the setting changed); turning jobs off refuses
the device's unfinished jobs. A device is online while a feed socket that
named it is open (the feed's heartbeat drops a silent one); the home
remembers the last 20 devices.

**A job.** After the hello's `ready`, when an agent makes one, and again on
each later hello until it ends, the device is sent each unfinished job:

```json
{
  "event": "phone_job",
  "job": "0123456789abcdef",
  "kind": "install",
  "at": 1795000000000,
  "expires_at": 1795001800000,
  "agent": "Claude in roamgate",
  "apk": {
    "url": "/api/phone/apk/<sha256>.apk",
    "sha256": "<sha256>",
    "size": 4194304,
    "package": "net.example.app",
    "version_code": 12,
    "version_name": "1.2",
    "file_name": "app-783fbfc.apk"
  },
  "notes": "Faster start\nA settings page\nand 2 more"
}
```

`kind` is `install` (with `apk`, and `notes` when there are some), `launch` (`package`, `activity` when
named: a class `.Settings` or a component `net.example.app/.Settings`;
else the package's launch intent), `screenshot`, or `logs` (`package`,
`since` in ms or null). `agent` is who asked, for the phone's notification.
Launch and logs jobs reach only apps Roamgate installed there: the home
remembers, per device, each package a done install job put on it
(`installed` in `phone/state.json`; a later refused or failed install keeps
it), and `phone_run` refuses (403) a launch or logs of any other package,
and a launch `activity` given as a component of another package
(`other.pkg/.X`). The app checks the same on its side.
The app runs a job once however often it is sent (by `job`), and only
jobs of the socket of the server it signed in to: `apk.url` is a path on
that origin, never another host.

- Install notes: what is new, for the install's notification (the first
  line collapsed, all of them expanded): plain text, one change per line,
  500 characters at most. They are the agent's `notes` when it gave some;
  else "First install" when no install job put that package on that
  device yet; else the subjects of the commits between the device's last
  done install of the package (`last_installs` in `phone/state.json`: its
  commit, checkout and notes) and this one's commit, newest first, four
  of them then "and N more" (`git log --no-merges` in the checkout); none
  when either commit is unknown or they are the same. The commit is
  `phone_run`'s `commit` (a revision), else a word of the APK's file name
  that is 7 to 40 hex digits (`gym-783fbfc.apk`, `-g783fbfc` of `git
  describe`), resolved with `git rev-parse` in `repo`, else `cwd`, else
  the APK's directory, on the asking pane's host; the job keeps its full
  id (`commit`, `repo`) and its `notes`, which the agent's answer shows.
  Cases in `contract/vectors/phone-install-notes.json`.
- Install: `GET /api/phone/apk/<sha256>.apk` with the login cookie, the
  sha256 and size checked before Android's PackageInstaller
  (`REQUEST_INSTALL_PACKAGES`, granted once) installs it. The first install
  of a package shows Android's confirmation, through a notification so it
  is one tap; from Android 12 an update of a package Roamgate installed
  needs none (`setRequireUserAction(USER_ACTION_NOT_REQUIRED)` with the
  `UPDATE_PACKAGES_WITHOUT_USER_ACTION` permission). Every
  install shows a notification naming the agent and the APK, and the app
  lists what it installed, with Uninstall.
- Screenshot: MediaProjection. Android asks the user once per test run;
  the app keeps the projection for the next screenshots until the user
  stops it or none came for 10 minutes.
- Logs: Android lets an app read only its own logcat, so an app under test
  writes its log to the Roamgate app's content provider
  `content://net.ts.roamgate.phonelog`: method `log` with the line as the
  argument (or `insert` with a `text` value). Android names the calling
  package, so an app writes only its own log, and only packages Roamgate
  installed for an agent are heard (others get `ok=false`). Each entry is
  kept with its time in ms; a logs job returns the entries since `since`,
  the newest 4 MiB. Crash reports the user sends from Android's crash
  dialog (`ACTION_APP_ERROR`, sent to the installer) go in the same log.
  On Android 11 and later the app under test declares
  `<queries><provider android:authorities="net.ts.roamgate.phonelog" /></queries>`
  in its manifest, then logs with:

  ```kotlin
  fun roamgateLog(context: Context, line: String) {
      runCatching {
          context.contentResolver.call(
              Uri.parse("content://net.ts.roamgate.phonelog"), "log", line, null)
      }
  }
  ```
- Upload, before the result: `PUT /api/phone/jobs/<job>/file` with the
  cookie and `X-Roamgate-Device: <id>`, a screenshot as `image/png` or
  `image/jpeg` (20 MiB at most, checked by its signature), logs as UTF-8
  `text/plain` (4 MiB). 204; 403 another device's job, 404 no such job,
  409 finished or a job without a file, 413, 415. Again replaces it.

The app says how far it is, `{"op":"phone_status","job":"...","stage":S}`
with `received`, `downloading`, `installing`, `awaiting_user`,
`awaiting_consent` or `running` (answered only when refused:
`{"event":"phone_status","job":"...","error":"unknown"|"finished"|"invalid"}`),
and ends it with `{"op":"phone_result","job":"...","status":"done"|"refused"|"failed","reason":"..."}`
(`refused`: the user said no; `failed`: with the reason), answered
`{"event":"phone_result","job":"...","ok":true}` or with `error`
`unknown`, `finished` (already ended: drop it), `no_file` (a screenshot or
logs said done before their upload) or `invalid`. The app keeps a result
until it is answered and sends it again after a reconnect. A job not
finished 30 minutes after it was made times out (`timed_out`: "the phone
stayed away" or "did not finish it"); a connected phone is told
`{"event":"phone_job_cancel","job":"...","reason":"timed_out"}`.

**The agents' side.** Only the user's own sessions make jobs: the agent
socket's `phone_devices`, `phone_run` and `phone_job` (no browser RPC
makes one). `phone_run` takes `kind` and its fields, `device` (an id, its
start or a name; by default the only phone allowing jobs, or the only one
of those online) and `wait`; `install` takes `notes`, `commit` and `repo`
(install notes, above), and its `apk_path` is read on the asking
pane's host (an SSH host's through its connection, 256 MiB at most; 512 MiB
here), relative to `cwd`, its manifest read for the package, versionCode,
versionName and launcher activity (refused when it is no APK), and kept by
its sha256. A run waits for the result while the phone is online, `wait`
seconds (90 for an install, 45 otherwise, 100 at most, under the clients'
120 s), and answers at once when it is away: `{job, message}`, the job's
`status` (`queued`, `sent`, `running` with its `stage`, `done`, `refused`,
`failed`, `timed_out`), `reason`, and for a done screenshot or logs
`file`, a path on the asking pane's host (an SSH host gets a copy in
`~/.cache/roamgate/phone/`), with the logs' last 16 KiB as `text`;
`message` is one line saying where the job is and how to wait again
(`phone_job {job}`). The Claude mod's and AGY's tools `phone_devices`,
`phone_install`, `phone_launch`, `phone_screenshot`, `phone_logs` and
`phone_job`, and `roamgate phone ...` (exit 75 while a job waits), send
them.

Storage: `phone/state.json` in the data directory (version 1: the devices,
with the packages installed on each, and the jobs), `phone/apks/<sha256>.apk` and `phone/files/<job>.<ext>`,
private. Finished jobs and their files go after a day (200 kept at most),
an APK no kept job needs an hour after it was written; at most 50
unfinished jobs per device. The `bridge.phone` log scope records each
device's hello (jobs, pending, refused) and each job queued, finished or
timed out.

## SSH transport

Unix SSH runtimes run one OpenSSH process forwarding both sockets into a private
temporary directory. Readiness needs a control `ping` and render handshake.

The control socket is reached through a relay the tunnel runs as its remote
command (`python3`, inline, see `crates/roamgate-exec/src/ssh/herdr_relay.rs`). Herdr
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
fish, that sshd does not run them in), with a watchdog that kills the session's process group (sshd gives
each session its own) two seconds past the deadline, and goes away when the
command ends; PowerShell commands for Windows hosts run as they are. A
client killed here frees its slot at once, but the host's session is still
counted against the destination's slots until that remote deadline.

Long-lived sessions (the agent history stat watcher, a chat's `!` shell
command) never wait for a slot: they take one of at most two of the eight
while one is free with nobody queued, and otherwise run on a connection of
their own, so they never starve short commands. Port forwards (the Herdr
tunnel, the review agent's `-O forward`) are not sessions, and conversation
holders reach the host through Herdr's forwarded socket. One master per
runtime is kept: a second would add a login and its lifecycle for sessions
that the retry and the streams' own connections already cover.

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

Production builds embed the frontend into one Rust executable
(`cargo xtask package`). Release binaries,
archives, checksums, and update manifests all use the `roamgate` name;
missing or legacy manifests fail closed. Publishing needs every target of
`targets.toml`. Old clients need [manual migration](./DEPLOYMENT.md#transition-from-herdr-studio--herdr-gui).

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
