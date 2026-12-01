# Install Roamgate: steps for a coding agent

You are a coding agent asked to install Roamgate on the machine you run on.
Roamgate is a browser workspace for the user's coding agents and terminals:
one `roamgate` binary that serves a web page for them. Its installer also sets
up [Herdr](https://herdr.dev), the terminal server underneath. Follow
these steps in order and report what you did at each one.

## Rules

- Run only the commands given here. Never copy an installer's contents into
  the shell, change them, or download Roamgate from anywhere else: the
  official installer checks the release's checksum.
- Ask the user first, and wait for their answer, before anything that needs
  `sudo` or an administrator, installs a background service (Roamgate's or
  Herdr's), or makes Roamgate listen beyond localhost. Roamgate's default,
  `127.0.0.1`, needs no question.
- Never print, log or share the login token anywhere but in your answer to
  the user.
- If a step fails, stop, show the user the error, and suggest
  `roamgate doctor`, which says what is wrong and how to fix it.

## 1. Detect the system

Find the operating system and the architecture (`uname -s` and `uname -m`;
on Windows, `$env:PROCESSOR_ARCHITECTURE` in PowerShell). Releases exist for
Linux (x86-64, ARM64, and x86-64 musl), macOS (Intel and Apple Silicon) and
Windows (x86-64 and ARM64). On anything else, stop and tell the user.

## 2. Check what is there

- `roamgate --version`: if it is installed already, skip to step 4 and say
  so; `roamgate update` updates it in place, after asking the user.
- `git --version`: Roamgate's review, Changes and worktree features need git.
  If it is missing, tell the user; installing it usually needs `sudo` or an
  administrator, so ask first.
- Ask the user whether the installer may also set up Herdr, the terminal
  server Roamgate runs on, as a background user service (it does by
  default). If they decline, add `ROAMGATE_SKIP_HERDR=1` in step 3: on the
  `sh` side of the pipe (`curl ... | ROAMGATE_SKIP_HERDR=1 sh`), or run
  `$env:ROAMGATE_SKIP_HERDR = '1'` first in PowerShell.

## 3. Install Roamgate

On Linux or macOS, run exactly:

```bash
{unix}
```

On Windows, in PowerShell, run exactly:

```powershell
{windows}
```

The installer needs no `sudo`: it writes `roamgate` (and its `roamgate-pi`
helper) to `~/.local/bin` (`%LOCALAPPDATA%\Programs\roamgate` on Windows). If it says that
directory is not on PATH, use the full path it printed for the next steps,
and tell the user how to add it to PATH.

Then, unless skipped, it sets up Herdr: when no `herdr` is found it downloads
the Herdr release this Roamgate supports, checks its pinned checksum, and runs
`herdr server` as a user service, or in the background where no user service
can run it. If that part fails, Roamgate stays installed and the installer
says what to run.

## 4. Check the install

Run `roamgate --version` and report the version.

## 5. Check that Herdr runs

Run:

```bash
roamgate herdr status
```

If it says Herdr is not running (the user skipped it, or the installer said
the setup failed), ask the user before running `roamgate herdr setup`, which
does the same setup as the installer. If they decline, point them to
https://herdr.dev to install Herdr and start it themselves, then go on.

## 6. Start Roamgate

`{start}` runs the server in the foreground and must keep running. Start it
so that it outlives your command, for example in another terminal or Herdr
pane, or in the background with its output in a log file
(`nohup roamgate > ~/roamgate.log 2>&1 &` on Linux or macOS,
`Start-Process roamgate -WindowStyle Hidden` on Windows). It listens on
`127.0.0.1:8787`.

Do not install it as a service (`roamgate service install`) unless the user
asks: a service listens on all interfaces (`0.0.0.0:8787`), so ask first.

## 7. Give the user the login link

Run:

```bash
{url}
```

It prints the login link, `http://localhost:8787/?token=...`. Give it to the
user: opening it in a browser logs them in. `roamgate url --qr` shows it as a
QR code for a phone.

## 8. Report

Tell the user the Roamgate version installed, whether Herdr runs, how
Roamgate was started and how to stop it, and the login link. Point them to
the tutorial at {site}tutorial/ and to `roamgate doctor` if something does not
work.
