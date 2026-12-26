# Contract changes

Each change of the server's observable surface after the freeze is logged
here, newest first, in the same commit as the change: a section per contract
version with the inventory digest the check computes (`inventory: <sha256>`,
also in `contract.json`), what changed, and the family it concerns, so the
Rust owner of that family can take it over.

## 1.152

inventory: 519bcb4aae31c7aca0229a701e7649282ddede2533af0a4bc75a9c73581af576

- `bridge.native` adds `options` and `configure` for per-chat agent settings.
  DeepSeek Harness joins the built-in agents. Its ACP picker, Kimi Code's
  and Pi's RPC picker refresh reasoning options after a model change.
  Native Chat starts Pi with its own tools, including edits and shell commands.
  State and `native_chat` updates include settings on supported agents and
  bounded tool inputs, results, timing and status on new tool messages.

## 1.151

inventory: 519bcb4aae31c7aca0229a701e7649282ddede2533af0a4bc75a9c73581af576

- `bridge.native` adds an optional socket watch to `state` and an `unwatch`
  operation. The front pushes revision-based `native_chat` updates to that
  socket while it watches the chat.

## 1.150

inventory: 3a98a632ca77643c1bbe7aba363b5e31f1094ad2cfd207f25ec6158da3b77b7a

- `bridge.native` adds `attachment_chunk`, accepts attachments on `send`
  and reads a saved image with
  `attachment` in its owning chat. The front stores files under
  `data:local-attachments` and keeps their metadata in the user message.

## 1.149

inventory: 69d20306998de17377fa262874b996065fded057bb40e2633d0c1aa88e1e966a

- `bridge.native` lists workspace checkouts and tabs in creation order.
  `create_worktree` adds or links a Git checkout with its first chat.
  `create_tab` starts a separate conversation in an existing checkout.
- Storage adds `data:local-workspaces.json`. Older chats keep their identifiers.

## 1.148

inventory: a894ec03994b615753433386481c95ce34bb2b54cfc0f1a03cc673e916dfbbd4

The home front runs local conversations without a Herdr pane.

- Browser RPC and core reverse call `bridge.native` manage projects,
  read-only files and diffs, messages, approvals, interruptions and archives.
- A fresh server waits for `connections.list` before connecting the default
  local Herdr profile. Doctor skips an absent optional terminal server.
- Storage adds `data:local-chats` and the optional `data:local-acp.json`.
- The front starts Codex, Claude Code, Pi and ACP agents over stdio.

## 1.147

inventory: c686af66ccfa70a1fd1551732a46f360bb372ecd35d7f417d02c519fcf82f8ac

- In agent_profiles, a manual `agent_profile.switch` blocked solely by
  background work queues the switch. `agent_profile.get` reports `queued`
  until the switch succeeds, expires after a day or is cancelled. A new
  request replaces the old one. Pass `cancel: true` to cancel or
  `queue: false` to refuse immediately. `session-profiles.json` retains
  pending requests across restarts.
- In agent_chat, `agent_chat.models` lists AGY's own model options.
  After changing agents, `agent_profile.get` reports the running agent
  and model and omits stale Claude launch and usage information.
- In limit_resume, `limit_resume.skip` applies to the recorded reset.
  A structured rate-limit failure on a background task produces a
  blocked `roamgate.task_notification` and a notice in conversation mode.
  `limit-resume.json` retains the last 50 notified task keys per session.
  These notices do not initiate a turn.

## 1.146

inventory: c686af66ccfa70a1fd1551732a46f360bb372ecd35d7f417d02c519fcf82f8ac

- A branch's own commits counted, and listed on demand.
  `bridge.work.branch` takes `commits` (default true; false: count
  them without listing them); its `stack` carries `count` (its own
  commits, merges left out) and `commits` only when listed. Merge
  commits are neither counted nor listed. The default branch, when its
  tip is not in the branch's first-parent history (merged back in, or
  moved on), is as far as the first commit of that history it reaches,
  so a branch that merges main back in sits on main, not on an old
  branch at a commit of main's below its fork. The board's item shows
  the count and lists the commits once it is tapped. New asset
  `sh/branch-distance.sh`. Family: work.

## 1.145

inventory: c686af66ccfa70a1fd1551732a46f360bb372ecd35d7f417d02c519fcf82f8ac

- Branch links in a stack. A work item's `branch` link takes an optional
  `base` (the branch it sits on; given again in `add_links`, it replaces
  the link's). New `bridge.work.branch {item, link}`: the link's checkout
  and the branch as it is now (`stack`: `{branch, headSha, base,
  baseFrom, commits, more?}`, null when its checkout cannot say), its base
  the link's while it is a branch there, else the nearest local branch
  below its tip (the default branch's remote-tracking ref counting too),
  else the default branch; its own commits newest first, 50 at most. The
  board's item shows them, read again while shown, and a Review action on
  its card and detail. `review.open` with `head` takes `base` too, and
  compares the branch with that same stack base rather than the default
  branch; the review records `stack: {asked?}`, is the one review of that
  branch (opening it again with another base moves it, comments with it),
  and its `state`, `diff` and `commits` reads move it to the branch's base
  of the moment when its stack moved (every 5 s at most). Core channel:
  `work.branch_stack`, `review.host`'s `loadStackBase` and
  `review.connection`'s `readStackBase`. Families: work, review.

## 1.144

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

Every file of a checkout, for the Files viewer's fuzzy finder.

- rpc `file.search` `mode: "paths"`: lists every file name (`git ls-files`,
  tracked then untracked but not ignored, hidden ones with `show_hidden`)
  with no query to match (`query` may be empty), cut at 50,000 instead of
  100. Family: file.

## 1.143

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

The review's diff asks the language servers. Family: lsp.

- `lsp.status`, `lsp.definition`, `lsp.references`, `lsp.hover` and
  `lsp.symbols` take `root`: another repository of the workspace than its
  checkout (authorized as git.diff's `root`), whose server answers for a
  path relative to it.
- `lsp.definition`, `lsp.references` and `lsp.hover` take `text`, the line
  the caller shows at the position: when the server's file has another
  text at that line, nothing is asked and the call fails with "this place
  is not known to the language server: its file differs from the review
  here".
- `lsp.status` with `head: true` adds `head`, the checkout's HEAD commit.

## 1.142

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

Roamgate's rules and skill put new tasks on the Work board first.
Families: work, agents.

- The "# Roamgate" rules every agent session receives (the Claude mod's
  system prompt, maki's, AGY's) gain a first Work bullet before "Work
  items you own": every task the agent starts or delegates (a request, a
  subagent, a bug it fixes, a follow-up) gets its item with `work_add`
  before or as the work starts, in Doing, owned by it (and the subagent's
  task id), one per task, then Verify with an ask, For you with an ask, or
  Done. Vector `mod-tool-requests.json` holds the text.
- The installed skill (`contract/assets/skill/SKILL.md`) opens with the
  same rule, in its own section.

## 1.141

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

A workspace pinned to a project, and an empty project deleted. Same
inventory.

- tool `work_project` takes `pin_workspace` (`CONNECTION/WORKSPACE`): that
  workspace's board is the project's whatever its folder, repository or
  name, a pin winning over the coordinator's project and the folder's. A
  workspace is pinned to one project: pinning it elsewhere unpins it.
  `unpin_workspace` undoes it. The connection must know the workspace
  then: its label is kept, and matches when Herdr gives it a new id.
  Family: work.
- storage `data:work` projects gain `workspaces`:
  `[{connectionId, workspaceId, label}]`, absent when empty. Family: work.
- tool `work_project` takes `delete: true`: an empty project with no
  subprojects is removed; one with items or subprojects is refused
  (`conflict`). Family: work.
- `work_list {boards: true}` marks a pinned workspace's board `pinned`,
  and a project line lists its `pinned` workspaces. Family: work.

## 1.140

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

- Install notes. Agent socket `phone_run` install takes `notes` (what is
  new, plain text lines, 500 characters at most), `commit` (the revision
  the APK was built from) and `repo` (its checkout); without `commit`, a
  7 to 40 hex digit word of the APK's file name names it. Without
  `notes`, the server derives them: "First install" when no install put
  the package on the device, else the subjects of the commits between
  the device's last done install of it and this commit (four, then "and
  N more"), else none. The `phone_job` event of an install carries
  `notes`; the job's view shows `notes` and `commit`. Storage
  `data:phone`: jobs keep `notes`, `commit`, `repo`; devices keep
  `last_installs` (package, commit, repo, notes, job, at). Tool
  `phone_install` takes `notes`, `commit` and `repo`, `roamgate phone
  install` `--notes`, `--commit` and `--repo`. Vectors in
  `contract/vectors/phone-install-notes.json`. Family: phone.

## 1.139

inventory: f884b470685bb902185311f92267f05e329c6434da1e49dbc870f8f4f4e78b33

- New CLI command `roamgate notify --title T [--body B] [--url URL]
  [--tag TAG] [--json]` and agent socket command `script_notify {title,
  body?, url?, tag?}`: a script on the machine sends the user an
  informational notification (feed kind `info`; devices and feed
  clients let it through under the switch of the alerts that need the
  user, `blocked`), on no pane or session and with no Work item. A
  tap opens `url` (an https link, or a `/#...` page of the app); a newer
  one with the same `tag` replaces it. 20 an hour; past that the socket
  answers `{notified: false, dropped: "rate"}` and logs a warning, apart
  from the agents' and the Companion's caps. The command exits 0 when sent
  or dropped, 1 when Roamgate is not running or refuses, 2 on usage. The
  service worker now opens any https link a notification carries, not
  only YouTube's. Family: notifications.

## 1.138

inventory: 812dbc3b334306544984bf3554f98ea4efb5d535460ff777e81aa7bd378f4088

A handover to conversation mode takes over a session another conversation
holds in the background instead of refusing it.

- `agent_chat.handover` (and the automatic hand-over of a Claude started in
  a pane, and `fg` of a suspended conversation): when another pane's lease
  holds the session but no holder shows it there (or that pane now runs
  another session), that conversation is let go once it is idle (its
  process stops, its lease goes) and the handover goes on. While it works,
  the refusal is `The session's background conversation is working; it is
  taken over once it is idle` (the automatic hand-over tries again). A pane
  that shows it still refuses, now naming it: `Conversation mode already
  owns this session in pane <pane>; switch it back to the terminal there
  first`. Family: conversation.

## 1.137

inventory: 812dbc3b334306544984bf3554f98ea4efb5d535460ff777e81aa7bd378f4088

A subagent whose spawn failed keeps what it was asked. Family: agents.

- A session's task of kind `agent` or `teammate` whose Agent call failed
  before it started (an unknown agent type, a refused call: no `agentId`)
  carries `prompt`, the prompt the call gave (its first 4000 characters),
  beside its `summary` (the call's error). The web shows both, with the
  task's type, in place of an empty conversation.

## 1.136

inventory: 812dbc3b334306544984bf3554f98ea4efb5d535460ff777e81aa7bd378f4088

The agent switcher asks the host again before it refuses.

- rpc `agent_chat.switch_agent` never refuses from a kept answer: a host
  that did not have the agent is asked again at the switch, so an agent
  installed since moves the conversation at once. A start that finds no
  program asks the host too; when the probe finds it there, the switch says
  the start's own words instead. Family: agent_chat.
- rpc `agent_chat.switch_agent`'s refusal says where it looked: "Maki
  wasn't found on Mac (looked for maki on PATH and
  /Users/me/.local/bin/maki); staying on Claude", or "(looked for maki on
  the pane's PATH)" when only the start could tell. Family: agent_chat.
- rpc `agent_chat.agents`: an agent the host has is kept five minutes, one
  it does not have thirty seconds, per connection and program. The probe
  runs as one `sh -c` line, so a login shell that is not POSIX (fish) tells
  too; a probe whose shell failed (the session's folder gone, a shell
  error) says null, never not installed. Family: agent_chat.

## 1.135

inventory: 812dbc3b334306544984bf3554f98ea4efb5d535460ff777e81aa7bd378f4088

- New `terminal.history_rows` (`terminal_id`, optional `lines`, at most
  1000): the last rows of an attached endpoint terminal's history, coloured
  (`text`, rows separated by newlines), read through Herdr's `pane.read`
  (source `recent`, format `ansi`) without moving anybody's view. The
  browser keeps them and scrolls through them locally, while its
  `terminal.scroll` still moves the pane's view. A legacy terminal is
  refused. Family: terminal.

## 1.134

inventory: 9ed855976f72d628ea61c17ca7249ecaa199a50c14dda43ce96f6818baa1e8e9

A running Claude conversation moves to another account in place again.

- storage `data:accounts`: `accounts/claude-sessions/<session>/`, a
  running Claude conversation's own configuration directory linked to its
  account (on macOS with its own Keychain item), with
  `.roamgate-account`, `.roamgate-holder` and `.roamgate-claude-code` (the
  Claude Code version it started, 2.1.223 or later); repointed under
  Claude Code's own locks on it (`.oauth_refresh.lock`,
  `.storage-write.lock`, `<session>.lock`). Family: agent_profiles.
- wire `roamgate node accounts`: the request's `swaps` (`session`,
  `from`, `to`) and the reply's `swaps` (`swapped`, or `refused` with
  `error`). Family: agent_profiles.
- exec `program claude`: `claude --version` in the pane holder before a
  conversation starts on an account (a native install's file name says it
  otherwise); `program security`: `delete-generic-password` for a session
  directory's own item. Family: conversation, agent_profiles.

## 1.133

inventory: 9ed855976f72d628ea61c17ca7249ecaa199a50c14dda43ce96f6818baa1e8e9

Language servers on SSH checkouts listed for their host.

- env `ROAMGATE_LSP_TRUSTED_SSH_CHECKOUTS`: `HOST:/absolute/path` entries
  separated by `;`, `HOST` the SSH profile's destination exactly. An SSH
  workspace's checkout runs its language server on that host, over SSH,
  when the checkout and a path listed for the host, both resolved on the
  host, are the same directory; unset denies all, as before.
- rpc `lsp.status`, `lsp.definition`, `lsp.references`, `lsp.hover` and
  `lsp.symbols` on such a checkout answer as on a local one (locations
  without their line text, as before); on any other SSH checkout they
  answer `unavailable` (`lsp.status`) or an error, as before. Family: lsp.
- exec `program ssh`: the trust check, the probe and the servers
  (`cd ROOT && exec ARGV`) on the host.

## 1.132

inventory: b9b3ece56503cb5bdf97d2d7685791f32ce5e10f7accce6dd30105b5d4ff93ca

The Hours view's day at once.

- rpc `bridge.time_report` `day`: answers with the day as last shown (this
  server's copy, else the provider's `stored DATE`) and `checking: true`,
  and checks it in the background: the input is built again and the
  provider asked only when it changed. A change of the day or a mapping
  drops the copy. Process `time_report` provider: `stored DATE`, optional.
  Family: bridge.time_report.

## 1.131

inventory: b9b3ece56503cb5bdf97d2d7685791f32ce5e10f7accce6dd30105b5d4ff93ca

A sidebar group's coordinator.

- rpc `bridge.work.coordinator.brief`: gives a group's new coordinator its
  first message (the workspaces it coordinates, their sessions, its Work
  project), delivered in the background once its agent takes messages.
  Family: bridge.work.
- storage `settings.json` `workspace_tree`: a group node names its
  coordinator's workspace (`coordinator`, a workspace ref), set or cleared
  with the `set_coordinator` operation of `bridge.workspace_tree.apply`.
  Family: bridge.workspace_tree.

## 1.130

inventory: 4b2cfe9f27c87f8c518d5da31269cf5e49e052004fb3d6fe9f2309315482ac6c

Reactions on a conversation's messages.

- rpc `agent_chat.react`: puts an emoji on a message of the pane's
  conversation (`on`, by default) or takes it off; replies with the
  session's reactions. Family: agent_chat.
- push `event:agent_chat.reactions`: the session's reactions changed, all
  of them. `AgentChatState.reactions` has them on a subscription. Family:
  agent_chat.
- storage `data:conversation-reactions`: one file per agent session.
  Family: conversation.
- The reactions not told yet go to the agent before the user's next
  message (a turn's or one that steers it), as a `<roamgate-reactions>`
  block that the history shows as a "reactions" notice
  (`injectedMessage`, vectors `vectors/agent-message.json`). Family:
  agent_sessions.

## 1.129

inventory: 8b0d8d4fa516fe96f5a87cfce03239af4e1a168fe5eed46475c896c785ba2ded

- rpc `review.diff`'s params name what the browser already sends:
  `summary`, `first`, `commit`, and `base`, `head` and `files` for files
  read whole. No behaviour change. A comparison (`compare`) is its two
  trees' diff, two versions with no ancestry between them included, and
  lists no commit: `first` answers all its changes (`view: null`).
  Family: review.

## 1.128

inventory: 8b0d8d4fa516fe96f5a87cfce03239af4e1a168fe5eed46475c896c785ba2ded

Language servers in the Files viewer.

- rpc `lsp.status`, `lsp.definition`, `lsp.references`, `lsp.hover` and
  `lsp.symbols`: a file of a workspace (authorized as `file.read`
  authorizes it, inside the checkout) asks the language server of its
  language and project (rust-analyzer, clangd, typescript-language-server,
  pyright, pylsp, gopls) in an explicitly allowed local checkout, started through
  `lspmux client` when lspmux is configured there, else directly, and
  stopped after 10 idle minutes. `lsp.status` gives its state
  (`stopped`, `starting`, `indexing` with the server's progress, `ready`,
  `failed`, `unavailable`); `start: true` starts it. Locations are
  relative to the checkout inside it, absolute outside, with their line.
  Routed by the workspace family (`wire/families.json`). Family: lsp.
- env `ROAMGATE_LSP_PATH`: directories searched first for the servers.
- env `ROAMGATE_LSP_TRUSTED_CHECKOUTS`: exact local checkouts authorized
  by the operator to start language-server processes; unset denies all.
- exec `program lspmux` and the servers' programs.

## 1.127

inventory: 40d27f0453574d91d5e409793e09db5d99e91d3fff6ec8249a9e0fa2f874237b

The account chain takes model steps.

- settings `profiles.chain`: `accounts` and `lines` take `model:<family>`
  (lower case, `[a-z0-9][a-z0-9-]{0,39}`), never `preferred` nor
  `last_resort`; the chain's error names model steps. A Claude
  conversation whose launch profile sets `ANTHROPIC_BASE_URL`, with the
  family among that endpoint's models, switches live to its newest
  `gpt-<version>-<family>` there, on your own Codex usage; a usage-limit
  move onto it sends `continue`. Logged in `accounts/switches.jsonl` with
  `to: "model:<family>"`. Family: agent_profiles.
- storage `data:accounts`: `accounts/model-steps.json`, the sessions on a
  model step and the model choice each replaced. Family: agent_profiles.
- wire `internal.conversation.set_model`: the chain's switch of a running
  agent's model. Family: conversation.
- vectors `vectors/agent-profiles.json`: `chainModelStep` and model steps
  in the chain's normalization.

## 1.126

inventory: 40d27f0453574d91d5e409793e09db5d99e91d3fff6ec8249a9e0fa2f874237b

Ranger's chat loads a page at a time.

- push `event:assistant` and the snapshot replies of `bridge.assistant.*`
  (`get`, `select_session`, `send`...): a page carries the chat's last 20
  messages, and `AssistantSnapshot.earlier_messages` counts the older ones.
  A finished tool call whose arguments and output pass 256 bytes comes without
  them and with `details: true` (`AssistantToolActivity.details`). The
  saved state is unchanged. Family: bridge.assistant.
- rpc `bridge.assistant.messages`: up to `limit` (1 to 50) messages before
  `before` in the open chat (`session_id`), with the count of those still
  earlier. Family: bridge.assistant.
- rpc `bridge.assistant.tool`: a tool call's arguments and output, whole.
  Family: bridge.assistant.

## 1.125

inventory: aac052e474622ef57e85d45f4c1933ab73e091b7dec088e9365c66a88a758d54

Ranger reachable from the Claude app.

- storage `data:settings.json`: `ranger.remote_control` on keeps Ranger's
  chat in one `claude -p` kept open (stream-json, input left open,
  `--replay-user-messages`) on Ranger's account with Claude as installed
  (no ANTHROPIC_BASE_URL: Remote Control only reaches api.anthropic.com).
  Remote Control is turned on through the control protocol
  (`remote_control`, named "Ranger", `keep_session_on_exit`, the kept
  session reattached). The session restarts on another model, effort,
  approval, account or chat. A message the session replays that Ranger
  did not write (one sent from claude.ai/code or the Claude app) joins the
  running turn as a steer, or between turns is sent as the user's
  message of Ranger's chat (queued behind a running turn) whose turn
  takes over the session's answer. Family: assistant.
- storage `data:assistant`: `claude/remote-control.json`,
  `{bridge_session_id, session_url}`. Family: assistant.
- rpc `bridge.assistant.*` and push `assistant`: the snapshot's
  `remote_control`, `{state (off, starting, connecting, connected or
  failed), name, account?, session_url?, detail?}`, on Ranger's own chat.
  Family: assistant.

## 1.124

inventory: aac052e474622ef57e85d45f4c1933ab73e091b7dec088e9365c66a88a758d54

Ranger's Claude Code runs on an account of its own, never moved by the
account chain.

- rpc `settings.ranger.get`, `settings.ranger.update`: settings.json's
  `ranger` section, `{account, remote_control, accounts}`: the Claude
  account profile Ranger's Claude Code runs on (null: the default profile
  on your own sign-in), whether its session is reachable from the Claude
  app, and the Claude account profiles it can run on. An update takes
  `account` (a Claude account profile's name, kept as the profile names
  itself, or null) and `remote_control`. Family: settings.
- storage `data:settings.json`: the `ranger` section, `{account?,
  remote_control?}`. Ranger's turns and scheduled runs on Claude Code
  start in that account's directory (CLAUDE_CONFIG_DIR) through the
  default launch profile; at its usage limit the turn fails with
  "Ranger's account <name> has reached its usage limit (resets in ...).
  Ranger stays on <name>: it does not move to another account." Family:
  assistant.

## 1.123

inventory: ff2ab38ce8611d0b35ea7617e1955ba5dc8cf9d30c15a2008d00ba497d18ae6e

A switch of agents converts the conversation instead of summarizing it.

- storage `file:converted-agent-session`: at `agent_chat.switch_agent`,
  the outgoing agent's whole transcript is written as a new session of
  the incoming agent's own (Claude's JSONL, maki's JSONL, AGY's SQLite;
  Codex's rollout ready for its driver), which it resumes; its first
  message is a short `roamgate-continuation` note (where the history
  comes from, the jobs Roamgate runs, the calls a switch cut off, what
  was left out for length). Without a writer or a transcript, or when
  the write fails, the history goes as the continuation message as
  before; so does it when the agent opens another session instead of
  the written one. The reply's `from_seq` is 1 and `reused_session`
  false for a converted session. Family: conversation.
- vectors `vectors/session-convert.json`: the writers' golden files, read
  by roamgate-agents.

## 1.122

inventory: 2a8293a45ceeb00b99d12f6aadacdab8fe2afa5b6384579815861848640838f1

Conversation mode drives Codex.

- schemas `ConversationAgent` (shared/agentChat.ts): `codex`, driven over
  its app server (`codex app-server`, JSON-RPC on stdio: threads, turns,
  approvals, `model/list`): `agent_chat.state`, `subscribe`, `handover`
  leases and `switch_agent` name it; `agent_chat.agents` lists it.
  `AgentChatCapabilities.slashCommands`: `codex` (its chat offers /model,
  /effort and /mode). Family: conversation.
- storage `data:settings.json`: `conversation.fallback_agent` may be
  `codex`. Family: settings.

## 1.121

inventory: 2a8293a45ceeb00b99d12f6aadacdab8fe2afa5b6384579815861848640838f1

maki's tool calls read in plain words.

- vectors `tool-summary`: maki's `batch` says its calls, "N tools: ...",
  each as it would read alone (its bash, read, write, edit, grep, glob,
  web and task calls as Claude's, the others by name and argument);
  `todo_write` reads as TodoWrite, `task` as Task. The history's tool
  entries (`agent_history.get`, `agent_task.get`) carry these summaries.
  Family: agent_sessions.

## 1.120

inventory: 2a8293a45ceeb00b99d12f6aadacdab8fe2afa5b6384579815861848640838f1

maki's subagents are tasks with their own transcript, and what maki writes
into the user's turn is not shown as the user's words.

- rpc `agent_tasks.get`, `agent_task.get` and the workspace tree's task
  summaries: a maki session's `task` calls (alone or in a `batch`) are
  `agent` tasks, `agentId` the `sub_msg` stream maki records for each
  (named in the meta's `subagents`, else the call's id), completed by a
  foreground call's result or by the observation maki writes when a
  background one ends (`settles: {task, end}`), its result the summary.
  `agent_task.get` pages the subagent's own messages (its stream; else
  its prompt and result). Family: agent_sessions.
- rpc `agent_history.get` (and its stream): maki's `context_update`
  messages are a `context` notice ("Model: provider/model"), a background
  task's observation a `task` notice with its result, and its internal
  receipts and empty nudges are left out; none is a user message. Times
  are each message's own `created_at` (maki 0.7). Family: agent_sessions.
- rpc `agent_session.get` and its kin: a maki pane's live session is the
  one its process holds open only once that session has a log (maki 0.7
  locks a new one first). Family: agent_sessions.

## 1.119

inventory: 2a8293a45ceeb00b99d12f6aadacdab8fe2afa5b6384579815861848640838f1

maki runs in an auto mode, as Claude and AGY do: Roamgate's own, maki's
build mode with each permission it asks judged by the permission reviewer
before the user is asked.

- schema `AgentChatCapabilities` (shared/agentChat.ts): `slashCommands`
  may be `maki` (a maki chat offers `/mode` and `/model`, which Roamgate
  answers, and refuses maki's TUI commands). Family: conversation.
- rpc `agent_chat.send`: in a maki chat, `/mode build|auto|plan` is
  answered by Roamgate (a `model_notice`, "Maki mode set to auto."):
  `session/set_mode` with maki's mode (`auto` runs in `build`). A maki
  session starts in `auto` unless its TUI ran with `--yolo`. Family:
  conversation.

## 1.118

inventory: 2a8293a45ceeb00b99d12f6aadacdab8fe2afa5b6384579815861848640838f1

maki panes show their session: Herdr reports a maki pane's agent and state
from its screen, with no session id, and Roamgate reads the directory's
newest maki session (`$XDG_STATE_HOME/maki/sessions/<id>.jsonl`).

- rpc `agent_session.get`, `agent_history.get` and the history stream: the
  agent `maki` (session `source: "maki-local"`, by the directory: the
  newest of the session `cwd_latest.json` names and those whose header
  names it). `agent_session.get`'s `title` is a string where the agent
  names its session (maki's last `meta` title, Claude's), and its
  `stats.token_usage` may carry `cached_input_tokens`. Family:
  agent_sessions.
- vectors `session-trajectory` (maki's records to ATIF; a server's tool
  `server__tool` reads as `mcp__server__tool`) and `token-usage` (maki's
  last `meta` is the running total).

## 1.117

inventory: da5ff941f1cec6069430fdfb96d6e3d14dbd04f4d176e157669620156f368f78

Conversation mode drives maki.

- schemas `ConversationAgent` (shared/agentChat.ts): `maki`, driven over
  ACP (`maki acp`) like AGY: `agent_chat.state`, `subscribe`, `handover`
  leases and `switch_agent` name it; `agent_chat.agents` lists it.
  Family: conversation.
- rpc `agent_chat.models` (conversation): an agent that lists its own
  models (maki's `model` configuration option) offers only those, not the
  Claude profile's. Family: conversation.
- rpc `settings.conversation.get` and `settings.conversation.update`
  (settings): `fallback_agent` may be `maki`. Family: settings.

## 1.116

inventory: da5ff941f1cec6069430fdfb96d6e3d14dbd04f4d176e157669620156f368f78

A launch profile can start maki, on the provider and model it names.

- schemas `AgentProfile` and `ProfileView` (shared/agentProfiles.ts):
  `agent` may be `maki`, and a maki profile's `model` (`provider/model`,
  one word) is the model it starts on; another agent's profile naming a
  model, or a maki profile naming an account, is refused. Family:
  settings.
- rpc `agent_profile.launch`: a maki profile types `maki --model
  <provider/model>` (its program, without a model when it names none).
  Family: agent_profile.
- rpc `settings.profiles.models`: a maki profile's models are what its
  program lists (`maki --no-plugins models`, run here with the profile's
  environment), `source: "maki"`, and `missing` names its `model` when
  maki no longer lists it. Family: settings.

## 1.115

inventory: da5ff941f1cec6069430fdfb96d6e3d14dbd04f4d176e157669620156f368f78

maki sessions get Roamgate's tools and rules, as AGY sessions get them from
Roamgate's AGY plugin.

- rpc `maki_integration.status` / `.install` / `.uninstall` (new,
  connection scope, this machine only): Roamgate's maki integration, in
  maki's configuration directory (`$XDG_CONFIG_HOME/maki`, else
  `~/.config/maki`): `[mcp.roamgate]` in `mcp.toml` (`roamgate-review mcp
  --agent maki`, `ROAMGATE_MCP_RULES=1`, `always_load`), `default =
  "allow"` under `[mcp.roamgate]` in `permissions.toml`, the review skill
  as `skills/roamgate-review/SKILL.md` and Roamgate's rules as a marked
  block of `AGENTS.md`, every other entry kept, written with the trusted
  folders' compare-and-swap; uninstall takes out only those. Reply:
  `available`, `installed`, `current`, `permission`, and `maki_version`,
  `reason` when known. Family: review (the Integrations rows).
- agent socket: a request with `via: maki-mcp` and no `agent` (`roamgate-
  review mcp --agent maki`) is named like the mod's, `Maki` instead of
  `Claude`. Family: review.
- `roamgate-review mcp`: `--agent agy|maki` (AGY without it) says whose
  server it is (its `via`, the tool names its instructions map to); the
  session it runs for is `ROAMGATE_AGENT_SESSION`, else the older
  `ROAMGATE_AGY_SESSION`. Conversation mode's ACP `mcpServers` set the
  former. Family: agent_chat.

## 1.114

inventory: 3096c48a98470f3e0765e7b133be1f5ccaa38fe4539f2a77ed9f3bca43c2d28c

Account tests can set `ROAMGATE_TEST_CLAUDE_STORE=files` to simulate a
file-backed home on macOS in builds with test clock support. An explicit
`ROAMGATE_SECURITY_PROGRAM` still selects the simulated node's Keychain.
Release builds keep the native account store.

## 1.113

inventory: 88b048dad6cf0f07d97c573f729cfb9e9e2c358beec2b46e82129cd9402c778d

The front serves GET and POST /api/notifications/inbox, including the
summary query and shared read state. The task inbox keeps the SQLite
history of the Bun server and checks jump targets against live connections.

Ranger runs HTTP model requests and optional A2A JSON-RPC directly in
Rust. The sidecar command and its environment override are removed. The
update and rollback commands only require a single release executable.
Legacy durable SQLite conversations remain available for read-only import.

## 1.112

inventory: 2ee601f0ccf5dad317af00259ffc5874e7413df6afd89d99ee20da977a33a87c

The Work board keeps the user's order.

- rpc `bridge.work.update` and tools `work_update` (work, voice-work,
  claude-mod): `position`, `top`, `bottom`, `{before: ID}` or `{after:
  ID}` (with `feature: ID` among that feature's steps), puts the item
  there in its column (its state's items in its project's family) by
  giving it a rank; Done refuses it, and so does an item of another
  column without the state. A move alone writes no history line and
  keeps `updatedAt`. Family: work.
- schemas `WorkItem.rank` (shared/work.ts): its place in the user's
  order; a live column sorts the ranked items by it before the others
  (the last changed first), a feature's `steps` and `list`'s items too.
  Family: work.
- storage `sqlite:work/db.rs:items`: a `rank` column, added in place on
  open (user_version stays 1, so an older Roamgate still opens the board
  after a rollback); the record in `data` holds no rank. Family: work.

## 1.111

inventory: 2ee601f0ccf5dad317af00259ffc5874e7413df6afd89d99ee20da977a33a87c

Agents stop repeating a thread answer in the chat.

- The closing line of each delivered prompt (review, chat, effort and
  Work item comments, triage, an item to take, and another agent
  session's message) ends with "Then write nothing in the chat: it shows
  each call as its own row." (`QUIET_AFTER`); the chat's longer "do not
  repeat it" sentence is that line now. Families: review, agents.
- The Claude mod's rules state it once, next to `review_reply`; the
  separate "Your chat with the user shows..." paragraph is cut to the
  description rule. Family: claude.
- agent socket `mod_event` `turn_complete` takes `repeat_after_reply`
  (characters of chat text the turn wrote after a successful
  `review_reply`, when a delivered comment started it): the server counts
  it per session and logs `claude mod repeat after reply` (connection,
  pane, session, chars, count). Measured only. Family: claude.

## 1.110

inventory: 2ee601f0ccf5dad317af00259ffc5874e7413df6afd89d99ee20da977a33a87c

A work item whose owner can no longer run goes to its project's
coordinator.

- An owner whose pane is gone, or whose folder was removed (Herdr reads
  its pane's cwd as `<path> (deleted)`), no longer takes the item's
  comments, and nothing is typed into its pane (where its agent would
  fail to start); a coordinator that runs takes the comments and becomes
  the item's owner, said in the item's history ("The coordinator took
  ... from <owner>, whose folder was removed (<path>)"). Its prompts say
  first whose item it was and why it came, for an hour. An owner whose
  machine is offline keeps the item; the coordinator's prompt says so.
  Family: work, review.
- `internal.work.owner_route` answers `note` with the pane. Family: work.
- With no coordinator that runs, the comments wait with `the comments
  wait: the owner's session (<address>) cannot start: its session's
  folder was removed (<path>) ...`; the item's view and the review offer
  no Retry for comments that wait. Family: work, review.
- The board's checks (at the start and every 10 minutes) move each live
  item owned by a session whose folder was removed to its project's
  coordinator when it runs, logging each move; done items are left.
  Family: work.

## 1.109

inventory: 2ee601f0ccf5dad317af00259ffc5874e7413df6afd89d99ee20da977a33a87c

A project's board is no longer shared on the share site; the GitHub
mirror stays.

- rpc `bridge.work.share.get`, `bridge.work.share.set`,
  `bridge.work.share.render` and `bridge.work.share.publish` removed, with
  the board's republish a minute after an item's change. Family: work.
- env `ROAMGATE_SHARE_COMMAND` (legacy `HERDR_GUI_SHARE_COMMAND`) and exec
  `program share` removed. Family: work.
- storage `file:share.json` and `data:work-share` removed: a
  `<work>/share.json` and `<work>/share/` left on disk are not read.
  Family: work.
- assets `js/share-board.js` removed. Family: work.
- The text cleaning the GitHub mirror posts through is unchanged (now
  `roamgate_work::redact`). Family: work.

## 1.108

inventory: ad92ada601b54756a3c7109f3eb6256d0200da7a3ab130ca6658e8bb711f9407

- rpc `bridge.work.import_docs`: a tracking file's feature takes its steps
  as `part` links on each step (a feature's `linked`), no longer as `item`
  links from the feature; `item` links stay for what an item needs (an
  RFC's work pointing to it, `wait_on_rfc`). A step the feature needs is
  left out: never a loop. Each existing step of an imported feature or
  RFC (its `part` links, the ids a tracking file names, the items an RFC
  needs) gets the design files' parts about it after its own text (its
  decision links' decisions, the parts its review threads are on, headings
  its file links' labels or its title's code words name, decisions and
  table rows mentioning those words), under a marker a rerun replaces; the
  reply's `steps` says what each got, from where, and the lines that say
  it is not now or superseded. `step_texts: false` leaves the
  steps alone. Family: work.

## 1.107

inventory: ad92ada601b54756a3c7109f3eb6256d0200da7a3ab130ca6658e8bb711f9407

Work items have steps: a step is part of its feature, and an item can
need another without either being the other's parent.

- Work links: a new kind, `part {id}`, set on a step and naming the item
  it is part of (its feature); an item can be part of several. The `item
  {id}` link keeps its stored form and now reads as "needs": the item
  can't finish, or would redo work, until that one lands. Both take an
  item's id or a prefix of 8 characters or more, stored as the whole id;
  a `part` link to no item is refused, and a link that would make an item
  part of itself, or need itself, through others is refused (the two
  relations apart). Family: work.
- rpc `bridge.work.board`: `relations` (`WorkRelations` by item id, items
  with none left out): `partOf`, `steps` (with `stepsDone` and
  `stepsForYou`), `needs` (with `needsOpen`, the ones not done) and
  `neededBy`, in the board's order. Family: work.
- tools `work_list`, `work_add`, `work_update` (agents', the mod's, the
  voice companion's) and Ranger's `work_items` / `work_item`: links take
  `part`; an item's line has `part_of`, `steps` (`done`, `total`,
  `for_you`, `items`), `needs` (with `blocked: true` while one is not
  done) and `needed_by`, each item by id, title and state. Family: work.
- The GitHub mirror's issue body and the shared board's pages say "Part
  of #N" / "Needs #N" (an item link said "after"). Family: work.

## 1.106

inventory: ad92ada601b54756a3c7109f3eb6256d0200da7a3ab130ca6658e8bb711f9407

The design repository import brings the answered decisions in too, and
takes the two choices a real board needs.

- rpc `bridge.work.import_docs`: an answered decision becomes a resolved
  thread on its part (`resolved`, the count of them; `threads` still counts
  the open ones), a decision stated as taken (`**Dn. ...**` opening a
  paragraph, `- **Dn:** ...`) among them. `states` (`{file: open | done}`)
  sets the state of the items the import makes, on a rerun too; another
  state is refused. `wait_on_rfc` (`{rfc path: item | [items]}`): those
  items wait for the RFC's item (an item link), their asks dropped (For you
  or Verify moves to open), and the RFC's item never links them back
  (`waits`). `rfc_items` (`{rfc path: item}`): an item that already is the
  RFC becomes its item (`action: adopt`: its title, tags, source,
  description and ask the RFC's). `features` (`{file: item}`): a tracking
  file's feature item where the board's links do not say it; it gets a
  file link to the file, so a rerun finds it. An item added done keeps its
  description. Family: work.
- rpc `review` (internal `resolve`): the work family resolves a thread of
  an item's review through the review service. Family: review.

## 1.105

inventory: ad92ada601b54756a3c7109f3eb6256d0200da7a3ab130ca6658e8bb711f9407

A project's board can be mirrored to GitHub issues in one private
repository.

- rpc `bridge.work.mirror.get`, `bridge.work.mirror.set`,
  `bridge.work.mirror.sync` (new): a project's mirror (off by default; its
  repository `owner/name`, set only from the user's page: a call with `by:
  agent` is refused), and a run by hand, which answers what it did
  (`report`: created, updated, comments, incoming, labels). A run, and each
  write of it, first checks with `gh api repos/<repo>` that the repository
  exists, is the one set and is private; otherwise the mirror is turned off
  (`stoppedAt`, `error`), nothing is written, and a For you item (source
  `github-mirror:<project>`, on the Roamgate project's board) asks the
  user. Every `gh api` path is checked to be under that repository before
  `gh` runs. Runs also come a minute after one of the project's items or
  threads changes, and every few minutes for new comments. Family: work.
- storage `file:mirror.json` (new): each project's mirror, its issues,
  mirrored threads, the comments it posted and those it brought in.
- exec `program gh`: the mirror's `gh api` calls.
- review comments: an author `github:<login>` (a collaborator's comment the
  mirror brings in) counts as a person's, as the user's (`you`) do: it
  reaches the item's owner and waits for its answer. Family: review.

## 1.104

inventory: bf091c88e70fda9e3e69346c786acb60561e8dd75a1e1b4ebf0ce7df7d03a2d7

Launch profiles apart from accounts (family agent_profile, settings).

- settings `profiles.launch`: the default launch profile (how sessions
  start: command and environment), absent for the built-in Claude, as
  installed. `profiles.default` is the default account (the built-in
  Claude: the user's own sign-in, which the chain moves). Older settings
  whose default is a launch profile normalise to it as `launch`, the
  default reset to Claude; settings.json is rewritten so once, at the
  settings family's first use, the file as it was kept as
  `settings.json.bak-launch-profiles`.
- rpc `settings.profiles.get` answers `launch`; `settings.profiles.update`
  takes it ("No launch profile is named X").
- rpc `agent_profile.get`: each profile's `kind` (`launch` or `account`)
  and `default_launch`; the session's `account` (null: the user's own
  sign-in) and `launch`, and the `default_launch`.
- rpc `agent_profile.switch` takes `account` (null: the user's own
  sign-in) and `launch`, each changing that choice alone; `profile` naming
  an account keeps the session's launch profile. It answers `account` and
  `launch`. `agent_profile.launch` takes `launch`.
- storage `session-profiles.json`: a choice may carry `launch`, its launch
  profile; an older choice naming a launch profile as `profile` is read as
  that launch profile on no account.

## 1.103

inventory: bf091c88e70fda9e3e69346c786acb60561e8dd75a1e1b4ebf0ce7df7d03a2d7

The history's prose files carry YAML front matter.

- storage `data:history` (new entry, the history repository): FORMAT 2. A
  Work item's file and a review thread's file start with YAML front matter
  (`---` lines) holding every field but the text, in a reading order (id,
  kind, project, title, state, tags, owner, ask, answers, links, ...; who
  and the dates last), multi-line texts as block scalars, links as a list
  of maps; then the item's description, or the thread's title line and
  each comment's text after a `<!-- comment <id> -->` line, the comments'
  fields listed under `comments:`. FORMAT 1's one-line JSON headers in
  HTML comments are gone: a FORMAT 1 repository is rewritten once, on the
  first pass, in one commit (`history: YAML front matter`) before the
  pass's own commits, each file checked to read back the same. Family:
  history.

## 1.102

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

A node's page shows the home's rendered pages.

- http `GET /rendered/{token}/...`: on a home with node origins (settings'
  `node_pages`, `ROAMGATE_NODE_ORIGINS`), the policy's `frame-ancestors`
  names them besides `'self'`, so a node's page (which mints its tokens on
  the home and frames the home's `/rendered/`) may show them. Family:
  standalone.
- rendered page frame messages: `error` (`kind` script, load or csp, the
  page's first few errors) and `blank` (the page drew nothing), shown by
  the Files preview over the page. Family: review.

## 1.101

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

A session on an older Claude mod takes the new one.

- agent socket `mod_tools`: gains `mod`, the version of the mod the
  session loaded (the checksum Roamgate's marketplace held then). A
  conversation mode session whose last hello named another version than the
  server's mod is stopped once idle for 2 minutes (when idle stop is on), so
  its next message starts it on the new mod. Family: conversation.
- agent socket `work` (the Claude mod): `spawned` also comes with a
  work_add the main loop makes right after spawning a subagent whose prompt
  could not name the item; Roamgate gives that subagent the owner's task
  as for a work_update. Family: work.

## 1.100

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

An agent's Work item naming no project goes to its workspace's board, never
silently to roamgate's.

- agent socket `work` (and the tools' `work_add`): with no `project`, an
  agent's item goes to the project of the calling pane's workspace, on
  whichever connection it is: the closest root holding its folder, else the
  project its repository or name belongs to, else a new project named after
  the workspace, rooted at its folder, made with this item (as a named first
  item did already). A call from no pane, or from a pane its connection does
  not place in time, is refused (400, "project is required: ..."). The
  user's own add (voice, the board) with none still goes to roamgate, and
  `workspace: false` only leaves the workspace's tag out. Family: work.

## 1.99

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

A Work item a subagent works shows that subagent.

- agent socket `work`: gains `subagent` (the agent id of the pane
  session's subagent making the call, which the Claude mod reads from the
  tool call's loop) and `spawned` (the subagent the main loop spawned
  whose prompt names the item). work_add and work_update give an owner of
  the pane's own session with no task that subagent as its `task`; an item
  moved to doing, nobody's or the session's, becomes `{session, task}`;
  with `spawned`, an item the session owns gets the task with no other
  change. Family: work.

## 1.98

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

A checkout full of changes no longer makes Changes' summary unbounded.

- rpc `git.diff_summary`: lists at most 2,000 entries, the changes to
  tracked files first and untracked files with the room left; the reply
  gains `omitted` (how many it left out, absent when none) while `counts`
  still counts every entry. An entry's `additions`, `deletions` and
  `file_size` are optional, as they already were past the untracked line
  count cap. Family: git.

## 1.97

inventory: 02ddb31452af2a5e26b6ed567cf3d22c4acbad9fd52d5a0e69f0da11ef4b34fe

Accounts work on every machine: the home owns and refreshes every
sign-in, and gives it to the SSH hosts and nodes its sessions run on.

- rpc `agent_profile.launch`, `agent_profile.switch`: an account profile
  on an SSH connection is no longer refused. The home first gives the
  account to that machine (its node's `roamgate node accounts`, the
  account's directory prepared there with the home's sign-in; on macOS the
  Keychain item Claude Code reads for it) and the session starts there in
  that directory. Refused with why when the machine cannot take it (no node
  installed: "Roamgate's node is not installed on <host>: `roamgate setup
  node <host>` installs it"; an agy account; not signed in); a launch of
  the default account there falls back to the own configuration instead.
  A session there records its account (`agent_profile.account.sessions`,
  `session_accounts`), and the chain moves sessions on every connection.
  Family: agent_profile.
- wire `profiles.host {op: accounts_sync, request}` (new op), and
  contract/wire/node-link.md, Account work: the request and reply of
  `roamgate node accounts`. Each minute the home keeps each other
  machine's accounts (those given there and those the user's own sign-ins
  follow) the home's, takes a newer sign-in an agent made there, and has
  the user's own sign-in there follow the same account as on the home
  (not while clauth's daemon runs there). Family: agent_profile.
- storage `data:accounts`: `accounts/machines.json` on the home,
  `accounts/machine.json` and `accounts/keychain-kept/` on the other
  machine. Family: agent_profile.
- env `ROAMGATE_SECURITY_PROGRAM`, `ROAMGATE_ACCOUNTS_GUI_JOB`; exec
  `program security`, `program launchctl` (the accounts job in the GUI
  session), `program ssh` (the account work on a host). Family:
  agent_profile.

## 1.96

inventory: c1d532a44baf9b91c63fb61d1f3928e16fa08486a76a75e46cf5f8667b36749f

Roamgate owns the Claude and Codex sign-ins: those clauth manages are
taken over, and the user's own sign-ins follow an account.

- rpc `agent_profile.import.take_over`: runs `clauth disable --yes
  <profile>` first (refused while clauth's daemon runs and clauth does
  not let the profile go: its active account, a Codex profile), waits out
  a refresh clauth is making under its own rotation lock, then copies the
  newest sign-in (clauth's file, Claude Code's save in the account, or the
  user's own while it is clauth's active account) as the account's own
  file, keeping what it replaced (`<name>.clauth-<date>`) and clauth's
  record (`.roamgate/clauth.json.taken-over-<date>`); a sign-in clauth
  says is dead is quarantined. Its reply gains `clauth_profile`,
  `disabled`, `from`, `needs_sign_in`, `backup` and `own`. Family:
  agent_profile.
- rpc `agent_profile.import.take_over_all` (new): the same for every
  account clauth manages, `{taken, refused}`. Family: agent_profile.
- rpc `agent_profile.account.own` (new): the account profile each agent's
  own sign-in follows (`accounts/own.json`); `settings.profiles.get`
  gains `own`, `agent_profile.account.current` the `via: own`, and
  `agent_profile.account.switches` the `kind: own` (the chain moves it
  past its lines and at a usage limit). Family: agent_profile.
- storage `data:accounts`: `own.json`; the user's own
  `~/.claude/.credentials.json` (`~/.codex/auth.json`) is kept a link to
  that account's sign-in, a file found in its place kept beside it
  (`.replaced-<date>`, the first `.before-roamgate-<date>`). Family:
  agent_profile.
- env `ROAMGATE_CLAUTH`, exec `program clauth`: the clauth a take-over
  runs. Family: agent_profile.

## 1.95

inventory: 138d216537908e5f57278e4f8aedba57b32c347656a27eafcf89b221051de323

A Claude account clauth manages keeps one sign-in: clauth's (no name
added or removed).

- storage `data:accounts`: the `.credentials.json` of an account clauth
  manages is always the link to clauth's credentials file. Claude Code's
  own save replaces the link with a file (which goes stale at clauth's
  next refresh, its refresh token spent); on start, at each minute's
  upkeep and before each start that file is kept as
  `.credentials.json.replaced-<YYYYMMDD-HHMMSS>` and the link is made
  again. clauth's files are never written; accounts clauth does not
  manage are unchanged. Family: agent_profile.
- rpc `settings.profiles.get`, the account chain and `account_usage`: an
  account clauth manages whose sign-in clauth's running daemon says is
  dead (`auth_status: "broken"` in its `status.json`, written after its
  credentials file) is `needs_relogin` (its usage `auth_expired`), and
  the chain passes it by. Family: agent_profile.
- agent chat `notice` (kind `error`): when Claude Code reports
  `authentication_failed`, the chat says which account's sign-in expired
  and how to sign it in again (`clauth login <profile>` for an account
  clauth manages, Roamgate's settings for another). Family: conversation.

## 1.94

inventory: 138d216537908e5f57278e4f8aedba57b32c347656a27eafcf89b221051de323

A project's Work board can be shared read-only on the user's share site,
and a design repository's RFCs and tracking files moved onto the board
(docs/ARCHITECTURE.md, "Sharing a board" and "Importing a design
repository").

- rpc `bridge.work.share.get`, `bridge.work.share.set`,
  `bridge.work.share.render` and `bridge.work.share.publish`: a project's
  share settings (on or off, the page's name, a passphrase or a named
  password, the expiry), its pages written to `<work>/share/<project>/`,
  and `share publish` run now (its passphrase, when one is made, answered
  once). Served only where the board runs. Family: work.
- rpc `bridge.work.import_docs`: the RFCs (`rfcs/NNNN-*.md`) and the
  tracking files (`<project>-*.md`) of a repository as items, their open
  decisions as threads on their parts, idempotent by source; `dry_run`
  plans only. Family: work.
- storage `file:share.json` and `data:work-share` under `data:work`.
- env `ROAMGATE_SHARE_COMMAND` (legacy `HERDR_GUI_SHARE_COMMAND`); exec
  `program share`.
- assets `js/share-board.js`, the shared pages' script (the web app's
  Markdown renderer, built from `web/src/shareBoard.ts`).

## 1.93

inventory: 6afc889eb9a099f26a624a16c13505845116339737fe2b8362936eb5237c8852

The Work board's store is SQLite, with no cap on items or projects; an
agent adds at most 60 items a minute.

- storage `data:work`: `work.sqlite` (`file:work.sqlite`, user_version 1,
  tables `sqlite:work/db.rs:projects`, `items` and `meta`, statements in
  `storage/sqlite/work.sql`) holds the projects and items, a row each
  written per change, in the board's order. On start the family's owner
  moves a `work.json` in once (one transaction, then renamed
  `work.json.migrated-<date>` and kept as a backup); a file that does not
  parse, a board in both, or another `work.json` after the move is
  refused and left as it is, and the family then answers every call with
  `unavailable` saying why (and logs it). The readers that do not own
  the board (a shadow read, the voice companion's state line, the local
  history) read `work.sqlite`, or a `work.json` not moved in yet.
  `history.jsonl` and the local history's copy are unchanged. Family:
  work (history reads it).
- rpc `bridge.work.add`, `bridge.work.project.set`, agent socket `work`
  and tools `work_add`, `work_project`: the 2000-item and 500-project caps
  ("at most 2000 items", "at most 500 projects") are gone. An agent's new
  item past 60 in the last minute (per session address, else agent name)
  is refused (`invalid`, 400) with the limit and the seconds to wait;
  the user's adds and every change are never limited. Family: work.

## 1.92

inventory: 4537f4c3d8e6effb7e1e6ff0db6fd5b6d2c6e377eeb5fec71d8ddffd54e8a4b5

Phone launch and logs jobs reach only apps Roamgate installed on that
phone.

- agent socket `phone_run`: a `launch` or `logs` job whose package no done
  install job put on that device, or a launch `activity` given as a
  component of another package (`other.pkg/.X`), is refused with 403 and
  the reason. Family: front (the jobs).
- storage `data:phone`: each device of `state.json` keeps `installed`, the
  packages done install jobs put on it (learnt from the kept done installs
  when absent); a later refused or failed install keeps them.
- tools `phone_launch` and `phone_logs` say so; `roamgate phone` help too.

## 1.91

inventory: 4537f4c3d8e6effb7e1e6ff0db6fd5b6d2c6e377eeb5fec71d8ddffd54e8a4b5

Phone jobs: agents install, launch, screenshot and read the logs of apps on
the user's phone through the Roamgate Android app, wherever the phone is
(docs/ARCHITECTURE.md, Phone jobs).

- ws `notifications`: the hello takes `device` ({id, name, model, sdk,
  app, jobs}); new client messages `phone_device` (the device again, its
  jobs setting changed), `phone_status` ({job, stage}) and `phone_result`
  ({job, status done|refused|failed, reason}); new server messages
  `phone_job` (a job for the device: after the hello's ready, when an agent
  makes one, again on each hello until it ends), `phone_job_cancel` (timed
  out), `phone_result` ({ok} or {error unknown|finished|no_file|invalid})
  and `phone_status` ({error}). Family: front (the feed's sockets).
- http `GET`/`HEAD /api/phone/apk/{apk}` (the APK, `<sha256>.apk`) and `PUT
  /api/phone/jobs/{job}/file` (a screenshot's image or a logs job's text,
  X-Roamgate-Device), behind the login. Family: front.
- agent socket `phone_devices`, `phone_run` and `phone_job`. Family:
  review (the socket), front (the jobs).
- cli `roamgate phone devices|install|launch|screenshot|logs|job`.
- storage `data:phone` (state.json, apks/, files/).
- tools: `phone_devices`, `phone_install`, `phone_launch`,
  `phone_screenshot`, `phone_logs` and `phone_job` in the Claude mod's
  table (deferred), served by AGY's MCP server too.

## 1.90

inventory: f6eb811c508f4c0652f92ae5578f4300cb1121840493eeaf3dabe2546ffa308a

A subagent's conversation reads back to its first prompt.

- rpc `agent_task.get`: a subagent's (or a workflow agent's) `entries` are
  its last 60 entries (tool calls aside) and no longer its last 200 cut at
  that, with `has_more` saying whether there are more before them;
  `before_id` (the oldest entry shown) reads the page before it and
  `limit` the size of a page (50 with `before_id`, at most 200), from the
  same cache and the same transcript reads as `agent_history.older`. An
  entry no longer in the transcript is an error (`That entry is no longer
  in the history`). Family: agent_sessions.

## 1.89

inventory: f6eb811c508f4c0652f92ae5578f4300cb1121840493eeaf3dabe2546ffa308a

A comment on a Work item is saved on the home whatever the state of the
connection its checkout is on; only its delivery waits, and the item says
why.

- rpc `bridge.work.review {method, params}` (new, bridge scope): a page's
  call on a Work item's review (`review.get`, `review.thread.add`,
  `review.reply`, `review.edit`, `review.delete`, `review.resolve`,
  `review.restore`, `review.retry`, `review.image.add`; `params.session_id`
  a Work item's review), answered as that `review.*` call on the review's
  own connection, which need not be ready. Another method, or another
  review, is refused. Family: work (served by the review family).
- core channel: `internal.work.owner_route {item}` (new): where the item's
  comments go now, on whichever connection its owner, else its project's
  coordinator, runs: `{connection_id, pane_id}`, else `{waiting}` (why, in
  words; null when nobody owns the item and its project has no
  coordinator); null for no such item. The `work.panes` reverse target
  takes `ready: true` and answers null for a connection that is not ready.
  Family: work.
- review delivery: a Work item's comments go to that pane on its own
  connection (no longer only one on the review's connection); while
  nobody takes them the review's `deliveryError` is `the comments wait: `
  followed by what became of the owner and the coordinator (a session gone,
  a machine offline) and when they go, and they are looked for again until
  one runs. Family: review.

## 1.88

inventory: 40ef4d428c3e82d5b7a2e802351b3df486a755767e541e5337e51fd4a6c92468

AGY sessions get Roamgate's tools, rules and end-of-turn reminder, as Claude
sessions get them from the Claude mod.

- rpc `agy_plugin.status` / `.install` / `.uninstall` (new, connection
  scope, this machine only): Roamgate's AGY plugin (`~/.cache/roamgate/
  agy-plugin/roamgate`, written at start) installed with `agy plugin
  install`, and `mcp(roamgate/*)` added to `permissions.allow` of AGY's
  settings.json (removed on uninstall), every other key kept. Reply:
  `available`, `installed`, `enabled`, `current`, `permission`, and
  `agy_version`, `reason` when known. Family: review (the Integrations
  rows).
- agent socket: a request with `via: agy-mcp` and no `agent` (AGY's MCP
  server, `roamgate-review mcp`) is named like the mod's, `AGY` instead of
  `Claude`. Family: review.
- AGY over ACP: `session/new` and `session/resume` carry Roamgate's MCP
  server in `mcpServers` on this machine, unless the plugin is installed.
  Family: agent_chat.

## 1.87

inventory: 1a1592256e6a2dd3b957d347b9da100483a53d947daa2c82dbaf2d8fc6c0c6f9

Folders trusted in one agent are shared with the others, so switching
agents in a folder never asks to trust it again.

- rpc `settings.trusted_folders.get` (new, connection scope): the
  connection's machine's trusted folders (`folders: [{path, from, added_at}]`,
  `from` the agent a folder was first seen trusted in, or `roamgate`), the
  folders removed and still to be untrusted there (`pending_removal`), and
  `error` when the pass over its stores failed (the list as it was kept).
  When `conversation.share_trust` is on, a pass over the machine's stores
  (locally, or over the connection's SSH command) first brings the list up
  to date. No parameters. Family: settings.
- rpc `settings.trusted_folders.remove {path}` (new): the folder off the
  list and untrusted in every agent store of that machine (now when sharing
  is on and the machine is reachable, else at its next pass); the same
  reply. Family: settings.
- rpc `settings.conversation.get` / `.update`: new `share_trust` (boolean,
  on by default; off: no agent store is read or written). Family: settings.
- storage `data:trusted-folders.json` (new): the list, per connection.
- wire `internal.conversation.ensure_trust {connection_id, pane_id, agent,
  env}` (new): before a profile's terminal launch, the pane's folder shared
  with the agent's stores. Before every agent process the conversation
  service starts (start, switch, resume, restart), the same pass runs for
  the session's folder: when the list covers it (the folder, a parent, or a
  worktree's main repository), its real path is written into the starting
  agent's stores that do not trust it yet (Claude Code's `.claude.json`
  `projects[path].hasTrustDialogAccepted`, every local account's copy too;
  Codex's `config.toml` `[projects."<path>"] trust_level`, comments kept;
  AGY's settings.json `trustedWorkspaces`; Pi's `trust.json`), only if the
  file still holds what was read. Family: conversation.

## 1.86

inventory: 36f33eb19e78972ba83e00a97ad667a1e289157977a39fe9e9c50b3c5bc7d378

The permission reviewer of an AGY chat in auto mode reviews as Claude
Code's auto mode does.

- rpc `settings.conversation.get` and `settings.conversation.update`: new
  `reviewer_rules` (`environment`, `allow`, `soft_deny`, `hard_deny`: lists
  of at most 100 prose entries of at most 2000 characters, trimmed, blank
  ones dropped; an update replaces the slots it names; settings.json
  `conversation.reviewer_rules`), added to the reviewer's built-in rules.
  Family: settings.
- wire `conversation.host` op `review_permission`: now `{stage, prompt}`
  (stage 1 or 2; the front adds the system prompt with the user's rules),
  run on `claude-sonnet-5`: stage 1 with `MAX_THINKING_TOKENS=0` and
  `CLAUDE_CODE_MAX_OUTPUT_TOKENS=64` (70 s), stage 2 with
  `MAX_THINKING_TOKENS=16000` (130 s). Family: conversation.
- The reviewer reads the user's messages and the agent's tool calls only
  (`{"<tool>": <input>}` lines), never the agent's words nor tool output.
  Read-only requests and edits inside the working directory run unreviewed.
  Stage 1 lets only a plain `<block>no</block>` run; stage 2 answers
  `<block>yes|no</block><category>...</category><reason>...</reason>`. No
  verdict (an error, an unreadable answer, 60 s for stage 1, 120 s for
  stage 2) asks the user. The `reviewer` notices read "Auto-approved by
  reviewer[: reason]", "Reviewer blocked it (category), so you are asked:
  reason" and "Reviewer could not decide (why), so you are asked". Family:
  conversation.

## 1.85

inventory: 36f33eb19e78972ba83e00a97ad667a1e289157977a39fe9e9c50b3c5bc7d378

An AGY chat runs in the mode AGY is set to, and in its auto mode a
permission reviewer judges what AGY still asks before the user is asked.

- rpc `settings.conversation.get` and `settings.conversation.update`: new
  `permission_reviewer` (boolean, default true; settings.json
  `conversation.permission_reviewer`). Family: settings.
- push `event:agent_chat.notice`: new kind `reviewer`, the permission
  reviewer's decision ("Auto-approved by reviewer: <reason>", "Reviewer did
  not approve, so you are asked: <reason>"). Family: agent_chat.
- wire `conversation.host`: new op `review_permission {system, prompt}`
  answering `{text}` (one bare `claude -p --model opus --effort low
  --output-format json` through the default profile, 25 s), or null when
  `conversation.permission_reviewer` is off. Family: conversation.
- An AGY process's ACP session is put in the TUI's `--mode`, else the
  `mode` of `.gemini/antigravity-cli/settings.json` under the home on the
  pane's host (the account's `HOME` for an account profile; over SSH a `cat`
  through the connection's command), with `session/set_mode` once the
  session is ready, before any prompt, when `availableModes` offers it.
  In `auto`, each `session/request_permission` goes to the reviewer
  first: its approval answers `allow_once` (reused for the same tool and
  input within the session); a refusal, an unreadable answer, an error or
  20 s without one asks the user. Family: conversation.

## 1.84

inventory: 36f33eb19e78972ba83e00a97ad667a1e289157977a39fe9e9c50b3c5bc7d378

A Codex pane whose session Herdr was never told (Codex's SessionStart hook
did not run for it), or that started a new thread after Herdr was told,
no longer leaves its chat's messages on their way forever.

- rpc `agent_history.get`: new param `awaiting` (the chat's sent messages
  the transcript does not show yet: `text`, `sent_at_ms`; at most 8 used).
  For a Codex pane with no known session, or whose known transcript has
  not changed 4 s after the oldest send, the rollouts of Codex's day
  folders around the send (`sessions/YYYY/MM/DD`, the day before and after
  too, changed since) are read at their end, and the one where the user
  said one of those texts after the send, and that no other pane has, is
  the pane's: Herdr is told (`pane.report_agent_session`, source
  `roamgate:codex`) and the read resolves to it. One search runs at a time
  for a pane's texts, its callers sharing its answer; one that found
  nothing is not run again for 5 s. Family: agent_sessions.
- A Codex session looked up by id (local or remote) is searched in the day
  folders its UUIDv7 id's time names, then in `archived_sessions/` and
  every `sessions/*/*/*/` day folder, never deeper: on a remote host through
  `sh/find-session.sh` (globs, its single flight and 15 s miss cache)
  instead of a Python `glob("**")` of the whole tree. Family:
  agent_sessions.

## 1.83

inventory: 36f33eb19e78972ba83e00a97ad667a1e289157977a39fe9e9c50b3c5bc7d378

Agent chats' merge and pull request statuses are kept per checkout.

- rpc `forge.status`: takes `workspace_id`; without a `path`, the request
  is read in that workspace's checkout (its git root), with that
  checkout's glab and gh credentials. Answers, gh logins and the batches
  of chips asked together are kept per checkout host and root, so one
  workspace's answer is never another's. A GitHub request's `unresolved`
  counts its review threads past the first hundred (read a page at a
  time), and is `null` when a later page cannot be read. Family: forge.
- env `GH_HOST`: gh's configured host (github.com when unset); a chip's gh
  call for another host runs without the environment's GitHub tokens
  (`GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`,
  `GITHUB_ENTERPRISE_TOKEN`), here and over SSH (where the host's own
  `GH_HOST` decides). Family: forge.
- rpc `git.pull_request`: a remote's push URL names the source project
  (a fork) and its fetch URL the project its requests go to; the tracked
  upstream branch names the request's source branch only when the tracked
  remote fetches from the source project itself. The reply is typed as
  `PullRequestStatus`. Family: git.
- rpc `git.pull_request`: the PR card's gh calls get the environment's
  GitHub tokens only for gh's configured host (`GH_HOST`, else
  github.com), and none for the host listing; its glab calls get the
  environment's GitLab tokens (`GITLAB_TOKEN`, `GITLAB_ACCESS_TOKEN`,
  `OAUTH_TOKEN`) only when they ask glab's default host (`glab config get
  host`, which also counts as a configured GitLab host), never for the
  version or the host listing. Family: git.

## 1.82

inventory: 5df98dad8d8f5bb780f3726e6a38b4e73859a0191eeff7f5de0bdcbe4c32803d

Node pages are set up by Roamgate itself: `roamgate setup node`, the
connection form's Node link, and `roamgate update` (docs/DEPLOYMENT.md,
Node pages).

- cli `roamgate setup node <profile or host>` (new action of `setup`, flags
  `--public-origin`, `--tailscale`, `--home-origin`, `--port`, `--binary`,
  `--web`, `--keep-binary`, `--check`, `--remove`, `--no-probe`): installs
  this home's version of roamgate on an SSH host (versions/ and one `bin`
  symlink under `~/.local/share/roamgate-node`), its launchd agent or
  systemd user unit for `roamgate node --listen`, the page's HTTPS address
  (`tailscale serve` or a given one), `node: true` on the profile and the
  page in settings.json; then checks it (healthz on the host and at the
  origin, the node link and its `node.page`, Claude's sign-in) and rolls
  back to the previous version when a check fails after a switch. With a
  server of this home running (a core in its data root's runtime
  directory), it runs there through `POST /api/node-setup`. Windows hosts
  are refused. Family: host.
- cli `roamgate update`: after installing a release, each node page
  `roamgate setup node` installed (`node_pages` entries with `managed`)
  gets the same version, checked and rolled back on its own. Family:
  update.
- http `POST /api/node-setup` (new): the setup run on the server, its
  steps streamed as JSON lines, then its summary; requires
  `x-roamgate-node-setup: 1`; 409 while that connection's setup runs.
  Family: host.
- rpc `connections.node_status` (new): a profile's node link (`starting`,
  `up` with the node's version, `fallback` with why), its node page from
  the settings and whether its /healthz answers now. Family: host.
- storage `data:settings.json`: a `node_pages` section (connection id to
  `{origin, managed, platform, port, tailscale, home}`); the home's node
  origins (CORS, the preferences frame, the page redirect) are its
  origins and those of `ROAMGATE_NODE_ORIGINS`, read again when the file
  changes. Family: settings, front.

## 1.81

inventory: 4ac5d50f1af20b8bef7d0ad45991d035cb187dcd2ecc6d54fb5b09187812c6ed

A browser on a node's machine that opens the home's page is sent to that
node's page (docs/ARCHITECTURE.md, Node pages).

- http `GET /api/node-redirect` (new): where a page navigation from the
  client goes, `{origin, reason}`: the node page's origin when the client
  (the last X-Forwarded-For address behind a proxy on the home's machine,
  else the peer) is on the machine of a node link that is up and that
  machine's page answers now; else `origin: null` and `not_a_node_machine`,
  `node_page_down`, `no_node_link`, `no_client_address` or `off` (the
  interface setting `nodePageRedirect` is false). 404 on a node. Family:
  front.
- http `GET /{static}`: on a home with `ROAMGATE_NODE_ORIGINS`, a page
  navigation (HTML accepted, a document; never `/api/`, `/ws`, rendered
  pages, the login or the preferences frame) that endpoint sends is
  answered 302 to the node origin with the same path and query;
  `?stay=home` is answered 302 to the address without it with the session
  cookie `roamgate_stay_home=1`, which keeps the browser on the home.
  Family: front (roamgate-http).
- node link `node.page` (new, within contract 2): the host's addresses
  and its node page when `page.json` in the node's config directory names
  one that answers its `/healthz`; `roamgate node --listen` writes that
  file (`{public_origin, listen}`) when given `--public-origin`.
- env `ROAMGATE_NODE_ADDRESSES` (new): addresses a node's machine has
  besides its interfaces', reported by `node.page`; `ROAMGATE_NODE_CONFIG_DIR`
  (listed now): a node's config directory, where `node.page` reads
  `page.json`.
- storage `data:page.json` (new, a node's): its public origin and listen
  address, read by its link's `node.page`.

## 1.80

inventory: 4061d343f9819866af306b4677ad6495468f2fe1581a3b902e4fbb6881831926

A host command can no longer leave processes running behind it, and a
burst of transcript reads no longer forks a process per read on a host.

- node `node.run`: the command runs in a group of its own (a process group,
  a job object on Windows), killed whole past its timeout, when the home
  cancels the call or when the link closes; the node runs at most 8 at
  once and the home sends at most 6 at once per link, the others waiting
  their turn within their deadline (`contract/wire/node-link.md`). Every
  command the process runner starts is killed with its group when its run
  is dropped. Family: connections, node.
- asset `sh/find-session.sh`: a remote transcript search by session id
  globs the agent's folders two levels down (`<root>/*/<id>.jsonl`; Pi's
  `*_<id>.jsonl` too) instead of a `find -L` walk of the whole tree; one
  search runs at a time for an id, its callers sharing its answer, and a
  search that found nothing or failed is not run again for 15 s. Family:
  agent_sessions.

## 1.79

inventory: 4061d343f9819866af306b4677ad6495468f2fe1581a3b902e4fbb6881831926

A node's page starts, once, from everything the home's page kept in the
same browser.

- http: `GET /node-preferences`'s frame also answers a node origin's
  `export`: every key of the home origin's storage with its value and the
  entries of the page's IndexedDB databases (`roamgate-draft-images`,
  `roamgate-agent-history`, `roamgate-review-list`), as `[key, value]`
  pairs. Family: front.

## 1.78

inventory: 4061d343f9819866af306b4677ad6495468f2fe1581a3b902e4fbb6881831926

A node page keeps working with its home away (Mac node phase 4): the
home's reads from a copy on the node, the writes made meanwhile queued
there and sent once each when the home is back.

- rpc `bridge.node.copy.put`, `.copy.get` (new): a node keeps the home's
  answer to a read its page shows (`{key, value, at?}`, at most 4 MB;
  `{kept: false}` past it) and gives it back with the time it was read
  (`{found, value, at}`). Family: node_offline.
- rpc `bridge.node.outbox.add`, `.list`, `.claim`, `.release`, `.settle`,
  `.retry`, `.discard` (new): the writes a node page queued for its home,
  in order, each id once (`review.thread.add`, `review.reply`,
  `review.resolve`, `bridge.work.update`, `.done`, `.reopen`,
  `agent_chat.send` only); one page sends them under a lease (`claim`
  answers `{held: true}` to the others), settles each `sent`, `conflict`
  or `failed` (kept with its reason) or `queued`, and `retry` (with
  `force`, sent without its check) or `discard` them. A home answers every
  `bridge.node.*` `not_a_node`. Family: node_offline.
- push `node_outbox` (new): `{entries, lease}` to every page of the node
  when its queue changes. Family: node_offline.
- storage `data:home-copy`, `data:outbox.json` (new, a node's) and
  `data:idempotency.json` (new, the server's).
- behaviour: a `/ws` request whose envelope has an `idempotency_key` (8 to
  64 letters, digits, `-` or `_`; else `invalid`) runs its family method
  once: the result is recorded (30 days, 2000 keys, a result over 16 KiB as
  `{idempotent: true}`) and the same key answered with it without running
  the call, across restarts; a key used for another method is refused; a
  failed call is not recorded.

Scenarios: `parity/scenarios/standalone/node-offline.yaml`,
`parity/scenarios/work/idempotent-replay.yaml`.

## 1.77

inventory: 0fcd6937d1cb762ae22346dfc95375a2ecc4db18b159b697c740c2e1cff31e5c

A page links the Work item ids a text names.

- rpc `bridge.work.locate` (new): `{ids}` gives `{found}`, by each id
  (8 hex digits or more, a whole id or a prefix naming one item) that
  names a Work item: its whole `item` id and its `title`. An id naming
  nothing, or several items, is left out. Scenario:
  `parity/scenarios/work/threads-targets.yaml`. Family: work.

## 1.76

inventory: 64897ed23bd7784c4713cb0503f2e7e844d238c378e9286d217976e225a25c39

A session a restart cut mid-turn is told so, in its own words.

- rpc `settings.limit_resume.get` and `.update`: `restart_message`, what
  such a session is sent (default "Roamgate restarted (Herdr or the
  computer) while you were working; continue where you left off."),
  instead of the usage limit's `message`. Scenario:
  `parity/scenarios/holder/restart-resume-mid-turn.yaml`. Family:
  settings, limit_resume.

## 1.75

inventory: 64897ed23bd7784c4713cb0503f2e7e844d238c378e9286d217976e225a25c39

Sessions a Herdr restart or a reboot cut mid-turn are continued, as a
usage limit's are once it resets.

- storage `data:restart-resume.json` (new): every Claude pane as the
  limit resumer last saw it, per connection and pane: its session, owner,
  `working`, and the resumer's run and connection generation it was seen
  under. Family: limit_resume.
- behaviour: a pane noted working that comes back stopped after a
  restart (a conversation whose holder is gone, `holder_gone_at`; a
  terminal seen under another run or generation) whose transcript's last
  turn was cut is sent `limit_resume.message`, one every 10 s, none while
  GameMode runs; a terminal pane still at its shell gets the agent's
  resume typed (`internal.conversation.resume_in_shell`). Idle,
  interrupted, usage-limited and closed ones are left alone. Scenarios:
  `parity/scenarios/holder/restart-resume-mid-turn.yaml`,
  `restart-resume-idle.yaml`, `restart-resume-interrupted.yaml`. Family:
  limit_resume.
- rpc `settings.limit_resume.get` and `.update`: `after_restart`
  (boolean, on by default) turns it off. Family: settings.
- vectors `contract/vectors/restart-resume.json` (new): how a transcript's
  end says its last turn was cut.

## 1.74

inventory: 5f8ae6b67419009d137ad5da6fb37adb8da82e8e38a74c23e4fbc4b3224f0459

A page links the thread and comment ids a text names.

- rpc `review.locate` (new): `{ids}` gives `{found}`, by each id
  (8 hex digits or more, a whole id or an unambiguous prefix) that names a
  thread or a comment of one of the connection's reviews: its `review`,
  its `thread` and, for a comment's id, the `comment`. An id naming
  nothing, or things in several reviews, is left out. Scenario:
  `parity/scenarios/review/browser-review.yaml`. Family: review.

## 1.73

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

A branch the scope picker offers says the worktree it is checked out in.

- reply: `git.refs`'s refs carry `worktree`, the directory of the
  worktree a local branch is checked out in, when it is not the checkout
  read. Scenario: `parity/scenarios/workspace/git.yaml` (golden
  `refs-worktree`). Family: git.

## 1.72

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

The project's coordinator takes an item nobody owns when the item's
comments go to it.

- behaviour: a comment on a work item with no owner, delivered to the
  project's coordinator (`sessionPane` of `work:<id>`), makes the
  coordinator the item's owner (`owner: {session}`, an agent's change
  logged as the coordinator's); an item whose owner's pane is gone keeps
  its owner. Scenario: `parity/scenarios/work/ownerless-comments.yaml`.
  Family: work.

## 1.71

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

An agent's name is matched without regard to case where a review compares
a comment's author with an agent.

- behaviour: a thread answered by its agent under a name cased otherwise
  than the review's agent (`claude` registered, `Claude` signed) no longer
  waits for it (`waiting`, `stop_check`, `watch`, delivery); the agent's
  own last comment, its edits and deletes, and the drafts a review request
  replaces match its name in any case. Scenario:
  `parity/scenarios/agent_socket/author-case.yaml`. Family: review.
- behaviour: a work item comment an agent rewrites is its own whatever the
  case of its name. Family: work.

## 1.70

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

A conversation whose pane holder went away and left its pane at the shell
(a host restart) stays in conversation mode, stopped, instead of going
back to the terminal.

- storage `data:conversation-leases.json`: such a lease keeps its session,
  agent and folder, drops `holder`, and gains `holder_gone_at` (and
  `asleep_at`); the agent lists it as a stopped conversation. Family:
  agent_chat.
- behaviour: the next start asked for (`agent_chat.send`, a message from
  another agent, `agent_chat.recover`, `agent_chat.resume` of its own
  session) types the pane holder into the shell again and goes on;
  `agent_chat.handover` to the terminal resumes the agent at the shell
  instead. A pane with anything else than its shell running gives the
  session to the terminal as before. Scenario:
  `parity/scenarios/holder/host-restart.yaml`. Family: agent_chat.

## 1.69

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

A local connection is supervised like an SSH one.

- A local connection whose Herdr does not answer (a boot that starts
  Roamgate before Herdr, on a Unix socket or a Windows named pipe) is no
  longer left in `error`: it is `reconnecting` and retried with the same
  capped exponential backoff, with no attempt limit, until it connects or
  the user disconnects or removes it. Family: connections.
- rpc: `connections.list`: an item's `error` (`message`), the last
  failure of a connection that is reconnecting or in error, now in the
  schema. Family: connections.

## 1.68

inventory: 294c0b96b2739383e846401f5591177c8627365b456c6e60f5c11df5167ad473

Each live session says the account it runs on.

- rpc: `agent_profile.account.current`: the account each live session of
  the server's machine runs on (`panes`: `connection_id`, `pane_id`,
  `session_id`, `agent`, `account`, `via`): its own account profile (or
  the user's own agy), else, for a session on the user's normal
  configuration, clauth's active account (`via: clauth`). Family:
  agent_profile.
- push `session_accounts` (keyed): the same, sent once to every browser
  when it changes. Family: agent_profile.
- reverse `profiles.host {op: panes}` gives each pane's `agent`.

## 1.67

inventory: 3745d8754bb1285bcad538bcc72a3a0e7342f6cb91604264a41ed80b9bf678bf

A conversation-mode chat's /resume lists the sessions of the pane's folder
and puts one of them in the pane.

- rpc: `agent_chat.sessions` (`pane_id`): the sessions the pane's agent
  kept for its folder on the pane's host, newest first (`agent`,
  `session_id`, `title`, `prompt`, `updated_at`, `size`, `current`), the
  one the pane runs marked and listed even with no transcript yet.
  Family: agent_chat.
- rpc: `agent_chat.resume` (`pane_id`, `session_id`): the pane's process
  starts again on that session of its folder (Claude's `--resume`, AGY's
  `session/resume`), a new work session; refused (`busy: true`) while a
  turn runs, a question waits, messages are queued or background work
  runs, and for a session the folder does not have. Family: agent_chat.
- assets: `sh/list-sessions.sh`, a folder's transcripts with their size and
  time, on a remote host.

## 1.66

inventory: 1f98c2bf4910a99d513a344eccef4d7b38dc2796ee523cb1c6aae9fe352c708a

The account chain takes any profile whose usage Roamgate reads, whatever
its agent: an account profile, or the user's own agy (a plain agy
profile, read as `agy/own`).

- settings: `profiles.chain.accounts` (and its lines, preferred and last
  resort) may name the user's own agy; a profile with no usage to read
  (an endpoint or API key profile, the built-in Claude) is still refused,
  now "<name> has no usage Roamgate reads (an account profile, or your
  own agy)". Family: agent_profile.
- push `agent_chat.notice`: `kind: account`, the chain's "Continued on
  <profile>" after it moved a conversation (sent since 1.57, missing from
  the schema). Family: agent_chat.

## 1.65

inventory: 1f98c2bf4910a99d513a344eccef4d7b38dc2796ee523cb1c6aae9fe352c708a

The Android app carrying a call says when Android gives its microphone to
another app, and when it comes back.

- ws: the voice socket's `{"op": "call_microphone_silenced", "call",
  "silenced"}`, from the app carrying the call: the page is told
  `{"event": "call_microphone_silenced", "call", "silenced"}`, to show
  "Another app has the microphone" until it comes back. Silenced, the
  utterance the page listens to on the call ends at once with what was
  heard, and no listening is told `stalled` or ended for want of audio;
  back, the call's listening watches its stream again. Family: voice.

## 1.64

inventory: c082c43943b5da7d320de1553f418f4ae288a70eb6172aa14376034c216b496c

The Work boards are listed by workspace, for agents and for Ranger, who
reads the Work board.

- tools: `work_list {boards: true}` lists every live workspace of every
  connection with its board (`bridge.work.place`'s): `{count, boards:
  [{workspace, workspace_id, connection, folder?, project, project_name,
  new?, parent?, open, for_you, coordinator?}], away?, note?}`, `project`
  null for a workspace without a folder, `away` the connections that did
  not answer in time. The tables `work`, `voice-work` and `claude-mod`;
  the review client's `work` help says so. Family: bridge.work.
- tools: Ranger's `work_boards`, `work_items {project?, state?, open?,
  tags?, query?, workspace?}` and `work_item {item}`, read-only, each the
  agents' `work_list` (`{boards: true}`, its item filters, `{item}`) run
  for the user, every board whatever the turn's scope; its instructions
  say when to use them. The Pi sidecar's run handler `work`. Family:
  assistant.

## 1.63

inventory: fcc0ac83d27886197075359f0bcd8bf058f596e33d4a4712b63221930766acb5

Every workspace has a Work board: a workspace no project holds makes its
own project, or joins the one its repository or name belongs to, with its
first item.

- rpc: `bridge.work.place {connectionId, workspaceId | paneId}` answers a
  workspace's board, `{project, new}`: the project holding it, or the one
  its first item makes (`new: true`) or joins (its folder among the
  roots). Family: bridge.work.
- rpc: `bridge.work.add` from a workspace (`workspace`, or the adding
  agent's address) naming that workspace's board (its id or name) makes
  the project, its outer workspace's as its parent, or adds the
  workspace's folder to the joined project's roots. Family: bridge.work.
- storage: a project's root may say `auto: true` (a workspace's folder: it
  holds that folder itself only, a workspace inside it gets a subproject);
  at most 500 projects (shared `WorkRoot`, `WORK_LIMITS.projects`).
  Family: bridge.work.
- shared: a workspace's place is its folder (its checkout and repository,
  else its main pane's directory), no longer its other panes'
  directories; `workFolderProject`. Family: bridge.work.
- tools: `work_add` says a workspace's name makes its board's project.
  Family: bridge.work.

## 1.62

inventory: f39eb98597398142beb73daebd227fb26fd9b173f2abdb1fbbd161ec35d76e63

Accounts read clauth's usage, and never take a session that did not choose
them.

- push `account_usage` and rpc `agent_profile.account.usage`: each reading
  says its `source` (`roamgate` or `clauth`). Family: agent_profile.
- rpc: `agent_profile.import.apply` lists the imported accounts that cannot
  start a session yet (`not_ready`: `name`, `reason`), and no longer
  changes the default profile; `agent_profile.import.take_over` gives a
  `warning` when the account cannot start yet. Family: agent_profile.
- rpc: `agent_profile.launch` gives `text: null` for the plain Claude (as
  it did; the schema now says so) and refuses an account on an SSH
  connection or one not ready to start. Family: agent_profile.
- push `agent_chat.notice` (`kind: error`): a session whose account cannot
  be used starts with the normal configuration, and its chat says why.
  Family: agent_chat.

## 1.61

inventory: f39eb98597398142beb73daebd227fb26fd9b173f2abdb1fbbd161ec35d76e63

An agent's comment can carry a question card: a short question and up to
six one-tap answers, as a work item's ask; the user's tap is their reply
in the thread.

- agent-socket: `add` and `reply` take `ask` (one or two sentences, 400
  characters at most) and `answers` (one per line, 6 at most, each cut to
  80 characters, repeats dropped), checked as a work item's; answers need
  an ask, a review comment (`draft`) and the user take none. Each comment
  of a thread's output carries `ask` and `answers` when it has a card.
  Family: review.
- cli: `roamgate-review add` and `reply` take `--ask ASK` and a repeated
  `--answer ANSWER`. Family: review.
- storage: a review comment keeps `ask` and `answers` (shared `ReviewComment`).
  Family: review.
- tools: the Claude mod's `review_add` and `review_reply` take `ask` and
  `answers` (a list). Family: review.

## 1.60

inventory: f39eb98597398142beb73daebd227fb26fd9b173f2abdb1fbbd161ec35d76e63

The one-line installers set up Herdr, which `roamgate herdr setup` can now
start without a user service.

- cli: `roamgate herdr setup --no-service` starts `herdr server` in the
  background instead of a user service (containers, machines without a user
  service manager); it does not start again after a reboot. Family: herdr.

## 1.59

inventory: 9183b30055dee35877a492c926632704654121f18548b76dc0d1fb4f453aa071

The agent switcher offers only the agents the pane's host has, and a
switch to one it does not have is refused before the running agent stops.

- rpc: `agent_chat.agents` (`pane_id`): each conversation agent (`agent`,
  `name`, `installed`, `current`) and the host's name (`host`); `installed`
  is looked up on the pane's host (over SSH for a remote one) with the
  login shell, kept five minutes per connection, null when it cannot tell.
  Family: agent_chat.
- rpc: `agent_chat.switch_agent`'s refusal says `not_installed: true` when
  the host does not have the agent's program; its `reason` is one sentence
  ("AGY isn't installed on Mac; staying on Claude"). limit_resume's
  fallback skips such an agent at once instead of asking again. Family:
  agent_chat.
- core channel: `conversation.host`'s `connection` answer gives the
  connection's `label`. Family: agent_chat.
- holder: a start that fails names the program it ran ("agy did not
  start: ...") instead of always claude. Family: agent_chat.

## 1.58

inventory: 03238ac03bba417704ef9f480b1a1dc3afd81d153f1c4c241ed7ed86f64b5255

The Usage view reads the account chain's moves and names the sessions that
spent an account.

- rpc: `agent_profile.account.switches` (`limit`): the chain's last moves,
  newest first (`at`, `kind`, `from`, `to`, `why`, `reading`,
  `session_id`, `ok`, `error`), kept in `accounts/switches.jsonl`. Family:
  agent_profile.
- rpc: `agent_profile.account.sessions` gives each session's `title`
  (its transcript's summary, else the first thing asked), `cwd`, the
  `pane` it last ran in and whether it is `pinned`. Family: agent_profile.

## 1.57

inventory: ab63cd4214c93ad2124286d8c01895c2c6a6b522812a37f79584261b63e0f4f4

clauth's profiles import as account profiles: each becomes an account
profile of the same name whose sign-in stays clauth's (a link to its
file, never refreshed, signed out or rewritten by Roamgate) until the
user takes it over; clauth's chain, lines, preferred account and days,
last resort, walk order and active profile carry over. Nothing under
`~/.clauth` is ever written.

- rpc: `agent_profile.import.scan` (what `~/.clauth` and the user's own
  agy hold, no secret), `agent_profile.import.apply` (`accounts`,
  `agy_default`), `agent_profile.import.take_over` (`profile`). Family:
  agent_profile.
- rpc: `settings.profiles.get`'s account gives `clauth` (the clauth
  profile) while clauth manages its sign-in. Family: settings.

## 1.56

inventory: 91f572a7a364cb6f8336b0f1ee55b966554e5c724f54fc42c127f19ef9b5c491

Account profiles form a chain that moves sessions along it: the global
default (`profiles.default`) leaves an account past its lines, the live
sessions on it follow (pinned ones only past the hard cap), and a session
stopped by a usage limit goes on with the next account. limit_resume's
fallback first asks the agent_profiles family; when no chain has the
session it keeps the conversation's fallback agent as before.

- types: `ProfilesSettings.chain` (`AccountChain`: `accounts`,
  `auto_switch`, `five_hour_line`, `weekly_line`, `lines`, `preferred`,
  `preferred_days`, `last_resort`, `walk`). Family: settings.
- rpc: `settings.profiles.get` and `.update` carry `chain`; `.update`'s
  refusal of other keys names it. Family: settings.
- rpc: `agent_profile.pin` (`pane_id`, `pinned`); `agent_profile.switch`
  takes `pin`; `agent_profile.get` says `pinned`. Family: agent_profile.
- env: `ROAMGATE_TEST_ACCOUNTS_URL` (from source only): a base URL for the
  account sign-in and usage servers. Family: agent_profile.
- wire: `internal.agent_profiles.chain_switch` (`connection_id`,
  `pane_id`; answers `applies`, `ok`, `unchanged`, `reason`), from
  limit_resume's fallback, retried and skipped as it;
  `internal.conversation.notice`
  (`pane_id`, `kind`, `text`). Family: agent_profiles, conversation.

## 1.55

inventory: b81d7ccb7746834f8fa021ba0cfb5b92d910a2052547ce4353736c0bd3429fee

Each signed-in account's usage is read by one scheduler (about every
90 s, `agy` every 10 minutes by asking `agy` itself) and kept in
`accounts/usage.json`; every browser is told what changed, once.

- rpc: `agent_profile.account.usage` (every account's last reading:
  `agent`, `id`, `status`, `usage` with its `windows`, plan, email,
  `read_at`) and `agent_profile.account.sessions` (`profile`, `since`,
  `until`: the sessions that ran on the account then, with the tokens
  their transcripts record there). Family: agent_profile.
- push: `account_usage` (keyed): `accounts` whose reading changed and
  `removed` keys. Family: agent_profile.

## 1.54

inventory: df089a2e7d64be8b4073b59a2dcd2461cce2eb45f85b4bf9dea7b97daa2d5aeb

An account profile signs in from Roamgate: Claude and Codex through their
own sign-in pages (the link opens in any browser; the code or the address
the page ends on is pasted back), `agy` inside `agy` itself, Roamgate only
asking it whether that works.

- rpc: `agent_profile.account.login.start` (`profile`; answers `kind`
  `link` with `login`, `url` and what to `paste`, or `terminal` with a
  `message`), `agent_profile.account.login.complete` (`profile`, `login`,
  `code`) and `agent_profile.account.logout` (`profile`), each answering
  the account's `auth`. Family: agent_profile.
- rpc: `agent_profile.get` lists an account profile's `account` (`id`,
  `auth`). Family: agent_profile.

## 1.53

inventory: 1ea6e625d343fe9210dc6b762ec9ec0b594918bbce0a3ef4b201ca4b6d1cfdcb

A profile may be an account profile: `account: {"id"}` names one sign-in
of its agent, whose configuration directory is
`<data>/accounts/<agent>/<id>/`. Profiles may name the agents `claude`,
`codex` and `agy`; settings without accounts read as before.

- types: `AgentProfile.account` (`ProfileAccount`), `ProfileView.account`
  (`ProfileAccountView`), `AccountAuthState`; `ProfileAgent` is
  `claude | codex | agy`. Family: settings.
- rpc: `settings.profiles.get` gives an account profile's `account` with
  its `dir` and `auth` (`unknown`, `signed_in`, `signed_out` or
  `needs_relogin`); `settings.profiles.update` keeps `account.id` and
  refuses two profiles on one account. Family: settings.
- storage: `data:accounts`, the account profiles' directories
  (`accounts/<agent>/<id>/`). Family: agent_profiles.

## 1.52

inventory: c119dd39a2b58b005c46f107ef82a616ddff98d092f9f19ce450b1d006a7aa87

A typed `~` path in Files is the connection host's home.

- rpc: `file.list` with a `path` of `~` or `~/...` lists that directory of
  the host's home (an SSH host's own), in either scope, as with `scope:
  filesystem` (the reply has `scope: "filesystem"` and absolute entry
  paths); its `scope` param and reply field are now in the entry.
  `file.reveal` reveals a `~` path in the host's home. Family: file.

## 1.51

inventory: c119dd39a2b58b005c46f107ef82a616ddff98d092f9f19ce450b1d006a7aa87

A node's page reaches its home only on the home's site, and takes the home
page's browser preferences.

- cli: `roamgate node --public-origin <https://origin>` names the node's own
  address on the home's site. Family: standalone.
- env: `ROAMGATE_NODE_PUBLIC_ORIGIN`, set by `roamgate node --listen` from
  it. Family: standalone.
- push: the hello's `node.public_origin` (and `GET /api/node`'s) carries it
  when given; the entry document's `<meta name="roamgate-node">` has it as
  `data-public-origin`. Family: front.
- http: `GET /node-preferences` on a home with `ROAMGATE_NODE_ORIGINS`: the
  frame a node's page opens to read, follow and write the home page's
  browser preferences over postMessage; framed by those origins only
  (`frame-ancestors`), answering only them, 401 without a session. Family:
  front.

## 1.50

inventory: 70d4b01c5087708a8b0d7a51e7a2eb30bc9dfbafdaae7c453fe4d35ee964af91

A conversation's permission nobody answers in time is denied, and the agent
is told to work around it.

- rpc: `settings.conversation.get` and `.update` carry
  `permission_timeout_seconds` (0, never, to 86400; 900 by default); an
  update takes it alone. Family: settings.
- channel: `conversation.host` op `permission_timeout_seconds` answers the
  setting; `ask`'s `timeout_ms` 0 means no time limit. Family:
  conversation.
- types: `AgentPermissionPrompt.expiresAt` is optional (absent: the prompt
  waits until answered). `InjectedKind` adds `permission`: the
  `<roamgate-permission-timeout tool seconds>` block an agent whose denial
  carries no message (AGY over ACP) is sent. Family: agent_chat.
- behaviour: an unanswered permission is denied with a message saying
  nobody answered within the time, to do the work another way if possible
  and otherwise to say what is needed and go on (Claude: in its `deny`
  control response; AGY: its reject option, then that message after the
  turn). Family: agent_chat.

## 1.49

inventory: 70d4b01c5087708a8b0d7a51e7a2eb30bc9dfbafdaae7c453fe4d35ee964af91

A conversation that hits its usage limit can continue on another agent
instead of waiting for the reset.

- rpc: `settings.conversation.get` and `.update` carry `fallback_agent`
  (`claude` or `agy`; an update's `null` clears it); an update takes either
  key. Family: settings.
- channel: the limit resumer calls `internal.conversation.switch_agent`
  with `reason: usage_limit` when it pauses a conversation and a fallback
  agent is set, then skips that pause. Family: limit_resume.

## 1.48

inventory: 70d4b01c5087708a8b0d7a51e7a2eb30bc9dfbafdaae7c453fe4d35ee964af91

A conversation-mode conversation is a work session kept across agents, and
moves between Claude and AGY in the same chat, one writer at a time.

- rpc: `agent_chat.switch_agent {pane_id, agent, reason?, fresh_session?}`
  answers `AgentChatSwitchResult`. Family: agent_chat.
- push: `agent_chat.backend_switched` (`from_agent`, `to_agent`,
  `work_session_id`, `session_id`, `reason`, the new agent's
  `capabilities`). Family: agent_chat.
- types: `AgentChatLease` and `AgentChatState` carry `work_session_id` and,
  during a switch, `handoff_phase`; the lease keeps the other agents'
  `agent_terminal_args`. `InjectedKind` adds `continuation`: the
  `<roamgate-continuation>` block an agent is given when a conversation
  moves to it. Family: agent_chat.
- storage: `data:conversation-continuity` (`<id>.json`,
  `<id>.events.jsonl`). Family: conversation.
- channel: `internal.conversation.switch_agent`. Family: conversation.

## 1.47

inventory: 049bad51aebad7406098bf2d0ce214d4bce2dba32087ca8791ced7d78d0efc5c

Conversation mode drives the Antigravity CLI (`agy`) as well as Claude
Code: an agy pane is taken over (the holder runs `agy acp --stdio`, ACP's
JSON-RPC) and handed back (`agy --conversation <id>`).

- types: `ConversationAgent` is `claude` or `agy`; `AgentChatCapabilities`'
  `slashCommands` may be `agy`. Family: agent_chat.
- exec: `program agy` (the pane holder's ACP child, the resumed TUI, and
  `agy -p /usage --output-format json` for the chat's /usage). Family:
  agent_chat.

## 1.46

inventory: 0cbf4749be847bf8ab63d58c516a6b1588c42ac164ad0f697ad6308f0cefa09a

A web search the voice companion runs is `searching` until it ends, as the
server and the page have always said; the schema named it `running`.

- http: `GET /api/voice/research` (and `?job=`): a job's `status` is
  `searching`, `done`, `failed` or `cancelled`. Family: voice.

## 1.45

inventory: 0cbf4749be847bf8ab63d58c516a6b1588c42ac164ad0f697ad6308f0cefa09a

A session's background tasks include those its subagents started
themselves, down to their own subagents, each listed once under the agent
that started it; and the agents the session did not start but resumed with
a message or heard end.

- rpc: `agent_tasks.get` and `agent_task.get` give `AgentTask`s (the shared
  type), with `parentAgentId` and `parent` (the agent that started one) and
  `foreign` (one the session only resumed or heard end). A subagent's own
  commands and monitors are listed only while both run. Family:
  agent_sessions.

## 1.44

inventory: 0cbf4749be847bf8ab63d58c516a6b1588c42ac164ad0f697ad6308f0cefa09a

The agents' clients on the server's machine are the roamgate binary itself
(`~/.cache/roamgate/bin/roamgate-review` and `roamgate-hold` link to it;
`roamgate review|hold` run the same); SSH hosts keep the Python clients of
`contract/assets/python`. Their command lines, requests on the agent
socket, output and exit codes are unchanged.

- env: the variables the clients read are listed, now that the crates read
  them: `ROAMGATE_REVIEW_SOCKET` (the agent socket, default
  `~/.cache/roamgate/review.sock`), `ROAMGATE_CLAUDE_START`,
  `ROAMGATE_HEADLESS`, `ROAMGATE_PANE_ID`, `ROAMGATE_HERDR_SOCKET_PATH`,
  and `ROAMGATE_HOLD_GUARD` (set by the holder on its child's guard).
  Family: review, conversation.

## 1.43

inventory: 9742d83183a59ed3e96c6adb4c1198d90ee7f5c1dffc54db23b58e1d83c6fe6c

The Bun server is gone (S25 cut-over, WP9): the server is the Rust binary
alone, `roamgate [server flags]` as the front with its own executable as
the core. The browser surface (RPC, pushes, HTTP, sockets, the agent
socket, the CLI) is unchanged.

- wire: `core-channel.md` describes the front and its core only. The
  owners table leaves: no `<data>/runtime/owners.json` (and no
  `roamgate owners`), no `owner` message, no `owners`, `shadow` or `side`
  in `hello` and `welcome`, no `shadow` flag on `call`, no shadow reads
  (`shadow.jsonl`); every family the core implements serves from the
  `welcome` until the channel closes. The Bun side of the channel leaves
  with the Rust core's link to a Rust front (`ROAMGATE_FRONT_CHANNEL`,
  `ROAMGATE_FRONT_TOKEN`), the Bun core (`ROAMGATE_SIDECAR_BIN`), the Rust
  core beside a Bun server (`ROAMGATE_CORE_BIN`) and the CLI pass-through;
  `ROAMGATE_CORE_STANDALONE` is no longer set or read (the core always
  answers in its own process). The handover targets (`*.release`,
  `review.socketsTaken`, `claude_mod.released`, `history.configure`,
  `activity.dayInput`, `review.addThread`) and the front's
  `internal.settings.get`, `.update`, `internal.history.release`,
  `internal.assistant.release`, `internal.voice.release`,
  `internal.review.mod_release` and `internal.review.close` leave. A socket
  no family serves is refused (`{accepted: false}`) instead of passed on.
  `owners/families.json` moves to `wire/families.json`, without `phase`,
  `shadow` and `cli`. The vectors keep the frames, the family of a method
  or path and the outbound queue.
- wire: `node-link.md`'s node contract is 2: the node link's `hello` and
  `welcome` lose `side` with the core channel's; a home or node of contract
  1 cannot read the other's handshake, a failed start that falls back to
  the SSH tunnel.
- env: the table lists what the Rust crates read, with the files that
  read it; `ROAMGATE_CORE_BIN` leaves, `ROAMGATE_CORE_SERVED_LOG` joins
  it, with the node's (`ROAMGATE_NODE_HOME`, `ROAMGATE_DATA_ROOT`,
  `ROAMGATE_NODE_TITLE_SUFFIX` and the home's `ROAMGATE_NODE_ORIGINS`),
  which no TypeScript read; `ROAMGATE_CLI_VERSION` is no longer read (the
  front and its core are one binary). `OPEN_BROWSER` and `--open` open the browser again once the
  server listens, as the Bun server did.
- storage: `file:owners.json` and `file:shadow.jsonl` leave.
- exec: the core channel's two spawn sites of the Bun server leave.
- schemas: `server.schema.json` is written by hand (its TypeScript source,
  `schemas/server-types.ts`, named the Bun server's types).
- assets: `assets/index.json`'s `used_by` names the crates' sources.
- The inventory digest is now that of the contract's own names
  (`scripts/contract/entries.ts`), not of the names the Bun server's code
  had: the check reads no server code.

## 1.42

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The node link carries terminals and the host's agent socket (family
connections, wire/node-link.md): a node profile's render socket is a proxy
whose streams go over the link while it is up, and the new `node.listen`
call has the node listen on the host's review socket and stream each of its
connections back to the connection's agent socket, instead of the master's
`ssh -O forward -R`, which stays the fallback and is set up again whenever
the link goes down. The inventory is unchanged.

## 1.41

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The node link (Mac node phase 2; family connections, wire/node-link.md): an
SSH profile may carry `"node": true` (refused with `remote_platform`
`windows`; kept by an edit that leaves it out), and the connection replies'
profiles name it (`connections.list`, `.connect`, `.create`, `.update`,
`.disconnect`). Such a profile runs `roamgate node --stdio` on its host over
its command master and sends its Herdr control calls, its event subscription
and its host commands through that link, falling back to the tunnel and the
master when the node is missing or speaks another node contract. The core
channel's `welcome` gains an optional `node` (`version`, `contract`), which
only a node sends. The inventory is unchanged.

## 1.40

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

A machine's node (Mac node phase 3; Rust only): `roamgate node --listen
<host:port> --home <origin>` runs the front and its standalone core again
with `ROAMGATE_NODE_HOME` (the home's origin) and `ROAMGATE_DATA_ROOT` (its
own data root, default `~/.config/roamgate-node`, in place of
`<config>/roamgate`, nothing migrated into it) and one local connection,
id `local`, to this machine's Herdr. The hello on its `/ws` carries
`node: {home, connection_id, version}` (push/hello.json) and an authed
`GET /api/node` answers `{node}` (404 outside a node). Its core serves the
front, host, workspace and agent_sessions families; every other family
keeps its name but answers `served_by_home` (calls), 404 with that code
(paths) and runs no background work, and the front refuses the same way
`settings.*`, `bridge.ui_settings.*`, `bridge.workspace_tree.*`,
`forward.*`, the connections' registry changes and `bridge.time_report`.
A node registers no notification feed, Claude mod hub or review agents,
records no activity, installs no Claude start hook, renames no tab,
publishes no task notification and runs no workspace auto-sync or
arrangement; its hello is not followed by the forwards. The server and
the browser surface of a home are unchanged; the inventory too.

## 1.39

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The Pi sidecar in installs and updates (S25 cut-over, WP8; family update,
cli/help/update.txt and rollback.txt, assets/sh/update-install.sh): the
installers (scripts/install-roamgate.sh, install-plugin.sh and .ps1) and
the update installer put the package's `roamgate-pi` (`roamgate-pi.exe` on
Windows) beside `roamgate` when the archive has one, with the binary's
checks (regular files, mode 0755, rename into place); an archive without
it is still accepted. The replaced `roamgate-pi` is kept as
`roamgate-pi.previous` beside `roamgate.previous` (none when the replaced
release had none), and `roamgate rollback` swaps that pair with the
executables; a `roamgate-pi` or `roamgate-pi.previous` that is not a
regular file makes it refuse before changing anything. `roamgate update`
on the latest release whose `roamgate-pi` is missing runs the update
installer, which then keeps the executable and `roamgate.previous` and adds
`roamgate-pi` (`Installed roamgate-pi <version> at <path>.`). The
inventory is unchanged.

## 1.38

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The core channel's frame kind 3 (S25 cut-over, WP6; wire/core-channel.md,
Frames): a `ws_send` of 4 KiB or more goes with its `data` apart,
unescaped, to a front whose `welcome` says `raw_data` (the Rust front's);
a Bun front gets kind 0 as before. A core built with
`roamgate-base/test-clock` follows the front's test clock as a debug one
does. Hybrid modes and the browser surface are unchanged; the inventory
too.

## 1.37

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

A standalone core builds each connection generation's composition root
(S25 cut-over, WP4; wire/core-channel.md, The standalone core): the
terminal bridge answers `terminal.*` and creation from a browser
terminal, which no longer fail with `standalone_unported`; the task
events reach the feed and the pages (`roamgate.task_notification`) from
Herdr's semantic notifications or the status tracker; tabs are renamed
after their agents; `host.master_ready` sets an SSH host's review client
up over the connection's master. Hybrid modes and the browser surface are
unchanged; the inventory too.

## 1.36

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The Rust binary's default server path (S25 cut-over, WP5):
`roamgate [server flags]` and `roamgate service run <file>` run the Rust
front with its standalone core (`roamgate front` stays a hidden alias),
`--help` prints the top-level help as the Bun server did, and a release
binary serves the web build it carries. On the standalone core
(wire/core-channel.md, The standalone core): the front sets
`ROAMGATE_PROFILE`, `ROAMGATE_PROFILE_DURATION` and `ROAMGATE_PROFILE_DIR`
(the CPU profile is the core's, ended on its clock) and
`ROAMGATE_CONTRACT_RECORD` (the front records requests and sockets, the
core its processes, in Bun's file format), passes `service run`'s
variables on, and sends one `internal.clock.advance` once the core is
started on a test clock. Hybrid modes and the browser surface are
unchanged; the inventory too.

## 1.35

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

A standalone core answers the browser RPCs and routes Bun answered with
its own code (S25 cut-over, WP3; wire/core-channel.md, The standalone
core): Herdr's topology and input methods with Bun's overlays,
`workspace.path`, `workspace.create`, `agent.list`,
`connections.agent_sessions`, `connections.agent_tasks`,
`integration.list`, `forge.status`, `forge.session`, `forward.*` (the
port forwards' registry, pushed to every browser), `settings.profiles.*`,
the uploads and the notification feed's socket. `internal.front.start`
carries `tls`, the scheme of the URLs the front was reached on, and
`port`, the port it listens on (never exposed by a remote forward).
Hybrid modes and the browser surface are unchanged; the inventory too.

## 1.34

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

A standalone core answers the rest of the reverse targets its families
call with what Bun did for them (S25 cut-over, WP2b; wire/core-channel.md,
The standalone core): the review family's (`review.socket`,
`review.host`, `review.forge`, `review.connection` with the rendered
pages' tokens and storage, `review.published`, `review.addThread`), the
mr_reviews family's (the inbox's glab and gh reads through one forge gate,
the reviews agent's turns on Claude Code), the work family's, the voice
family's, the notification feed's and `mr_cache.load`. Its `front` family
serves `/rendered/<token>/...` and a sandboxed frame's stray requests. Its
`voice.session_cookie` goes on to the Rust front, which answers it with a
new login. Hybrid modes and the browser surface are unchanged; the
inventory too.

## 1.33

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

A standalone core answers the reverse targets of the connections,
conversation mode, the Claude mod hub, profiles, Ranger, settings, the
local history, the activity log and the host family's generations with
what Bun did for them (S25 cut-over, WP2a; wire/core-channel.md, The
standalone core), feeds its families what Bun's runtime fed them, runs the
Claude mod hub from its start and tells the review family its agents (this
machine's socket). Its `server.scheduleExit` goes on to the Rust front,
which answers it and exits with code 0 a second later; a connection's
endpoints a family declares reach the core's `front` family first when no
connection is in their context. Hybrid modes and the browser surface are
unchanged; the inventory too.

## 1.32

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The Rust front runs without Bun (S25 cut-over, decision D1;
wire/core-channel.md, The standalone core): without
`ROAMGATE_SIDECAR_BIN` it spawns its own executable as `roamgate core` with
the new `ROAMGATE_CORE_STANDALONE=1` (`0` on a Bun core), welcomes it with
every family Rust's and sends it every route and socket it does not serve
itself. The front's new internal calls `internal.front.start` (the server's
configuration; the connections start) and `internal.front.stop` (at its
shutdown) go to the core's new `front` family, which terminates `/ws` (the
hello, RPC routing to connections and families, replies, pushes,
`bridge.ping`, `bridge.status`, `bridge.pause_others`, Herdr pass-through
with list deltas), answers `/api/health` and the connection-scoped routes,
and refuses what Bun answered with its own code and no family serves yet
(`standalone_unported`). A standalone core answers reverse targets in its
own process (`unknown_target` for one nobody registered) and delivers its
pushes to its own `/ws` sockets. The hybrid modes and the browser surface
are unchanged; the inventory too. `roamgate.bun` next to the front's
executable is no longer looked for.

## 1.31

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The local history is a family the core serves (S25 prerequisite, item
df7df4e2; wire/core-channel.md, The history family): `history` in
owners/families.json (`/api/history`, `/api/history/commit`,
`roamgate history`, the repo's status file and pass lock). While the core
owns it, roamgate-history runs the repo with Bun's files and commits; it
asks the new reverse target `history.release` (Bun's runtime stops, its last
pass written) before it starts, and `history.configure` to change
settings.json's `history` while Bun owns that file; the front sends the
writes of the stores it still owns as `internal.history.changed` and
`internal.history.work_changed`, one at a time, and asks
`internal.history.release` before its own runtime runs again. The browser
surface and the inventory are unchanged.

## 1.30

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

Behind the Rust front the Rust core serves the voice socket while it owns
the voice family (Phase 10, S22; wire/core-channel.md, The Rust core's link
to the Rust front): the Rust core links to the front
(`ROAMGATE_FRONT_CHANNEL`, `ROAMGATE_FRONT_TOKEN`, set by the front on its
Bun core and inherited by the Rust core), which sends it the `ws_open` of
`/api/voice/ws` and `/api/voice/call/signalling` first; a core that does not
own voice answers `{accepted: false, pass: true}` and the socket is the Bun
core's as before. The Bun core forwards `POST /api/voice/call/handoff` to
the core while it owns voice behind a Rust front. The browser surface and
the inventory are unchanged.

## 1.29

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

`roamgate setup voice` is the voice family's (Phase 10, S22;
wire/core-channel.md, CLI pass-through): passed through to the core while
Rust owns voice, `setup`'s other words staying the Bun CLI's. The browser
surface and the inventory are unchanged.

- owners: a family's `cli` entry may name a command and its first word;
  `voice` gives `cli` `["voice", "setup voice"]`.

## 1.28

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The voice family changes hands with one helper at a time (Phase 10, S22;
wire/core-channel.md, Families in the core): Bun's voice steps aside while
the core owns the family. The browser surface is unchanged; the inventory
too.

- wire, reverse target: `voice.release` (Bun closes its voice sockets and
  stops its helper, low-GPU watch, setup job and companion before the core
  serves voice).
- wire: the front's own call `internal.voice.release` (the core stops its
  own before Bun runs voice again).
- http: `/api/voice/ws` and `/api/voice/call/signalling` answer 503 from
  Bun while the core runs voice.

## 1.27

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

Ranger's archive and Workspaces arrangement tools run in the Rust core on
the archive and workspace families' code (Phase 11, S23), so the core no
longer asks Bun for them.

- wire, reverse targets: `assistant.workspace_tree` and `assistant.archive`
  are gone.

## 1.26

inventory: 55a67ea9b2a338ffd4cc48bb11d525829ca22a8477c59286f87c0b7ef869996a

The Rust front's Bun core runs the Rust core (Phase 7, S18;
wire/core-channel.md, Stage 2): with `ROAMGATE_CORE_BIN`, which the front
passes on, the Bun core spawns the Rust core and routes the families the
owners table gives it as behind the Bun front, handovers included.

- env: `ROAMGATE_CLI_EXEC` and `ROAMGATE_CLI_STANDALONE`, set by the Rust
  front for its Bun core: the front's executable, which the update family
  replaces (front).

## 1.25

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

The Claude mod hub runs in the Rust core while it owns both the review and
the conversation families (S21; wire/core-channel.md, The Claude mod hub),
Bun's otherwise. The browser surface, the agent socket and the mod's
requests are unchanged; the inventory too.

- wire, reverse targets: `claude_mod.mirror {mods: [{gone, live_until,
  pane}], tools}` (what Bun's synchronous readers read while the core runs
  the hub), `claude_mod.changed {connection_id, pane_id, change}`,
  `claude_mod.released`.
- wire: the front's own calls `internal.review.mod_take`, `.mod_release`,
  `.mod_flush` (at the front's shutdown) and `.mod_deliver {connection_id,
  pane_id, text, kind}` (the message id, null when the mod is gone, or the
  error `claude_mod_refused`).
- storage: claude-mod-inbox.json changes hands through the file between
  Bun's hub and the core's: the side giving the hub up writes it first.

## 1.24

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

Agent history cursors are the transcript's (agent_sessions, S21): either
side, or a restarted server, answers a browser's cursor the same, so a
cursor survives a flip and shadow reads compare like with like.

- rpc: `agent_history.get`'s `cursor.revision` is the transcript's size in
  bytes plus one and `cursor.epoch` a hash of the agent, path and file
  identity (with the signature once the file was seen rewritten); a delta
  is answered whenever its base can be read again from the transcript's
  prefix (append-only formats; Antigravity answers a snapshot unless
  nothing changed). The schema now lists the `cursor` parameter and the
  delta's `base_revision`, `upserts`, `removed` and `order`.

## 1.23

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

Conversation mode served by the Rust core (Phase 9, S21; wire/core-channel.md,
The conversation family), while the owners table gives the conversation
family to Rust. The browser surface (`agent_chat.*` and its events), the
holder protocol and the agent socket are unchanged; the inventory too.

- wire, reverse targets: `conversation.host` (what the core's services
  need of Bun by `op`: the connection, the SSH argv for its host, prompt
  cards, idle stop and keep awake, the profiles' launches, the mirror of
  the state Bun's synchronous readers read, `released` after a handover of
  the family).
- wire: the front's own calls `internal.conversation.attach`, the
  holder's requests (`.holder_hold`, `.holder_fg`, `.holder_output`,
  `.holder_handback`), Bun's callers of the service (`.prompt`, `.send`,
  `.switch_session`, `.restart_process`, `.restart_terminal`,
  `.auto_start`) and its notices (`.pane_closed`, `.sweep`,
  `.socket_closed`, `.stop`).
- storage: conversation-leases.json and conversation-suspended.json have
  one writer, the family's owner; they change hands through the files (the
  side giving the family up saves the holders' read positions on the
  leases first).

## 1.22

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

The review family served by the Rust core (Phase 8, S19; wire/core-channel.md,
The review family), while the owners table gives the review family to
Rust. The browser surface (`review.*`, `claude_mod.*`,
`/api/review/image`, the `review` push) and the agent socket's requests are
unchanged; the inventory too.

- wire: the front's own calls `internal.review.agents` (which hosts run the
  review client, the panes whose mod has its tools, the agent socket keys),
  `internal.review.call` (the front's own use of the service: Work board
  links, MR reviews, conversation mode's roots and prompts, Ranger's
  thread replies) and `internal.review.close` (before the front opens
  reviews.sqlite again).
- wire, reverse targets: `review.release` (Bun closes its service and lets
  go of reviews.sqlite), `review.socketsTaken` (the core listens on the
  agent sockets, renamed over Bun's paths), `review.published` (the core's
  pushes Bun acts on), `review.host`, `review.forge`, `review.connection`
  and `review.socket` (what the service and the agent socket ask of what
  Bun still owns, by `op`).
- agent socket: while the core owns the family it serves Bun's socket
  paths; the Claude mod's requests on it still reach Bun's hub until S21.

## 1.21

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

The workspace family served by the Rust core (Phase 6, S17;
wire/core-channel.md, The workspace family), while the owners table gives
it to Rust. The browser surface (`file.*`, `git.*`, `worktree.*`,
`bridge.workspace_tree.*`, the file routes, the `workspace.git_status`,
`workspace.last_step_completed` and `workspace_tree` pushes) is unchanged;
the inventory too.

- owners: the workspace family now also answers the settings that need git
  or worktree hooks (`settings.workspace_auto_sync.*`,
  `settings.worktree_directory.get`, `settings.worktree_hooks.get`,
  `settings.worktree_command.update`, `settings.update_repo`); `/api/history`
  and `/api/history/commit` left it (they stay with the local history
  runtime, the front's). Its writes of settings.json go through the
  settings family's writer, so the core must own settings too.
- wire: the front's own calls `internal.workspace.runtime_start`,
  `.runtime_stop`, `.events` (its runtimes and what their subscriptions
  saw), `.enrich`, `.last_step`, `.invalidate` and `.tree` (`get`, `apply`,
  `place`).
- wire, reverse targets: `workspace.ssh_run` (a command on a connection's
  SSH host, through whoever owns the host family's slots),
  `workspace.kept_steps` (the review service's steps with threads);
  `herdr.call` takes `fresh`; `connections.ready` names each connection's
  `ssh_host`; a browser call's ctx carries `client_ip` (file.reveal's
  loopback check).

## 1.20

inventory: 82630773da82f87c93e300a6bc0036fa849854059c54a53850415913eaebb075

Spawns off the server's event loop (Work item e5872732):

- exec: the shared runners (runProcessWithCode and its timeout), the
  binary runners, the runners fed on stdin and the Claude successor lookup
  spawn their commands from a worker thread (`utils/spawn-thread.ts`), one
  entry `spawn utils/spawn-thread.ts#spawnOnLoop` in place of their four
  (spawned on the loop only when threads are off). Commands, arguments,
  environment, timeouts and outputs are unchanged.
- The MR reviews' efforts store and the Reviews agent's conversation are
  written in the background, the JSONL appends share one appender, and a
  Ranger run's files are removed asynchronously; files and formats are
  unchanged.

## 1.19

inventory: 31a27c547dd692d57fa719181b21e2cd034d673e75b9c8e7341e7b44be734694

The agent sessions and the agent profiles served by the Rust core (Phase 9,
S21; wire/core-channel.md, The agent_sessions family and The agent_profiles
family), while the owners table gives those families to Rust. The browser
surface (`agent_history.*`, `agent_session.*`, `agent_seen.*`,
`agent_profile.*`, the agent session downloads, `agent_history.changed`) is
unchanged; the inventory too.

- wire, reverse targets: `agent_sessions.connection`, `.herdr_call` (Herdr
  as the readers see it, conversation mode's and the Claude mods' panes
  included), `.host_read` (a transcript read on the connection's host,
  stdout in base64), `.herdr_boot`, `.watch_remote` (the remote history
  watch helper), `.seen_written`, `notifications.clear_pane`;
  `profiles.host` (what the profile calls need of a connection, by `op`)
  and `profiles.sessions_changed` (each write of session-profiles.json).
- wire: the front's own calls `internal.agent_sessions.annotate`,
  `.quiet_turn`, `.note`, `.seen_reload`, `.flush`, `.socket_closed`,
  `.refresh`, `.remote_stat`, `.remote_exit`, and
  `internal.agent_profiles.store`.
- storage: agent-seen.json and session-profiles.json have one writer, the
  family's owner; the seen marks are flushed and read again on each change
  of hands, Bun's profile store follows the core's writes in memory.

## 1.18

inventory: 31a27c547dd692d57fa719181b21e2cd034d673e75b9c8e7341e7b44be734694

The voice family's adapter in the Rust core (Phase 10, S22;
wire/core-channel.md, Families in the core), landed Bun-owned: the voice
socket stays the front's until Rust is the front, so the family flips with
Phase 10. The browser surface (`/api/voice` and under it) is unchanged; the
inventory too.

- owners: `owners/families.json` gives `voice` the CLI command `voice`
  (`roamgate voice`), passed through while Rust owns the family.
- wire, reverse targets: `voice.errand_read`, `voice.errand_prompt` and
  `voice.errand_status` (the sessions the companion's errands go to,
  through Bun's own code for them), `voice.work_tool` and
  `voice.work_states` (the Work board the companion uses) and
  `voice.session_cookie` (a login for a call handed to another device).

## 1.17

inventory: 31a27c547dd692d57fa719181b21e2cd034d673e75b9c8e7341e7b44be734694

Stage 2 of the core channel (Phase 7, S18; wire/core-channel.md, Stage 2:
the Rust front): the Rust front holds the port and runs the Bun server as
its portless core. The routes, methods and pushes are unchanged: the
inventory reads the server's request handler, now `handleFetch` (Bun.serve's
`fetch` and the front's forwarded requests both call it).

- env: `ROAMGATE_CORE_CHANNEL` and `ROAMGATE_CORE_TOKEN`, set by the Rust
  front for its Bun core (front).

## 1.16

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

The MR reviews served by the Rust core (Phase 8, S20; wire/core-channel.md,
Reverse targets and Families in the core), while the owners table gives the
mr_reviews family to Rust. The browser surface (`bridge.mr_reviews.*`, the
`mr_reviews` pushes) is unchanged; the inventory too.

- wire: the front's own calls `internal.mr_reviews.board_tool` (the agent
  socket's `reviews` command), `.call` (a `bridge.mr_reviews.*` method the
  front asks, for an effort's leader pane), `.tree_changed`, and, for the
  reviews agent's turns run by Bun, `.agent_tool` and `.agent_event`.
- wire, reverse targets: `mr_reviews.connections`, `mr_reviews.connection`
  (scripts, folders, Herdr, launch and conversation mode on a connection),
  `mr_reviews.fetch` (glab and gh reads through Bun's forge gate),
  `mr_reviews.settings_write` (settings.json's `mr_reviews`, written only
  when unchanged since the core read it), `mr_reviews.review`,
  `mr_reviews.tree`, `mr_reviews.create_worktree`, `mr_reviews.run_model`,
  `mr_reviews.inference_models`, `mr_reviews.agent_command`,
  `mr_reviews.agent_turn` and `mr_reviews.agent_stop`.
- owners: the mr_reviews family takes the `roamgate reviews` command
  (`cli: ["reviews"]`): the core binary runs it while Rust owns the family.

## 1.15

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

Ranger served by the Rust core (Phase 11, S23; wire/core-channel.md, The
assistant family), while the owners table gives the assistant family to
Rust. The browser surface (`bridge.assistant.*`, the `assistant` and
`assistant_notification` pushes) is unchanged; the inventory too.

- wire: the front's own calls `internal.assistant.connections` (the
  connection table after each change), `.resume`, `.deliver_chat_comments`
  and `.release` (before the front takes Ranger back).
- wire, reverse targets: `assistant.release` (Bun disposes its own service
  before the core starts its), `assistant.connections`, `assistant.host`
  (what Ranger's context reads of the runtimes Bun owns, by `op`, with the
  dispatch gates and `gate_revoke`), `assistant.workspace_tree`,
  `assistant.archive` and `assistant.chat_thread_reply`; a message Ranger
  may show crosses as code `assistant_user` or `unsupported_platform`.
- wire, pushes: the core's `{assistant}` (key `assistant`) and
  `{assistant_notification}` go to the browsers through the front's
  per-socket deltas and the notification feed, as Bun's own service's.
- env: run from source, the front gives the core `ROAMGATE_PI_SIDECAR`
  (Bun's `server/src/assistant/pi-sidecar-main.ts`) unless it is set.

## 1.14

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

The Work board served by the Rust core (Phase 4, S15; wire/core-channel.md,
Families in the core), while the owners table gives the work family to
Rust. The browser surface (`bridge.work.*`, the `work` push) is unchanged;
the inventory too.

- wire: the front's own calls `internal.work.tool` (the agent socket's
  `work` command and the Claude Code mod's `work_*` tools),
  `internal.work.user_tool` (the voice companion's Work tools),
  `internal.work.questions_seen` and `internal.work.owner_pane`.
- wire, reverse targets: `work.review` (the review service: `find`,
  `open`, `get`, `session_of_comment`, `add_thread`, `add_image`,
  `edit_comment`, `delete_comment`, `move_thread`, `set_anchor`), `work.notify`
  (the For you notification), `work.git`, `work.read_file`,
  `work.checkout`, `work.panes`, `work.workspaces`, `agents.addresses`,
  `connections.list`, `history.changed` and `history.work_changed` (the
  local history Bun keeps), each run by Bun's own code for the board.
- storage: `data:work` (work.json, history.jsonl) has one writer, the
  family's owner; the voice companion's state line only reads work.json.
- vectors: `vectors/tool-params.json`, how every catalog tool's parameters
  are refused, in typebox's words, for the Rust tool registry
  (`roamgate-claude`) to say the same.

## 1.13

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

The host family served by the Rust core (Phase 5, S16; wire/core-channel.md,
The host family), while the owners table gives it to Rust.

- owners: `owners/families.json` gives `host` the eight profile methods by
  name (`connections.list`, `.create`, `.update`, `.remove`, `.set_default`,
  `.connect`, `.disconnect`, `.test`) instead of the `connections.` prefix:
  `connections.agent_sessions` and `connections.agent_tasks` read agent
  sessions and stay with the agent_sessions family. `host` keeps
  `connections.json` alone; `agent_profile.` and `session-profiles.json`
  move to a new `agent_profiles` family (Phase 9, with conversation mode);
  `data:profiles` (the `--profile` CPU profiles) moves to `front`.
- wire: the front's `internal.host.start`, `.stop`, `.herdr_call`, `.run`,
  `.ssh_hold` and `.ssh_release`; the reverse targets `host.runtime_start`,
  `host.runtime_stop`, `host.events`, `host.status` and `host.master_ready`;
  the handover of the connections in each direction without two processes
  holding SSH masters or session slots at once.
- http: while the connections are being handed to the Rust core, an API
  request (but login and logout) waits for them to settle, 10 s at most;
  the inventory reads that `/api/` prefix check as no route of its own.

## 1.11

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

Disk writes off the server's event loop (`up/loop-stall`):

- storage: reviews.sqlite and tasks.sqlite run with `PRAGMA synchronous =
  NORMAL` in WAL mode (FULL before), as activity.sqlite does: a crash never
  corrupts them, a power loss can take the last commits. roamgate-assistant
  opens tasks.sqlite the same way.
- The JSON stores, the contract recorder and the Work history write behind
  their changes, off the event loop; their files and formats are unchanged.

## 1.10

inventory: d1974dc1f1c8441606395df22b7df0530f55309e459f6b7aaa742d9c09dfc00b

The Herdr relay on SSH tunnels (Work item 3c813194): Herdr sleeps 100 ms
when a control connection's request is not there yet, which through an ssh
`-L` forward it never is, so every call to an SSH host took about 105 ms.

- exec, connections: the Herdr tunnel of a POSIX SSH host runs
  contract/assets/python/herdr-relay.py as its remote command instead of
  `-N`, and forwards the control socket to the relay's
  `~/.cache/roamgate/herdr-relay-<token>.sock`; the tunnel is ready once
  the relay prints `roamgate-herdr-relay ready`. A host where it does not
  start gets the direct forward for the rest of the runtime.
- env, connections: `ROAMGATE_DISABLE_HERDR_RELAY=1` (legacy
  `HERDR_GUI_DISABLE_HERDR_RELAY`) always forwards directly.

## 1.9

inventory: 858ef95c89ead36eee2dfeab1288e69afcb4fe9363a8f263bd97d5706ba06107

Fixed in the server and the contract together (Work items d2560b86 and
adbda23a):

- schemas, work: a work item's `title` and `source` are at most 300
  characters and a stored `ask` read back at most 400, the "..." of a cut
  included (`oneLine` kept `max - 1` characters plus "...": 302 and 402).
- push, agent_chat: a conversation's process started for a message, or
  warmed up with messages queued, stays `starting` until the message is
  written, then `working`; it no longer reports `idle` in between, which
  told the browsers and Herdr a turn had ended.

## 1.8

inventory: 858ef95c89ead36eee2dfeab1288e69afcb4fe9363a8f263bd97d5706ba06107

The Pi sidecar (Phase 12, S24; wire/pi-sidecar.md): Ranger's Pi driver
served over a child's stdin and stdout, for the Rust server at the cut-over
and for the Bun server when asked. Nothing changes without the variable.

- env: `ROAMGATE_PI_SIDECAR`, the sidecar Ranger runs Pi in; unset, Pi
  runs in the Bun server as before.
- exec: `spawn assistant/pi-sidecar-client.ts#defaultSpawnSidecar`, that
  sidecar, started on the first Pi call and closed after five idle minutes.
- wire: `wire/pi-sidecar.md`, its JSON-RPC methods both ways, held to
  `vectors/pi-sidecar.json`.

## 1.7

inventory: 7a9f4c37bd29ddf5c043740889e556fd1781240a2b911221336c08bed223a3a3

Bugs the parity suite found in the Bun server, fixed in the server and the
contract together (Work item a7b37023):

- rpc, activity: `bridge.activity.timeline` leaves out the connections in
  `activity.exclude.connections`, as `roamgate activity` does (it kept their
  focus spans).
- http, auth: `POST /api/logout` ends the cookie on the server too: a copy
  of it no longer logs in, even after a restart. storage:
  `data:session-secret.revoked.json` and `data:session-secret-*.revoked.json`
  (version 1, the SHA-256 of each ended cookie with its expiry in epoch
  seconds, dropped once expired, 10000 at most, 0600).
  `roamgate-base::revoked_sessions` reads and writes it (for the front's
  port, Phase 7).
- ws: a reply made after its browser left is skipped (debug log `send after
  close skipped`) instead of logged as `websocket send dropped during
  <context>`.
- http, voice: `POST /api/voice/settings` with no usable voice.json answers
  the `speech_rate` or `max_pause_ms` it kept, and `GET /api/voice` reports
  them, instead of the defaults.
- push, agent_chat: `agent_chat.session` carries the new `session_id` (the
  lease's old one before).
- http: `GET /api/voice/companion/memories` and `DELETE
  /api/voice/companion/memories/{file}`, served but missing, are listed;
  the inventory reads routes told apart by `pathname.match`.
- rpc: `bridge.mr_reviews.effort.*` and `bridge.mr_reviews.ledger.*` (16
  methods handed to `handleEffortRpc`), served but missing, are listed.
- env: `ROAMGATE_TEST_VOICE_HARDWARE` and `ROAMGATE_TEST_VOICE_MODELS_URL`,
  a test server's voice hardware and model download mirror, honoured from
  source only.
- `scripts/contract/scaffold.ts` writes only what it adds into an existing
  YAML file (anchors, flow mappings, quoting and comments kept; any other
  change is refused), pads appended Markdown rows to the table, and writes
  JSON as biome formats it, so `--regenerate` leaves no churn.
- cli, storage, archive: the contract follows the archive as the server
  keeps it since its search moved to the text repo: `roamgate archive`
  lost `--index` and `rebuild-index` (`rebuild-db` remains); its database is
  `archive.sqlite` (`DB_VERSION` 2, pinned in place of `INDEX_VERSION`, the
  `files` and `meta` tables only), the old `index.sqlite` with its FTS5
  tables is read as is and migrated by a writer, then deleted; the search
  results' `source` is `text` or `raw`. The inventory follows string
  constants through imports in `join(...)` storage paths, which adds
  `owner.pid`, `owners.json`, `roamgate-pass.lock`, `roamgate-status.json`
  and `shadow.jsonl`, served but missing.

## 1.6

inventory: e8d2775b8d2d0d084c05cd3b9614c25f53df62090f92d05dd69d596b212ede72

The data families served by the Rust core (Phase 3, S13 and S14;
wire/core-channel.md), each while the owners table gives it to Rust.

- settings (S13): the core is settings.json's one writer while it owns the
  family; the front reads and writes through it. owners: the family's `rpc`
  names the methods whose answer is settings.json alone (`settings.get`, the
  agent auto rename, claude start, conversation, limit resume and terminal
  transport settings, `bridge.ui_settings.*`), no longer the `settings.`
  prefix: the profile, worktree, repository and workspace auto-sync settings
  stay with their families. wire: `internal.settings.get`,
  `internal.settings.update` (error code `stale`), the reverse target
  `settings.changed`, and The settings family. vectors: `settings.json`,
  `normalizeGuiSettings` for every section.
- mr_cache (S14): `owners/families.json` gives the family no RPC any more
  (`forge.status`, `forge.session` and the PR card of `git.pull_request` stay
  answered by Bun, whose forge reads go with the host layer); it keeps
  `mr-cache/state.json`. Wire: the front's `internal.mr_cache.get` and
  `internal.mr_cache.flush`, the reverse targets `mr_cache.load` (a reader's
  forge read or pause, by token) and `mr_cache.release` (Bun writes and drops
  its own cache before the core reads the file).
- notifications (S14): `owners/families.json` gives the family the `push`
  command; the front's internal calls `internal.notifications.state`,
  `.publish`, `.clear_tag`, `.clear_pane`, `.clear_blocked_pane` and
  `.clear_prompt`; reverse targets `notifications.feed` (the feed's events
  after a change, and those to send to the notification sockets, which the
  front keeps until Phase 7), `notifications.clients` and
  `notifications.current`. http: `/api/notifications/push` describes its
  403 (`Forbidden`, text), which a recording now captures when the core
  answers. notifications.json, web-push.json and the feed's messages are
  unchanged.
- activity (S13): `owners/families.json` gives the family its CLI
  (`activity`, `roamgate activity` passed through to the core while Rust
  owns it). wire: the front's `internal.activity.start`,
  `internal.activity.signals` (what only the front sees in stage 1, each
  stamped with its arrival time: connection states, the Herdr events and
  listings the recorder reads, the agents conversation mode runs, closed
  browser sockets), `internal.activity.flush` (asked before each advance
  of a test clock) and `internal.activity.stop`, the handover of
  activity.sqlite without two writers, and the signals held while the
  table names Rust and the core has not connected (15 s at most); the
  reverse target `activity.hostScript` (the recorder's read-only git
  script on a connection's host); `activity.dayInput` is asked only while
  Bun owns the activity family (the core builds the day itself while it
  owns it). At shutdown the activity log stops before the core.

## 1.5

inventory: e8d2775b8d2d0d084c05cd3b9614c25f53df62090f92d05dd69d596b212ede72

The leaf families served by the Rust core (Phase 2, S12; wire/core-channel.md,
Families in the core, CLI pass-through): limit_resume, time_report, update
and herdr_setup, each while the owners table gives it to Rust.

- owners: `owners/families.json` gains `cli`, the commands of a family
  (`herdr` for herdr_setup, `update` and `rollback` for update); herdr_setup
  no longer lists `/api/herdr-info` (a connection endpoint, moving with the
  host family); the owners table gains `core`, written by the Rust binary's
  hidden `roamgate owners`.
- exec: `spawn core-channel/cli.ts#defaultRunCore`, the core binary running
  such a command while Rust owns its family.
- storage: `data:runtime`, the channel's runtime directory, now named by the
  CLI too.
- wire: `welcome.clock` and `internal.clock.advance`, the front's test clock
  followed by the core's families; `internal.<family>.<op>`, the front's own
  calls to a Rust-owned family (`internal.limit_resume.poke`); the core's
  variables `ROAMGATE_CORE_SERVED_LOG`, `ROAMGATE_CLI_EXEC`,
  `ROAMGATE_CLI_VERSION`, `ROAMGATE_CLI_STANDALONE` (the executable an update
  replaces, set by the CLI pass-through and by the Bun server for its core).
- wire, reverse targets: limit_resume's `connections.ready`,
  `settings.limit_resume.get`, `conversation.owned_panes`,
  `conversation.prompt`, `claude_mod.panes`, `claude_mod.deliver`,
  `agent.transcript_tail` and `herdr.call`'s `timeout_ms`; time_report's
  `activity.dayInput` (until the activity family moves, S13); herdr_setup's
  `herdr.setupGuard` and `herdr.ping`; update's `server.scheduleExit`. The
  update and herdr_setup families are routed to the core at their own
  routes, keeping the front's method match and idle budget.
- rpc: `limit_resume.resume_now` and `limit_resume.skip` replies list
  `reason` (both servers always sent it; the schema was typed from
  recordings that lacked it).

## 1.4

inventory: d5e5059d19561624ff411e94d84f54be73194cd192816f98f826e21ea0a5e78b

The internal channel to a Rust core (wire/core-channel.md), off unless
`ROAMGATE_CORE_BIN` names one (the channel itself, no family):

- env: `ROAMGATE_CORE_BIN`, `ROAMGATE_CORE_TEST`.
- exec: `spawn core-channel/supervisor.ts#defaultSpawn`, the core.
- constants: the voice helper's frame codec moved to
  `server/src/utils/frames.ts` (`MAX_FRAME` unchanged); the channel's
  `PROTOCOL` 1, body chunk kind 2 and 64 MiB frame cap are pinned.
- wire: `core-channel.md`; owners: `owners/families.json`, the families, their
  methods, paths, files and shadowed reads; vectors: `core-channel.json`.

## 1.3

inventory: 7502f4677baf20ae3c3b0888708790b4aad9f3903f373ad9ce31068e3edb5176

No inventory change; the schemas follow shared/ (all families):

- schemas: `shared/agentSession.schema.json` (AgentCommand, AgentTask,
  AgentTaskSummary, PublishedArtifact, SessionArtifact, WorkflowAgentView,
  WorkflowView) and `shared/agentHistory.schema.json` (HistoryCursor,
  HistoryEntry, HistoryUpdate), the session and History wire types the server
  now takes from shared/.
- schemas: `shared/mrEffortBoard.schema.json` is gone with its module, which
  moved into the web app (MrEffortColumn was never on the wire).
- the check fails on a schema file no module of shared/ or the server's
  types makes any more, and `scaffold.ts --regenerate` deletes such files.

## 1.2

inventory: 7502f4677baf20ae3c3b0888708790b4aad9f3903f373ad9ce31068e3edb5176

No inventory change; the parity suite now covers every entry.

- typed from the parity suite's runs: every RPC method but `bridge.ping` and
  the Herdr pass-through, every push but `event:workspace.git_status` and
  `event:workspace.last_step_completed`, every socket message, the agent
  socket's operations (requests name every field the Python client,
  roamgate-hold and the Claude mod send; HolderReply accepts a hold carrying
  `commands` and `output_from`) and 44 of the 78 HTTP operations.
- schemas: `AssistantSource` carries `connection_label` and `label`
  (reconcile.json).
- golden/: goldens of the parity scenarios, recorded from Bun.
- normalize.json: more normalizers (hex and short ids, git shas, tokens,
  opaque stamps, sizes, session file stats, history entry ids).
- the record checkers (TS check.ts and the suite's Rust one) treat a key
  several anyOf branches describe as unknown only when every branch lacks
  it, and ignore schema errors on values the recorder redacted.

## 1.1

inventory: 7502f4677baf20ae3c3b0888708790b4aad9f3903f373ad9ce31068e3edb5176

Found by the parity suite (parity/), no change of the server:

- pushes: `event:roamgate.limit_pauses` (limit_resume), which the inventory
  missed because its name is a constant imported from shared/; the inventory
  now reads such constants.
- typed from the suite's runs (params and replies of what the scenarios
  exercise, against the generated schemas where they exist):
  - pushes `hello`, `event:roamgate.limit_pauses`, `ui_settings`,
    `settings.terminal_transport.updated`;
  - limit_resume: `limit_resume.list`;
  - settings: `settings.get` and get and update of `limit_resume`,
    `agent_auto_rename`, `claude_start`, `conversation` and
    `terminal_transport`; `bridge.ui_settings.get` and `.update`;
  - notifications: `bridge.notifications.status`, and in the HTTP document
    `/api/notifications/push` (GET, POST, DELETE);
  - herdr: `/api/herdr-info` (both), `/api/herdr/setup`, `/api/herdr/status`;
  - update: `/api/update/check`, `/api/update/install`;
  - time_report and activity: `bridge.time_report`,
    `bridge.activity.timeline`, `activity.presence`;
  - archive: `bridge.archive.search` and `.open`;
  - mr_reviews and forge: `bridge.mr_reviews.inbox`, `seen`, `feedback`,
    `pin`, `unpin`, `hide`, `unhide`, `order`, `override`, `view`,
    `settings.get` and `settings.update`; `forge.status`;
  - work: the fifteen `bridge.work.*` methods, and `/v1/work` on the agent
    socket.
- vectors: `vectors/voice-frames.json`, the voice helper's frame codec, read
  by bun test and by the parity suite.
- `normalize.json`: the parity suite's named normalizers.
- http: a last `{static}` or `{path}` segment of a path stands for the rest of
  the path (the app shell at `/`, nested static files, a rendered page's
  files); the record checker matches them so.

## 1.0

inventory: f12917316e11265ca4378b30d1f301b5886c9edeb904e002e3ea02f6e1e8d2ea

The first inventory of the Bun server, frozen: 259 browser RPC entries
(including the Herdr pass-through), 46 pushes, 68 HTTP paths (48 tested with
their method), 52 operations and events of the notification, voice and
signalling sockets, 38 agent socket commands, 164 CLI names (18 commands with
their actions and flags, 18 server flags) with 20 help goldens, 107
environment variables, 90 storage names with the SQL of 5 databases, 65
process names (41 spawn sites, 24 programs), 27 pinned versions and limits,
and 317 JSON Schema definitions generated from shared/ and the server-local
wire and file types.
