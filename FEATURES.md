# Roamgate Features

A Web/PWA workspace for coding agents.
[Install](./docs/DEPLOYMENT.md) | [Tutorial](./docs/TUTORIAL.md) |
[Keyboard shortcuts](#keyboard-shortcuts)

## Local chats

The home page opens **Native Chat**. Choose **New workspace** and select a
workspace folder to start a branch, or choose **Add folder** to register
another folder. For your first workspace, the folder form opens directly.

Browse to a trusted folder on the server, select an
[installed agent](./docs/DEPLOYMENT.md#local-chat-agents) and choose
**Create workspace**. The folder appears as **Main checkout** with one chat
tab. The agent starts in that folder when you send the first message or open
**Agent settings**.

- **Workspaces** lists the worktrees under each workspace. Select a worktree
  to return to its tabs. The number beside it counts open chats.
- Selecting a workspace folder or using the branch button next to its name
  opens **New branch** with an editable name. Use **Shuffle** for another
  suggestion or type your own. The form previews the folder name.
  **Create worktree** creates a sibling directory from the workspace's
  current commit, leaving uncommitted edits in place. **Link existing** adds
  another checkout of the same repository. Both require Git checkout roots.
  Choose a default agent for the worktree and its first tab.
- Use **+** beside the tabs to start another chat. The worktree's agent is
  preselected. You can choose a different one. Tabs share files and keep
  separate conversations and drafts. Drafts stay in the current browser tab.
  Enter inserts a newline. Ctrl+Enter or Command+Enter sends the message.
- **Agent settings** beside the attachment button loads available models for
  Codex, Claude Code, Pi, Kimi Code, DeepSeek Harness (dsh), AGY and Maki.
  Change settings while idle. Saved choices apply from the next message in
  that tab.
  - Codex offers the selected model's reasoning levels and read-only or
    workspace-write access. Claude Code offers plan, standard and accept-edits
    modes.
  - On Pi, Kimi Code and dsh, choose **Save model** to load the new model's
    thinking options. Pi uses its own tool settings and can edit files and run
    commands directly. Kimi Code exposes Default and Plan permissions when
    the agent offers them.
- Expand a tool call to inspect and copy its input, command or result. File edits
  show a diff when the agent provides the patch or before and after text.
  Consecutive calls share a collapsible group with running and failure counts.
  Older chats may only have tool names and outcomes.
- Sending clears the editor immediately. Use **Queue message** while the
  agent is working or the connection is down. Up to eight pending messages
  per chat run in order when connected and idle. You can edit or remove
  queued messages. A failed send pauses the queue until you retry or remove it.
  After a reload, check any unconfirmed messages before retrying them.
- Switching tabs or opening **Changes** preserves your reading position.
  Use **Jump to latest** to resume following replies.
- Paste a screenshot, drop files anywhere in the chat, or use **Attach files**.
  On mobile, **Add images** opens the photo picker. Check thumbnails, open an
  image at full size, or remove a file before sending. A message can contain
  just attachments. You can attach up to eight nonempty files, 5 MiB each and
  8 MiB in total. Unsent files stay in memory when you change chat tabs.
  Choose them again after a page reload.
- Roamgate sends PNG, JPEG, GIF and WebP images to agents with image input.
  Other files and images for text-only agents are shared by local path. The
  agent needs permission to read that path. Sent images remain viewable in
  the chat. Archiving retains the local files with the chat history.
- **Preview Markdown** shows how your draft will look before you send it.
  Prompts and replies render headings, lists, tables and highlighted code.
  Use **Show raw Markdown** to read the source or **Copy Markdown** to copy
  it. **Wrap lines** changes how a code block fits on screen. **Copy code**
  preserves its indentation and line breaks.
- **Chat** lets you check progress, answer questions, approve a tool once,
  deny it or interrupt a turn. Wait for the turn to end before sending another
  message. You can close the browser and continue from another device.
- **Files** and **Changes** show read-only file previews and Git diffs for
  the selected worktree.
- **Archive tab** stops an idle agent and closes the tab. Its local record,
  branch and files stay on disk. The worktree remains available even after
  you close its last tab.

Switch between **Native Chat** and **Herdr** at the top of the workspace
sidebar. On a phone, tap the sidebar icon in the upper left to open it.
Switching views leaves both the chat and terminal running. Each keeps its
own history.

## Workspace, Tab, and Pane Navigation

- On desktop, select the current workspace in the top bar to search across
  workspaces and panes. The command menu searches actions and files, with
  matches in command names ahead of matches in descriptions. Activity, Zen
  mode, shortcuts and Preferences sit below the workspace list.
- Click **Views** at the top of the desktop sidebar to collapse or expand
  the shortcuts. The current view stays open and its name remains visible.
  The browser remembers this setting across workspaces and reloads.
- Create, rename, pin, reorder, switch, and close workspaces and tabs. Linked Git
  worktrees group under their repository. Pinned tabs lead the tab strip and
  cannot be closed from Roamgate. Drag-to-reorder needs Herdr 0.7.2+.
- Linked GitHub PRs and GitLab MRs appear in right-side sidebar badges with their
  number (`#N` for GitHub, `!N` for GitLab) and an open, draft, merged, or closed
  icon, preserving the workspace name. When several requests match, the sidebar
  shows the most recently created one. The workspace menu opens that request
  directly. Clicking the badge (or Enter or Space on it, or a tap on a phone)
  opens the request on its forge in a new tab without selecting the workspace;
  Option+click opens a GitLab request's review in Roamgate. The badge uses the
  status already loaded and asks the forge nothing. Status refreshes every
  minute after each check; unresolved requests keep the branch label. A
  refresh keeps the current badge visible, and a failed refresh keeps the last
  known request dimmed with its last successful check time. A rebase stopped on
  a detached HEAD keeps the rebased branch's request. This uses
  the same host-side authentication as the
  [PR/MR status card](#workspace-inspector).
- New workspace paths accept absolute paths or `~/` and suggest subdirectories
  as you type. Leave the field blank to use Herdr's default directory.
- Split, resize, focus, swap (drag the handle at a pane's top center), zoom, and
  close panes. On desktop, use the controls below the terminal to split it
  or click the folder name to copy the working directory.
- Drag a pane's handle onto another tab to move the pane there, or onto **+**
  to give it a tab of its own. Hold it over a tab to open that tab, then drop
  it on a pane's edge to place it on that side. Running programs keep going.
- Select the magnifying glass in the top bar to open the command menu.
  Search workspaces, worktrees, files, tabs, panes, and agents, or type a file
  path to open it.
- Desktop **Zen mode** hides app chrome so the terminal fills the window. The
  small tab at the top edge exits Zen or opens the application menu in place.
  When a view with its own header fills the top of the screen (the expanded
  inspector, the review, a pane's chat, a file's Review only bar), those two
  buttons sit at the end of that header instead of hanging over it.
- **Preferences > Sessions > Automatic tab renaming** names default tabs
  from the focused agent's bound session title, or its own terminal title.
  Existing custom labels are preserved. After a bridge restart, previously named
  tabs are also preserved rather than adopted again. The setting is shared by
  connections; turn it off to stop automatic updates.

When a pane on an SSH connection prints a `localhost` URL, clicking it offers to
**forward the port** over SSH (to the same port number when free) and opens the
forwarded address. **Forward a port** in the command menu does the same. The
connection switcher lists the ports your own processes listen on, on either
side, and forwards either way: a remote port brought here, or a local one exposed
to the remote so processes there, agents included, can reach it. Active forwards
are listed with a stop button. Forwards bind loopback here and ask for loopback
on the remote (a remote sshd with `GatewayPorts yes` binds every interface
instead), close with their connection, and are offered only when Roamgate runs
on the machine you browse from.

Each browser keeps its own workspace and tab selection on endpoint connections;
older (legacy) connections share navigation. Pane focus, layout, and terminal
sizes within a tab are always shared. See
[compatibility](docs/DEPLOYMENT.md#herdr-compatibility).

### Overlay Tab

Each Space (Herdr workspace) can float one of its tabs above the others: press
`Option+O` (`Alt+O` on Windows/Linux) to show it, and again to hide it. The
first press in a Space without one creates a tab with a shell in the workspace
root (the checkout Herdr reports, otherwise the focused pane's folder) and shows
it. **Show as overlay** in a tab's menu or the command menu floats any other tab
instead, which sends the previous one back to the tab strip; **Back to tabs**
undoes it.

The overlay is an ordinary tab: split, focus, resize, and close its panes as
anywhere else, with the same paste, selection, image paste, and theme; its
split buttons sit in its title bar, where they hide no terminal text. Its
terminals stay attached while it is hidden, so showing it is instant. Showing
it puts the keyboard in its focused pane, even from an agent chat's message box,
and hiding it gives the keyboard back to the pane underneath. Drag its title bar
to move it and its edges or corners to resize it (double-click the title bar to
recentre it). Its maximise button, or `Option+Shift+O` (`Alt+Shift+O`) while
it shows, fills the main area right of the sidebar and below the header, and
restores its floating size and place the same way. Each browser remembers
where it was, whether it was maximised, and whether it was shown in each Space:
only hiding it (the shortcut, Hide, Back to tabs, or Stop) hides it, so
switching Spaces shows each Space's overlay as it was left there, and a reload
brings it back. Pressed in a review, `Option+O` shows the overlay above the
review, and hiding it gives the keyboard back to the review. On a phone it
opens as a sheet over the terminal from **⋮ > Overlay tab**, and Back hides
it; a switch or a reload leaves it closed there.

The overlay tab never appears in the tab strip, tab counts, the phone's tabs
button, the pane switchers, workspace rows, or Ranger's lists. The choice of tab
is kept on the Roamgate server, so every browser sees the same one, and it
survives restarts of Herdr, Roamgate, and the machine. **Stop** in its title bar
closes the tab and its shells; closing the workspace closes it too. Herdr's own
TUI shows it as a regular tab.

### Recent Pane Switcher

Switch between the 12 most recently focused panes across tabs and workspaces.
On macOS hold Ctrl and press Tab (Shift reverses); release the modifier or press
Enter to switch, Esc to cancel. Press K to switch to search mode.
Pressing the shortcut twice comes back to the pane it started from, whichever
connection that pane is on.

With **All servers** selected in the workspaces panel, other connections' panes
follow yours, labelled with their connection: one per workspace here (the one
most recently used there), every pane in search. Selecting one switches to that
connection and focuses the pane. With **Current** the switcher covers only the
connection you are on.

### Workspace Scope

**Switch between workspaces** in Menu → Preferences → Behavior turns the
switcher into a workspace switcher: one entry per workspace, most recently used
first across every connection, landing on the pane you last used there. One
press returns to the workspace you were on just before; each extra press while
the modifier is held goes one workspace further back. The history is kept in
this browser, so it survives a reload. The recent switcher and its
search both follow the setting, which is remembered for this browser, and
search lists equal matches in the same order. Every
workspace is listed, including ones never visited here, and a search still
matches on the tab, directory, or agent of any pane in a workspace.

### Pane Search

`Alt+K` searches **every** live pane by workspace, tab, cwd, or agent
name/status, on this server and the other ready ones; every row shows its
server, which is searchable too. All words must match, in any order, each
fzf-style: its letters in order within one field (`rgdic` finds
`roamgate-dictation`), with word, path and camelCase starts and runs of
letters scoring higher; the matched letters are highlighted. A workspace whose
name is the query comes first, then names starting with it, names with a word
starting with it, names containing it, names matching letter by letter, and
last the workspaces matched only by directory, tab or agent, on every server
alike. Equal matches put what needs you first, then keep the recent order. The
phone's workspace search ranks the same way. Enter switches, opening another
server's agent on its server; `Alt+K` or Esc closes.

With **All servers** selected, search covers every pane of every connection, not
only agent panes, so typing a workspace, agent, or connection name finds it
wherever it lives.

## Full Browser Terminal

- Server-rendered terminals with full keyboard input, IME, CJK punctuation, and
  multiline paste.
- Scroll with wheel, trackpad, touch, or page shortcuts. Mouse-aware apps
  receive clicks and drags; hold Option (macOS) or Shift to select text instead.
  A trackpad's burst of wheel events scrolls once per frame, and a selection
  dragged past the pane's edge keeps scrolling, up to a page per step.
- A shell's last 1,000 history rows scroll locally: the first wheel up reads
  them once, without moving anybody's view, and the next wheel moves repaint
  at once while the pane's own view follows. Above them, or in a viewer
  narrower than the pane, scrolling goes through Herdr as before.
- Terminals paint with WebGL when the browser has a hardware GPU context, and
  with xterm's DOM renderer otherwise (no WebGL, a software rasterizer, or a
  lost context).
- On macOS, Option types characters (`@`, `[`, `~` on many layouts) by default.
  **Menu > Preferences > Behavior > Option key as Alt in terminals** makes it
  send Alt-modified keys instead, for shell and Herdr Alt bindings.
- Paste images or drop files onto a pane to upload them to that pane's host and
  insert their quoted paths (without pressing Enter). Dropping explorer rows
  inserts paths without uploading. Uploads expire after 24 hours by default.
- `Cmd/Ctrl`-click opens URLs in a browser tab and file paths in the preview.
  On touch, long-press and choose **Open link** or **File actions**.
- OSC 52 clipboard writes go to the browser that most recently typed into the
  foreground session, which is not necessarily the pane that produced the
  write; see [clipboard limits](docs/DEPLOYMENT.md#herdr-compatibility).

Herdr 0.9.1+ resolves URLs that wrap across lines. See
[link contracts](docs/ARCHITECTURE.md#links).

## Workspace Inspector

Open **Files**, **Changes**, **Commits**, **Agent History**, **Work**,
**Reviews** or **Activity** from the desktop sidebar, Inspector button, shortcuts, or
workspace and agent menus. Select **Terminal** or **Chat** in the sidebar
to return to the current tab, even after switching tabs with the inspector open.

- The header is the inspector's only row of chrome: the checkout, the
  view tabs (each an icon with a tooltip naming it and its shortcut; below
  a wide inspector only the shown tab is named), the shown view's own
  controls, then Expand, **More** (dock right or bottom, expand, the
  commands; its tooltip names the checkout once the row has no room for
  it) and Close; expanded in the app's Zen, Zen's way out joins them. No
  view needs a separate toolbar for navigation. The header beside the tabs
  contains the following controls.
  - **Work** keeps the project picker, workspace filter and counts next
    to search on the board. Use **New item**, or **+** on a phone or in
    an item. The header offers Switch workspace, layout options, Read
    again (`r`) and Keys (`?`). Actions that do not fit move to **More**.
  - **Reviews** keeps Inbox and Chat together. Refresh (`r`), Keys
    (`?`) and Settings also move to **More** as the panel narrows.
    On a phone, use **+** to add a request.
  - **Changes**: the review's whole head, from the changed files and
    Review only buttons, the scope or review picker and the commit bar to
    the agent's chip, **Overall comment**, the reviewed count, the
    comments and unresolved chips and the side by side / unified / wrap
    menu. The review's context (scope, commit) follows the tabs, its state
    and actions are at the row's end. The scope never gets narrower than
    readable: the other controls go first, by priority (the commit picker
    and the threads chip last), measured as the row is drawn, into the
    row's one menu, which is the inspector's **More**: the controls with
    no room, then the review's entries (context, resolved threads, GitLab,
    copy), then docking and Commands. When even the scope has no room, the
    view tabs fold into one button, as on a phone;
  - **Files**: the file shown, its Back and Forward, name (its path in the
    tooltip) and actions, as icons with tooltips (URL a globe, Point a
    crosshair, Scripts a code mark lit while they run); its comments are one
    control ("2 open of 5", "2/5 open" once on one, "All resolved"), with the
    unresolved arrows and "only those" beside the count. The row is never
    wider than its room: the name gives way first, then the least used
    actions go behind a ⋮ button at the row's end, measured as the row is
    drawn and resized, and listed under it with their names; the comments,
    Full screen (Review only), the Preview/Source switch and Close stay. Its
    tabs and its tree's search stay in the view;
  - **Commits**: the checkout's pull or merge request, as a chip;
  - **History**: the session's name, its chips and actions.
    A view keeps controls inside its content (Work's Back, a column's head),
    never a full-width bar. Review only and the Files preview's zen, which
    cover the window, keep their one row of their own. A narrow dock and a
    phone keep the one row: the tabs as icons, the view's controls next to
    them scrolling sideways, More and Close at the end. From the tabs, Tab
    goes on to the view's controls; every key stays as it was.
- Dock right or bottom, resize, or expand. Narrow layouts use drill-down views.
- **Open the inspector expanded** (Preferences, Layout, desktop) opens it
  expanded every time it opens, however it is opened; Restore Inspector dock
  docks it until it closes, and the next opening is expanded again.
- Single-click opens a temporary preview tab; double-click keeps it. Open files
  are restored per connection and checkout. A file outside the checkout, and
  any file of a workspace without one (whose Files root follows its focused
  pane), is kept by its absolute path, so it reopens where it really is.
- Files search covers names, paths, and file contents across the checkout
  (respecting `.gitignore`, up to 100 results).
- Files refresh automatically after an agent step completes in the workspace,
  preserving expanded directories and selections.
- Commits browses the current branch with per-commit diffs and file previews.
  Wide panels show commits, changed files, and diffs in three columns; drag the
  commit-list divider to resize it, or double-click to reset. Narrow panels
  navigate from commits to files to diffs, with Back returning one level.
- Changes counts the lines of untracked files when there are at most 500 of
  them; a larger untracked tree is listed without line counts.
- `gt` / `gT` go to the next and previous view (`2gt` to the second), from
  anywhere in the inspector but a text field, the Work and Reviews board
  too; the tabs' arrow keys stay.
- **Work** and **Reviews** hold the board (see [Work board](#work-board) and
  [Reviews inbox](#reviews-inbox)): `Option+W` (`Alt+W`) and `Option+M`
  (`Alt+M`) open the focused workspace's inspector on them, close it when it
  shows that tab, and switch tabs otherwise; the Work tab wears the For you
  count.
- Changes is the review (see [Review](#review)), with its cursor and keys,
  Vim keys on or off (`:novim` only makes the comment editor plain): `j`/`k` (counts too),
  `J`/`K`, `gg`/`G` and `12G` or `:12` (line 12 of all the changes),
  Ctrl-d/u/f/b/e/y, PageUp/PageDown, `H`/`M`/`L`, `zz`/`zt`/`zb`, `{`/`}`
  hunks, `[`/`]` files, `w`/`b`/`E`, `h`/`l`/`0`/`^`/`$`, Left and Right
  as `h`/`l` (side by side, past a line's start or end to the line beside
  it), `/`, `*`, `#`, `n`/`N` (a search that finds no line goes file to file
  by path, the tree marks the files with a hit), `V` Visual lines
  (Shift+click too), `S` side by side, `R`/`gr` reload, `f` the tree, `o`
  Review only. By touch too, the start of the diff's head has a button
  hiding or showing the changed files beside the diff (remembered) and a
  Review only button, pressed again to bring the rest back; a head too
  wide for the screen scrolls sideways. A click puts the cursor on a line,
  a second click there opens the comment box. Ctrl-f is the page down
  (Cmd+F still finds on a Mac) and `:split` / `:unified` switch.
- Changes' `:` line has the review's commands, with Tab completion, and
  says so for a word that is none of them. `:q` (`:quit`, `:close`, `:wq`, `:x`...) and Esc with nothing else to
  leave (a selection, a search, Review only first) close the review as the
  review toggle does, back to what the inspector showed; with Changes opened
  by hand, `:q` closes the inspector and Esc does nothing. `:w` saves the
  comment being written, `:reviews` lists the reviews in progress (the Reviews tab's Local reviews), `:review`
  asks the agent for a review at once (`:review what to focus on` gives it
  instructions) and a notice says it started, `:conversations` lists the comments even when there are none yet.
  `?` and `:help` show the review's shortcut list, then Changes' own
  rows. Each file's head has **Open** (and **Rendered** on
  Markdown, a page or an SVG), which opens it in the Files preview at the
  cursor's line when the cursor is in that file, as `gf` does.
- The review in Changes keeps your place: the
  cursor's file and line, and how far down the view it stood, per review
  (the last 50 reviews), back after a page reload, a server restart or
  when the review opens again; a read that fails meanwhile (the server
  restarting) keeps the place for the next try. Each workspace remembers
  in the browser the review its Changes shows (a commit's, a range, a
  compare, a merge request) and shows it again after a reload; the scope
  picker lists the other reviews opened there lately, the latest first,
  named as what they show (`commit d2726424 Fix it`, `range a..b`,
  `branch topic vs main`, `MR !12 ...`). Obsolete ones drop out of the list:
  a discarded review, one whose code is gone from the checkout, one whose
  merge request is merged or closed, one with no thread not shown for two
  weeks; one with open threads stays, marked outdated. With no side by side or
  unified chosen yet, it opens side by side when Changes is 1100 px wide or
  more, unified below. A review of commits that could not be read says why
  with Retry, and reads itself again once a lost connection is back (once:
  another failure waits for Retry).
- Changes has the review's comments. `c`, Enter, `i` or
  `a` comment on the cursor's line, or on the lines `V` selected, in the
  review's Vim editor under that line (Cmd+Enter, Save or `:w` sends it, Esc
  keeps what you wrote as a draft that comes back: reopening the review
  reopens the newest one where it was written and says where the others
  are, `:drafts` reopens the next; a key or two is a stray
  and is not sent, an image pasted in is stored with the review, `s` or
  `:suggest` starts a suggestion with the line as it reads, in GitLab's
  suggestion format; on a removed line it says
  suggestions are for the new version). The editor says where the comment
  goes: a review comment, for the agent as you save, or
  held until Send; a review comment (no agent the comments go to) is saved by
  Esc too. On a line with an open discussion `c` answers it; on your review
  comment there `c` rewrites it; `C` and `:ask` answer where the line is
  discussed, else ask the agent. With no agent to ask, the question
  is held for Send in the workspace's threads, and drawn on its line saying
  so. `gn` / `gN` go to the next /
  previous unresolved thread through every file (`n` / `N`, with no search
  going, go thread to thread), `gH` shows only the unresolved ones, `g;` the
  comment written last, `za` folds the thread on the line, `r` resolves or
  reopens it, `e` rewrites the message selected if it is yours, else your
  last comment on the line, else your latest anywhere (the cursor goes
  there), `dd` deletes your comment on the line (not the agent's), `T` lists
  the comments, `t` hides them all. Words selected in a message offer
  **Comment**, a discussion quoting them, and a comment on a part of a message
  is written in the review's editor too. A comment on a file and no line is
  drawn at the file's head, above its lines. The review's overall comment is
  above the diff: **Overall comment** in the head (or
  the agent group's **Overall**, `:overall`) opens it in the review's editor,
  Esc keeps it as written; once written it shows with Edit and Delete. `j` / `k` step into the messages drawn under a line, and the parts of a
  message, before going on to the next line (`k` up onto a line lands on its
  last message); `n` / `N` go message to message, `gl` to the thread's last
  message, `c` on a message answers it (on a part, comments on that part),
  **Reply** on a message (or `R` on it) answers that message in a thread on
  the whole of it, drawn under it after the threads on its parts, an
  agent's question card under its comment (a question and up to six
  answers) answers with a tap, or `1` to `6` while the cursor is in that
  thread, as your reply there (the chosen answer stays highlighted),
  `u` brings back the comment `dd` deleted, and the `+` in a message's margin
  comments on its part. A comment on its way shows "Sending..." under its
  line, then "Not saved" with Retry and Discard if the server refused it
  (it is also kept in this browser). Comments on the whole review or on code
  the diff no longer shows are listed above the diff, the forge's under
  GitLab. A comment
  written on a staged or unstaged entry is drawn on the line that still
  reads as it did, in whichever entry of the file has it. Once the checkout's
  review has an agent, the diff's head gets its agent group: **Live**
  (comments go to the agent as you write them), **Hold**, **Send**,
  **Review** and **Overall**, also `:send`, `:hold`, `:review [what to focus on]` and
  `:overall`. The agent's name opens its menu: how
  comments reach it, **Ask Claude about this line** (`C`), its review, and
  **Go to Claude's pane** (the review is kept). With no agent bound to the
  review, the workspace's agent pane is its agent.
- A file a comment, a chat message or a Work item names opens in Files on
  that view's connection, never as a page of the server: a Markdown link to
  a path of the review (relative, `./`, `../`), an absolute path anywhere
  on the host, a `~/` path (the host's home, over SSH too) or a `file://`
  URL, and plain `path:line` references or absolute and `~/` paths to a
  file written in the text. With a line, its source at that line; without,
  rendered (Markdown, images, PDFs, audio and video players), else a
  download; a missing file says it was not found. A middle or Ctrl click
  opens it in a tab of its own; web addresses stay links to the web.
  A bare line in backticks right after such a link (`` `:340` ``) is that
  file at that line. In a Work item's text, a relative path opens from the
  first that holds the file of the workspace's checkout and the item's
  project roots (the server looks on the project's other machines); one
  none of them holds says where it was looked for. An agent's chat
  messages and their threads link to files the same way, opened in Files,
  never as a browser tab: a relative path opens from the first of the
  workspace's checkout, the agent's folder and the two folders above
  them that holds it; a link whose target names no line takes its label's
  (``[`a.rs:34-47`](wt/a.rs)``), and a bare `` `a.rs:50` `` after a link
  to that file is that file.
- Files and Changes are one review of the checkout.
  A comment written in Files, on the source or the rendered Markdown, HTML
  or diagram, is a thread of the checkout's review, the one Changes writes
  to: Changes draws it on its file's diff at its source line (words of a
  rendered file with no source line found, at the file's head), lists it in
  the comments (`T`) and walks it with `gn` / `gN`; a comment written in
  Changes shows in Files at its line. Send, Hold and the agent group act on
  all of them, wherever each was written. The reviewed tick is the same
  mark in both trees: Files' tree ticks the review's reviewed files, and the
  preview's **Reviewed** button (or `:reviewed`) ticks or unticks the file
  shown. A file with no change joins the review when you comment on it or
  tick it in Files (opening it does not): Changes lists it under **Other
  files**, below the changed files in its tree and under the diff, with its
  threads (each saying its line; **Open in Files** shows them in place) and
  its tick, and Files' tree marks it with a dot (a tick once reviewed).
  Unticking it and resolving or deleting its threads takes it out. Its tick
  is a tick only: chunk counts are the changed files'. Comments made in
  Files before this are kept in their file's own review: Files shows them,
  and Changes too on a file with a change.
- Whatever scope a comment was written under (Working, the Branch scope
  against one base or another, a commit's view, a range an agent opened),
  Changes shows it with the checkout's other comments: each scope lists the
  threads of all the checkout's reviews (not a compare's or a step's), each
  drawn where its line is found and listed with where it was written when
  not (another commit's, all the changes', or Other files). The chip and
  the Comments panel count them all. An agent's `review_open` of a range
  that names the same commits as the Branch scope (`main..topic` with topic
  checked out) joins that review.
- A comment written on a commit follows it when the branch is amended,
  rebased or replayed: onto the commit it became (the same patch, else the
  same subject) and its line there, found by its text, else onto that line
  in all the changes. One whose line is found nowhere stays where it was,
  marked **outdated** in the Comments panel; Go to it shows the nearest
  line.
- Each scope of Changes is a review: Working the checkout's
  uncommitted work, Branch the branch's review against its base (a base
  picked in Compare against is its own review), Last step the review of the
  agent's last step. Showing a scope opens no review: the first comment,
  mark or agent action does. The Branch scope has the review's commit
  bar: one commit at a time, oldest first, its message first as a file you
  can comment on, `<` / `>` (or the bar's arrows) to the previous / next
  commit and to all the changes, `gc` or a click on its name to pick one by
  its subject or sha, `:commit 2`, `:commit words`, `:all`, `:commits`; the
  tree lists the commit's files. A search that finds no file of this
  commit goes to another commit's file by its path. A comment written on a
  commit stays on that commit. A branch with nothing beyond its base shows
  its history, latest first. After a rebase or an amend the commit shown is
  followed (by its patch, else its subject; a commit gone with nothing it
  became shows all the changes, said so), and the view shown is kept per
  review. When the code changes, the bar offers to reload (R, gr, `:e`).
  Every way a review opens lands in Changes: the review toggle, the tab
  bar's and the phone's Review, the Reviews tab's Local reviews (Option+Shift+R), the
  Reviews inbox, an agent's `review_open` and `/rg-review` (in a workspace
  you are not in, it waits in that workspace's Changes and shows when you
  get there), Files' Review, and Commits' **Review this commit**
  (`:reviewcommit`: the Branch scope on that commit, or the commit's own
  review when the branch does not hold it). Rendered reviews of a file or a
  site keep their home in Files. Changes opens expanded the first time;
  Cmd+K, arriving by voice and Go to the agent's pane dock an expanded
  Changes (a docked one stays), and the toggle expands it again. Review only
  also hides the merge request card. On a phone, Back closes the `:`
  prompt, then the comments list, then Review only, then the diff for its
  tree, then Changes. With several repositories, `p`, `(` and `)` go
  through them; one with only uncommitted work shows
  its Working scope. They open in Changes: a range of other ends, two versions compared, an older step's
  review and a merge or pull request's review show as a scope of their own,
  named in the scope line, until you pick another scope. A review of a
  repository the workspace does not hold (its workspace closed, an agent's
  without one) shows in the focused workspace's Changes, marked **from
  elsewhere**. On a review of another repository than the inspector's
  checkout (a series repository, a request's review worktree, one from
  elsewhere) the tree offers no git actions and `:stage`, `gs` and
  `:discard` say why they do not act there.
- The scope line's picker (what Changes compares) opens on a search: the
  scopes first (the reviews shown lately, Working tree, the branch against
  its automatic base, Last step), then every branch, remote branch and
  recent tag to compare against, named without `refs/heads/`. With nothing
  typed they come Automatic's base first, then the branch's upstream, its
  stack's neighbours (the branches just below and above it), the other
  branches by their last commit, remote ones, tags, and `backup/` copies
  last; a branch checked out in another worktree says which. Typing
  matches names in parts as the workspace search does (`ar ru` finds
  `android-rust`, `up/work` finds `up/work-view`), and a worktree's
  directory name finds its branch; the best matches come first, the newest
  first among equal ones, the matched letters marked. **Head:** picks the other side, the checked-out branch
  until another is chosen (Esc goes back to the bases): the checked-out
  branch against a branch is its Branch scope, another head or a tag opens
  a review of the two. Up / Down (then `j` / `k`, `/` back to the search)
  move, Enter or a tap picks, Esc closes.
- In a merge or pull request's review, its
  GitLab or GitHub discussions are drawn on their lines (one written on an
  older head is found again in today's file, folded, "outdated (was line
  N)") and above the diff (on the whole request, open ones and a folded
  Resolved list), with a line counting them, those on code outside the
  commit shown linking to all the changes; they are read again every minute
  while shown and as soon as the page is back. **Draft reply** writes a
  draft on the forge, never published from Roamgate; your draft replies
  have Edit and Delete; `r` only folds a discussion (it is resolved on the
  forge). The head has the **Local / GitLab** switch (`gm`, `:switch`; in
  the **More** menu, with **GitLab mode**, when Changes is 1100 px wide or
  less), a link counting your drafts on the forge, **GitLab draft (N)** to
  put the comments waiting here there as drafts, and in More, **Open the
  merge request** (`O`, `:open`) and **Copy the review as Markdown**. An
  agent's comment has **Make it mine**, which makes it your forge draft.
  The agent's Send reads **Send to Claude**: nothing labelled Send reaches
  the forge. A comment written in a review shown this way is that review's,
  never the checkout's own. With an agent bound to the request's review,
  `c` asks it (a discussion, sent as written) and `C` writes your draft for
  the forge; without one, `c` writes that draft. A draft the agent answered
  in is talked through with it: your replies there reach it too. A security
  merge request (or one not read yet) is kept from agents: no agent group,
  `C` refused, comments are your drafts. The
  **Local / GitLab** switch opens the request the PR/MR card shows (its
  remote as chosen there). `gn` / `gN` reach a thread written on a commit
  since rewritten out of the review, shown on that commit, "(no longer in
  the review)". `gf` opens
  the file at the cursor in Files; on a request's review worktree that
  follows on demand it is checked out first, never over local changes.
- A comment on the Last step goes to that step's own review (agents open it
  with `roamgate-review open --last-step` or `review_open` with
  `last_step`), drawn on that step only. A step's snapshots are kept while
  its review has comments, and for the last 5 steps, across restarts;
  untracked files over 50 MB are left out of them, and the step says so;
  nothing smaller keeps a step from its snapshot.
- Threads in Changes show under each of
  your messages how it goes to the agent (sent, on its way, held, not
  delivered with Retry, not sent with Send, for another review's thread that
  review's way), "edited" and forge draft marks, Edit and Delete (`u` brings
  a deleted one back); Reply, Resolve or Reopen, and Fold on a resolved one,
  in the thread's bar; a reply or a rewrite in the review's editor, shown at
  once with "Sending...", then "Not saved" with Retry and Discard (its text
  comes back in the reply). `n` / `N` and Tab / Shift+Tab go message by
  message through every thread, the review's own above the diff first, and
  around past either end; `j` / `k` go through the review's own messages and
  down to the first line. The head has a comments button (`t`,
  `:comments`) with the hidden count, the unresolved threads' arrows (where
  you are among them, and only them), and the review's status line (the
  agent waiting for an answer, not delivered, reviewing, working, what a
  review pass left, unsent drafts kept). Lines with a thread keep a dot in
  their margin while the comments are hidden; a click on one shows them, and
  so do the agent's new answers and a comment you write. `T` lists the
  comments, open ones first, the latest written first.
- Changes shows more of the code around the changes:
  between the hunks and at the file's ends a line says how many lines are
  hidden, with **↓ 20**, **Show all** and **↑ 20** (the end of the file
  reads **more lines** and **Show the rest** until the file is read). `zo` or
  `x` shows 20 more lines on both sides of the hunk at the cursor (a count
  asks for that many times 20), `zO` or `X` every hidden line around it,
  `zR` the whole file; the cursor stays on its line. A thread on unchanged
  code the diff hides opens the hunk nearer to it, three lines past it, so it
  is read on its line. The lines come from the checkout's file; a file that
  reads otherwise there (other changes in it not shown) says so and shows no
  more. The review's **More** menu (`...`) sets the context around every
  change, remembered in the browser: none (the lines a comment is on stay),
  git's 3 lines (the default), 10 lines or the whole file. A file whose
  lines were opened has a fold button on its header that hides them again.
  **More** also holds **Hide resolved threads** (`gH`), on a phone too.
- A reviewed file folded to its header opens again when it is picked in the
  tree, the cursor on its first line.
- On the working changes, `gs` stages the file at the cursor, and `:stage`,
  `:unstage`, `:discard` and `:delete` act on the file at the cursor or the
  files `V` selected, with the same confirmations as the tree's menus (a
  discard or a delete asks first). There is no single-letter staging key.
- On the working changes `r` marks the chunk at the cursor reviewed (or the
  chunks `V` selected; on a line with a comment it resolves the thread
  first), then goes on to the next chunk not reviewed, and `r` again unmarks
  it. `v` and `Option+V` (`Alt+V`) mark the file, every chunk of it. `gu` and
  `gU` jump to the next and previous chunk not reviewed. By touch, each
  chunk has **Mark chunk reviewed** under it, each file's header a
  **Reviewed** toggle (a check on a desktop), and the head's reviewed count
  goes to the next chunk not reviewed. The marks are the
  checkout review's, so a chunk keeps its mark when it is staged. The diff
  shows each file once, its staged and unstaged changes together against
  `HEAD` (an untracked file as new), the lines comments are anchored on, so
  staging never moves a comment. Every chunk carries its state in the
  margin, told line by line from the index: green staged, amber unstaged,
  both when it is partly staged; a reviewed chunk is dimmed.
  The tree lists the working changes in groups, **Staged**, **Changes** and
  **Untracked**, a file changed twice in both (each row shows the same
  diff, and its menu acts on that group's change), with its reviewed chunks
  (`3/7`, a check once every chunk is) beside its name. Comments written on
  the staged or unstaged diffs before are moved onto that file's lines by
  their text; one whose line is gone is listed in the Comments panel.
- The **PR/MR status** card in **Changes** and **Commits** shows the branch's
  GitHub pull request or GitLab merge request: state, checks, and reviews. It
  needs `gh` or `glab` authenticated on the checkout host and never changes
  anything remotely. If a refresh fails, it keeps the last known request marked
  **Last known**. A detached checkout resolves a request only while a branch
  rebase is in progress.

Sidebar and worktree PR/MR badges keep the last successful summary in this
browser (up to 200 checkouts). Reloading or reconnecting shows it as **Last known**
while the status refreshes. Temporary Git, network, CLI, or authentication
failures do not erase a known link. Cached summaries are isolated by connection
destination, repository, checkout, and branch; a confirmed missing or ambiguous
request clears the cached link. Cached links require a known branch; temporary
Git status failures retain the last confirmed branch. A detached checkout waits
for Git to confirm an active branch rebase before showing a request, and must
confirm it again after reconnecting.

Inspector state is scoped to each checkout; see
[resource ownership](docs/ARCHITECTURE.md#workspace-resource-ownership).

## Agent Awareness and Session Inspection

- See recognized agents and their working/blocked/done/idle status in the
  sidebar, switcher, command menu, Agent panel, and notifications.
- Open **Workspace view options** (the sliders beside **Workspaces**) to
  choose **Compact**, **Nested**, or **Separate** under **Agent layout**.
  The Separate panel offers grouping and attention-first ordering.
- Sort **Separate** agents by **Recently opened**: blocked, done, and working
  agents stay first, and idle agents follow the last time this browser opened
  them. Open times stay in this browser's local storage.
- A workspace row gives its name the whole line, cut at the end; a worktree
  under its repository drops the name prefix it repeats (`gstreamer-ocio`
  under `gstreamer` reads `ocio`). At the right sits one compact status: the
  changes (Δ12), else commits ahead or behind (↑1, ↓4), and a dot in the most
  urgent agent state of its tabs. Rows of a server other than the default
  local one start with a dot in that server's colour, always the same, so
  the list keeps its order, nesting, folds and colours whichever server is
  displayed: only the selection moves. When the sidebar is wide enough, a muted second line
  shows the branch (when it differs from the name), the PR or MR, and numbered
  tab chips colored by agent state (click one to open that tab, on any
  server; extra tabs fold into +N). Hovering a row on a desktop shows a card
  with its full name, server, branch, path, changes, ahead and behind, and
  panes.
- In **Workspace view options**, set **Tab display** to **Expanded** to list
  tabs without an agent beneath their workspace. Click a row to open that tab
  on its server. **Inline** keeps the numbered tabs in the workspace row.
  Compact always uses Inline. Returning to Nested or Separate restores your
  browser's saved choice.
- Switch **Current / All servers** in the **Workspaces** heading in any agent
  layout. **All servers** marks the other servers' workspaces with their dot,
  preserving the existing worktree nesting and indentation. **Nested** also
  shows agents under their workspace, **Compact** keeps them out of the list,
  and **Separate**
  collects agents in their own panel. Selecting a workspace or agent opens its
  server. Disconnected servers and failed reads remain visible. Other servers'
  context menus offer navigation; switch to their server for workspace and pane
  actions. Creating a workspace from **All servers** lets you select a connected
  server in the dialog; choosing one switches the current server and checks the
  working directory there. The scope and creation server selectors are hidden
  when fewer than two servers are connected.
- Arrange the **Workspaces** list your way: any workspace can hold others, from
  any repository and any server, and plain label groups (the folder button in
  the heading, or **New workspace group** in the command menu) nest at any
  depth. **Move into…** in a row's context menu (long press on a phone, or the
  menu key) and in the command menu opens a searchable list of groups and
  workspaces, or makes a new group. **Move to top level** (also the first
  choice in **Move into…**) takes a workspace out of anything, including the
  repository the list would nest a worktree under, and keeps it at the top
  level in the list's order; **Back to its usual place** undoes any placement.
  Drag a row onto the middle of another to nest it, or into the gap between two
  rows to make it a sibling at that level: between a deeper row and a
  shallower one, the pointer's horizontal position picks the level, and the
  drop line starts at that indentation. Dropping between two top-level rows
  puts a workspace at the top level there, and the very top and bottom of the
  list take a workspace or group above or below everything. Workspaces you
  have not placed show as before. A worktree or workspace made for an agent lands under
  the workspace that asked: from a workspace's **New worktree…** (when that is
  not already where the list nests it), from Ranger, and from
  `roamgate-review worktree`, `workspace` and `place`, which agents use; with
  `--group gst/upstreaming` these put it in that group instead (names matched
  case-insensitively, `--create-group` makes missing ones, and
  `roamgate-review groups` lists the paths). The arrangement lives on the Roamgate server, so every browser and device shows
  the same one. A parent row sums up everything below it in the agent status
  colours: agents working, agents idle with work running in the background,
  agents waiting on you (asking, or finished unseen), and subagents running;
  collapsing keeps the sum, and the collapsed state of
  a group is kept with the arrangement. A placed workspace whose server is
  down, or that is no longer open, stays where it was, greyed, with a button to
  remove it.
- Give a group a coordinator: **Add a coordinator…** in the group's menu
  starts an agent (any of your agent profiles) in a workspace of its own on
  the server you pick, in the directory you pick: by default the common
  parent of the group's workspaces, or `~/devel/<group>` (made for it) when
  they span servers. The group maps to the Work project of the same name
  (made when missing, with the group's workspaces as its places), whose
  coordinator the agent becomes, and its first message lists the workspaces
  it coordinates, their sessions and machines, with how to reach them
  (`agent_sessions`, `agent_message`) and the board. Its workspace is not
  listed with the others: the group's row shows it, an agent icon coloured by
  its state (working, idle, waits on you, asks you something), and clicking
  the row or the icon opens its agent; the chevron still folds the group, and
  the group's sum leaves it out. It stays across server restarts, Herdr
  restarts (found again by its directory) and group renames. **Remove
  coordinator…**, or deleting the group, asks whether to close its workspace
  or keep it as a workspace of its own.
- Under a Claude agent in the **Nested** layout, a collapsed line such as
  "3 subagents | 1 running" opens onto its running subagents and workflows,
  its teammates (idle ones stay: a message wakes them), and failures you have
  not opened yet, each with its live elapsed time. Finished subagents leave
  the list for the **Tasks** sheet, which keeps them all, as it keeps
  background commands and monitors; "N done" opens it. One started in a
  part of the session since rewound carries the same rewind arrow as in
  the sheet. Clicking a subagent opens it in the Tasks sheet. The lists follow the agents' own state changes,
  without polling, and whether a line is open is kept in this browser.
- A Claude agent Herdr calls idle while its subagents, running teammates,
  workflows, background commands or monitors still run shows a hollow,
  breathing dot instead of the idle one, in the Workspaces list (its row,
  its workspace's dot and hover card, which lists what runs), the pane
  switcher and Find workspace, with "idle | 2 running" as its status. An
  idle teammate waiting for a message does not count. This comes from the
  tasks the list already reads; Herdr's own status is unchanged.
- In agent chats (and Ranger's), GitLab merge requests and GitHub pull
  requests become live chips: `!123` and `#123` (read against the pane's
  repository: its `upstream` remote, else `origin`, or the parent of a fork),
  `group/project!123`, `owner/repo#123`, and their web URLs, in your messages
  and the agent's, never inside code. A chip shows the number, state (open,
  draft, merged, closed), pipeline or checks, approvals and unresolved
  threads; hovering it shows the title, author, branches, failed jobs and when
  it last changed (and when the forge was last read, with a Refresh button).
  Known requests show at once when you switch workspaces: the server keeps
  them (across restarts, for every device) and reads GitLab or GitHub again
  only when they are older than their state allows (see `mr_cache` in
  [deployment](docs/DEPLOYMENT.md#merge-and-pull-request-cache)). A click opens its page; **Review** opens a GitLab merge
  request's review in Changes. The chat's header shows the request of each
  repository the session works on (the pane's checkout, its `subprojects/` on
  a branch, and repositories the agent worked in), folded into one "3 MRs"
  chip listing them when there are several. The request button next to it
  lists every request of the conversation by repository: its branches', those
  it created (`glab mr create`, `gh pr create`) and those it named. Statuses
  are read through glab and gh on the checkout's host, only while shown, and
  a running pipeline is followed until it ends. A host glab or gh is not
  signed in to shows "not signed in"; confidential security projects show no
  content.
- **Agent History** shows the latest 200 conversation entries with search, a
  minimap, and tool details. The **Chat view** toggle reads them as
  conversation bubbles with rendered replies and collapsible tool-call blocks
  that follow new output (a collapsed block lists what its running calls and
  its last few finished ones do, one line each, in plain words: the file read
  or edited, the agent a message went to, the review thread answered, the
  tools loaded; MCP tools go by readable names such as "Spotify: search").
  What an agent writes in Roamgate (a reply, a new thread or review
  comment, an edit, a Work item added, moved, retitled or marked done),
  through its tools or `roamgate-review` in a shell, shows as its own tool
  row even in a collapsed block: the call's `description` (the short words
  the agent gave it), else where it went and the first words ("Replied on
  Work: Inspector header bar - Right: splitting...", "Moved "Kokoro
  voices" to Verify"); opened, the row shows the words written, and its
  link opens the thread's review where it lives, or the item on the Work
  board. Agents are told not to repeat these in the chat, and the voice
  companion reads none of these rows: a turn that only answered in threads
  is read as "Answered 2 threads." The chat has
  a message box that types into the agent's terminal and shares the
  pane's terminal composer draft. Paste images or use
  **Add images** to choose them on desktop or mobile; the box shows each as
  `[Image #N]` with a thumbnail above it (and a button to remove it) while the
  draft keeps its uploaded path, which is what the agent gets. In the
  conversation, an image sent that way shows as the image, loaded from the
  pane's host through the file download, instead of its path; a click shows
  it over the app fitted to the window (a click on it gives its own size;
  Esc, the backdrop or the close button put it away), and Cmd, Ctrl or a
  middle click opens it in a tab. In a Claude session, typing `/` lists the
  commands that match what follows (Claude Code's own, then the session's
  skills and custom commands, read from its transcript); a click, or the
  arrows and Tab or Enter, fill in `/name`, Enter on a whole name sends it,
  and Esc closes the list. **Vim keys** in Preferences > Behavior (on by
  default; one setting for every device, which the review's `:vim` and
  `:set novim` change too) makes chat message boxes Vim editors: insert mode
  first, `:w` sends, Alt+Enter queues while the agent answers (and sends
  otherwise), PageUp/PageDown scroll the conversation, and on touch
  screens an **Esc** button stands in for the missing key. Enter sends and
  Shift+Enter adds a line; on touch keyboards Enter adds a line and the Send
  button sends. Messages are submitted in the terminal with the agent's
  submit key (see **Agent submit keys** below). On phones the box replaces the terminal composer dock while the
  chat is open. Sending to a working agent queues the message (it shows as
  **Queued** in the conversation until the agent takes it); sending to a
  blocked agent or one in an unknown state first shows where the text will
  land and needs **Send anyway**. The timeline view adds User/Agent/Tool filters. Exports are always
  complete. **Session Inspector** adds metadata, a timeline, raw/ATIF
  transcripts, and export.
  In a Claude session, messages sent while Claude works show where it took
  them, and those still waiting in its queue show at the end marked
  **Queued**. What Claude Code writes into the user's turn itself (system
  reminders, task notifications, notes on images a tool read) is not shown as
  the user's, and a compaction summary shows as one **Conversation
  compacted** line that opens the summary.
  Your messages and the agent's read apart at a glance: yours on the right
  in an accent-filled bubble, the agent's on the left in a neutral one, in
  the light and dark themes alike.
  In conversation mode you can react to any message, yours or the agent's:
  the smiley beside it on a desktop, or a long press on a touch screen,
  opens a row of quick emoji and **More** for the rest. A reaction shows as
  a round chip under the bubble's corner (tap it to take it back) and is
  kept with the conversation on the server, so it is there after a reload
  and on every device. It never starts a turn: the agent is told with your
  next message ("the user reacted 👍 to your message: ..."), which the chat
  shows as a **Reactions told to the agent** line, and a reaction taken
  back before then is never told. This goes the same way for every agent
  with a conversation mode (Claude, Codex, AGY, maki).
  **Speak** beside an assistant message reads its full text aloud; **Stop**,
  another message, or closing/switching the chat cancels it. Two engines read
  aloud, here and in voice chat. When the server has Roamgate's voice engine
  ([voice chat](docs/DEPLOYMENT.md#voice-chat)), its voices read a sentence
  at a time, at the server's reading speed, and the sentence being read is
  highlighted; otherwise the browser's speech synthesis reads, with the voice
  and speaking rate saved for this browser (unavailable voices fall back to
  the browser default). **Preferences > Speech** says which
  engine reads and whether voice chat can listen, sets the browser voice and
  rate, and with the server engine its reading speed and whether this browser
  reads with its own voices instead. **Set up voice** there (or
  `roamgate setup voice`) shows the GPU, memory and CPU found, proposes a
  heavy (GPU) or light (CPU) set of voice models with each one's size and
  speed, lets each part be changed, downloads them with their progress
  (resumed when stopped, checksums checked), and removes the models no
  longer used ([setup](docs/DEPLOYMENT.md#voice-setup-assistant)).
  **Gaming: light voice models** there (or `roamgate voice profile low-gpu
  on`, a game's hook, GameMode running as a call starts) keeps the GPU free:
  voice calls go on with the CPU's models (Parakeet, Pocket TTS reading
  French and English and Kokoro the other languages, each in its own
  voice), the call bar says **Light voice**, and the
  companion knows why the voice changed
  ([low-GPU profile](docs/DEPLOYMENT.md#low-gpu-voice-profile)).
  Both engines read the same text: code
  blocks, Mermaid diagrams, oversized tables, and long hashes/values are
  omitted or announced instead of read aloud, simple tables retain column
  labels, and raw HTML blocks are omitted. On desktop, Speak appears on hover
  or keyboard focus, like Copy; Stop remains visible during playback. On
  mobile, the speech control stays visible. Playback reads a snapshot, never
  automatically narrates new replies, and is limited to one message per
  browser tab. Some browser voices use online services and may send message
  text to their provider; the browser engine needs no microphone or
  server-side speech software. Browser support and voices vary; background
  and locked-screen playback are not guaranteed, including on iOS.
- An agent pane can show its conversation **as a chat** instead of its
  terminal, which keeps running underneath and does not take the keyboard:
  the chat button in the pane's toolbar, Ctrl+Cmd+M (Ctrl+Alt+M elsewhere), or
  on a phone the bottom bar's **Chat** or **Chat in pane** in More options.
  The chat takes the whole pane, with one slim row for
  the agent's icon, what a Claude session is about (its `/rename` name, else
  the title Claude Code gives it, also shown as Agent History's heading), its
  status, the pages the session published with Claude Code's Artifact tool
  (a list to open or copy each link; each publish also links under the tool
  calls that made it), search, **Stop** (Esc in the terminal) and, on a
  desktop, the way back to the terminal (on a phone, **Terminal** in More
  options); on a phone that row stands for the top bar, which hides,
  and the message box sits in the bottom bar, taking the whole width while
  you write. Below the conversation, a working agent shows its own word for
  what it does, read from its screen (Claude Code's "Sublimating... (1m 5s)"),
  and an agent asking something shows its question with its choices as
  buttons. The question takes the keys its terminal menu does: the arrows or
  `j`/`k` (`h`/`l` between questions), 1 to 9, Tab, Enter, Esc and Space; the
  choice the agent's cursor is on is marked. The message box steps aside
  while only a choice is asked, and comes back for a "Type something." answer.
  A menu shows as a question even before the agent's hooks report it blocked
  (a new session asking to trust its folder). Each pane
  remembers its view; until switched, an agent pane opens as a chat on a
  phone, and on the desktop as **Open agents as a chat** in Preferences >
  Behavior (off by default) says. Review
  feedback sent to a pane shown as a chat is pre-filled in its message box;
  its **Send** button sends it at once.
  A Claude pane is the exception: it shows the view of its mode
  (conversation mode below), never a chat over its terminal mode, except
  where the server has no conversation mode (an older Roamgate, a Windows
  host).
- A message sent from a chat's message box (in a pane or in Agent History)
  shows at once at the end of the conversation, dimmed with **Sending...**,
  then **On its way** once the pane took it, until the transcript's own entry
  replaces it. One the pane refused, or that the transcript has not shown 90
  seconds later, stays marked **Not delivered** with **Send again** and
  **Discard**, also after switching the pane to its terminal and back; it is
  still replaced if its entry shows up later. Answers typed into a question,
  `/commands` and `!` lines are sent as before. With Roamgate's permission hook (see
  [Deployment](docs/DEPLOYMENT.md#permission-prompts)), what an agent asks
  leave to do shows in its chat, or as a card over its terminal, with
  **Allow**, **Always** (the terminal's don't-ask-again rules) and **Deny**,
  and its multiple-choice questions as a form (one choice, several, or one's
  own words), a sheet of its own on a phone; **In the terminal** hands either
  back, and the terminal asks anyway once the hook stops waiting. **Dismiss**
  (Esc, or `d` on a permission card) puts either away unanswered: the agent
  is told the user dismissed it and goes on, and its chat shows the step as
  _Dismissed_. In conversation mode (Claude and AGY), a permission nobody
  answers in time (15 minutes by default; **Preferences > Permissions & trust >
  Deny unanswered permissions**, or never) is denied: its card goes, and the
  agent is told nobody answered, to do the work another way if it can, and
  otherwise to say in the chat what it needs and go on with the rest. A
  question keeps its own 30 minutes. A conversation-mode pane shown as a terminal says when Claude
  waits on a question, with **Show the question** and **Dismiss it**; on a
  call, "dismiss it" (or "laisse tomber la question") does the same.
  A pane's chat keeps your place in it. Leave it for another pane,
  workspace or connection, for its terminal, for a phone's Workspaces
  sheet, or reload the page, and coming back shows the conversation where
  you were reading: the same message at the same height, kept by the
  message rather than by a scroll offset, so what the agent answered
  meanwhile waits under it, and a place among older messages reads them
  back in. Left at the end, the chat follows the newest message as before.
  Messages that came under your place are counted in a **N new messages**
  pill at the bottom of the chat, which goes to the newest. The chat's
  comment threads come back as you left them: folded or unfolded, the
  comments panel open, and the reply or comment you were writing with its
  words (kept in the tab's memory, not across a reload). A pane whose agent
  started a new session opens at its end.
  With [voice chat](docs/DEPLOYMENT.md#voice-chat) set up, the call button
  beside the message box talks hands-free: speak, and what you said is sent
  once you pause; the agent's answer is read aloud by the engine Speak uses
  (as Speak cleans it), in its language with the server's voices (English,
  French, Spanish...), then it listens
  again; speaking up while it reads stops the reading and is heard. It
  listens while the agent works too: each further message said is sent,
  queued behind the others, and the answer read is the one to the last.
  The agent's messages are read as it works, each once it is complete, so
  progress is heard; at the end, only what was not read yet is. A
  pause of 2.5 s sends what was said, or a tap at once. While it is on, a
  call bar floats over the chat: who you talk to (the agent and its
  workspace), what it is doing, the call's length and the microphone level
  on the left; mute, the reading speed and a red hang-up button on the
  right. Hang-up ends it at any time; so do saying just "stop" ("arrête",
  "para"...) and a tap on the call's name while it waits or listens before
  anything was said. A tap there while it reads stops the reading and
  listens. It keeps listening through silence,
  waits while the agent asks something on screen, and reconnects on its
  own; when the voice helper on the Mac restarts, what was being said is
  sent and it listens again, the call going on. Only one thing reads aloud at a time. Voice chat is a WebRTC call
  with the Mac, and the microphone is only sent while it listens. With a
  headset, or in a car, the phone treats it as a phone call (its echo
  cancellation takes the replies out of what the microphone hears); a phone
  without one plays the replies on its loudspeaker, and the Mac takes
  their echo out. On an Android phone, a button by hang-up shows where the
  call plays (loudspeaker, earpiece, a headset) and moves it to the next;
  the replies come at broadcast loudness so the loudspeaker is loud enough
  ([setup](docs/DEPLOYMENT.md#voice-calls)). The phone's screen stays on
  during a call: Chrome on Android gives a web page no microphone with
  the screen off. Turned off anyway (the power button), the call bar
  shows "Microphone paused by the phone" and the call says it aloud;
  once the screen is back the microphone opens again and the call goes
  on, never hung up. On a phone with the Roamgate Android app, a call
  started in the web UI goes to the app, which keeps the microphone with
  the screen off: the call bar then says "In the Roamgate app" (and
  "Another app has the microphone" while Android gives it to another
  app, the utterance going on with what was heard), and
  hang-up still works from the page; a "Move to the Roamgate app" button
  does it by hand when the app did not open by itself. On Tailscale, the call's audio needs `call_ice_address`
  ([setup](docs/DEPLOYMENT.md#voice-calls)). Where the call cannot be
  made, or does not connect (a note then says so), replies play with the
  microphone's audio; with replies played as
  media (Speech settings), other apps' music or podcasts on a phone pause
  while voice chat is on.
  Its mute button, on the call bar, stops listening without
  ending it: replies are still read, and what was being said when it was
  pressed is sent, as a tap would.
  With a speaker model set up, the voices heard are told apart, and the
  companion hears each thing said with who said it: you, another voice
  (a radio, a TV, someone nearby), or both. It learns which voice is yours
  from the conversation (the voice it answers, or that tells it "c'est
  moi"), answers you, leaves background voices unless they clearly speak
  to it, and asks briefly when unsure. Only your voice cuts a reply. The
  voices heard often are kept across calls on this machine, as voice
  prints, never audio: you are known from your first words, and the people
  around you by the names you give them on a call ("c'est Theo qui
  parle"), corrected the same way (voice profiles in
  [deployment](docs/DEPLOYMENT.md#voice-chat): where they are kept and how
  to delete them). For
  noisy places, `drop_other_voices` keeps only the first voice heard in a
  voice chat (its first two seconds of speech), other voices left out;
  with recordings of your voice (`speaker_reference`), yours is the one
  listened to from the start, in each language you recorded. While a
  call's music plays, it is not taken for your words; with
  `drop_other_voices` and without recordings of your voice, the music
  waits, silent, until you have spoken a little, so that its singer is not
  taken for you.
  With a turn model set up, a pause sends what was said only when it sounds
  finished, and the words read as finished too when a text turn model is
  set up: a pause after "I think we should", or after an "um", "euh", "and"
  or "du coup", waits for the rest. Five seconds of silence sends it anyway
  (ten after an "um").
  With a cleaner set up, what was said is cleaned before it is sent:
  fillers, false starts and misheard words go, self-corrections keep what
  was meant. Words said to someone else in the room are held, greyed above
  the box, with a tap to send them after all; a cleaned message's voice
  label shows what was heard.
  Dictate, the microphone on the message box, types what you say there
  instead of sending it: the words show as they are heard, and when you
  press it again the cleaned text (fillers, false starts and
  self-corrections gone, spoken punctuation written, each language kept)
  goes in at the cursor. It hides during a voice call, which listens
  instead. The same microphone is on every comment box and shows at the
  right edge of any other text box while it has the focus (titles,
  settings, notes), except filters on names, such as the workspace and
  shortcut searches. While the server loads its listening models the
  status line says so; what is said meanwhile is still heard. The
  Android dictation app uses the same server side to type into any app
  ([protocol](docs/ARCHITECTURE.md#dictation)).
  With a router set up, voice chat reaches every agent session: each thing
  said goes to the agent on screen unless it asks for another session, by
  what it is about ("go to the tracer session in gst-plugins-rs", "tell
  TASK-184 to build the image"), on any connection. Roamgate says "Switched
  to …", shows that session's chat, sends it the words if they were for it,
  reads its answer and keeps listening there. When two sessions fit, it
  asks which one. A question about your sessions ("what is TASK-184 up to?",
  "which ones wait on me?", "has its merge request been merged?") goes to
  [Ranger](#ranger), which reads them and answers aloud, in its own chat,
  without switching. Talk about Roamgate itself goes to the session working on
  Roamgate. A question or errand about nothing in your sessions (the news,
  a WhatsApp message) goes to the session in your errands folder, without
  switching; its answer is read and shown when it comes. Talk to someone
  else in the room is held as above. What the router says (a switch, its
  question) shows on one line above the message box, labelled Roamgate,
  never in the conversation with the agent. An answer from Ranger or the
  errands session is read aloud, and that line's **Open** shows it in full,
  in Ranger's chat or that session's.
  With a front set up, a fast model answers each thing said within a second
  or two, in your language, before any agent does: it says what it does
  with the words ("Je lance ça sur la session roamgate") and the
  words go on exactly as said, or it answers what Roamgate already knows
  itself (what runs, which sessions wait on you, a Ranger task, a merge
  request's CI) and nothing is sent. It never works, approves or answers for
  an agent. With a front, a call is with it: **Call the companion** in the
  application menu or the command menu (`Cmd+Option+V`, `Ctrl+Alt+V`), or
  an agent chat's call button, whose session is then only where work goes
  by default. The call lives in the top bar, wherever you go: the
  companion's chip (Speech settings name it) says what it does (idle,
  listening, thinking, speaking, jobs running) with the call's timer,
  microphone and hang-up, and one line under the top bar shows what is
  said now, pushing the page down rather than covering it. The chip opens
  its own conversation: what it heard and said, and the work it started on
  which session and how it went. On a phone a call shows that conversation
  on the whole screen, with **Mute** (the microphone is closed until you
  unmute; it still speaks) and **Hang up**; hanging up goes back to where
  you were. The conversation keeps the newest in view as it comes, unless
  you scrolled up to read: then it stays put and **Jump to latest** brings
  you back. While you speak, what the transcriber hears so far is written
  as a caption under the last line, and becomes your line once you pause;
  its send button (`Cmd+Enter` / `Ctrl+Enter`) sends it at once, without
  waiting for the pause. Work for another session ("ask gst2 to
  rebase") starts there and the call stays with it, the answer coming back
  through it; the session gets your words with only its addressing
  dropped ("rebase", not "ask gst2 to rebase"), a yes or an answer exactly
  as said, marked `[Voice]` as in voice chat (with the sentence you cut
  off), so its chat shows them as said by voice. It
  answers what it already knows (recent answers, sessions, notifications)
  and only starts work when a session must look or work. You talk with it
  alone: the agents' answers are not
  read as they come but given to it, and it tells you about them as the
  conversation goes (a short summary naming the agent, the exact words when
  they matter, or nothing yet while you are on something else). "Read me
  the whole answer" ("lis-moi toute la réponse") reads one as written;
  "read everything" ("lis tout") has every answer read for the rest of the
  call, "just summarize" goes back. Speech settings' **Answers on calls**
  keeps either as the default. When an agent asks you something (a
  permission, a question with choices, its terminal's menu), the question
  and every choice are read at once as written, and the choice you say
  ("two", "yes", "release/1.2") answers it; everything still shows in the
  chat. It answers general questions itself, briefly, from what it knows
  (a fact, an explanation, a definition, quick help). A question that
  needs fresh or checked information (news, opening hours, prices, the
  weather, a release, "check that") is looked up on the web in the
  background: it says at once that it looks ("Je regarde ça sur le web,
  je te redis"), the call goes on, and it tells you what it found once you
  are not talking, naming the source when it matters. Several searches can
  run at once; ask "where is that search?" or "cancel that search". Each
  shows in its conversation with its steps, its whole answer and its
  links, and a **Cancel** button while it searches. With the MCP tools
  voice.json lists for it (`companion_mcp`, see
  [deployment](docs/DEPLOYMENT.md)), it also does what they do: pause,
  skip or play music, find a video or its transcript, read your messages.
  It says at once that it does it ("Je mets en pause.") and tells you how
  it went. Anything that would send, write or delete (a message, a mail, a
  reaction) is never done as asked: it reads back exactly what it would
  send and to whom, and does it only when you say yes. In its conversation
  that read-back has **Yes, do it** and **No** buttons, and a plain yes or
  no typed there answers it too; it stops waiting after 5 minutes.
  With its tools, it also has your [Work board](#work-board): ask "qu'est-ce
  qui m'attend ?" (the For you items with what each asks) or "où en est
  la musique dans la voiture ?" (an item and its comments), and it reads
  them; ask it to add something, comment on
  an item, answer an item's question with one of its answers, or mark one
  done or reopen it, and it does it in your name once you say yes to its
  read-back, as for a message.
  Its conversation also takes text, in a call or without one, for a quick
  question with no microphone: **Ask the companion** in the application
  menu or the command menu (`Cmd+Option+Shift+V`, `Ctrl+Alt+Shift+V`), or
  its chip when no call runs, opens it with its message box focused (full
  screen on a phone). The box is the agent chats' message box, with Vim keys
  under **Vim keys** (Esc then leaves insert mode first, and
  closes the dialog the next time), and its draft is kept until sent. Enter
  sends, on a phone too; it says it is thinking while it decides,
  then answers in writing as it would on a call (an answer, a web search,
  its tools, work started on a session, Ranger), and nothing is read
  aloud. With no agent session open, it still answers; work then needs a
  session named. The companion remembers across calls: when you come back
  (a new call, or later, after a restart or a move to the other host) it
  knows what was said, the work it started and how it went, and what is
  still open, from a summary written when the call ends. It also keeps
  long-term memories that last across calls, in
  `~/.config/roamgate/companion-memories` (a `MEMORY.md` index and one fact
  per Markdown file): who people are,
  how you want things done, projects, decisions. Ask it what it remembers,
  tell it to forget one thing, or open **Memories** in its panel to read
  and delete them. Say "repars de zéro" or "start over" to it, or use
  **Start over** in its conversation, and it forgets the conversation and
  the summary only: memories stay, gone one at a time only when you ask.
  Between turns it
  tells you what happened elsewhere when it is worth it (a session done or
  waiting for input, a Ranger task run), never over you. Speaking up stops
  it. Only its own words are said: no canned "Got it, on it." while it is
  slow, and silence for what it takes as not for it (talk in the room),
  which the card still shows. Say "c'était pour toi" or "you didn't
  answer me" and it takes back the last thing it skipped and handles it
  ("Ah, tu me demandais de ..., je m'en occupe."). While
  it or the router decides, the call bar says "Choosing who it's for".
  Voice chat follows you between workspaces (sidebar, Find workspace,
  shortcuts, the phone's switcher): the workspace you go to shows its agent's
  chat (the pane on screen when it is an agent, else its most recently used
  one, on any connection), an expanded Changes there docks (Option+R
  expands it again), and the conversation goes on there; what was held
  stays with the pane it was said to, and only one voice chat listens at a
  time. A
  workspace with no agent is not switched to: Roamgate says so and asks
  whether to move anyway; "yes" or Move switches and turns voice off for
  the keyboard, anything else or Stay keeps voice where it was, and the
  answer is never sent to the agent.
  What is heard shows above the message box as it is said (with Parakeet,
  updated about every second). With Whisper's model set up too, a sentence
  Parakeet wrote in English while the conversation is in another language
  (it drifts to English on some French) is read again in that language
  when it was said in it.
  Replies are read a little faster than the voice's own pace (1.2x); the
  speed button on the voice card steps through 1x, 1.1x, 1.2x, 1.3x and
  1.5x, from the next sentence on in a call (the sentence playing on
  otherwise), and every browser keeps it; the server makes the speech at
  that speed, keeping the voice's pitch.
  With the server engine, the same **Speech** section (in the menu, on
  phones too) lists its voices
  after the browser's settings, grouped by model: your recorded voices,
  Qwen3-TTS's stock speakers (Ryan, Aiden, Vivian, Serena... with a
  CustomVoice model) and Kokoro. Hear each voice say a short sentence in the
  language chosen above the list (the browser's by default), choose which one
  reads every reply or only one language (French read in a French voice,
  say), rename or delete the recorded ones, and set the speed. **New voice** clones one, simple enough for
  children: give it a name and a language, press the big button and read the
  two short sentences shown aloud (a level meter follows the voice); the
  recording stops by itself at the pause after the reading, or on stop, never
  mid-sentence before its 30 s limit. Listen back or record again, then
  **Make the voice**; a few seconds later it can be heard and chosen. When
  only part of the text was read, or something else was said, the voice
  learns from what the recording says, shows it, and offers to record again. A choice applies from the next sentence, without
  restarting anything.
  **Surprise** (in the Speech section) reads each
  reply with one of your recorded voices at random, never the same one twice
  in a row: a whole reply in one voice, whatever its language (a voice
  recorded in French reads English with its own timbre). The voice call says
  who speaks ("Anaïs is speaking"); choosing a voice with **Use** turns it
  off. Every browser keeps it.
  **Music under a call**: with `call_background` set in `voice.json` (such
  as what the Spotify app plays on the Mac), a voice call can hear it under
  the conversation, ducked while either side talks, at its own speed
  whatever the reading speed. A call starts without it: ask the companion
  to put the music on, then to turn it down, up or off
  ([setup](docs/DEPLOYMENT.md#music-under-a-call)).
  An open request ("mets de la musique", "something calm", "un truc pour
  bosser") is picked from your Spotify taste: your own playlists and liked
  songs first, then your top artists and genres, never the same pick twice
  in a row, and the companion says in a few words what it picked and why.
  "Pas ça" or "autre chose" right after a pick puts it aside for a month;
  a lasting dislike said on a call ("plus jamais de jazz") is remembered.
  A request that names what to play ignores it, and the companion can say
  what you listen to lately
  ([setup](docs/DEPLOYMENT.md#your-music-taste)).
  A YouTube video left playing when a call ends is kept: a notification
  opens it in the YouTube app at that second, and "reprends le podcast" in
  the next call takes it up there; with `youtube_account`, your YouTube
  watch position follows it as it plays
  ([setup](docs/DEPLOYMENT.md#youtube)).
  The sentence being read is highlighted. What is said goes to the agent
  marked `[Voice]`, with the sentence it cut short when it interrupted the
  reading, so the agent knows it talks live and what was heard; the chat
  shows that as a label on the message.
  Listening needs the server's voice engine: without it, the microphone is
  dimmed and says so when tapped. Reading works with either engine; with the
  browser's voices, the speed button steps the browser's speaking rate.
  Starting voice chat while Speak reads with the server's voices lets it
  play on, until you talk over it.
  **Conversation mode** (Claude Code, and the Antigravity CLI `agy`): an
  agent pane has two modes, each with one view. In terminal mode the pane
  shows the agent's terminal only, with **Conversation mode** in its toolbar
  (and the pane's chat shortcut, or **Chat** on a phone, which asks first):
  it hands the session to a headless agent that the chat drives (`claude
  -p`, or `agy acp`). While Claude works, waits
  on a question or runs background work, the switch says so and waits for
  it, until cancelled; when it cannot go (a draft in the prompt box, say),
  the terminal says why. When another Claude runs the same session in
  another pane (one left open there), it says where, by the workspace and
  tab names the sidebar shows (and the connection when it is not local),
  that only one Claude can write a session, and whether that one is idle;
  **Go to it** shows that pane and, while that Claude is idle, **Quit it
  and switch** exits it (its pane and shell stay) and switches. One that
  works or waits on a question is never quit. When conversation mode
  already holds the session elsewhere but no pane shows it (a conversation
  left running in the background, its pane now on something else), the
  switch takes the session over: it waits until that conversation is idle,
  stops it and goes on; one shown in another pane keeps it, and the refusal
  names that pane. In conversation mode the
  pane shows the chat only,
  with no mode label in its header, and **Open in terminal** in that header
  (on a phone, **Terminal** in More options) hands the session back; when it
  cannot go, the header says why until you put it away. **Ctrl+Z** in the
  chat suspends the conversation as a job of the pane's shell, as Ctrl+Z
  suspends a program there: the pane shows its terminal with the shell's
  prompt (no Claude runs; the session is saved), a line over it says what
  is suspended, and `fg` typed there (or the line's **fg** button) brings the
  conversation back as it was, in the chat. Ctrl+Z never takes undo from a
  message box: it suspends the conversation only with the box empty, in Vim's
  normal mode, or on a Mac (where undo is Cmd+Z); `:suspend` (`:sus`,
  `:stop`) in the Vim box and **Suspend** in the chat's header (on
  a phone too) do the same. The shell's own jobs keep their order: `fg`
  alone takes its current job, and `fg %?roamgate-hold` (or the **fg**
  button, which names it) picks the conversation's. Nothing switches by
  itself: which view a device shows never moves the session. A
  terminal-mode Claude's History is read only, with the switch in its
  header. When the pane's environment has an
  `ANTHROPIC_API_KEY`, the headless Claude uses it only if you said yes to
  Claude Code's own question about it; if you never answered, the chat asks
  the same question (the API key, billed to the API, or your subscription
  login) before Claude starts, messages waiting meanwhile, and files your
  answer where Claude Code keeps it, so the terminal does not ask again.
  In conversation mode replies, tool calls and
  their results appear as they are written; messages sent while Claude works
  wait in Roamgate's queue (taken back or edited as below) and go as one
  turn when it ends; **Stop** interrupts the turn, keeping what was written;
  a command or subagent the turn waits for shows **Background** on its
  block (Ctrl+B in the chat moves all of them, as in the terminal): it
  goes on running, the turn goes on without it, and its block then links
  to it in the background tasks, where a running one shows **Stop**;
  `/compact`, `/clear`, `/cost`, `/usage`, `/context`, `/init`, `/config`
  and `/rewind` work, and other terminal-only commands are refused.
  `/advisor` (the stronger model Claude consults at key moments, or `off`),
  `/effort`, `/output-style` and `/autocompact` go to Claude Code, which
  applies and keeps them as it does in the terminal and says what it set
  (alone, the current one); typing a space after the name offers its
  values. `/model` opens a picker of the models
  the session's Claude offers, with the other models of its profile's
  endpoint (a gateway's whole list), the current one marked; typing filters
  it or names a model it lacks. `/model <name>` switches at once, a turn
  running or not (that turn keeps its model). The chat says which model it
  is now, or why Claude refused it, and the choice holds when the process
  restarts (idle stop, hand-back) until the session has answered with it.
  On an agent that lists its own models (AGY, maki, Codex), the picker shows
  those models and marks the current one. After you switch agents, the
  profile menu identifies the active agent and its model.
  `/mcp` opens the session's MCP servers: each one's state, where it comes
  from and its tools, with Reconnect, Enable or Disable (kept for the
  project, in the terminal too) and Sign in for one that needs it. A
  sign-in opens the server's page; from a phone or another machine, paste
  the address that page ends on to finish it. A message starting with `!` runs as a
  shell command, as Claude Code's bash mode does: on the pane's host (over
  SSH for a remote one), in the session's directory, with your login shell.
  The chat shows its output as it comes, its exit code and **Stop**; Claude
  reads the command and its output (the first 30,000 characters of each
  stream) with your next message, without a turn of its own. After a turn,
  Claude Code's guess at your next message (its prompt suggestions, unless
  turned off in your Claude Code settings) shows in grey in the empty box:
  Tab or Right puts it in the box to edit, typing anything else puts it
  away, and nothing is ever sent by itself. A phone shows it as a chip
  above the box that fills it; a voice call shows none. Voice reads each sentence as soon as it is written,
  cleaned as Speak cleans a whole reply: a list item once the next starts, a
  table once it is complete, a code block announced once its fence closes;
  speaking up while Claude only writes interrupts the turn and starts the
  next one, while it runs a tool steers that turn, and "stop" interrupts it.
  **Start Claude in conversation mode** (Preferences > Sessions, off
  by default): a `claude` you start by hand in a Herdr pane, here or on an
  SSH host, goes to conversation mode as soon as it is up, with the flags
  it was started with (`--model`, `--permission-mode`, `-c`, `--resume`);
  a prompt given on its command line runs in the terminal first. It stays
  in the terminal when something is typed in its prompt box first, for
  `ROAMGATE_CLAUDE_START=terminal claude`, and for a session just handed
  back. See [Starting claude in conversation
mode](docs/DEPLOYMENT.md#starting-claude-in-conversation-mode).
  **Agent profiles** (Preferences > Profiles & accounts): run Claude Code
  against another backend (an Anthropic-compatible gateway, its models in
  each of Claude Code's model slots, its token in a secret file), picked
  from the gateway's own model list. The default profile starts new
  sessions, conversation mode and Roamgate's own helpers; **Run with:
  <profile>** in a Claude pane's profile menu (the gauge in its toolbar) or
  the command menu moves that session to another profile, keeping its
  history: the terminal's Claude exits and resumes the same session, a
  conversation restarts its process. A Claude chat's header has one
  chip beside its status for all of it: the model and the account
  ("Fable 5 | work"; the agent named only when it is not Claude, "Codex |
  codex-work"), and a small ⇄ when the launch profile is not Claude as
  installed (Proxy). Its title has the agent, the whole model id, the
  account and how it was launched; its menu, Running now, usage and every
  switch. It follows `/model`, a profile switch or a fallback, and gives
  way first: on a narrow header its words go, the account before the
  model, down to its icon, before the session's name or its subagents'
  tabs are cut. A Pi or Codex chat shows its model there ("GLM 5p3"); a
  terminal's toolbar has the same chip. On a phone a chat's
  header row keeps the session's name, its state (a dot, or the count of
  its background work), its subagents and its account's gauge with the
  5-hour use ("34%", coloured as in the menu, the account named in the
  menu's **Running now**); the model heads its **⋯** menu, with search,
  the session's Work items, Add to Work, Suspend and Refresh. When a session
  hits a usage limit, the pane shows the local reset time, for example
  **Limit | 5:20 PM**, with **Use <profile>**. Its menu
  also has **Retry** (sends `continue` on the same profile, for a limit
  that is over or an account that changed) and **Continue with** each
  profile. The notice goes once a later turn succeeds, after a retry, or
  past the reset time; optionally the session goes back to the default
  after the reset. On a narrow header only the icons stay, their words in
  the titles and the menu. The agent launcher offers **Agent: <profile>**
  for a new session. **Account profiles** are several sign-ins of one
  agent side by side (two Claude accounts, Codex accounts, Antigravity
  accounts): each starts its agent on a configuration directory of its
  own that keeps the sign-in, while settings, plugins, skills, MCP
  servers, MCP logins and transcripts stay shared with yours. An account
  runs only the sessions of this machine that chose it (a session that
  never did keeps your own configuration, and an SSH connection's
  sessions always do), and only once its directory is complete. Sign each
  in from the settings (**Sign in**: open the link in any browser, paste
  back the code or address it ends on; agy signs in inside itself), see
  whether it is signed in, sign it out; Roamgate refreshes the sign-ins
  before they expire. Each account's usage (5-hour and 7-day windows,
  per-model weeks, agy's windows per model group, reset times) shows as bars, read once for every
  browser, and **Sessions this week** lists the sessions that spent it,
  with their tokens. An **account chain** orders the accounts, and your
  own agy, whose usage Roamgate reads too (a Claude session can go on in
  agy there): past a
  line (5 hours at 95 %, the week at 98 %, or a burn that will get there)
  the default account moves to the next one with the sessions on it, a
  session a usage limit stops goes on with the next account (another
  agent's through the conversation handoff, "Continued on <account>" in
  its chat), and with **Go back once a limit resets** what it moved
  returns to an earlier account as soon as its 5-hour window resets
  (the Usage view numbers the order and says when your own sign-in goes
  back); a session pinned to its account stays there until 100 %;
  a chain step can be a model (`model:astra`): a Claude conversation
  run through a proxy that also serves Codex (claude-code-proxy) goes
  on with the newest Codex astra in the same session, its model switched
  live, and gets its own model back once its account resets;
  each session's profile menu offers **Pin to**, **Unpin** and **Move
  to** an account. That menu also shows each account's 5-hour and weekly
  use as the Usage view's bars, with its next reset, beside **Move to**
  and **Run with**, the session's own account usage under its
  header, and a link to the Usage view. If switching profiles would
  interrupt background tasks, the switch waits for them to finish. You
  can choose **Cancel** or select a different profile while you wait.
  The request expires after a day. Your own `claude` and `codex` (a plain
  one in a terminal,
  a session that chose no account) run on the account the Usage view
  names for them, which moves with the chain. Coming from clauth, the
  settings offer to import its accounts, chain and lines; **Take over from
  clauth** (or **Take all over**) then makes each sign-in Roamgate's own
  without signing in again. See [Agent
profiles](docs/DEPLOYMENT.md#agent-profiles) and [Account
profiles](docs/DEPLOYMENT.md#account-profiles).
  With Roamgate's Claude Code mod the chip's title and menu also show the
  session's context and plan usage ("Context 34% | 5-hour 61% | weekly
  15%").
  **Resume after a usage limit**: a Claude session that stopped on a usage
  limit (5-hour or weekly; terminal or conversation mode, asleep or not,
  on any connection) shows **Paused | 1:41 AM** in its pane's toolbar, on
  its row in the agents lists and in the phone's tab sheet ("Paused by the
  usage limit, resumes at 1:41 AM"), and at the end of its chat. A minute
  after the limit resets, Roamgate sends it a message (by default: continue
  where you stopped, and restart the background agents and workflows the
  limit stopped) as you would, typed into the idle terminal or queued in
  the conversation, waking it. Only once per reset, and not if you resumed
  it already. **Resume now** sends it at once. **Don't resume** skips
  only this reset (**Resume at the reset** undoes it). Ranger sees the pause
  too. If a background task hits a usage limit, Roamgate reports the
  blocked task without sending a message to the agent. The switch, the
  margin and the message are in Preferences > Sessions. See [Resuming after a usage
limit](docs/DEPLOYMENT.md#resuming-after-a-usage-limit).
  A message queued in a Claude chat can be taken back before the agent
  reads it (the cross beside **Queued**) or into the box to edit (the
  pencil); Up in the empty box takes the whole queue back to edit, as in
  Claude Code's prompt. The others stay queued, in order. When Roamgate
  cannot read the conversation process any more, the chat says **Lost the
  conversation process** and why, with **Recover**, which ends that process
  and resumes the session in a new one with the queued messages; messages
  that wait 30 seconds with Claude not at work show the same warning.
  **Stop idle conversations** (Preferences > Sessions, after 30
  minutes by default): a conversation idle that long has its headless
  Claude stopped to free its memory, the pane and its chat staying as they
  are. The next message of any kind (typed, spoken, a review comment, the
  voice companion, Ranger, another agent's) starts it again, with **Waking
  Claude...** in the chat, then goes to it once. Never while Claude works,
  asks you something, runs background work, during a voice call or a
  companion job on it, or within 10 minutes of another session's message.
  **Switch agent** (the agent's icon in a conversation's header): the
  conversation goes on with the other agent, in the same chat. The outgoing
  agent's turn is stopped (a tool call it cut off is named to the incoming
  agent as one whose outcome is unknown), and the incoming agent is given
  the whole conversation, written as a session of its own (nothing cut:
  the agent compacts what its model cannot hold), with a **Continued from
  Claude** (or AGY) line in the chat. Back to an agent that had the
  conversation before, its own session is reopened, whole, with what
  happened since added after it. Messages sent meanwhile go to it after; each agent keeps
  its own terminal flags. An agent the session's host does not have is
  shown as **Not installed on** that host and cannot be picked; the
  running agent is never stopped for it. **Share trusted folders between
  agents** (Preferences > Permissions & trust, on by default): a folder you
  trusted in Claude, Codex, AGY or Pi (or a folder above it, or a
  worktree's main repository) is marked trusted in the agent Roamgate starts
  or switches to there, so it does not ask again, on every machine; the
  list of each machine's trusted folders is there too, and **Remove**
  untrusts one in every agent of that machine. **At a usage limit** (Preferences >
  Sessions, **Wait** by default): a conversation that hits its usage
  limit continues on the agent chosen there instead of waiting for the
  reset, which is then not resumed (an agent the host does not have is
  skipped). In an AGY conversation Roamgate answers
  /usage (the account's quota, from `agy`), /context and /mode itself.
  A maki conversation starts in **auto**, as Claude's and AGY's do: maki
  has no such mode of its own, so Roamgate's permission reviewer judges
  each permission maki asks before you are asked (unless its terminal ran
  with `--yolo`, where maki asks nothing). `/mode build` asks you again,
  `/mode plan` is maki's plan mode, `/mode auto` goes back.
  A Codex pane switches to conversation mode and back as Claude's does
  (Codex's app server in the chat, `codex resume` in the terminal), its
  approvals and questions as cards in the chat. It starts in **auto**: the
  workspace sandbox, Roamgate's permission reviewer judging what Codex
  still asks (unless its terminal chose its sandbox or approvals).
  `/mode read-only|default|auto|full-access`, `/model`, `/effort` and
  `/compact` are answered in the chat, the model and effort taking effect
  from the next turn.
  **/resume** in a conversation (Claude or AGY) lists the earlier sessions
  of the pane's folder, newest first, the current one marked, each with its
  title or first message, date and size, searchable; picking one restarts
  the agent on it and the chat shows its history. `/resume <id or words>`
  resumes the one session they name. Refused while a turn runs.
  A Claude chat rewinds as /rewind does: the arrow beside one of your
  messages restores the code and the conversation, or either, to before
  it, through Claude Code's own rewind menu. The message comes back in the
  box to edit, and the turns undone leave the chat. Your messages the
  rewind cut stay as one "Rewound" line in their place, never as queued
  or current: open it to send one again, or to put it back in the box. /rewind typed in the
  box lists your messages, newest first, to pick one with the arrows or
  j/k and Enter, then the restore's number.
  In conversation mode the headless Claude Code rewinds itself, the code
  included, and the rewind lasts: the terminal, shown later, goes on from
  the same point. A turn running is stopped first if you confirm; queued
  messages must be sent or taken back first. What a rewind takes out is no
  longer read aloud. Restoring the code undoes the edits Claude made with
  its file tools, not what commands changed: when the turns undone edited
  no file, or only before Claude Code kept checkpoints, the code choices
  are off and say why, and the conversation alone is rewound.
  A Claude chat also lists what the session runs on the side (the tasks
  button in its top row, counting those still running; `/tasks` typed in
  the chat; Ctrl+Cmd+T, Ctrl+Alt+Shift+M elsewhere, from the chat or
  over the pane's terminal; or **Show background tasks** in the command
  menu): background
  commands, monitors, subagents, teammates (by name) and workflows, with
  how each ended (or **lost**: no end notice a day later). The subagents'
  own subagents show too, down to theirs, each once under the agent that
  started it (**from cross-tests**), with what the last word on it says:
  running again after a message resumed it, done on its latest end notice;
  a subagent's own commands and monitors show while both run. A command shows
  the end of its output, followed while it runs; a subagent or teammate its
  own conversation; a workflow its phases in order with their progress
  (done ones folded, the running one open, failures marked), each agent's
  state and time, its conversation, and the result. **Follow** keeps the
  running agent in sight until you move or scroll. Each block of tool calls
  that started one links to it. The files a block's calls changed (Edit,
  Write, NotebookEdit) show under it as the terminal shows them, whether
  folded or not: the file, the lines added and removed, and the change
  with its line numbers, its first ten lines and the rest a tap away; a
  call that failed shows none, and one still running shows what it asks.
  A permission card for such a call shows the change it asks to make. In the sheet, `j`/`k` (or arrows) move,
  `g`/`G` go to the first or last, `n`/`N` and `e`/`E` to the next or
  previous running or failed one, `Enter` opens, `h`/`l` fold and unfold a
  phase, `f` follows, `Esc` or `Backspace` goes back and then closes, and
  `?` lists the keys. Closed and opened again, the list comes back where it
  was left in that session (in this browser tab): the task or agent shown,
  the row, the folded phases, the scroll and whether it followed. A task
  opened from its link in the chat goes back to that place.
  A task started in turns a rewind undid stays listed while it runs (a
  teammate also while idle), marked **started in a rewound part**, and
  leaves the list once it ends.
  Once the turn has ended while some of them still run (subagents, running
  teammates, workflows, background commands, monitors), the chat's status
  reads **Idle | 2 subagents running** in its own colour instead of a bare
  Idle, with what runs in its tooltip; clicking it opens the list. An idle
  teammate waiting for a message does not count. Herdr's own status is left
  as it is.
- A chat's subagents (running ones, and those finished in the last day)
  show in the chat's header, joined to it. On a wide screen with room for
  at least two of them, they sit as tabs after the session's name: the
  session first, then a branch line into one segmented control of its
  subagents, each with its fork mark, name and status (a spinner and its
  time while it runs, a check and its total time once done, **!** when it
  failed); the shown one is filled, finished ones are dimmed and closable,
  and those that do not fit fold under **+N**. What fits follows what the
  header's other items leave free, as the window or they change. Without
  room for two, the session's name stays with **⑂ 1/7 ▾** beside it
  (running out of all, or the total once none runs). **+N** and the count
  open a popover drawing the session and its subagents as a tree (a
  subagent's own ones one step further), each with its status, time and
  task, older finished ones folded under **Show finished**; the arrow keys
  move between its rows, Enter or a click switches the chat and closes it,
  Escape or a click outside closes it. On a phone the header shows the
  session's name, a branch and the count, and a tap opens the same tree in
  a bottom sheet. Inside a subagent, collapsed or on a phone, the header
  shows the way back to the session, then the subagent's name (which opens
  the tree again) and status; on a wide screen a button beside them splits
  the subagent beside the session. Swiping left or right on a phone's chat
  moves between the session and its subagents, with dots showing where
  you are for a moment. On a keyboard, in the focused pane's chat,
  `Option+[` / `Option+]` (`Alt+[` / `Alt+]` elsewhere) do the same, in
  the same order and stopping at the ends, with the same dots;
  `Option+Shift+[` (`Alt+Shift+[`) goes back to the session and
  `Option+S` (`Alt+S`) opens the tree's popover, whose arrow keys and
  Enter then pick one. They work from the chat's message box too, and
  are rebindable like the other shortcuts; the header's buttons name
  them in their tooltips.
- **Claude Code mod**: Preferences > Integrations > Claude Code mod
  installs, on this machine or an SSH host, a Claude Code mod that runs
  inside each Claude session in a Herdr pane. What Roamgate has for a
  session (review and chat comments, other sessions' messages, companion
  errands, the usage-limit resume, Retry) then arrives as a prompt once
  Claude is idle, never typed into a permission prompt, a menu or your
  draft; a session you stopped with Esc gets it after your next prompt's
  turn. Its status (working, waiting on you, idle), session, model and
  usage come from Claude itself instead of the screen. Sessions without it
  are typed into as before. Every Claude session with the mod, conversation
  mode included, also gets tools to answer review and chat comments, leave
  review comments, tell you to act and message other sessions: Markdown goes
  as written, with no shell quoting, and the comments it gets name the tools
  instead of `roamgate-review` command lines. In Claude, `/rg-review` opens
  Roamgate's review of the branch (or `worktree`, `BASE..HEAD`, `compare OLD
  NEW`, a merge request URL) and `/threads` lists the threads waiting for
  that session's answer. See [Claude Code
mod](docs/DEPLOYMENT.md#claude-code-mod).
- **Menu > Preferences > Integrations** installs, updates, or removes Herdr's
  bundled agent integrations (not the agents themselves). See
  [version lookup](docs/ARCHITECTURE.md#agent-integrations).

- Session inspection supports **Codex, Claude, Kimi, Grok Build, Pi, OMP, Muse
  Code, Antigravity CLI, and maki**. Herdr reports no session for a maki pane:
  Roamgate shows its directory's newest maki session, with the title maki gave
  it and its token usage. OMP sessions are discovered across local profiles
  and configured roots, including `PI_CONFIG_DIR` (resolved relative to the
  user's home directory). Remote panes must report the transcript path because
  local profile discovery is never used over SSH. Transcripts must be readable
  by the bridge. Over SSH, Roamgate reads the session path Herdr reports, or
  finds a Claude, Codex or Pi transcript by its ID on the remote host; it never
  searches local files for a remote Claude, Codex or Pi pane. A Claude session
  that went on in a new transcript (a resume or `/clear` that Herdr still
  reports under the old ID) is followed there. Session folders that are
  symbolic links are followed. A Pi pane whose session Herdr does not report
  (no Pi integration) shows the newest session Pi keeps for the pane's
  directory, on this machine or the SSH host. This fallback cannot distinguish
  two Pi panes in the same directory; install Herdr's Pi integration to bind
  each pane to its own session. Muse needs session logging
  enabled (no `--no-session-log`). See
  [History synchronization](docs/HISTORY.md).

## Ranger

Ranger is an **experimental** assistant that answers questions about your
workspaces and can manage them. Open it with the compass icon in the topbar,
**Ranger** in the mobile **⋮** menu, or its shortcut.

- **Setup:** in **Preferences > Ranger**, open **Models & credentials** to
  connect a provider or use Claude Code with the bridge's `claude` sign-in.
  Save your default model, then open **Workspace access** to
  allow workspaces (none by default) and manage high-permission mode.
  The gear in Ranger opens model preferences. The permission indicator next to
  Send opens workspace access. See
  [model setup](docs/DEPLOYMENT.md#ranger-model-connection). Interrupted Claude
  Code turns stop without automatic retry: review action receipts before
  sending a new question.
- **Ask:** Ranger reads workspace status, agent history, diffs, and terminal
  output, and cites its sources. Type **@** (or use the **@** button) to point
  it at a workspace or agent: the picker lists them, all or by kind, and a pick
  becomes a chip above the message box, sent with the message as a reference.
  Ranger's box is the agent chats' message box, Vim keys included: the picker
  opens as **@** is typed in insert mode, its arrows, Enter and Tab pick, and
  Esc puts it away without leaving insert mode.
  When the model shares its reasoning, a collapsible **Thinking** section shows
  it above the reply.
- **Chat:** Ranger's conversation is an agent chat: Markdown replies with copy
  and speak buttons, search, and the minimap, whose jumps scroll the
  conversation alone. Select words of a reply and **Comment** to open a thread on them, as
  in an agent's chat: Ranger gets the comment in that chat and answers in the
  thread. A chat's comments wait while another chat shows. The microphone
  starts a [voice chat](docs/DEPLOYMENT.md#voice-chat) with Ranger: what you
  say goes to Ranger, its answer is read as it is written, with the acks, and
  its tool use is narrated. Action and task cards show under the reply that
  proposed them.
- **Mobile:** Chat and Tasks share a compact header. History, new chat, and
  settings icons sit beside Close. Ranger uses the bottom Message input while
  open, keeping its draft separate from the terminal draft. Model and thinking
  options open above the input; the message box grows with your draft.
- **Steer or queue:** while Ranger answers, **Enter** (or **Steer**) adds your
  message to the current answer after its next step (with Claude Code, once
  the answer finishes), and **Alt+Enter** (**Option+Enter** on macOS, or
  **Queue**) sends it once the answer finishes. Waiting messages show above the
  message box, where you can edit or remove queued ones; **Up** in the empty
  box takes the last one back to edit.
  After **Stop** they wait until you choose **Send next**.
- **Go to:** asked to go to or open a workspace or agent session, Ranger shows
  it in the browser you asked from, switching connection when needed.
- **Arrange:** asked to group, nest or reorder workspaces in the Workspaces
  list, Ranger reads the arrangement and changes it with the same moves as the
  list itself, across every server, in one change and without asking you to
  confirm, since it only moves rows and can be undone.
- **Work board:** asked what is on your plate or your list, what a board says
  ("what does the gym board say"), or which workspace has which board, Ranger
  reads the [Work board](#work-board): each workspace's board with its open and
  For you counts and coordinator, a board's items by state, tags or words, and
  one item with its description and comments. It reads every board whatever
  the workspaces you chose, and cannot add, change or answer items.
- **Act:** Ranger can create workspaces, worktrees, tabs, and splits, and start,
  prompt, or close agents and panes. You confirm each action unless
  **High-permission mode** is on. Closing never deletes files or history.
  A workspace or worktree Ranger creates is one it may use in that chat (and
  that task run) without changing your workspace choice, which a scheduled
  task over it still needs; with **Full access**, workspaces created while
  Ranger answers are in reach too.
- **Schedule:** the **Tasks** view runs a prompt once, daily, or every N minutes
  while the bridge is running, and can notify you when a run finishes or when
  Ranger decides something needs attention.

Conversations are saved on the bridge and shared across your devices. Ranger
has the same [full authority](SECURITY.md#trust-model) as any Roamgate user.

## Git Worktree Lifecycle

Open **Worktree Lifecycle** from a workspace menu or the command menu to:

- Create a worktree from `origin`'s freshly fetched default branch without
  touching the current checkout. Creation stops if the remote is unavailable.
  An optional [worktree command](docs/DEPLOYMENT.md#worktree-command), such
  as `git recworktree add`, can create it instead of Herdr, and a remove
  command, such as `git recworktree remove`, remove it.
- See each worktree's path, branch status, uncommitted changes, and PR/MR badge.
- Focus, pull, configure branch updates, or remove worktrees (with confirmation
  and hooks).

### Worktree Hooks

`roamgate.json` (or legacy `paseo.json`) defines `setup`, `opened`, `teardown`,
and `removed` hooks. **Hooks are on by default and run unsandboxed repository
code** on the connected host; review or disable them under **Worktree hooks**.
A failed teardown stops removal. See
[configuration](docs/DEPLOYMENT.md#worktree-hooks).

### Automatic Branch Updates

Opt in per checkout to fetch and merge `origin`'s default branch every 10
minutes while the workspace is open. Dirty or detached checkouts are skipped,
conflicts are aborted, and nothing is ever pushed. Manage saved repositories
under **Preferences > Automatic branch updates**.

## File Explorer and Preview

- Browse the tree with Git status badges, hidden-file toggle, and name/glob
  filtering of loaded entries.
- **Browse filesystem** opens read-only browsing outside the checkout.
- Preview text with highlighting and search, Markdown (with Mermaid diagrams,
  centred in the chat's reading column however wide the view; wider tables,
  code and diagrams scroll in their own box), static HTML (workspace CSS/images/fonts; scripts blocked; 512 MiB limit),
  images, PDFs, audio up to 25 MiB, and video (MP4, WebM, Ogg, QuickTime;
  streamed in the ranges the player asks for, any size). Browsers without a native PDF viewer
  use a responsive three-page window with previous/next navigation.
- A file written on disk after it was shown says so above the preview
  (**Changed on disk**), locally and over SSH, without reloading by itself:
  `R`, `:refresh` (or **Reload**, or the refresh button) reads it again
  where you are in it, scroll, cursor and threads kept. The check is a stat
  every few seconds while the preview is seen, and at once when an agent step
  completes.
- Upload by drag and drop, download files or folders (`.tar.gz`), copy paths,
  create folders, move files by dragging, and delete with confirmation. All of
  this works over SSH (moves need `python3` on the remote host).
- The preview's Download button, and the one a binary file shows under
  "Binary file cannot be previewed", download the whole file, never the
  preview's first 512 KB, streamed from the host with no size limit (over
  SSH too). An `.apk` comes as an Android package, so a phone offers to
  install it.
- With [host file reveal](docs/DEPLOYMENT.md#host-file-reveal) enabled, local
  loopback clients can open files in the host's Finder/File Explorer.
- Drag a file into a terminal or the composer to insert its path.

### Split view

The Files view splits in two: two files, or the same file at two places,
each side with its own file, scroll, cursor, selection and comments.

- Split with the preview's split button, `Ctrl+Alt+\` (`Option+Cmd+\` on a
  Mac), `:vsplit` (`:vs`, side by side) or `:split` (`:sp`, one above the
  other); each takes a file (`:vs src/main.rs`, Tab completes its path) and
  shows the file shown when none is named. The new side takes the focus.
- Open a file on the other side with **Open beside** in the tree's entry
  menu, a middle click on it in the tree, or by dragging it onto a side
  (with one side, onto its far half). A link Ctrl/Cmd-clicked in a file
  opens on the other side; a plain click opens on its own.
- The focused side has a line in the accent along its top; `Alt+\`
  (`Ctrl+\` on a Mac) or `:wincmd` focuses the other side. `:only` (`:on`)
  keeps the focused side, `:close` (`:clo`) or `:q` closes it, `:swap`
  exchanges the two files, and the second side's bar has swap, rows /
  columns and close buttons. While split, Review only is `:zen` (`o`).
- Drag the divider (or step it with the arrow keys, Home and End;
  double-click resets it) to share the room; its size, the split's
  direction and the second side's file are kept for the workspace across
  reloads.
- A file with working changes can show them on the first side (its
  Changes switch) while the second side shows the whole file.
- On a phone one side shows at a time, with a switch between them above
  it and a close button for the side shown.

### Language servers

A source file in the Files view knows its definitions, references and
symbols, from the language server of its language: rust-analyzer, clangd,
typescript-language-server, pyright (or basedpyright, pylsp) and gopls.

- Language servers are off by default. The server operator must explicitly
  allow the checkout (see [deployment](docs/DEPLOYMENT.md#language-servers)).
  They run on the machine that holds the checkout (this one, a node, or an
  SSH host whose checkout is listed for it), on the project the file
  belongs to (the Cargo workspace,
  the `package.json` / `go.mod` / `pyproject.toml` directory, the checkout
  for C with a `compile_commands.json` in `build/`, `builddir/`, `_build/`
  or `out/`). When lspmux is set up there (`~/.config/lspmux/config.toml`)
  it starts through `lspmux client`, so your editors and Roamgate share one
  server per project, and never without it: when lspmux is not installed
  or not running, the header says so (`rust-analyzer: failed`, the reason
  in its tooltip) until it runs. It stops after 10 idle minutes.
- Its state shows in the file's header (`rust-analyzer: indexing 40%`,
  its progress in the tooltip) and never blocks the file: the keys answer
  as soon as the server does.
- Go to a definition with Ctrl/Cmd-click, `F12`, Vim's `gd` (`gD`
  declaration, `gy` type, `gi` implementation) or `:def`; in another file it
  opens in the viewer at the definition. Ctrl/Cmd+Alt-click, `Alt+F12` or
  `:vdef` open it on the other side of the [split view](#split-view).
- `Shift+F12`, `gr` or `:refs` list the references beside the file, each
  with its line; a click opens it (Ctrl/Cmd or Alt-click: on the other
  side).
- Hover a name, or `K` / `:hover` at the cursor, for its signature and
  documentation.
- `:symbol NAME` (`:sym`) searches the project's symbols as you type; Enter
  opens the first.
- `Ctrl+O` and `Ctrl+I` (also `Alt+Left` / `Alt+Right`, `Cmd+[` / `Cmd+]`
  on a Mac, or the Back and Forward buttons) step back and forward through
  the places you jumped from and to.
- These keys, and the viewer's other ones, are its
  [shortcuts](#files-viewer-shortcuts): change them from its `?` list.
- A file opened from a review of a commit, a branch or the staged changes
  says "definitions from the working tree": the server knows the checkout's
  files as they are on disk.
- The [review](#review)'s diff has them too, on the new side's lines and
  the unchanged ones: Ctrl/Cmd-click, `F12`, `gd` (`gD`, `gy`, `gi`) or
  `:def` go to the definition, in the review when it shows that line (at
  its hunk), else in the Files viewer; `Shift+F12` or `:refs` list the
  references beside the diff, each opening its place the same way; a name
  pointed at, `Alt+H` or `:hover` shows its hover; `:symbol NAME` searches
  the project's symbols; `Ctrl+O` / `Ctrl+I` (`:back`, `:forward`) step
  back and forward through the jumps. The review keeps its own `gr`
  (reload) and `K` (10 lines up), so references are `Shift+F12` and the
  hover `Alt+H` there, and there is no split to open a definition beside.
  The server's state shows in the header of the cursor's file. It works on
  the checkout whose files the diff's new side is: the working tree for
  the working and staged changes, the repository the diff is of (another
  repository of the workspace, a merge request's review worktree), at its
  HEAD for a commit, a branch or a merge request. When the shown version is
  not that checkout's (the staged version of a file with unstaged changes
  too, a commit or head other than the one checked out, the last step) it
  says "definitions from the working tree". A line the server's file has
  another text at, or a removed line whose text is not at its place, is not
  known to the server: the review says so rather than guess.

## Workspace threads

**Threads** (in the tab bar, `Cmd+Option+A`, or **⋮** on a phone) lists the
workspace's comments in one panel, independently of the Inspector:

1. **To send**: the comments held for your Send. Selecting terminal text and
   commenting on it holds the comment in the chat review of the agent running
   in that pane, the same review its chat threads are in; a review's `C` with
   no agent pane in the workspace is held here too. Each card says where
   it was written; edit its words, move it up or down, delete it, or go to it
   (its pane, its file or its review). Its words are edited in the comment
   editors' Vim editor while **Vim keys** is on (Esc in
   normal mode leaves it, the words kept as typed).
2. **Send** hands every held comment to the agent pane picked below them in
   one prompt, **Pre-fill** types it into that pane's input or chat message
   box without sending (review it and press Enter yourself), and **Copy** puts
   the same text on the clipboard; without an agent pane, Send copies. The
   agent answers each in its thread. **Go to agent** goes to the pane it was
   sent to, and **Clear held** deletes them all, after asking.
3. **Conversations**: every thread of the workspace's reviews (diffs, files,
   sites, chats, and the terminal comments sent), open ones first, with the
   threads panel's keys: `j`/`k`, Enter goes to the thread in its review,
   `r` resolves, `R` replies, `/` searches, Esc closes.

Comments written in the Files, Changes, Commits and History views go to the
review of what they are on at once (below); they are not held here. A
comment Roamgate cannot save yet stays in this browser and is moved, held
for your Send, on the next load.

## Review

Option+R (Ctrl+Alt+R elsewhere), **Review** in the tab bar, or on a phone **Review** in the ⋮ More options sheet, opens a review of
the focused workspace's branch against its default branch, in the workspace
inspector's Changes view. That base is the one the Branch scope shows under Automatic
(below), and the review's title names it. Option+Shift+R lists the reviews in progress, in the
inspector's Reviews tab as its [Local reviews](#local-reviews), the ones with
new commits or discussions waiting on you first. Closing a review (Option+R
again, `:q`, Esc) only hides it, back to what the inspector showed: Option+R
brings it back as you left it (view, place, drafts), and a workspace's other
repositories keep theirs too. The review Option+R brings back follows the
workspace's latest activity: when another of its reviews gets a thread, a
comment or new code after the one shown (a branch an agent answered on
today, beside a merge request reviewed days ago), Option+R shows that one
instead; a review you open yourself stays until something newer happens. On a phone, Back closes it too. When the
code changes under an open review it says so; `R`, `gr`, `:e` (or **Reload**) reads it
again, and comments follow their code or show as outdated.

- Comment a line with `c` (to the agent while **Comments → Agent** is on,
  else a review comment) or `C` (always a discussion with the agent working
  on the code; with no agent pane in the workspace, it waits in
  [Workspace threads](#workspace-threads)' To send). A message to the agent or a draft reply on the forge leaves only when
  you save it (`Cmd+Enter`, Save, `:w`); Esc or moving away keeps it unsent
  until you reopen it. Unsent text, and text whose save failed, stays in this
  browser through reloads and connection switches. `t` hides every comment until you show them again, click a
  marked line, or the agent answers; each review opens with them shown.
  **Conversations** (`T`, `:conversations`, or the `N open of M` chip at the
  head's right end) opens a panel on the right listing every thread of the
  review, in any commit and resolved ones too, open ones first and then
  the latest message, and goes to the one you pick; a thread whose commit
  a rebase took out of the review opens in that commit, as long as git
  keeps it. Resolved ones are hidden until `H` (or their count) shows them
  after the open ones, one line each until unfolded; the choice is kept in
  the browser. A click selects
  a thread; `j`/`k` move, Enter or `o` goes, Space folds, `r` resolves or
  reopens (the selection moves to the next open one and the list stays
  where it is), `R` (or `a`, or **Reply**) answers right there, and Esc or `q` closes.
  `/` searches them all (file, author or words), where arrows select,
  Enter goes and Esc returns to the list.
  `gn`/`gN` (or the up and down arrows beside the chip) go to the next or
  previous unresolved thread only, in any file or commit of the review:
  a reviewed or folded file opens, and the thread it is drawn in unfolds.
  Past the last one they wrap around to the first and say so; the arrows
  show where you are ("2 of 5 unresolved"). `gH`, `:unresolved` or the
  filter button beside them shows only the unresolved threads (`n`/`N`
  then skip the resolved ones, and `r` goes on to the next unresolved
  one); the choice is kept in the browser, for agent chats too.
  A long message is read in parts (paragraphs, list items, each code
  line): `n`/`N` select it whole, `j`/`k` step into its parts, and `c` or
  the `+` in a part's margin
  comments on that part, as does **Comment** on words selected with the
  mouse. Each such comment is its own thread, drawn under the part it
  quotes and given to the agent with the quote. `za` folds any thread,
  resolved or not, and unfolds it again; `gl` goes to the last message of
  the thread selected or on the line, and `g;` to the comment written last,
  in any view (in an agent chat too).
  In an agent chat, Claude's messages are in parts too: the `+` in a
  part's margin, or **Comment** on words selected, starts a thread under
  that part. On a phone, the part tapped shows its `+` at its own left
  edge, a finger wide, and **Comment** comes below the selection's
  handles. The threads are the chat's own review: Claude gets them with
  the quote and where it is, answers in them, and you reply, resolve or
  fold them there. The message that hands them over shows as one line.
  They go to the chat's Claude session in whichever pane runs it now.
  When it runs in none, each comment it did not get says so ("Not
  delivered: Claude for this chat is not running in any pane") with
  **Retry**, the comments chip counts them ("1 not delivered"), and they
  go by themselves once the session runs in a pane again.
  The files Claude changed take comments the same way, in their cards
  under the tool blocks: the `+` over a line's number (a tap on the line
  shows it on a phone), **Comment** on lines selected, or the head's
  comment button for the file as a whole. The thread is drawn under its
  last line, and Claude gets it as a review comment on that code: the
  file, the lines as its change numbered them, and their text. A folded
  card shows down to its last thread, and a thread whose lines are no
  longer in the change shows at the card's end with what it quotes.
  From the chat's message box, Up on its first line (or `k` there in
  Vim's normal mode, or Alt+Up) goes up into the conversation: `j`/`k` step through the
  parts of Claude's messages, the lines of the files it changed (each
  card's head first) and the threads under them, `gg`/`G` to the
  first or last, `zz`/`zt`/`zb` place the one you are on, `c` or Enter
  comments on a part or answers a thread, **Reply** on a thread's message
  (or `R` on it) answers that message in a thread on the whole of it,
  drawn under it, `r` resolves, `za` folds, `dd`
  deletes your own comment, `J`/`K` go message by message, `n`/`N` go
  to the next or previous thread, `gn`/`gN` (or the arrows beside the
  comments chip, which says "2/5 open") to the next or previous
  unresolved one, reading older messages for it if need be, and `gH`
  shows only the unresolved ones,
  and `i` or Esc (or Down past the last one) go back to the box. `T` (or the comments chip at the top
  of the chat) opens the chat's comments, open ones first: `j`/`k` select,
  Enter goes to one, `r` resolves (the selection moves to the next open
  one and the list stays where it is), `H` shows or hides the resolved
  ones, Esc closes.
  A thread stays on its message when the chat is read anew and the
  message comes back with another id (a long transcript read from its
  end): it is found by its time and the words it quotes; a thread on a
  file Claude changed is found by its tool call. Open threads on
  messages not shown are counted beside the chip ("2 on messages not
  shown") and listed in the panel, where Go to it reads older messages
  until it is there.
  Comments are Markdown; paste or drop a screenshot into one and it is
  kept with the review, shown in the comment, and given to the agent as
  a file path it can read. Comments follow their code through rebases and
  show as outdated once it is gone. Discussion comments reach the agent as
  you write them; with **Hold** (`:hold`) they wait until **Send** (`:send`)
  hands them over in one go. Comments go to the agent's session wherever
  it runs now, not to a pane it left. A comment that could not reach the
  agent says so ("not delivered" and why) with **Retry**, and goes by
  itself once the session runs in a pane again. Threads show on their
  lines: a large file with open threads starts unfolded, and a thread on
  unchanged code shows with three lines each side. `e` rewrites your
  last message; the agent hears about the change, and can rewrite its own
  answers too.
  While the agent works on a thread, the thread says so with what it is
  doing and for how long, until it answers there.
- `gf` (or a file's **Open**) opens the file at the cursor line in the
  Files preview, as the checkout has it now; Option+R comes back to the
  review.
- A source file's [language server](#language-servers) answers on the
  diff's lines: Ctrl/Cmd-click or `gd` goes to a definition, `Shift+F12`
  lists the references, pointing at a name shows its hover, `:symbol`
  searches, `Ctrl+O` comes back. The preview moves with Vim keys too (`j`/`k`, `gg`/`G`, `/`,
  Ctrl-d/u...) unless `:vim` turned them off, and `:files` (or its button
  beside refresh) hides the file tree next to it, until shown again.
- Vim-style keys throughout: counts, `gg`/`G`, Ctrl-d/u/f/b, `{`/`}` hunks, `]`/`[`
  files, word motions, `*`/`#` and `/`/`?` search, `:` commands, `zo`/`zO`/`zR`
  to show more context. Comments are written in a Vim editor (`:novim`, as
  Preferences' **Vim keys** switch off, on every device, makes it a plain
  one, the other keys stay);
  on touch screens its **Esc** button stands in for the missing key.
  `j`/`k` stop on each message under a line as on a line, so `r`, `e` and `dd`
  act on it there; side by side they go straight down or up on one side, and
  only the left and right arrows change side.
- **Local** and **GitLab**: a local review shows the checkout's diff and only
  your local comments. **GitLab** (the MR chip, `gm`, `:switch`) opens the
  review of the branch's merge request in Changes: the diff and
  commits as GitLab has them, its discussions on their lines (older ones
  moved to today's code), and your review comments and overall comment as
  GitLab draft notes, shared with any other tool that writes them. Review
  comments written in the local review (and the agent's draft replies) wait
  there until **GitLab draft (N)** puts them on GitLab as draft notes; you
  submit the review on GitLab. In this mode the head's **Send** (and each
  held comment's) reads **Send to Claude** (the agent's name): it only
  hands your comments and the open discussions to the agent, and nothing
  labelled Send reaches GitLab or GitHub. **Local** goes back to the local review; each keeps its own place.
  A GitHub pull request's conversation comments show as discussions of the
  whole request; GitHub keeps no draft of a reply to them, so they are
  answered on GitHub. Replies to discussions are draft replies too, published only when you
  submit your review on the forge; `r` on a forge discussion only folds it
  here (resolving there is public). Roamgate publishes nothing itself.
  Security merge requests are never shared with agents.
- `<` / `>` (or the arrows of the commit bar) step through the branch's
  commits and its whole change, wrapping around; on the default branch
  itself, through its history, latest first. The bar names the commit shown
  by its subject; clicking it, `gc` or `:commits` opens a list of the
  commits by subject, sha, author and date, the one shown marked: typing
  searches subject words (letters in order too) or a sha prefix, `j`/`k`
  (until you type) or the arrows move, Enter shows it, Esc closes.
  `:commit 2` goes to the second one, `:commit words` to the one matching,
  `:all` back to the whole change. In Review only (`o`) the commit bar stays,
  and these keys still work.
- `r` resolves the thread on the line (or the selected message's), and
  reopens a resolved one. On a line without a thread it marks the chunk
  (hunk) there reviewed: it folds to one "chunk reviewed" line and the
  cursor goes on to the next chunk not reviewed, in any file. `r` again
  unmarks it; a click or `za` shows it again (`za` folds it back), and a
  chunk with comments stays open. After `V`, `r` marks every chunk the
  selection covers. `gu`/`gU` (or `:unreviewed`) go to the next or
  previous chunk not reviewed, wrapping around. Resolved threads fold.
- `Option+V` (`Alt+V` on Windows/Linux, or `v`) marks the whole file
  reviewed, as in tuicr: it folds to its header and the file list ticks it;
  `Option+V` again unmarks it and its chunks.
  A file whose every chunk is reviewed is reviewed too; until then the file
  list shows how many are ("3/7 chunks"). Marks are kept per view (all the
  changes, or each commit) and a chunk is known by its changed lines, not
  its place: a rebase or new changes elsewhere keep the marks, while a
  chunk whose own lines change is no longer reviewed, nor its file. The
  same chunk marked in another view counts too, unless unmarked in this one.
- **Several repositories**: a workspace's review covers each repository its
  panes (and the `subprojects/` on a branch, not pinned by a build tool)
  have recent changes in, or that the agent edits or names; `p` searches them (name, branch or path) and `(` /
  `)` step through them. Option+R reopens the repository last reviewed in
  the workspace, else the focused pane's, else the agent's.
- **Agent review** asks the agent in the workspace for review comments, with
  an optional focus. **Send to** hands it the open discussions, and your
  overall comment when it has not had it yet.
- The overall comment is a comment like the others: **Overall comment** (or
  `:overall`) opens the same editor, and it then shows as a card with Edit,
  Delete and whether the agent has it. With comments sent as written, saving
  it sends it.

Agents drive a review with `~/.cache/roamgate/bin/roamgate-review` (open,
watch, reply, add, summary...); `roamgate-review skill` prints how. Where
they exist, Roamgate links its skill into `~/.claude/skills/roamgate-review`
and the client into `~/.local/bin`, never over a file of yours.
`open --repo PATH=BASE..HEAD` adds another repository's range, for a series
across a project and its subprojects. It works in panes on SSH hosts too.

### Commenting on rendered files and sites

Comments happen in place, in the Files preview of the workspace inspector:
Markdown, HTML pages, SVG, images, and any site's page (the **URL** button, or
an agent's `review_open` with `file`/`url`, which opens the same preview).
Select words and comment; with **Point** (or Alt) click a diagram, SVG or
image for a point or drag a box. Animations pause while the comment is
written, and the agent gets the source lines, the words, the region in
fractions of the graphic, the element, the animation's time and a snapshot.
Threads sit under what they are on and in the Comments panel, drawn and
keyed as an agent chat's: resolved ones folded, what is commented on marked.
The stops are the blocks, but each list item (nested ones too) and each table
cell (the header's too) is a stop of its own, in a chat's messages as in the
preview: a comment on one takes its own lines and words, and sits under the
item or under its cell, in the cell's column (under the row, indented and
pointing at the cell, when the column is too narrow for it), a row's threads
by column. An open thread's words are highlighted where they are, even part
of a word or across inline code; words said twice are told apart by the
thread's line. j / k step through the stops and the threads'
messages; in a table they move as in a grid, h / l along a row and j / k down
and up a column. n / N and gn / gN go thread to thread, c comments on a stop,
R answers (on a thread's message, Reply on it or R answers that message in a
thread on the whole of it, drawn under it), r resolves, za folds, dd deletes,
gH shows only the unresolved ones, `g;` goes to the comment written last, T lists them, and a page's frame
hands these keys on.

A file's threads are shared with the code reviews of its checkout (the
branch, a range, its work, a merge request): a comment written on the
rendered file shows on its line in each code review whose changes have the
file, and a comment written on a Markdown, HTML or SVG file in a code review
shows in its rendered view, on the block of its line. Each stays in the
review it was written in, which sends it to the agent once; replying,
resolving and reopening work from either view. A thread finds its line again
by the line's text after the file changes; one on a removed line is listed in
the Comments panel only. A merge request's GitLab discussions and your GitLab
drafts on the file show there too, as Changes draws them (Draft
reply, Edit, Delete); nothing written on the rendered file becomes a GitLab
draft by itself. A part of a comment takes a thread of its own (+, words
selected, c on a part), as in Changes and a chat. **Review** in the
preview's bar shows the file in its checkout's code review at the cursor's
line, and **Rendered** beside a file's Open in Changes shows it
rendered at the cursor's line.

The source view takes the same thread keys, with Vim keys on or off: `n` /
`N` go thread to thread (with Vim keys, while no search is highlighted: a
search made with `/`, `?`, `*` or `#` keeps `n` / `N` for its matches until
Esc or `:noh`), `gn` / `gN` to the unresolved ones, `g;` (or `:latest`) to
the comment written last, `gl` to the last message of the thread on the
line, `c` / Enter comment or answer, `r` resolves, `za` folds, `dd`
deletes your lone comment, `gH` shows only the unresolved ones and `T`
lists them.

In the source view, `s` or `:suggest` comments with a suggestion of the
cursor's line, or of the selected lines (`V`), as they read, in GitLab's
suggestion format, as `s` does in Changes: edit them in the box. In the
rendered view, `s` or `:suggest` does the same with the source lines of the
cursor's part (a paragraph, a heading, a list item, a table cell, a code
block); a comment on words selected in a part suggests the whole lines of
that part. The box's **Suggest** (or `:sugg` in it) puts one in a comment
started with `c` or **Annotate selection**.
A suggestion left as the lines read changes nothing and is not sent. In a
thread it is drawn as the change it makes to the file's lines, here and in
Changes, and it goes where the comment goes (the agent, the review, a merge
request's draft). `o` or `:only` (or the expand button) hides all the
chrome, in the rendered view and in the source alike; `o`, Esc or Show all
brings it back.

`:` opens the inspector's command line, wherever the inspector has the
focus. It lists every command there at once, above the prompt, each with
its argument (`:vsplit [file]`, `:symbol [name]`) and what it does,
filtered as you type (a command's arguments once its name and a space are
typed); Tab / Shift+Tab or Down / Up go through them, a click picks one,
Enter runs, Esc or Backspace on nothing leaves it and gives the focus back.
It opens
from its tab strip and buttons, the Files tree and preview (the source,
with Vim keys or not, the rendered file, a
page's or a site's frame, whose script hands `:` over even for a key the page
handles, Review only, a phone's keyboard), Changes, Commits and History;
never in a comment box, a search box or another field, where `:` is text. In
the Files preview's source view, `:` with Vim keys is this prompt too (not
while Vim waits for the rest of a command, as `f:`); the editor's own words
(`:set` options it has, `:noh`, `:marks`) go to its Vim. A preview shown outside
the inspector has the same prompt, with its own commands. In Changes it has
the review's commands too. Each command does what a
key or a button already does, where that one is; the shown view's come
first, then the inspector's own. `?` (or `:help`) lists them with the view's
keys, filtered as you type; `:help WORD` opens the list filtered:

| Command                        | Does                                                                                                                        |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| `:view NAME` (`:v`)            | the Files, Changes, Commits, History, Work, Reviews or Activity tab; the start of a name is enough (`:v c` is Changes)      |
| `:activity`                    | show the activity timeline in the inspector                                                                                 |
| `:work`, `:reviews` (`:inbox`) | the Work or Reviews tab (in Changes, `:reviews` stays the reviews in progress: `:inbox` there)                              |
| `:files`                       | Files, beside a file: hides or shows the file tree (its button); Changes: its changed files' tree; Commits: its commit list |
| `:only` (`:o`)                 | Changes: Review only, the diff alone over the app; Esc, `:only` or **Show all** bring the inspector back                    |
| `:dock` (`right` / `bottom`)   | the dock button                                                                                                             |
| `:expand`                      | the expand button, or restore                                                                                               |
| `:vim`, `:novim`               | Vim keys in comment editors, message boxes and the previews, on / off (one setting); the review's other keys stay           |
| `:set vim` / `novim`           | the same                                                                                                                    |
| `:set wide` / `nowide`         | full width diffs (the review's view menu's **Full width diffs**), or diffs in a centred column of code width (the default)  |
| `:help` (`WORD`)               | the shortcut list (`?`), filtered by the word                                                                               |
| `:map` (`:keys`, `WORD`)       | the shortcut list, to change a shortcut's keys ([Changing keys](#changing-keys))                                            |
| `:q` (`:quit`, `:close`)       | Files: closes the file's tab (split: the focused side); elsewhere closes the inspector                                      |

The Files view's split ([Split view](#split-view)):

| Command                   | Does                                                                        |
| ------------------------- | --------------------------------------------------------------------------- |
| `:vsplit` (`:vs`, `FILE`) | the file shown, or FILE, on a second side beside it; Tab completes the path |
| `:split` (`:sp`, `FILE`)  | the same, one side above the other                                          |
| `:only` (`:on`)           | split: keeps the focused side only                                          |
| `:close` (`:clo`)         | split: closes the focused side                                              |
| `:swap`                   | split: exchanges the two sides' files                                       |
| `:wincmd` (`:winc`)       | split: focuses the other side                                               |

A source file's [language server](#language-servers):

| Command                    | Does                                                         |
| -------------------------- | ------------------------------------------------------------ |
| `:def` (`:definition`)     | goes to the definition of the name at the cursor (`F12`)     |
| `:vdef`                    | the same on the other side of the split (`Alt+F12`)          |
| `:refs` (`:references`)    | lists the references to the name at the cursor (`Shift+F12`) |
| `:symbol` (`:sym`, `NAME`) | searches the project's symbols                               |
| `:hover`                   | the hover of the name at the cursor (`K`, `Alt+H`)           |

In a review's diff the same commands answer on the cursor's line (no
`:vdef`: no split), with `:back` and `:forward` (`Ctrl+O`, `Ctrl+I`)
through its jumps.

The Files tree, its toolbar's:

| Command                      | Does                                  |
| ---------------------------- | ------------------------------------- |
| `:refresh`                   | **Refresh**                           |
| `:hidden` (`on` / `off`)     | **Show hidden files**                 |
| `:newfolder` (`:mkdir`)      | **New folder** in the workspace root  |
| `:browse`                    | **Browse filesystem**                 |
| `:search` (`:find`, `WORDS`) | the search box, filled with the words |

The Files preview, for the file shown (from the tree too):

| Command                                       | Does                                                                |
| --------------------------------------------- | ------------------------------------------------------------------- |
| `:only` (`:o`, `:zen`)                        | Review only (`o`); `:zen` while the view is split                   |
| `:conversations` (`:threads`, `:conv`)        | the Comments panel (`T`)                                            |
| `:togglesource`                               | the source or the file rendered, in turn (the Source switch)        |
| `:tree`                                       | the file tree, focused                                              |
| `:tabnext`, `:tabprevious` (`:tabn`, `:tabp`) | the next or previous file tab                                       |
| `:unresolved` (`:openonly`)                   | only the unresolved threads, or all again (`gH`)                    |
| `:next`, `:previous` (`:prev`)                | the next or previous unresolved thread (`gn` / `gN`)                |
| `:comment`                                    | a comment on the cursor's block, or an answer to its thread (`c`)   |
| `:suggest` (`:sugg`)                          | a comment suggesting a change of the line, selection or block (`s`) |
| `:fold`                                       | folds or unfolds the cursor's thread (`za`)                         |
| `:N`                                          | the cursor on the block of line N                                   |
| `:source`, `:rendered` (`:preview`)           | the Source switch                                                   |
| `:scripts` (`on` / `off`)                     | **Scripts off** / **Scripts on**                                    |
| `:point`                                      | **Point**                                                           |
| `:review`                                     | **Review**: the file in its checkout's code review, at the line     |
| `:reviewed`                                   | **Reviewed**: ticks or unticks the file in its checkout's review    |
| `:reload` (`:refresh`, `:e`, `:edit`)         | the refresh button (`R`); `:refresh` here with the focus in it      |
| `:copy`                                       | **Copy**                                                            |
| `:url` (`ADDRESS`)                            | **URL**: its form, or that page opened                              |
| `:back`, `:forward`                           | Back and Forward (Alt+Left / Alt+Right, Cmd+[ / Cmd+] on a Mac)     |
| `:q` (`:quit`, `:close`)                      | outside the inspector: closes the preview                           |

Changes, its toolbar's and its diff's (a commit's diff in Commits has the
diff's too):

| Command                                | Does                                                           |
| -------------------------------------- | -------------------------------------------------------------- |
| `:scope working` / `branch` / `last`   | the scope switch (Working tree, Against the branch, Last step) |
| `:reload` (`:e`, `:edit`, `:refresh`)  | **Refresh**                                                    |
| `:base BRANCH` (`auto`)                | **Compare against**, scope branch only                         |
| `:next`, `:previous` (`:prev`)         | the next or previous change (the arrows)                       |
| `:find` (`:search`, `WORDS`)           | the find field, filled with the words                          |
| `:diff` (`:s`)                         | **Split** / **Unified**, whichever is not shown                |
| `:split`, `:unified`                   | **Split** / **Unified**                                        |
| `:wrap`                                | **Wrap**                                                       |
| `:conversations` (`:threads`, `:conv`) | the comments chip                                              |

Commits:

| Command                               | Does                                                           |
| ------------------------------------- | -------------------------------------------------------------- |
| `:reload` (`:e`, `:edit`, `:refresh`) | **Refresh commits**                                            |
| `:files`                              | hides or shows the commit list beside the commit (not compact) |
| `:commit N` / `WORDS`                 | the commit of row N, or whose subject or sha has the words     |
| `:more`                               | **Load more commits**                                          |
| `:preview`, `:diff`                   | **Preview at commit** for the file shown, **Back to diff**     |
| `:reviewcommit`                       | **Review this commit**, in Changes                             |

History:

| Command                               | Does                                        |
| ------------------------------------- | ------------------------------------------- |
| `:reload` (`:e`, `:edit`, `:refresh`) | **Refresh**                                 |
| `:search` (`:find`, `WORDS`)          | the search field, filled with the words     |
| `:chat`, `:timeline`                  | the **Chat view** switch                    |
| `:details`                            | **Session details**                         |
| `:transcript`, `:export`              | **Open transcript**, **Export raw session** |

Where the source view's own Vim keys take the threads' keys, the bar's
hints name these commands instead.

Back and Forward (the arrows at the start of the preview's bar, Alt+Left /
Alt+Right or Cmd+[ / Cmd+] on a Mac, `:back` / `:forward`) work as a
browser's, with the focus in the preview or in a page's frame (its script
hands the keys over): through the files a link in the preview opened and the
pages a page's or a site's frame went to (links, a script's pushState), each
shown again where it was scrolled. Each tab keeps its own history; the
arrows are disabled when there is nothing to go to.

A tab is shown again as it was left: back from Changes, Commits or History,
from another workspace, or after a page reload, the preview has the same
file at the same scroll (a page's frame too), with its cursor, its threads
folded or opened, the Comments panel, the Source switch and its Back /
Forward history. A page the frame had gone to that is not there any more
gives way to the tab's own file, and that place leaves the history; a link
to a page that is not there shows why, with a link back to the tab's file.

Scripts are one choice for every format (Markdown, HTML, SVG, sites): off by
default, always shown in the preview. **Scripts off** in the preview turns them
on for that file; **Always here** adds its folder or site to **Settings,
Instance, Sites we work on**. They always run in a sandbox with no access to
Roamgate; in Markdown only its SVG and raw HTML blocks are framed, the rest
stays commentable by source line. A listed folder's links that start with `/`
start at the site's root: the folder above it where they are found (below
your home folder), or the **Root** set beside the entry in Settings.

Comments written from the Files, Changes, Commits and History views are
threads of the review of what they are on: the view
draws each under what it is on and lists it in its Comments panel, the focus
stays where you wrote it, and the workspace's agent gets it as that review's
settings say (as you write, or held until Send), answering in the thread. A
click on a block, a list item or a table cell, or words selected in it, puts
the Files preview's cursor there. A comment whose lines are gone from the
file (outdated), or written on the whole file, is listed above it under its
count, saying the line it was on and its words: as tall as its comments up
to part of the view, scrolling on its own, the count kept in view. A
comment on terminal text is a thread of the chat of the agent in that pane,
held in [Workspace threads](#workspace-threads) until you send it with the
others (**Send**, **Pre-fill**, **Copy**).

### Agents messaging each other

Agent sessions talk to each other through the same client, across every
connection: `roamgate-review sessions` lists the sessions Roamgate manages
(name, workspace, connection, agent, mode, state, and an address such as
`desktop/w17:p1`), and `roamgate-review message ADDRESS -- TEXT` sends one a
message. A session in conversation mode gets it through Roamgate's queue; a
terminal Claude running Roamgate's Claude Code mod through the mod, as a
prompt once it is idle; another terminal session gets it typed in once it
is idle (never while it asks you something). The receiver is told it comes from another agent, not from you,
that it carries none of your authority and approves nothing, and how to
reply. Both chats show it: **From NAME** in the receiver's, **To NAME** in the
sender's. Only sessions Roamgate manages can send or be addressed, and a
rate limit stops two sessions answering each other in a loop.

## Reviews Inbox

**Menu > Reviews**, the command menu, `Option+M` (`Alt+M`) or, on a phone,
**More options > Reviews** opens the merge and pull requests waiting for
you, from every GitLab and GitHub host glab and gh are signed in to on the
Roamgate machine (or the hosts listed in its settings), in the
[Workspace Inspector](#workspace-inspector)'s **Reviews** tab; the same key
closes the inspector again. Its neighbour tab is the
[Work board](#work-board): a click on a tab, `[` / `]`, `gt` / `gT` or each
one's shortcut switches. It is the inspector's: docked beside the page,
expanded over it (the inspector's Expand, Zen too), full screen on a
phone; Esc with nothing else to leave closes the inspector. **To
review** lists the open requests where you are a
requested reviewer, an assignee or mentioned (a pending GitLab to-do, a
GitHub mention); **Mine** lists the requests you opened, open ones and those
merged or closed in the last few days (the closed-review setting);
**Suggested** lists those Claude picked from the projects
you follow, each with why. A row shows the state, the pipeline, what changed
since you last looked (new commits, new comments) and how many drafts you
have pending on the forge. On a phone it fills the screen. **All**, **To
review** and **Mine** above the list (`f`, `:all`, `:review`, `:mine`) show
everything or one side only; the choice is kept in the browser.
Merged and closed requests leave Pinned, To review, Mine's lanes,
Suggested and Local reviews (a merge request's review goes with it) for
**Merged / closed**, folded at the end (the board's last column), newest
first; `za` on a row with nothing of its own to fold (or a click on its
title) unfolds it, `state:merged` in the search too. A pinned one stays
pinned, back in Pinned if reopened. One whose move is yours (set by hand)
stays in its lane and counts; the others are left out of the counts.

**Mine is a status board of your own work**, in lanes saying who it is on
is: **Needs you**, **Waiting**, **Merging**, **Blocked**, **Not proposed
upstream yet** and **Stale**, each with its count; `za` (or a click on
its title) folds a lane, kept in the browser. Each row is one line
(reference, title, chips) and a second line saying the **next step**.
Before anything is set by hand, the lane and the next step come from what
the forge says: a failed pipeline, conflicts, changes requested, unresolved
threads, a needed rebase or a draft put it in Needs you ("Fix the failed
pipeline", "Answer 2 unresolved threads"); otherwise it waits for review
(or, approved, to be merged); no activity for 90 days (the `stale_days`
setting) makes it Stale. Claude then **infers** who it is on and the
next step from the request's threads (the last note of each, who wrote
it, resolved or not), its description and status, and your branches' local
state ("Answer bob on the locking question", "Waiting for bob to
re-review"): marked "inferred" on the row and shown beside what you set by
hand in its details, which always wins. It runs twice a day over what
moved (every 12 hours, the **Your own work** settings, which also name
its model: empty, Sonnet, or any model name), and at once for
one request when someone else answers, a pipeline fails, changes are
requested, it conflicts or it is merged or closed (at most every two hours
a request); your own pushes wait for the next run. `:infer` reads the
selected one again now. References in descriptions and notes (`!12`,
`group/project!12`, request URLs) and a request whose commits are all in
another make it wait for that one, even without the model. A request that waits for another of yours is
drawn under it, indented and joined by a thin tree line, with "after !12" on
it and "blocks N" on its parent, and counts in Blocked; `za` on the parent
folds them. `J`/`K` and drags move a request within its lane (or among the
requests under the same parent); a request changes lane when its whose-move
changes, not by a drag.

**Branches headed upstream** show before any request exists. A group of
the Workspaces tree marked **Headed upstream** (its menu; groups inside it
are too) says its workspaces hold work meant to go upstream; a workspace
there shows **Headed upstream (as GROUP)** in its menu and can say **Not
headed upstream**. A workspace in no such group is marked **Headed
upstream** by itself from its own menu (unchecked again the same way). A
checkout with no remote on one of your forge hosts is left out. Each such
workspace's branch
with commits beyond its target (the `upstream`, else `origin` remote's
default branch) is a row in **Not proposed upstream yet**: its commits,
how far behind it is, changed and unpushed files, and its next step
("Propose 3 commits upstream", "Commit or stash 2 changed files", "Rebase
on origin/main"). `b` (or `:unsent [TITLE]`, or **Will be a request** in its
details) says it will be a request, **not proposed yet**, titled after its
first commit unless you name it; when the request opens on that project
from that branch it takes the row's place in your order and what you set
on it. A branch whose request is open (same branch, or one holding all its
commits by patch id) shows no row: its request says "from BRANCH" and what
is not pushed. Enter and `w` go to its workspace. Branches are read from
the checkouts, at most once a minute; a request's head is fetched into the
clone (`refs/roamgate/mr/N`, never your own branches) only when it moved.

**Upstreaming efforts** follow a large branch commit by commit until all
of it is upstream. Declare one on a group or a workspace headed upstream
(its menu, **Declare an upstreaming effort…**, which from a workspace's
menu starts from that workspace's branch, or `:declare` in Reviews): the
source branch (resolved once to one exact ref of the clone, the local
branch first, refused when only several remote ones fit), its target (`origin/main` unless said), feeders (branches
landing into it) and a name; **Preview** first shows what it holds and the
other efforts or branches holding the same commits, with the proposed
layout (one effort and a feeder, stacked efforts, or shared commits put in
one part only). Its card at the top of Mine shows a bar by disposition and
"N of M upstream"; Enter or `i` opens it maximized, on the tab last shown
there. **Board** (`B`, the first) shows its work as the inbox's own
requests: a card per planned request in columns, side by side on a wide
screen, one list under the columns' titles on a phone. A plan without a
part is **Planned** ("proposed" or "accepted"), one whose part has no
request yet **Not proposed yet** (its branch's row when the inbox has
one), one whose request is open in that request's lane (**Needs you**,
**Waiting**, **Merging**, **Blocked**, **Stale**) drawn with the inbox's
card (number, title, pipeline, approvals, next step, merge-after, home
button), and merged ones in **Done**, folded until you open it. A part's
branch links to its request by name (a request opened from
`you:upstream/<name>` too) or by the patch ids of its commits, from the
requests the inbox already read. Each card says the plan's "after X", its
commits and its part's state (ported, conflict). The inbox's keys work on
it: `j`/`k` from card to card in a column (through every column on a
phone), `h`/`l` between columns, Enter the request's review in its home
(a part with no request: its workspace; a plan with no part: its place in
Plans), `o` on the forge, `e` its next step and who it is on, `w` its
workspace, `za` folds a column, and `c` comments on the card for the
leader. **Progress**
(counts, a burndown, a breakdown by directory, overlaps), **Ledger** (every
commit of `target..source`: `j`/`k`, `x` and `V` select, `/` filters with
words and `disposition:`, `dir:`, `file:`, `author:`, `:mark not-upstream
REASON`, `:supersede REF`, `:plan NAME`, `:unsort`, `u` undoes the last
bulk change, Enter shows the commit's versions across rewords and rebases)
and **Feeders** (their commits not on the source yet, their drift); `B`,
`P`, `L`, `F` switch tabs. A commit upstream under another patch id (reworded,
reworked) gets **proposed matches**: upstream commits since the merge base
touching the same files with a close subject, author and size, scored
locally, shown in its row ("like abc1234 (0.8)") and under the ledger;
`:confirm [N]` makes it upstream by hand pointing at that commit (and adds
it to the commit's versions), `:reject [N|all]` never proposes it again.
`d` takes you to the head workspace and shows the commit's diff in its
Changes, as Enter on a request opens its review in its home (the Reviews
pane hides); in a commit's versions (Enter), pick two and `d` compares
them there, tree to tree (as text in the pane when that workspace is not
open).
**Plans** (`R`) lists the planned requests, each the content of one future
request: the leader session proposes them, you **Accept**, `:split NEW`
(the selected commits out of their plan) or **Drop** them, and `:plan NAME` puts the selected commits in one
(a commit is in one planned request only, across efforts). An accepted
one's **Make its part** (`:part [NAME]`) makes a worktree workspace
through your worktree command, nested under the effort's head workspace
in the Workspaces tree (in the effort's group when it has no head), moves it onto its
base and cherry-picks its commits in order, then folds each `fixup!`,
`squash!` or `amend!` commit into its target (a plan's fixup rows say
where they fold; one whose target is not in the plan stays a commit and
is said). Its base is the part of the plan it depends on (the last one
in source order), or, for a plan made only of fixups of another plan's
commits, that plan's part (refused until that part exists); the target
otherwise. When a local `upstream/<plan name>` branch already holds the
plan's changes over the target, the part starts at its commit instead,
nothing picked, that branch left as it is. When that branch is a port of
the plan (its content differs) sitting on the part's base, the part
starts there too, never with the source's commits: the card says "from
`upstream/<plan name>` (ported: differs from the plan's commits)" and the
result lists the files only in the plan and only in the branch. A conflict stops there and
is reported, left for that worktree's session to resolve. Its branch is
then a request not proposed yet, until its request opens. A part whose
branch was moved by hand (onto a port or a squashed commit) gets
**Refresh part** (`part_create` with `refresh: true` for the leader): it
makes, picks and moves nothing, reads its worktree and the branch it is
on now, and rewrites only the part's record, with Undo: its base, the
`upstream/*` branch at its commit (or the one named by `from`), ported or
not, which fixups it still holds as commits and its stop; the card then
shows that. A worktree or branch gone is refused, saying so; `from` then
names an existing branch to attach the part to (its worktree, or a new
one at a free path, that branch not moved). **What changed**
(`W`, and "N changed" on the card) lists what moved since you last looked:
new unsorted commits, commits landed upstream or now in review, feeders
landed, parts merged, matches to confirm, and commits upstream anyway;
**Seen** (`:seen`) starts it again. A commit is upstream when its patch is in the target
(fetched into `refs/roamgate/upstream/...`, never your own remote-tracking
refs, only when it moved), in review when one of your open requests holds
it, in a part when a branch of the group holds it; what you mark by hand
(not for upstream, superseded, planned) follows the commit across rewording
and rebases. **Leader session** (`gl`) goes to the Claude session of its head
workspace, which leads the effort through the board's tools; with none, it
offers to start one there, and nothing starts it but you.
Comment anywhere in an effort's view, for its leader: select words, or
point at something (a click, `j`/`k`, the ledger's cursor) such as a card
of the Board, a plan card, a commit row of the ledger, a plan or What changed, a count of
Progress, a directory, a feeder or a heading of What changed, then `c` or
**Comment**; `C` comments on the tab. The thread sits under what it is on
(a ledger row shows how many are open on it, its threads under the ledger
when the cursor is on it) and keeps its place across refreshes and
rebases, a commit by its ledger key; one whose item is gone is listed with
the tab's own. It goes to the leader session as review comments do, with
the tab, the item and the words quoted, and the leader answers in the
thread. While no leader session runs, comments wait ("waiting for the
leader session", **Retry**) and go once one does. The heading counts the
open threads; `n`/`N` and `gn`/`gN` go from thread to thread (the open ones,
on any tab), and on a thread `r` resolves or reopens it, `R` replies, `dd`
deletes your lone comment and `za` folds it, as in Changes. `?` lists the
view's keys. **Delete effort…**
in its view (or `:delete`) takes an effort out, a duplicate declared by
mistake for one, after a confirmation naming it: its card, ledger marks,
plans and history leave Reviews and Undo brings them back; its parts'
branches and worktrees stay as they are, and so do the other efforts'
ledgers, even over the same commits.

**Export and import** what you authored in Reviews (the order, pins,
removals, what was set by hand, views, requests not proposed yet, groups
headed upstream, efforts and their ledgers) from the Reviews settings or
with `roamgate reviews export` / `import`: a stable JSON file without
secrets; an import shows what it would change before you apply it
([deployment](docs/DEPLOYMENT.md#export-and-import-of-the-reviews-state)).

**Set it by hand** when you know better: `e` (or **Set by hand** in its
details) edits who it is on (you, the reviewer's, external, or a
person's), the next step, the requests it waits for, labels, a link (a URL,
or a file opened in its workspace's Files preview with `gx`) and stale.
What you set wins and says "set by you" (or "set by Claude" when an agent
set it); once the request moves on (a push, a comment, a state change),
whose-move and the next step show dimmed as "changed since" until you look
again, while labels, links and dependencies never age. `E` clears it all.
The `:` line does the same in a word: `:note TEXT`, `:whose
me|reviewer|external|NAME`, `:after group/project!12`, `:label X`, `:unlabel
X`, `:link URL`, `:stale`, `:clear [FIELD]`. Each change offers Undo, and
is kept in Roamgate's settings (`mr_reviews.overrides`), so every device has
it. Any agent session reads and annotates the board too (`roamgate-review
reviews reviews_list` and `reviews_override`, with the order and pin tools);
what it changes shows on every page with Undo, naming the session ("Claude
in sequence-head set the next step on !12").

One of your own requests shows where it stands: its pipeline, who approved
it, who asked for changes (GitHub), its unresolved threads, conflicts, and
whether GitLab wants it rebased. What changed since
you last looked is marked on those chips and said in the row ("pipeline
failed, approved by bob, 2 new comments", "merged"): a pipeline that changed,
new approvals, conflicts, threads to resolve, a merge or close, new commits
and comments. It stays marked until you look: its details (`i`), its review,
`o` or its workspace. Your requests are never shown "new": only what happens
on them after they first show is. Every open one shows, however old.
They come from a light list per host and refresh, with the costly details read
only for those that changed since (or whose pipeline is still running), served
from the inbox's store at once and read again in the background as the inbox
is; a host that lacks some of the fields
is asked the basic ones (pipeline, conflicts, rebase).

A request's own workspaces, on every connection, are a click away: the
house button on its row (with their count when there are several), its
details' **Workspaces** (each with its connection and why), `w` (`2w`
for the second), or Enter, which goes to the first one and opens the
request's review only when it has none. A workspace is a request's when its checkout is on the
request's source branch, or tracks it, in a clone of the project (or of a
fork of it), when its name carries the request's number (`!12`, `#12`,
`mr-12`) or branch, or when it is the request's review workspace. The
target's branch never counts. With none, `w` says so and goes nowhere. These
are read from your workspaces and their checkouts, at most once a minute per
connection; never from the forge.

The list is in your order: drag a request by its grip, or select it and
use its up and down buttons (on a phone) or `J`/`K`, within its section.
**Scheduled merges and merge bots** show on your own requests. A label
that schedules the merge after a delay ("Merge after: 2 days",
"merge-after: 1 week", "merge after 3d") gives a chip "merge after 2 days,
mergeable Thu 14:00", counted from when the label was added (else the last
approval, else the last update; the chip's tooltip and the details say
which): the request waits on time in **Waiting**, then goes to Needs you
("Mergeable: the merge-after delay passed") the moment the time passes. A
request a merge bot is merging (Marge-bot, bors, Mergify, Kodiak, assigned
or as a reviewer), with a queue label, in GitHub's merge queue (with its
position) or with auto-merge set goes to **Merging** ("queued to merge by
marge-bot"). A failed attempt (the bot's note "I couldn't merge this
branch: CI failed!", the bot unassigning itself, a removal from the merge
queue) puts it in Needs you with the bot's reason as the next step. These
facts win over what Claude infers; what you set by hand still wins over
them. The patterns, bot names, failure notes and queue labels are settings
(**Scheduled merges and merge bots** in the Reviews settings, one per line,
the defaults shown when empty), with scopes for a host, a group
(`host/group/*`) or a project replacing the lists there ("Off here" turns
a detection off). Roamgate only reads: it never assigns a bot, sets
auto-merge or posts anything.

Your order is kept in Roamgate's settings (`mr_reviews.order` in
`settings.json`), so it is the same after a reload and on every device, and
it wins over the inbox's own sort in every section, Suggested included. A
change made on any device (a drag, `J`/`K`, or the reviews agent) shows on
all the others at once, without losing your selection, scroll or a drag in
progress; a new request comes first. The search
box (`/`) narrows the list to the requests whose title, project, author,
number (`!123`, `#45`), branches, labels or next step hold every word typed,
and reads GitLab-style tokens: `project:group/name` (or `group/*`),
`label:x` (the forge's labels and yours), `waiting:me|reviewer|external|NAME`,
`lane:needs-you|waiting|merging|blocked|not-sent|stale|done`
(`lane:your-move` still works),
`state:open|draft|merging|merged|closed`, `merge-after:yes|no|waiting|ready`,
`bot:NAME|any|queued|failed`, `waiting:time`, `stale:yes`, `draft:yes|no`, `author:NAME`,
`pipeline:failed|running|success`, `is:mine|review|pinned|suggested|unread`;
`-` before a token or word excludes it, and several values of one key match
any of them. Tab and the arrows complete keys, then values taken from the
list (projects, labels, people). `:save NAME` keeps the search as a **saved
view**: a chip after All, To review and Mine, on every device (Roamgate's
settings, `mr_reviews.views`, at most 20); `f` and `F` cycle all the chips,
`:view NAME` shows one and `:delview NAME` deletes it. Agent sessions create
and delete views too (`reviews_view`), and `reviews_list` takes the same
filter.

**Add** and **remove** requests from the view. `p` opens a one-line prompt
where the `:` command line opens (on a phone, the head's **+** button) that
takes the URL of any merge or pull request on one of your hosts, or
`group/project!12`: Enter adds it, Esc closes it. `:add URL` (or `:pin URL`)
does the same; a request's URL pasted in the search offers **Add this
request**, which Enter takes (or goes to the request when the list has it),
and pasting a URL anywhere else in the panel, or dropping a link on it,
adds it at once. It goes into a **Pinned**
section above For you, read from the forge, and stays there whether or not
a query lists it, with its state, pipeline and what changed like any row.
One the forge does not give (not found, no access, host down) shows why,
with a button to remove it. `P` (or the pin button of the selected row, its
details' **Pin**, `:pin`) pins any request of the list on top without a
call to the forge; `P` again (or `:unpin`) puts it back where a query lists
it, and the toast's Undo takes either back. Pinned requests keep your order and answer the
search. Removing a request (`dd` or `Delete`, `x` on a request that is not a
suggestion, or the row's button) unpins a pinned one; any other one is
hidden until something happens on it (a push, a comment, a state change),
and an **N hidden** chip (`H`) lists the hidden ones with Restore. `u` right
after takes the removal back (a toast offers it for a few seconds). `x` on
a suggestion stays "not interested". Pins and hidden requests are kept in
the settings (`mr_reviews.pinned`, `mr_reviews.hidden`), so every device
follows. The keys, as in Roamgate's other lists (`?` lists them, and so
does the shortcut cheat sheet):

| Key                      | Action                                                                                                                                |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- |
| `j`/`k`, Down/Up         | Next / previous request; a count repeats (`3j`)                                                                                       |
| `gg`/`G`, Home/End       | First / last (`2G`: the second)                                                                                                       |
| `zz` / `zt` / `zb`       | Show the selected request in the middle, at the top, at the bottom of the list                                                        |
| `Enter`, a click         | Its review in its home (the first); with none, in the project's review workspace                                                      |
| `i`                      | Its details                                                                                                                           |
| `c`                      | Its Claude session                                                                                                                    |
| `o`                      | Open it on GitLab or GitHub                                                                                                           |
| `w`                      | Go to its workspace (`2w`: the second), on its connection                                                                             |
| `P`                      | Pin it on top, or unpin it                                                                                                            |
| `e` / `E`                | Set by hand (who it is on, next step, waits for, labels, link) / clear it                                                             |
| `b`                      | A branch headed upstream will be a request (not proposed yet), or back                                                                |
| `za`                     | Fold the requests under it, or its lane                                                                                               |
| `gx`                     | Open its link (a URL, or a file in its workspace)                                                                                     |
| `gH`                     | Start a review with a home: its own workspace and a Claude told its job (`:home`)                                                     |
| `h`/`l`, Tab/Shift+Tab   | On a wide pane (columns): the column on the left / right                                                                              |
| `f` / `F`                | Next / previous of all, to review, mine and your saved views                                                                          |
| `:`                      | A command: `note`, `whose`, `after`, `label`, `unlabel`, `link`, `stale`, `clear`, `pin`, `unpin`, `all`, `review`, `mine`, `refresh` |
| `J`/`K`, Alt+Down/Alt+Up | Move it down / up in your order (`3J`)                                                                                                |
| `/`                      | Search; in the box Enter opens, Esc clears and goes back                                                                              |
| `p`                      | Add a request: a prompt to paste its URL in (Enter adds, Esc closes; `:add URL` too)                                                  |
| `dd` / `Delete`          | Remove it from the view (a pinned one is unpinned)                                                                                    |
| `u`                      | Undo the last change (a removal, a pin, what was set by hand, an agent's change)                                                      |
| `H`                      | The hidden requests, to restore                                                                                                       |
| `x` / `+`                | Not interested / more like this (a suggestion); `x` on another request removes it                                                     |
| `r`                      | Refresh                                                                                                                               |
| `a`                      | Ask the reviews agent                                                                                                                 |
| `?`                      | List the keys                                                                                                                         |
| `Esc`                    | Step back: the key list, the search, then hide the panel (maximized or not)                                                           |

**A request's home** is a workspace of its own: one on its branch, one named
after it ("!3326"), or one made for it. Enter, a click and **Review** open
its review in its home's Changes (the first; the others are in its details),
its head fetched there; only a request with no home opens in the project's
shared review workspace below. **Start a review with a home** (`gH`,
`:home`, the row's button on a request without one, or its details) makes
one: a worktree through your worktree path (your `worktree_command`, else
Herdr's) on the request's branch name at its head, named after the request
("!3326 rtpgccbwe: Fix..."), placed where the project's reviews go in the
Workspaces tree, with the review shown there and a Claude session started
in it and told its job: this workspace is the home of that review; review it
with Roamgate's review tools, read the forge discussions, draft comments as
your pending drafts (only you send them), never post to the forge, and keep
its notes there. The text is a setting (Reviews' settings, **Review homes**;
`{url}`, `{ref}`, `{title}`, `{author}`, `{target}`, `{source}`,
`{project}` take the request's) and shows in the button's tooltip. The board
remembers the home (`mr_reviews` state), so the request goes there from now
on; git only fetches from the forge.

**The search and the filter are kept**: reopening the panel, reloading the
page or restarting shows the search you left (`project:gstreamer/*`), on
your other devices too (`mr_reviews.panel`); Esc or clearing the box empties
it everywhere. A saved view whose search it is shows selected.

**On a wide pane** (maximized, or any width that fits two columns of 420 px)
the lanes show side by side as a board: each lane, and To review, Pinned and
Suggested, a column with its title and count that scrolls on its own;
requests waiting for another stay nested under it in its column; a folded
lane is a narrow column, an empty Suggested none. The board scrolls sideways
when there are more columns than fit, so the lanes keep their order on one
line. `j`/`k` stay in a column, `h`/`l` and Tab go across at the same
height, `zz` centers in its column; the add box, search and filters span the
top, the efforts' cards too. Narrow panes and phones keep the one list.

Opening a request gives each project one review worktree,
`<your clone>.worktrees/review`, shown as a **Reviews / project**
workspace, and opens the request's review there, GitLab merge requests and
GitHub pull requests alike, in that workspace's Changes. The worktree checks out the request's head,
detached, at once or only when you browse its files (`gf`, Open in Files;
a setting); nothing is built. If it has local changes you are asked: keep them as a WIP commit on
a `review/<number>` branch, or discard them; leaving it as it is changes
nothing. Your clone is found among your workspaces' checkouts by its
remote, on the default connection first (the review worktree and its
workspace go there), then on the others; with none, the inbox asks where it
is and remembers it (Reviews' settings list and forget those, and can forget a project's
review worktree: its next review makes a new one, the old one stays for
you to remove). While the
default connection is down, a project's first review waits for it. In the
Workspaces sidebar a review workspace has a pull request mark, and its
second line shows the request checked out (`!12846 pitch: ...`) rather
than a detached commit, whatever you named it. A new
review workspace goes into the Workspaces tree where the project's
setting says (a path such as `gst > reviews`, matched by name and made
when missing), else into a "Reviews" group under the clone's workspace,
else into a top-level "Reviews" group; one you moved is never moved again. Heads of the inbox's
requests are fetched in the background, so switching is just a checkout.
Each request keeps its own review, with its place and drafts. A request's
review state goes a few days (a setting) after it is merged or closed; the
worktree stays. The command menu finds a request by number or title.

Each review workspace has one Claude, and each request its own Claude
session. **Review with Claude** (a request's details) starts or resumes
the request's session there and asks it to review in Roamgate:
it reads the request and leaves its threads in the review, where you
answer them; its threads stay Roamgate notes, never forge comments. **Ask
Claude** (`c` in the list) takes you to the request's session. Claude
starts there in the mode the claude start setting says; in conversation
mode, switching request moves the pane's conversation to the other
session through conversation mode itself, never by exiting it. Opening
another request's review resumes that request's session, after the
checkout; a Claude in the middle of a turn is never stopped: you switch
when it is done, or leave it on its request. A Claude you started there
yourself is left alone. Nothing starts Claude or asks it to review but
your click.

In a request's review your comments are drafts on the forge: GitLab draft
notes, or comments of your pending GitHub review (its overall comment is
the pending review's body). Editing or deleting one there changes the
forge draft, and drafts written on the forge show up in the review. The
review's head shows **N drafts on GitLab** (or GitHub), a link to the
request: you submit your review there; Roamgate has no submit button and
never publishes anything. Claude's threads stay Roamgate notes until you
choose **Make it mine** on one: its text becomes your draft on the forge
(Claude's review comment is then yours, its discussion resolved).

**Suggested** is picked by Claude in the background, rarely and in
batches: among the followed projects' open requests that are not yours, it
picks the few you would want, from your own history (what you committed
to in your clones lately, your unmerged branches), the requests you
reviewed and with whom, your hints, and your feedback: `x` (not
interested) and `+` (more like this) are remembered and given to it as
precedent. It only filters; it never reviews or comments. Only requests
updated in the last 30 days (a setting) are considered, and a request is
ranked again only when its head or title changes. Turn it off in the
settings.

**Chat** (or `a` in the inbox) talks with the reviews agent: ask "anything
new on GES or the RTP stack?", "find MRs touching validate" or "why did you
suggest !12967?". It answers from your inbox, your suggestions and why each
was picked, your history in your clones, your hints and feedback, and
read-only searches on the forges, and shows what it looked at under **Work
performed**. Asked to, it suggests a request, records your x / +, changes
your hints, or opens a request's review; it never comments, drafts or
approves anything on a forge. It can also arrange your list: "put aisuneko's
MRs at the top" moves just those to the top of their section (Pinned, For
you and Suggested stay separate lists; pinning puts one above all), and
"sort the suggestions by score", "after !123" and add, remove or restore
requests work the same. A toast says what moved ("Claude moved 3 requests to
the top") with Undo (`u`), on every device that shows the panel. In the chat `i` (or Enter) goes to the message
box and Escape back to the inbox; questions sent while it answers wait their
turn; **New chat** starts over. With the voice companion, say "ask the
reviews agent..." (or just ask about requests to review): its answer is
told on the call and kept in its chat.

The inbox only reads: one GraphQL query per host every 5 minutes while it is
shown (15 otherwise), through the same per-host budget as the forge chips.
Its settings (gear) hold the hosts, the followed projects, when the review
worktree follows the selected request, how long a closed request's review
is kept, and hints for the suggestions.

### Local reviews

**Local reviews**, the first lane of the inspector's Reviews tab (atop the
list on a narrow inspector or a phone), lists Roamgate's own reviews of the workspace's
checkouts: branches, ranges, uncommitted work and merge requests reviewed
here, not a chat's or a rendered file's threads. Option+Shift+R
(Ctrl+Alt+Shift+R elsewhere) and Changes' `:reviews` open the Reviews tab
on them, the first one selected (the shortcut again closes it). They are
the workspace's (**Only** _workspace_ says so; removing it shows every workspace's),
and every workspace's from a project coordinator's workspace, as the Work
board does. The ones with news come first: new commits on the branch since
you last looked, discussions waiting for you; then the latest worked on. A
row says its comments, its agent at work, GitLab, and what its branch is
now: chips that fill in as each checkout answers (each is read on its own,
so a slow one holds back no other): **checkout removed**, **base gone** or
**head gone**, **branch not read in time** for a checkout that did not
answer within five seconds, and **on** _machine_**, offline** for a review
of a connection Roamgate does not reach now, never waited for. `j`/`k` and
`h`/`l` walk them with the requests, `Enter` shows one in its workspace's
Changes, `w` goes to its workspace, `dd` (or `x`, `Delete`) discards it and
`u` (or Undo) brings it back with its threads; `/` narrows them by title,
repository and range.

## Work board

**Menu > Work**, the command menu, `Option+W` (`Alt+W`) or, on a phone,
**More options > Work** (wearing the For you count) opens the
[Workspace Inspector](#workspace-inspector) on its **Work** tab: your work
items in columns by state, **For you** (waits on you), **Doing**,
**Verify** (built, to be confirmed in real use), **Open** (nobody on it)
and **Done** (folded until asked). Work and the
[Reviews inbox](#reviews-inbox) are the inspector's two board tabs, one
board: the inspector's place (docked, expanded, Zen, full screen on a
phone), its close and `:` commands (`:work`, `:reviews`), the tabs
switching (a click, `[` / `]`, `gt` / `gT`; the Work tab wears the For you
count), the same columns (side by side on a wide pane, each scrolling on
its own, the row scrolling sideways when more are shown than fit; one
list on a narrow pane or a phone), the same cards and keys (`j`/`k`,
`h`/`l`, `gg`/`G`, `za`, `/`, `?`, Esc). `Option+W` opens the inspector on
Work, closes it when it shows Work, and switches to Work from another tab;
`Option+M` does the same for Reviews; each workspace's inspector shows
the tab it was left on. Every workspace has a board, the same whichever of
its panes is focused: the project whose root holds the workspace's folder
(its checkout, or its main pane's directory) the most closely (`roamgate`
for a Roamgate worktree, `gst2` for the GStreamer 2.0 ones, `gstreamer`
for the other GStreamer checkouts, Meson subprojects inside its checkout
included), or the project whose coordinator runs in the workspace, the
workspace's name on the board. A workspace no project holds shows its own
board, named after it and empty until its first item: that item makes the
project, rooted at the workspace's folder, coordinated by the agent session
running in the workspace if one does. A workspace inside another
workspace's folder (`tasks/subtasks/Gim` inside `tasks`) makes a
subproject of the outer workspace's project. A board is the project's on
every machine: a workspace on another connection, or another checkout of
the same repository, shows the board of the project its repository (the
same `origin`, else the same first commit) or its name belongs to, and its
first item adds its folder to that project's roots. An agent adding an
item without naming a project adds it to its own workspace's board, on
whichever machine it runs (never to another project's by default); one
Roamgate cannot place is asked to name the project. A
project can be made of several (**subprojects**: `gst2` is part of
`gstreamer`): a parent's board shows its own items and its subprojects',
each card naming its subproject, and the project picker lists the
subprojects under their parent ("in gstreamer"), each counting its
subprojects' items. Every workspace of a project has a tag,
`ws:` and its name (`ws:gst2-video`, shown on a card as the workspace's
name with a workspace mark): an item added from the workspace, with the
board's **+** or by an agent working there, gets it besides the tags read
from its words. Opened from the project's coordinator's workspace, the
board shows the whole project; opened from any other of its workspaces, it
shows that workspace's items. The filter beside the project picker shows
the workspace name, or **This workspace** when the names match. Tap the
filter to see the whole project and **Only** to narrow it again. Each
workspace remembers its choice. On the Work tab, `Option+K` (`Alt+K`) switches boards: the
switcher lists the workspaces, each with its board's project and its open
and For you counts, and picking one opens that workspace on its Work tab
(elsewhere `Option+K` is the pane switcher). Select the project name beside
the counts to open the project picker. It lists **All projects** first (each card then
says its project), with their open and For you counts, for a parent
project's whole board or a project with no workspace open; typing searches
them fzf-style and Enter or a tap shows one. A project with a
coordinator also brings its coordinator's pane forward behind the board
(its server, workspace and tab), the board staying open on that project
(on a phone the board stays the screen); with no coordinator the board
alone shows, and when its pane is gone or its machine is not connected,
the board and a note saying which. The choice is remembered for the workspace it is shown in; a
page with no workspace in a project shows the last choice. The search box (`/`) takes words, an owner (`owner:desktop/w36:p2` keeps
that session's items, its subagents' too), and tags as
`#voice` or `tag:voice` (each one named, all of them): typing `#` offers
the scope's tags, most used first, narrowed as you type (Tab, the arrows
and Enter take one, Esc puts them away), and tapping a tag on a card puts
it in the search. The columns come right under the search. A phone's Back closes the item's
detail, then the view.

A phone's head keeps to one row: the views, the project, the counts alone
(For you, then open; the words in their tooltip), **Switch workspace**,
**+**, More and Close, an item's detail adding Back and its comments.
**Switch workspace**, on the board and in an item's detail, on a phone and
a desktop, opens the page's workspaces (a phone's list over the board, a
desktop's sidebar): the workspace picked shows its board, not an item it
was left on; on a phone the one shown (or Back) returns to the board. The
list's previous and next card are in a phone's More, with Share the
board, Read again and Keys. In an item's detail, a swipe left or right
shows the next or previous item of the list it was opened from (its
search, its folded columns left out), its position ("4 / 70") shown a
moment; a swipe started in a box or in something that scrolls sideways is
theirs.

On a wide pane, the handle in the gap on a column's right resizes it (the
arrows, Home and End too); the widths are kept for each project, and a
double-click on a handle gives the column back its share. The button in a
column's top right corner, or `zf`, shows that column alone at the
board's width: `h`/`l` move to the next column, the button again, `zf` or
Esc show every column.

Once a project exists, choose **Mirror to GitHub issues** in the board
header or under **More**. It mirrors the project's items to issues of one
private GitHub repository you set there (`owner/name`), so a few
collaborators can read and comment with
their GitHub accounts; it posts with your own `gh` account. It is off
until you turn it on, and only you change it there: agents cannot. Each
item is an issue (its title, description, ask and links, labels for its
state and tags, closed when done; a done item tagged `reference` is mirrored
too, as a closed issue), each question on a part of its
description a comment, marked resolved with its answer. A collaborator's
comment comes back as a thread on the item signed `github:<login>` (or an
answer in the thread it quotes), which reaches the item's owner as yours
do, and the owner's answer goes back, an agent's starting "(agent)".
Session addresses, local paths and screenshots stay out, and edits made on
GitHub are replaced: the board stays the source. Before every run and
every write the repository is checked to be private: when it is not, or
the check fails, the mirror stops, writes nothing, and a For you item asks
you. It runs a minute after the items change and every few minutes for
new comments; **Sync now** runs it at once, and the dialog shows the last
run and its error. A mirrored item's detail links its issue.

Hidden (the inspector closed, another tab, Esc, Alt+W, or stepping aside
for a session it opened while the inspector filled the window or the
phone's screen; docked beside the page, it stays) and shown again, the board is where it
was left in that workspace, through a reload of the page too: the search,
the selected card, the focused column, the item's detail or the new item
form, and where each list was scrolled. Opened on an item (a notification,
a link), it shows that item.

Each card is an item: its title (wrapping, the card as wide as its
column), tags, owner (the session working on it; a subagent of a session
shows as one, with its name and status, a spinner and its time while it
runs, a check once done, **!** when it failed, as its session reports it,
and a click opens its chat in that session), its links
(a review thread, an effort, a request, a commit, a branch, an RFC's
decision, a file such as the plan or doc it follows, shown by its name)
and when it moved. Items relate in two ways. A step (a rebase, a fix, a
landing) is **part of** its feature, and can be part of several: the
feature's card shows a progress bar ("2/5 done"), a **1 for you** chip when
a step waits on you, and the step's card says **↳ feature**, a tap opening
it. An item that **needs** another (it reuses its code, or can't land
before it) says **← needs A (doing)** with a **blocked** mark while A is not
done, a quiet ✓ once it is; the needed item's card says **→ 2 need this**.
Steps fold inside their feature's card (open them in place); a step in
another column than its feature shows there too, dimmed and naming its
feature, but at full strength in For you. **By feature** (a head button,
in More on a phone) switches to swimlanes: a row per feature with its
steps across the state columns and a last **Other** row; on a phone one
feature at a time, swiped sideways. **Show links** draws the needs as
dashed arrows between cards; hovering a card brings out its own. Both
choices are remembered. A For you or
Verify card says what you have to do right under its title, as a
highlighted line ("Choose: media to the car with the phone mic, or no
music on car links", "Dictate once after 10 idle minutes; text should
appear"); a decision offers its answers as small buttons, and a tap posts
that answer as your comment on the item, which reaches its owner. The
item's detail says it first too. The selected card
offers **Open the agent's work** over its corner, and every card not done
(For you, Doing, Verify, Open) offers **Done**: over its corner on hover,
and on a phone as a button at the end of its last line. Marked done from
the board, the item is said at the bottom of the list with **Undo** (`u`),
which puts it back in the state it left, its ask and answers kept. Drag a card
to another column to change its state (a mouse moves it at once; a finger
holds it a moment first, a swipe still scrolls the columns; the column
under the pointer lights up, the title follows it, Esc lets go); the keys
do the same (`s`). The live columns are in your order: drag a card up or
down its column (a line shows where it goes; dropped in another column,
it goes there at that place), or select it and press `K` / `J` to move it
up or down (`3K`: three places), `T` / `G` to send it to the top or the
bottom; **Move to top** is over a card's corner on hover, and in a
phone's More for the card selected or the item open. The order is kept
for everyone and every device, and agents set it only when you ask
(`work_update` `position`). Items never moved stay in their usual order
(the last changed first) after the ones you placed, and a new item comes
after them; Done keeps the order its items were done in. A feature's
steps have their own order, set the same way: dragged in its **Steps**
or in its row of the By feature view, where `K`, `J`, `T` and `G` move a
step among its feature's steps. A card
never grows in its column: opening it (`Enter`, `i`, a tap or a click)
shows the item's detail in the view, as a request's detail is shown, with
**Back** to return to the view it came from (Esc too): its title and state, its
**description** (the text it was added with, images at the detail's
width; an item's design doc is its description: with a heading it reads
as a document, its wrapped lines joined, its headings, tables and task
lists drawn, at a larger size on a phone, and you comment on its parts
right there, where the owner asks its open questions too), a state menu (`s`), tags (`t`), its owner with **Open the session** (`o`: the owner's pane) or, for a
subagent, what it was started for and **Open the subagent's chat** (its
chat in its session's pane, as the subagents' tree opens it; when the
session no longer lists it, the board and the chat say so), its project, its **Steps** (with **+ Add a step**, a new item part of
this one), **Needs** (**+ Needs…** picks another item) and **Needed by**,
each row with its state, ask and owner, Done and a button removing the
link, links (a commit, a branch or a landing opens its review in
Changes, in whichever of the project's repositories holds it, or says it
is in none of them; the copy button beside takes its sha or name; a
file, listed with its path, opens in Files, rendered for Markdown, HTML,
SVG and images, at its line when it names one),
The doc keeps no list of decisions: the owner asks each open question as
a comment on the part of the description it is about (the question, the
options, its recommendation), and a card with such questions open says
how many: **3 questions open**. Once you answer one, the owner writes the
decision into the doc where it applies (the day and your words) and
resolves the thread; every earlier version stays in the item's history.
**Done when** (how it becomes done by itself: its commit landing, or
every decision ticked; in Verify or For you, only the user's word) and
dates, **Done**
(`dd`) or
**Reopen**, **Delete**, then its thread: the comments, each with Reply,
and **Comment** (`c`; `r` replies to the last thread) in the review
comment editor (images pasted, dropped or added with its button are kept
with the comment), whose Send and Cancel are always in view. The
description and every comment are messages in parts, as a chat's: the
`+` beside a part (on a phone, the part or message tapped shows its +)
comments on that part, a thread of its own drawn under it quoting it,
with its own Reply, Resolve and Fold; **Reply** on a comment (at the right
of its author, shown as the pointer is over it; under the description,
which has no author row) answers the whole comment in a thread of its own,
drawn under the comment after the threads on its parts and headed "On this
message"; words selected in a comment offer **Comment**, quoting them. The
keys are the chat threads' (`j`/`k` through the parts and messages, `c` on
a part comments on it, on a message answers its thread, `R` on a comment
(or the description) answers the whole of it, `r` resolves, `za` folds,
`n`/`N` thread to thread, `gg`/`G`; off a stop, `c` is a new comment and
`r` an answer to the last thread). The threads go to the owner session, which answers in
them as it does a review's (a thread on a part reaches it with the words
quoted); a comment with no owner running waits and says so, sent once one
runs.

Press `a` or choose **New item** beside the search field. With a saved draft
the button reads **Continue draft**. On a phone or in an item, use **+**.
In the editor, describe the task in your own words and paste, drop or add
images. Images are stored with the thread when you add the item.
Cmd+Enter or **Add** adds it, open, in the board's project. Its title is
your text's first line and its tags are read from its words (the
project's tags it names, or a synonym of one, and the app's areas it
names: the phone, reviews, voice, the Files pane...) until the project's
coordinator sorts it: a clear short title, its tags set, its state, and
split into several items when your text holds several tasks (linked to
the first); its card says **being sorted** meanwhile. An item an agent
adds without tags gets them from its words the same way. `za`
folds a column; `?` lists the keys. An item entering For you notifies you
once; the notification, on the page, on your phone's Web Push or in the
Android app, opens the view on the item's detail.

**Add to Work** from an agent's chat: the conversation's header (the list
icon), a message's own buttons (beside Copy: the whole message quoted),
**Add to Work** beside **Comment** on words selected, and a part's menu,
open the board's add form for that session, its words quoted and the
message linked. A right-click on a part of a message (a long-press on a
phone, the menu key or `Shift+F10` on the part `j`/`k` are on) opens its
menu: **Comment**, **Add to Work** and **Copy**, for the words selected in
the message if any, else the part's (the arrows or `j`/`k`, Enter, Esc);
links and images keep the browser's own menu, and the part's `+` still
comments at once. The **message** link opens the session's chat on that
message. The item lands in
the project holding the session's workspace, owned by that session, which
sorts it as the coordinator sorts yours (a clear title, its tags, its
state). The header says how many live items the session owns ("3 items");
a tap opens the board on them, in every project.

An item you add without an owner (any state but For you) goes to the
project's **coordinator** session: it owns the item, and the item is
told to it as your comments are (the title, the description, the images),
so that it picks the work up; so is an item reopened with no owner, and a
comment on an item whose owner session is gone or cannot start again
because its folder was removed: the coordinator then owns the item, told
whose it was and why. Live items whose owner's folder was removed go to
the coordinator by themselves too. With no coordinator that runs, the
comments wait and the item says why, with no Retry. A For you item of yours
with no owner is a note for you alone. An agent sets a project's
coordinator with `work_project` (`coordinator: CONNECTION/PANE`), and its
parent project (`parent`), when you ask.

Every task an agent starts or delegates goes on the board as it starts, an item in Doing it owns (Roamgate's rules and skill say so first). Agents keep the board true with their `work_*` tools (`work_list`,
`work_add`, `work_update`, `work_done`, `work_reopen`, `work_adopt`,
`work_comment_edit`, `work_comment_delete`, `work_project`; the review
client's `roamgate-review work` does the same for a session without
them; `work_list {"workspace": "self"}` lists the items of their own
workspace, `work_list {"boards": true}` every live workspace with its board,
that board's open and For you counts and its coordinator, and an item they add gets their workspace's tag unless they
coordinate the project or pass `"workspace": false`): an item they take
says `doing` with them as owner (a session a
connection knows, else refused; a subagent's task id when one does the
work), a fix links its commit, and a `doing` or `open` item becomes
**done by itself** once that commit is on dogfood's deployed build (the
`roamgate` project) or on the project's branch (`gstreamer2/main` for
GStreamer 2.0); one the user must try says `verify` with what to try,
and stays there when its commit lands, its card showing **landed**, until
it is marked done (For you too); an item whose links are all
decisions is done once every one is ticked in the RFC or plan (`- [x]
**Dn**`, or its `### Dn` heading answered), committed or still in the
checkout's working tree (the item says uncommitted then). Importing the
same source twice changes the item and says so; a new title needs
`replace`. In a review's Comments panel,
**Work item** on a thread moves it to the board as an item: its comments
and id are kept, the review linked.

The voice companion, when it has its tools (`companion_mcp`), reads the
board on a call or in its conversation: what waits for you, with each
item's ask, and where an item stands with its comments; it knows how many
items are For you and to verify. It writes only what you ask, in your
name, once you say yes to its read-back: an item added from your words
(no title: the coordinator sorts it, its source `voice` and the time), a
comment that reaches the item's owner as one typed on the board does, an
answer to an item's ask (one of its answers), done, reopen, a new title,
tags or state.

## Diff Viewer

- Compare **Working tree**, **Against branch**, or **Last step** (the latest
  completed agent turn; not proof of which agent made the change).
  Branch comparisons detect the recorded repository default (including `master`
  and custom names), and let you choose a comparison branch per repository.
  **Automatic** takes the newer of the local default branch and its remote
  counterpart: `origin/main` when the local `main` is behind it, the local
  one when it is ahead (unless it is checked out), and when they diverged
  the one whose merge-base with the branch is newest. A remote HEAD naming
  a tool's metadata branch (Entire's `entire/checkpoints/v1`, notes) is
  passed over for `main` or `master`; a branch's review once based on one
  moves onto the default branch with its comments. **Against** and
  **Compare against** name the base chosen. Option+R and an agent's review
  use the same base; when it moves (a stale `main` caught up, say) the
  branch's review follows it with its comments. A comment under a branch
  picked in Compare against goes to that base's own review.
  Inspection uses local refs only and never fetches from a remote.
- Side-by-side or unified view, search, syntax highlighting, and image previews.
  Generated and very large files start collapsed.
- Stage, unstage, mark resolved, discard, or delete from file/folder menus.
  Destructive actions require confirmation and are rejected if the file changed.

## Preferences

Open **Menu** for **Work**, **Reviews** and **Search past sessions** under
**Workspace**, or **Activity** and **Usage** under **Insights**. Expand
**Help & updates** for the changelog, reload and updates. **Connection details**
shows the server version, protocol, address and socket.

In **Menu > Preferences**, search the sidebar or the category picker on narrow
screens. Search matches controls as well as categories. For example, search
for `idle` to find **Sessions** or `trusted folders` for **Permissions & trust**.
Filtering keeps the current page open. Save pending edits before switching
categories. Esc clears a sidebar search first. **Back to workspace**, Esc or
browser Back returns to your session. **Preferences > Speech** holds
dictation, read-aloud and the server's voices.

## Mobile and PWA

- Above a session, tap **Files**, **Changes**, **Commits**, **Work** or
  **Reviews** to open that view. The row hides in Zen mode, with the
  keyboard open and on short screens. The **More** menu groups views
  and tools in two columns.
- **Preferences > Layout** selects Automatic, Mobile, or Desktop
  (`?layout=mobile|desktop|auto` overrides it).
- Agent panes have a **Chat** button immediately to the right of **Direct**
  in the bottom bar. It opens Agent History for reading and replying in a
  conversation, without adding a row above the content. Chat is the default
  history view; a saved timeline preference is still respected.
- Mobile agent sessions initially open in Chat. Each agent pane keeps its
  own Chat or Terminal choice, remembered on this browser across switching
  sessions and reloading; a pane never switched opens in Chat.
  Shell panes open in Terminal.
- The bottom bar holds **Message…**, **Direct**, **Chat** (for agent panes), **Workspaces**, **Tabs** (with the workspace's
  tab count, red when another agent needs you) and **⋮**, a menu of views and tools: Chat, Terminal,
  Files, Changes, Commits, Threads, Ranger, and Workspaces.
  **Workspaces** sits beside **Tabs**, for switching workspaces in one tap;
  **Tabs** shows only while the workspace has more than one tab or pane
  (**New tab** is in **⋮**).
- The phone's workspace list opens on the recent ones, most recent first,
  as the switcher lists them, so the previous one is the second row; **All**
  shows the whole tree. It opens again on the list it showed last in that
  browser. Its search matches as the pane switcher's does
  (workspace, tab, directory or agent name, across connections): while it
  holds text, the matching workspaces replace the list.
- Mobile hides the top tab strip. Use **Tabs** in the bottom bar to switch,
  create, or close tabs. Tabs with multiple panes list their panes underneath;
  select a pane to open it directly, including across tabs. The current pane is
  highlighted, without a separate pane-switching toolbar above the terminal.
- Touch scrolls without opening the keyboard. Long-press selects text for
  **Copy**, **Add comment**, or link actions.
- Floating terminal shortcuts (a `2×8` grid plus side buttons) are customizable
  under **Preferences > Mobile terminal shortcuts** and can be
  dragged to either edge.
- **Message…** is the editable draft in the bottom bar, with IME,
  dictation, images, and multiline input. Tapping it raises the keyboard and
  reveals **Attachment**, **Keyboard shortcuts**, and **Commands**, in that
  order. Tools expand above the same field, without a separate Composer dock.
  **Insert** adds text without submitting it; **Send** submits it with the
  agent's submit key (Enter by default). The terminal button beside Message
  activates **Direct** (keys go straight to the terminal).
  File and image uploads in Direct paste their paths into the terminal without
  Enter; in Message they insert into the draft. If the original Direct target
  changes during an upload, its paths stay in that pane's draft with a warning.
  Several files (or a chat's images) upload three at a time, keep the order
  they were picked in, and show "Uploading 3/8" over a thin bar; a chat shows
  each image's thumbnail once it is up. A file that fails is named in the
  error and the others are kept. A chat message takes at most 20 images, said
  as soon as more are picked.
  Message is the agent chats' message box with Vim keys while **Vim keys**
  is on (on unless turned off): insert mode first, an
  **Esc** button for the phone keyboard's missing key, `:w` sends; Insert,
  Send, Direct, Commands, uploads and drops work as in the plain box.
  While editing a multiline draft (including visual wraps), Message expands
  and temporarily hides Direct, Chat, Tabs, and **⋮**. Leaving the field restores
  the single-line preview and navigation; tapping Message resumes editing.
  Drafts stay in the field when collapsed. Sends, scrolling, and shortcut
  actions leave a dismissed keyboard closed.
  Files and Workspaces keep only the bottom input/navigation row. Ranger Chat
  uses that input for Ranger. History and Tasks keep navigation
  without terminal input. Returning to Terminal restores the tools and
  shortcuts as left, without changing the draft/caret or reopening the keyboard.
  Ordinary Tabs and **⋮** popups keep the underlying page's input-tool visibility.
- The phone's Back gesture or button closes Tabs or **⋮**, then the visible input
  tools or a mobile view such as Workspaces, Files, Changes or Ranger, one per
  press, before leaving the page. Hidden input tools do not intercept a view's Back.
- **Agent terminals** beside Message appears only in ordinary shell terminals
  on mobile, not existing agent or pad terminals. Selecting an agent sends its
  launch command to the current terminal and presses Enter. Start from an empty
  shell prompt and Message draft. A failed send retains the command in Message.
  Use the pencil beside any agent to edit its command, including arguments or a custom
  executable, even when its default command is not detected on the server.
  Commands are saved in this browser per connection and agent; **Reset** restores
  the detected command. Agent status reporting uses its existing Herdr integration.
- **Agent submit keys**: **Preferences > Integrations** sets each agent's
  **Submit key** (Enter, Shift+Enter, Alt+Enter, Ctrl+Enter or
  Cmd/Super+Enter), the key composer and chat messages to it end with,
  kept in this browser. Shells and other agents keep Enter. A modified key
  only submits if the agent binds it (oh-my-pi: `super+enter` to
  `tui.input.submit`).
- The **Commands** button in the input toolbar offers slash commands for
  Claude Code, Codex, Pi, Kimi Code, Grok Build, Antigravity CLI, and maki.
- Install as a PWA for an app-style window; see
  [installation steps](README.md#install-as-a-pwa). **A PWA is not offline
  access**: Roamgate must stay reachable.
- **Agents test apps on your phone**: with **Let agents install and test
  apps** on in the Roamgate Android app's settings (off by default), an
  agent of this Roamgate installs an APK on the phone, starts it, takes
  screenshots and reads its logs (`phone_install`, `phone_launch`,
  `phone_screenshot`, `phone_logs`, or `roamgate phone`), on any network.
  Android asks to confirm a first install and once per test run to allow
  screen capture; each install is notified with the agent's name, and the
  app lists what it installed. A job for a phone that is away waits for
  it 30 minutes. See [phone jobs](docs/ARCHITECTURE.md#phone-jobs).
- **Preferences > Instance > Title suffix** names each server (for example
  `Roamgate - Home`); see [instance naming](docs/DEPLOYMENT.md#pwa-instance-names).

## History and backup

Everything you and your agents write in Roamgate is kept in a git
repository on your machine, as readable files: each Work item as a Markdown
file whose `git log` is its history (who changed what, when), review threads
with their comments and screenshots, settings without secrets, connections,
the Reviews' state, the companion's memories and the voice settings. It is
on by default and commits a few seconds after a change; secrets never go
in. **Preferences > History & backup** shows the last commit,
the size and anything kept out, moves it, or commits now; `roamgate history
status|commit` does the same from a terminal
([deployment](docs/DEPLOYMENT.md#local-history)).

## Session archive

`roamgate archive sync|search|cat|session|resume|health|status|rebuild-text`
keeps every Claude Code, Codex and Pi session from every machine in one
compressed, searchable archive, so the agents' own cleanup can run without
losing history. It works without the server. `search` greps the conversation
text (prompts, answers, tool calls) of every host and agent, including what
was said since the last hourly pass: words that must all appear in one message,
"phrases", OR and NOT, or a Perl regex (`--regex`); one line per session, the
sessions with the most matching messages first (`--recent`: newest first),
filtered by `--agent`, `--host`, `--project`, `--role`, `--since`, `--until`.
Tool output is searched only with `--tool-output`, which reads every archived
transcript and is slow. `cat <id>` prints a session byte-identical to the
original; `resume <id>` restores it on this machine where it does not exist
(never overwriting) and says what to run to continue it.

**Search past sessions** (command menu and the application menu) is the same
search in the UI: type, filter by machine, agent, project and date, tick
**Include tool output (slow)** when needed, and open a hit to read the
conversation around it, tool output included. Ranger and the voice companion
search the same way. See
[Session archive](docs/DEPLOYMENT.md#session-archive).

## Remote, Multi-Client, and Operations

- Save local and SSH connection profiles; each browser selects independently
  and reopens the connection it was last on, or the default if it is gone.
  Linux/macOS bridges can reach Unix or Windows SSH hosts. See
  [connection setup](docs/DEPLOYMENT.md#multiple-and-remote-herdr-connections).
- Give a macOS or Linux SSH host a node page of its own: a browser on that
  machine uses its local Roamgate, the home keeping the shared state.
  `roamgate setup node <host>`, or **Set up node page** in the connection
  form, installs and checks it; `roamgate update` keeps it on the home's
  version. See [node pages](docs/DEPLOYMENT.md#node-pages).
- Task notifications when an agent needs input or a review asks for you, and
  for finished agents when you turn that on, delivered by
  [Web Push](docs/DEPLOYMENT.md#web-push-notifications) even with the page
  closed. Delivery is best-effort.
- Scripts on the machine notify you too: `roamgate notify --title T [--body
  B] [--url URL] [--tag TAG]` sends an informational notification to the
  feed and your devices; a tap opens the link, a newer one with the same tag
  replaces it, 20 an hour at most. See
  [script notifications](docs/ARCHITECTURE.md#script-notifications).
- Select the inbox icon next to the Ranger compass on desktop or choose
  **More options > Task inbox** on mobile. The inbox shows up to 500 task
  events received in the last 24 hours across the bridge's Herdr connections,
  even when browser notifications are off. Each entry names its server.
  The Inbox badge counts unread events, and **Unread only** filters
  the list. Opening the original session or choosing **Mark as read** clears
  that event's unread status across browsers on the same Roamgate instance.
- **Preferences > Appearance** controls the app theme, accent color, and
  interface scale (80–150%). **Preferences > Terminal** controls the terminal
  font, text size, and color themes. Preferences sync across tabs in the same browser.
- A black background option turns the dark theme pure black with neutral
  greys, and the default dark terminal with it; with the default accent,
  highlights are grey too.
- A flat desktop style (**Preferences > Layout > Desktop style**) runs the
  sidebar, tab bar and panes edge to edge with 1px dividers, marks the active
  split pane with an accent line, and squares every corner except status
  dots and spinners. Phones keep the standard look.
- Run as a [user service](docs/DEPLOYMENT.md#run-as-a-user-service) with
  checksum-verified updates, and probe `/health` or `/healthz`.
- An open page reloads itself when the server serves another frontend build:
  checked when it reconnects or comes back to the foreground, every five
  minutes, and when voice chat fails. Message box drafts (attached images
  included) come back after it; a draft the browser could not save, its box
  shown or not, holds it until sent or cleared. It waits for uploads and
  submissions to finish,
  a pause in typing, and a pause in a voice call (the call goes on); an open
  dialog closes with it once the page has been left alone two minutes, and
  text typed elsewhere holds it until cleared. While it waits, a notice says
  why and offers to reload now.
- An opt-in [activity log](docs/activity.md) records which workspace had your
  attention on each device, agent states, idle time and recording gaps, never
  terminal contents. Turn it on in
  [settings](docs/DEPLOYMENT.md#activity-log).
- **Usage** (the command menu, the application menu, `Option+U` / `Alt+U`,
  or the header's usage chip, which shows the default account and its
  tightest window, such as "work 61% 7d", yellow from 80 % and red from
  95 %) shows each account as a card: its agent, plan and email, its
  sign-in (or that clauth manages it), how fresh its reading is, its
  windows as bars with their reset times, its place in the account chain,
  the Default badge or **Make default**; the chain's order, auto-switch,
  lines and the account it would move to next (**Edit the chain** opens
  the settings); the sessions that spent each account today or this week,
  by name and workspace, the most spent first, with their tokens, pinned
  ones marked and live ones one click away; and the chain's recent
  switches with the reading behind each. Its numbers come from the
  server's usage pushes, never polled by the page.
- **Activity** opens in the [Workspace Inspector](#workspace-inspector).
  Select it under **Views**, in either menu or with `Option+A` / `Alt+A`
  (also in Zen mode). Dock it alongside or below the terminal, or expand it.
  The timeline covers all workspaces and keeps its day and zoom when you
  switch inspector tabs. Your lane is coloured per workspace (Herdr's TUI focus hatched,
  only where no browser or phone had your attention), idle time hatched grey
  and disconnects in red, then a lane per workspace with its agents' working
  (green) and blocked (red) stretches. Hover or tap a band for the workspace,
  times, duration and source. Below, a table totals attended, working and
  blocked time per workspace; click a workspace to go to it. Step through days
  with the arrows or **Today**; today refreshes every minute. Drag across the
  hours to zoom to them, or zoom around the pointer with Ctrl/Cmd + wheel or a
  pinch; zoomed, drag the lanes (or scroll sideways) to pan, and the ticks go
  down to 5 minutes. **Work hours** fits your first to last attention, **Full
  day** shows it all, **Reset** goes back; the timeline and the Hours strip each
  keep their zoom while it is open, across Workspaces, Subjects and Hours. **Subjects**
  gathers the workspaces under their [subjects](docs/activity.md#subjects)
  (groups of the Workspaces tree, else folders under `activity.subject_roots`)
  and colours them per subject. With a
  [time-report provider](docs/time-report.md), the table's **Project** column
  says where each workspace's (or subject's) time goes, split between several projects if need be; click it to correct.
- **Hours** (the timeline's **Hours** tab, with a
  [time-report provider](docs/time-report.md); searching the command menu for
  "hours" opens it there) shows a day's time
  to report as one line per project and task type: the time to report
  (worked time rounded up to whole 15 minutes, as `h:mm`), whether it is
  pending, accepted or submitted, and the day's total; time still waiting for
  an answer is a line of its own. **Accept** on a line accepts its proposed
  blocks. A line opens (click, Enter, or `za`) on its blocks: questions
  answered in place (the model's guess first; every answer is recorded,
  **Remember** makes it stick), blocks to accept, edit, split, delete or
  explain. **Timeline** opens the provider's cleaned timeline with the blocks
  over it, and the gaps to claim. Publishing is one press: under the day, the
  entries that would be written show as soon as no question is open
  (previewed in the background, nothing written), and **Publish N entries to
  Olmo** sends them; with proposed blocks left it reads **Accept N blocks and
  publish** and accepts them first. Entries that would replace or delete ones
  already in the tracker are said on the bar, and the button then reads
  **Publish and replace**. If accepting proposals reveals a replacement or
  deletion, review it and press **Publish and replace** to confirm.
  If the entries changed since they were shown,
  nothing is sent and the bar says so. Success and failures show in place.
  The full view works on a phone.
  `roamgate activity` prints the same totals in a terminal
  ([command line](docs/activity.md#command-line)).
- [Command-line tools](docs/DEPLOYMENT.md#command-line-management) such as
  `roamgate doctor`, `url --qr`, `config`, `auth`, and `connections`.

**Normal runtime requires login, including on loopback, and login grants full
terminal/file access.** Read [Security](./SECURITY.md#trust-model) before
sharing access.

## Keyboard Shortcuts

On desktop, press `Cmd+Shift+K` (`Ctrl+Alt+Shift+K` on Windows/Linux) or choose
**Menu > Shortcut cheat sheet** for a filterable overview. Change a shortcut's
keys there ([Changing keys](#changing-keys)), or under
**Menu > Preferences > Keyboard shortcuts** (up to three per
action, with JSON import/export).

The cheat sheet and every view's own keys (`?`, or its **Keys** button, in
the Work board, Reviews, an effort, the background tasks sheet, the
inspector's views and the review in Changes; `:help WORD` there) open the
same shortcut help, the list of the command menu: its search has the focus
and filters by a key (one key lists the rows holding it) or by words; `Up`
and `Down` (or `Ctrl+N`/`Ctrl+P`) move, then `j`/`k` too, `/` goes back to
the search; `Enter`, a click or a tap runs the shortcut in the view, as if
its keys were typed there (a `:command` row runs the command); `Esc` closes
it. A row that cannot run on its own (a count, a key of a comment box, the
list itself) is listed, greyed.

### Changing keys

**Change keys** in the cheat sheet's head, or in a view's `?` list where it
has app shortcuts (the Files viewer; `:map` opens it so), turns the list's
rows into what you change: Enter or a click on a shortcut shows its keys
now and takes the next keys pressed. **Use these keys** gives them to it,
**Add as another** keeps the ones it has (up to three), **Reset** gives back
its default keys, **Unassign** leaves it none, and Esc or **Cancel** goes
back to the list. Keys the app needs for typing (a letter without Ctrl, Alt
or Cmd) are refused; keys another shortcut holds there say which, and
**Take it** gives them to this one only; keys a browser or system may keep
for itself say so. **Reset all** goes back to the automatic defaults (the
preset changed stays in Preferences). The first change makes a custom
preset from the one in use; like every preset it is kept on the server.
Vim keys (`gd`, `K`, `gg`...) follow Vim: listed, not changed. On a phone
the list shows the keys without changing them.

### Files viewer shortcuts

The Files viewer's own keys answer while it has the focus (its file, its
tabs, its tree, not while typing in a comment or a field). Each runs one of
its `:` commands, so the key, the prompt and the `?` list do the same
thing; its header's buttons name their keys in their tooltips, and its
keyboard button (or `?`, `:help`) shows them all, then its Vim keys.

| Action                                         | macOS                                                                  | Windows / Linux                               | Command                    |
| ---------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------- | -------------------------- |
| Go to the definition                           | `F12`                                                                  | `F12`                                         | `:def`                     |
| The definition on the split's other side       | `Option+F12`                                                           | `Alt+F12`                                     | `:vdef`                    |
| The references                                 | `Shift+F12`                                                            | `Shift+F12`                                   | `:refs`                    |
| The type and docs at the cursor                | `Option+H`                                                             | `Alt+H`                                       | `:hover`                   |
| The project's symbols                          | `Option+Shift+S`                                                       | `Alt+Shift+S`                                 | `:symbol`                  |
| Back / Forward                                 | `Ctrl+O` / `Ctrl+I`, `Cmd+[` / `Cmd+]`, `Option+Left` / `Option+Right` | `Ctrl+O` / `Ctrl+I`, `Alt+Left` / `Alt+Right` | `:back`, `:forward`        |
| Find a file (the tree's search)                | `Option+P`                                                             | `Alt+P`                                       | `:search`                  |
| Find a file by fuzzy name                      | `Cmd+P`, Leader `e`                                                    | `Ctrl+P`, Leader `e`                          | `:findfile` (`:ff`)        |
| Switch among the open files                    | `Option+B`, Leader `b`                                                 | `Alt+B`, Leader `b`                           | `:buffers` (`:ls`)         |
| Focus the file tree                            | `Option+Shift+E`                                                       | `Alt+Shift+E`                                 | `:tree`                    |
| Previous / next file tab                       | `Ctrl+Option+[` / `]`                                                  | `Ctrl+Alt+[` / `]`                            | `:tabprevious`, `:tabnext` |
| Close the file's tab (split: the focused side) | `Option+Shift+W`                                                       | `Alt+Shift+W`                                 | `:q`                       |
| Source or rendered                             | `Option+Shift+P`                                                       | `Alt+Shift+P`                                 | `:togglesource`            |
| The file in its code review                    | `Option+Shift+V`                                                       | `Alt+Shift+V`                                 | `:review`                  |
| The file reviewed, or not                      | `Option+V`                                                             | `Alt+V`                                       | `:reviewed`                |
| Split the view / one side again                | `Option+Cmd+\`                                                         | `Ctrl+Alt+\`                                  | `:vsplit`                  |
| Focus the other side                           | `Ctrl+\`                                                               | `Alt+\`                                       | `:wincmd`                  |

The leader key, Space unless changed in Preferences > Keyboard shortcuts
(Space, `,`, `\` or `;`), starts Vim-style sequences in the file shown, not
in the tree (Space selects there): Leader `e` opens the fuzzy finder over
every file of the checkout (tracked, then untracked but not ignored), the
open and recent files first; Leader `b` lists the open files only. Typing
narrows the list as fzf does, the name weighing above its folders; Up /
Down, `Ctrl+N` / `Ctrl+P` or `Ctrl+J` / `Ctrl+K` move; Enter opens the file
here, `Ctrl+V` beside it and `Ctrl+S` under it (the view split); Esc
closes, the focus back where it was.

App shortcuts also work from a message box (an agent chat's composer or its
Vim box, a terminal's composer, a review comment) whenever the key edits no
text there: `Cmd+K`, `Option+A` or `Option+O` do, typing, moving, deleting,
copying and undoing keys stay the box's.

Presets live on the Roamgate server, so every browser you open shares them and
a change reaches the others at once; each browser keeps a copy so bindings work
before the connection is up. A preset records the platform it was written for
and is skipped, with a note, on a browser that does not match.

| Action                                                                | macOS / iOS               | Windows / Linux / Android               |
| --------------------------------------------------------------------- | ------------------------- | --------------------------------------- |
| Command menu                                                          | `Cmd+K`                   | `Ctrl+Alt+K`                            |
| Shortcut cheat sheet (desktop)                                        | `Cmd+Shift+K`             | `Ctrl+Alt+Shift+K`                      |
| Sidebar                                                               | `Cmd+B`                   | `Ctrl+Alt+B`                            |
| Workspace Inspector                                                   | `Cmd+Shift+B`             | `Ctrl+Alt+Shift+B`                      |
| Expand / restore Inspector (desktop)                                  | `Cmd+Option+Enter`        | `Ctrl+Alt+Shift+Enter`                  |
| Workspace threads                                                     | `Cmd+Option+A`            | `Ctrl+Alt+A`                            |
| Ranger                                                                | `Cmd+Option+Shift+A`      | `Ctrl+Alt+Shift+A`                      |
| Call the voice companion                                              | `Cmd+Option+V`            | `Ctrl+Alt+V`                            |
| Ask the companion in writing, without a call                          | `Cmd+Option+Shift+V`      | `Ctrl+Alt+Shift+V`                      |
| Activity timeline                                                     | `Option+A`                | `Alt+A`                                 |
| Usage (accounts)                                                      | `Option+U`                | `Alt+U`                                 |
| Reviews inbox                                                         | `Option+M`                | `Alt+M`                                 |
| Work board                                                            | `Option+W`                | `Alt+W`                                 |
| Zen mode (desktop)                                                    | `Cmd+Shift+Z`             | `Ctrl+Alt+Z`                            |
| Recent pane switcher                                                  | `Ctrl+Tab`                | `Ctrl+Alt+J`                            |
| Search panes                                                          | `Alt+K`                   | `Alt+K`                                 |
| Show / hide the Space's overlay tab                                   | `Option+O`                | `Alt+O`                                 |
| Maximise / restore the overlay tab                                    | `Option+Shift+O`          | `Alt+Shift+O`                           |
| Focus terminal input (desktop)                                        | ``Ctrl+` ``               | ``Ctrl+` ``                             |
| Create / close tab or pane                                            | `Cmd+T` / `Cmd+W`         | `Ctrl+Alt+T` / `Ctrl+Alt+W`             |
| Previous / next tab                                                   | `Cmd+Option+Left/Right`   | `Alt+Shift+Left/Right`                  |
| Focus neighboring pane                                                | `Cmd+Ctrl+Arrow`          | `Ctrl+Shift+Arrow`                      |
| Move pane (swap with neighbor)                                        | `Cmd+Ctrl+Shift+Arrow`    | `Ctrl+Alt+Shift+Arrow`                  |
| Split right / down                                                    | `Cmd+D` / `Cmd+Shift+D`   | `Ctrl+Alt+D` / `Ctrl+Alt+Shift+D`       |
| Zoom / restore pane                                                   | `Cmd+Shift+Enter`         | `Ctrl+Alt+Enter`                        |
| Claude pane's background tasks                                        | `Cmd+Ctrl+T`              | `Ctrl+Alt+Shift+M`                      |
| Previous / next subagent of the focused chat (stops at the ends)      | `Option+[` / `Option+]`   | `Alt+[` / `Alt+]`                       |
| Back from a subagent to its session                                   | `Option+Shift+[`          | `Alt+Shift+[`                           |
| Open / close the chat's subagents tree                                | `Option+S`                | `Alt+S`                                 |
| Move what a conversation's turn runs to the background (chat)         | `Ctrl+B`                  | `Ctrl+B`                                |
| Suspend a conversation to its shell (chat; `fg` resumes it)           | `Ctrl+Z`                  | `Ctrl+Z` (box empty or Vim normal mode) |
| Numbered tab                                                          | `Ctrl+1…9`                | `Ctrl+Alt+1…9`                          |
| Numbered command menu action                                          | `Option+1…9`              | `Alt+1…9`                               |
| Workspaces                                                            | `Ctrl+Shift+W`            | `Ctrl+Alt+O`                            |
| File Explorer (Files panel)                                           | `Option+F`, `Cmd+Shift+E` | `Alt+F`, `Ctrl+Alt+E`                   |
| Split the Files view / one side again                                 | `Option+Cmd+\`            | `Ctrl+Alt+\`                            |
| Focus the Files view's other side                                     | `Ctrl+\`                  | `Alt+\`                                 |
| Diff Viewer                                                           | `Ctrl+Shift+G`            | `Ctrl+Alt+G`                            |
| Review of this branch (open / close)                                  | `Option+R`                | `Ctrl+Alt+R`                            |
| Local reviews (the Reviews tab)                                       | `Option+Shift+R`          | `Ctrl+Alt+Shift+R`                      |
| Agent history                                                         | `Cmd+Shift+H`             | `Ctrl+Alt+H`                            |
| Search raw preview / diff                                             | `Cmd+F`                   | `Ctrl+F`                                |
| Send composer / add review comment / pre-fill agent (focused surface) | `Cmd+Enter`               | `Ctrl+Enter`                            |
| Copy the comments to send (in Threads)                                | `Cmd+Shift+C`             | `Ctrl+Shift+C`                          |
| Copy terminal selection                                               | `Cmd+C`                   | `Ctrl+Shift+C` / `Ctrl+Insert`          |
| Terminal paste                                                        | `Cmd+V`                   | `Ctrl+V` (also `Ctrl+Shift+V` on Linux) |
| Open terminal links / file paths                                      | `Cmd+Click`               | `Ctrl+Click`                            |

On Linux/Android, new tab is `Ctrl+Alt+Shift+T`, split right is
`Ctrl+Alt+Shift+D`, and split down is `Ctrl+Alt+Shift+S`, avoiding
desktop-reserved keys. Browsers and OSes may intercept some shortcuts; rebind
them or use the menus. Plain `Ctrl+C` always goes to the terminal.
