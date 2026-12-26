# Roamgate

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./site/assets/roamgate-lockup-on-charcoal.png" />
    <img src="./site/assets/roamgate-lockup-charcoal.png" alt="Roamgate logo" width="400" />
  </picture>
</p>

Roamgate is a **browser and PWA workspace** for coding agents. Open a
project, chat with an agent, approve tools, read files and review diffs.
Roamgate runs the agent directly, so you can close the browser and pick up
on your phone. [Herdr](https://herdr.dev) is optional for terminal workspaces.

The release ships one native `roamgate` executable with the web app and
Ranger's model clients built in. Linux/macOS hosts it reaches over SSH need
`python3` (standard library only) for agent features
([what an SSH host needs](docs/DEPLOYMENT.md#multiple-and-remote-herdr-connections)).

## Get started

Install on Linux or macOS:

```bash
curl -fsSL https://github.com/powerfooI/roamgate/releases/latest/download/install-roamgate.sh | sh
```

On Windows, in PowerShell:

```powershell
irm https://github.com/powerfooI/roamgate/releases/latest/download/install-roamgate.ps1 | iex
```

Then run `roamgate` and keep it running. In another terminal, `roamgate url`
prints the login link (`http://localhost:8787/?token=...`): open it, and the
token in it logs you in. `roamgate url --qr` shows a QR code for your phone,
and `roamgate doctor` diagnoses problems. Choose **New workspace**, select a
trusted directory and an [installed agent](./docs/DEPLOYMENT.md#local-chat-agents),
then choose **Create workspace** and send a message in the first chat tab.
Choose **Herdr** in the sidebar for terminal workspaces.
[Deployment](./docs/DEPLOYMENT.md#install-a-release) covers pinned versions,
mirrors, services, and updates.

Or let your coding agent (Claude Code, Codex, AGY, Pi...) do it: paste this
line into it, and it runs the official installer, starts Roamgate and gives
you the login link, asking before sudo, a service or listening beyond
localhost.

```text
Install Roamgate on this machine by following https://roamgate.dev/install-agent.md
```

## Step away. Stay in flow.

Start on any computer, then continue in the same workspace from your phone:
your sessions keep running in between.

[![Continue the same workspace from computer to phone with Roamgate][handoff-demo]][handoff-demo]

## Screenshots

### Desktop

A real Northstar demo workspace with code changes and passing tests.

<!-- markdownlint-disable MD033 -->

<table width="100%">
  <thead>
    <tr>
      <th width="33.33%" align="center">Changes</th>
      <th width="33.33%" align="center">File explorer</th>
      <th width="33.33%" align="center">Threads</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-changes.png"><img src="./docs/images/roamgate-desktop-changes.png" alt="Northstar's code changes with the agent's thread on a changed line" width="100%" /></a>
      </td>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-files.png"><img src="./docs/images/roamgate-desktop-files.png" alt="A rendered Northstar page in Files, with a comment on a sentence and the agent's answer" width="100%" /></a>
      </td>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-threads.png"><img src="./docs/images/roamgate-desktop-threads.png" alt="The Threads panel listing comments on code and on a rendered page, each answered by the agent" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

### Mobile

<table width="100%">
  <thead>
    <tr>
      <th width="33.33%" align="center">Code changes</th>
      <th width="33.33%" align="center">Terminal and tests</th>
      <th width="33.33%" align="center">HTML preview</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-changes.png"><img src="./docs/images/roamgate-mobile-changes.png" alt="Northstar status-filter code diff in Roamgate on mobile" width="100%" /></a>
      </td>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-terminal.png"><img src="./docs/images/roamgate-mobile-terminal.png" alt="Northstar passing tests with Roamgate's mobile Composer and terminal shortcuts" width="100%" /></a>
      </td>
      <td width="33.33%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-files.png"><img src="./docs/images/roamgate-mobile-files.png" alt="Northstar task board in Roamgate's mobile static HTML preview" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

### Work board and reviews

Agents track their work on one board and discuss their changes with you, line
by line, in Roamgate's reviews.

<table width="100%">
  <thead>
    <tr>
      <th width="40%" align="center">Work board</th>
      <th width="40%" align="center">Design doc with a question</th>
      <th width="20%" align="center">Work on a phone</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="40%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-work.png"><img src="./docs/images/roamgate-desktop-work.png" alt="The Work board for the Northstar demo project" width="100%" /></a>
      </td>
      <td width="40%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-work-item.png"><img src="./docs/images/roamgate-desktop-work-item.png" alt="A work item's design doc with the agent's open question on one paragraph" width="100%" /></a>
      </td>
      <td width="20%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-work.png"><img src="./docs/images/roamgate-mobile-work.png" alt="The Work board on a phone" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

<table width="100%">
  <thead>
    <tr>
      <th width="50%" align="center">Branch review with the agent</th>
      <th width="50%" align="center">Comments on a rendered file</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="50%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-review.png"><img src="./docs/images/roamgate-desktop-review.png" alt="A review of the Northstar status-filter branch with the agent's question on a line" width="100%" /></a>
      </td>
      <td width="50%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-rendered-comments.png"><img src="./docs/images/roamgate-desktop-rendered-comments.png" alt="Northstar's README rendered in the Files preview with a comment thread" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

### Agents as conversations

Drive a Claude Code or Antigravity CLI session as a chat, switch it from one
agent to the other without losing the context, and answer its permissions
and questions as cards.

<table width="100%">
  <thead>
    <tr>
      <th width="75%" align="center">Desktop</th>
      <th width="25%" align="center">Mobile</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="75%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-agent-chat.png"><img src="./docs/images/roamgate-desktop-agent-chat.png" alt="An AGY conversation continued from Claude, waiting on a permission to run bun test" width="100%" /></a>
      </td>
      <td width="25%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-agent-chat.png"><img src="./docs/images/roamgate-mobile-agent-chat.png" alt="The same AGY conversation on a phone, with its Allow, Always, and Deny buttons" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

### Ranger

An experimental workspace management assistant for desktop and mobile.
Inspect workspace context, manage supported operations, and schedule background
checks. It works while Roamgate runs.

<table width="100%">
  <thead>
    <tr>
      <th width="75%" align="center">Desktop</th>
      <th width="25%" align="center">Mobile</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td width="75%" align="center" valign="top">
        <a href="./docs/images/roamgate-desktop-ranger.png"><img src="./docs/images/roamgate-desktop-ranger.png" alt="Roamgate's Ranger workspace assistant on desktop" width="100%" /></a>
      </td>
      <td width="25%" align="center" valign="top">
        <a href="./docs/images/roamgate-mobile-ranger.png"><img src="./docs/images/roamgate-mobile-ranger.png" alt="Roamgate's Ranger workspace assistant on mobile" width="100%" /></a>
      </td>
    </tr>
  </tbody>
</table>

<!-- markdownlint-enable MD033 -->

Click any screenshot to open the full-resolution image.

[handoff-demo]: ./docs/images/roamgate-handoff.gif

> **Moving from Herdr Studio / herdr-gui?** Follow the
> [migration guide](./docs/DEPLOYMENT.md#transition-from-herdr-studio--herdr-gui);
> automatic upgrades are not supported.

## Install as a PWA

**Recommended for daily use:** a separate app window without browser tabs or
the address bar. Log in to Roamgate, then install:

- **iPhone/iPad Safari:** Share -> Add to Home Screen.
- **macOS Safari 17+:** File -> Add to Dock.
- **Chrome/Edge:** browser menu -> Install app.

**A PWA is not offline access:** Roamgate must stay running and reachable.

## Documentation

- [Website](https://roamgate.dev/) and
  [hands-on tutorial](https://roamgate.dev/tutorial/)
  ([Markdown](./docs/TUTORIAL.md)): local work, mobile, and private remote access.
- [Features and shortcuts](./FEATURES.md)
- [Deployment](./docs/DEPLOYMENT.md): installation, configuration, services, builds.
- [Architecture](./docs/ARCHITECTURE.md): system contracts.
- [Security](./SECURITY.md) and [contributing](./CONTRIBUTING.md).

## Development

Use Bun 1.5.0 or newer, a stable Rust toolchain and a running Herdr server:

```bash
bun install --frozen-lockfile
bun run build:web
# Run in separate terminals:
bun run dev:server   # the Rust server, cargo run -p roamgate
bun run dev:web
```

Open <http://localhost:5173>. See [CONTRIBUTING.md](./CONTRIBUTING.md) for checks
and pull requests.

## Security

Roamgate controls terminals and real files. Normal runtime requires login, even
on loopback; only the loopback development server (`bun run dev:server`) skips
it. Keep the default loopback binding and read [SECURITY.md](./SECURITY.md)
before giving another device access.

## License

Code: [MIT](./LICENSE). Bundled fonts and brand assets retain their original
terms; see [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md).
