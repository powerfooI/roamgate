# Repository Guidelines

## Project Structure & Module Organization

This repo contains Roamgate's Rust server and a React/Vite frontend for Herdr.
The Cargo workspace lives at the root: the
server binary in `crates/roamgate`, its libraries in `crates/roamgate-*`, the
parity suite in `parity/`, release tooling in `xtask/` (driven by
`targets.toml`), and the voice helper in `voice/helper`.
Frontend code lives in `web/src`, with reusable UI under `web/src/components`,
assets under `web/src/assets`, and styling split between `web/src/styles`
(theme tokens, base primitives, vendor overrides, app-shell layout) and
co-located `web/src/components/*.css` files (see the style organization
guidelines in `CONTRIBUTING.md`).
The remaining TypeScript server modules live in `server/src`. Embedded assets shared by both sides live in `contract/assets`.
Release helpers live in `scripts/` and `xtask/`.
Generated build output belongs in `web/dist`, `server/public`, `target/`
(packages in `target/dist`), `server/roamgate*`, and `dist/`; these paths
are ignored and should not be committed.

## Build, Test, and Development Commands

Install all Bun workspace dependencies from the repository root with
`bun install --frozen-lockfile` (Bun 1.5.0 or newer), and a stable Rust
toolchain with `rustfmt` and `clippy`. The root `bun.lock` is the only
lockfile of the TypeScript workspaces and `Cargo.lock` the Cargo
workspace's; shared TypeScript, Bun types, and lint/format tooling belong in
the root manifest. Keep runtime dependencies in their owning workspace.

- `bun run dev:web`: start the Vite frontend on port 5173.
- `bun run dev:server`: run the Rust server (`cargo run -p roamgate`) in
  development mode on port 8788.
- `bun run build`: build the frontend and the release server binary.
- `cargo xtask targets`: list the release targets of `targets.toml`.
- `cargo xtask package <platform...|all>`: build, package and verify release
  targets (versioned and latest `tar.xz` archives, `.zip` on Windows, checksums and update manifests in
  `target/dist`); run `bun run build:web` first.
- `cargo xtask update-proof <platform> --from <roamgate>`: install a package
  through an earlier binary's `roamgate update` in a sandbox.
- `bun run build:assets`: rebuild `contract/assets/js/rendered-helper.js`,
  the Claude mod's tool table and `contract/assets/index.json` after changing
  an embedded asset, a tool or the rendered helper (see `contract/assets`).
- `bun run format [paths...]`: format the given paths with the pinned root
  Biome config, or all supported files when no paths are given.
- `bun run format:check [paths...]`: check formatting with the same path scope.
- `bun run lint`: lint JavaScript, TypeScript, and React code with Oxlint.
- `bun run test`: run the TypeScript tests (web, shared, the
  scripts and the contract checks) serially.
- `bun run test:quick`: run the same suite with four workers.
- `bun run typecheck`: run all TypeScript checks.
- `bun run typecheck:bun`: run Bun's native `bun check` against all three
  TypeScript projects (CI).
- `bun run typecheck:quick`: the same checks with `tsc` and no dependency
  rebuild. See [local validation](CONTRIBUTING.md#validation).
- `bun run precommit`: run formatting, lint, full type checks, and `test:quick`.
- For one-off Rust validation in a temporary worktree, prefer
  `bun run cargo:temp test --locked -p <crate>`. It cleans its private
  build directory on exit. Keep Cargo output directories separate across
  worktrees and share [compiler cache](CONTRIBUTING.md#local-rust-builds-in-multiple-worktrees)
  entries with sccache.
- `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings` and
  `cargo test` (or `cargo nextest run`): the Rust checks; `cargo test -p
  roamgate-parity --test scenarios` runs the parity suite against this
  checkout's debug `roamgate` (`ROAMGATE_SERVER_CMD` names another server).

## Coding Style & Naming Conventions

Use TypeScript, React function components, and the existing CSS class naming
style. Format supported files with the root `biome.json`; do not rely on a
global or editor fallback formatter. Prefer small, focused components in
`web/src/components`. Keep manual edits ASCII unless the file already uses
non-ASCII text. Use existing store and bridge helpers before adding new
abstractions.

Do not use the middle dot (U+00B7) as a separator in project-generated text,
the website, or documentation. This includes HTML entities and Unicode
escapes. Use `|` between parallel details, `/` for hierarchy, and `-` before
a title suffix. Put a space on each side of these separators. Use commas
for lists, parentheses for extra context, and words for counts such as
`3 open of 4`. Keep tests and contract examples in sync with the displayed
text. Preserve raw external input and support for older labels in parsers
and compatibility fixtures.

## Documentation Guidelines

Keep `README.md` concise and English-only. Use it as the project entry point and
link to focused documents instead of embedding detailed operation or
implementation material. Put the feature tour and shortcuts in `FEATURES.md`,
deployment and configuration instructions in `docs/DEPLOYMENT.md`, and system
contracts in `docs/ARCHITECTURE.md`. Permanent docs describe current supported
behavior and contracts, not task status, plans, phases, dated verification logs,
or agent transcripts; keep those details in PRs, external artifacts, or Git
history. Add a focused document only when an enduring topic cannot fit an
existing home. Keep one canonical home per topic and link to it. When finishing
work, consolidate or delete stale status documents and repair their links.

## Testing Guidelines

TypeScript tests live beside their modules as `*.test.ts` and use `bun:test`;
Rust tests are each crate's (unit tests in its modules, integration tests in
its `tests/`). The cases of `shared/` logic and of the server's parsers and
builders are JSON vectors in `contract/vectors` (format in its README),
replayed by the crates and by `bun test` for `shared/`: change or add a
vector there, not a test body. The server's observable behaviour is held by
the parity suite's scenarios (`parity/scenarios`, run against the server
from outside); a behaviour change ships its scenario and its contract entry
(`contract/README.md`). During local iteration, run a related file with
`bun test <path>`, a crate's tests with `cargo test -p <crate>`, or one
scenario with `cargo test -p roamgate-parity --test scenarios -- <name>`.
The server and the parity suite need the web build: run `bun run build:web`
once on a fresh checkout. Automated tests do not launch browsers; validate affected UI and browser security
behavior manually against a real backend using the checklist in `CONTRIBUTING.md`.
Use Bun's fake timers for timer deadlines and events for socket readiness rather
than waiting out production timeouts; restore real timers in `finally`.
The local pre-commit hook runs lint and native Bun type checks. Without the hook,
run `bun run lint` and `bun run typecheck:bun` before committing. Run formatting
and related tests separately. PRs use the focused Rust checks described in
[CONTRIBUTING.md](CONTRIBUTING.md#validation). Full cross-platform Rust tests
run nightly, on demand and before release. Do not also run the hook's
checks manually immediately before committing an unchanged revision. See the iteration
workflow in [local validation](CONTRIBUTING.md#validation).
For frontend-facing work, also run `bun run build:web`. For user-visible UI
changes, use the [visual-evidence skill](.agents/skills/visual-evidence/SKILL.md)
to capture and show the finished UI in the final reply. Release work must package
(`cargo xtask package`) and inspect every supported platform archive and checksum.

## Commit & Pull Request Guidelines

Git history uses concise imperative messages, for example `Use built-in CLI
argument parser` or `Add command palette and release 0.0.3`. Keep commits
focused and mention user-visible behavior in the message when relevant. PR
descriptions should include a short summary and verification commands.
Attach visual evidence to a PR when explicitly requested. Do not commit
screenshot files solely for PR review.

## Release Notes

GitHub Releases is the canonical release history. Notes are generated by GitHub
from merged pull requests using `--generate-notes` and the categories in
`.github/release.yml`; keep PR titles and labels accurate instead of maintaining
a shared release-log file. Preserve migration, security, breaking-change,
data-loss, and platform-compatibility guidance in permanent documentation linked
from the release notes. Leave detailed records in PRs, external artifacts, or
Git history.

Stable releases use separate prepare and publish phases:

1. Run the **Prepare Release** workflow with `X.Y.Z` or
   `patch`/`minor`/`major`. It updates the three `package.json` versions, the Cargo
   workspace version (`Cargo.toml` and `Cargo.lock`) and `herdr-plugin.toml`,
   and opens a normal release PR.
   Review that PR and select **Approve workflows to run** to start CI for the
   bot-created PR. Wait for its checks to pass before merging; the workflow
   never merges or tags on its own.
2. Run the **Publish Release** workflow with the merged `X.Y.Z` version. It
   finds and verifies the matching release commit on `main`, creates the
   annotated `vX.Y.Z` tag there, and starts `.github/workflows/release.yml` on
   that tag, which publishes the GitHub release with generated notes.
   To retry a tagged release after fixing the packaging workflow, run
   **Release** from `main` with the existing tag as its `tag` input.

For local preparation, `bun run release:prepare <X.Y.Z | patch | minor | major>`
updates the release files without committing, tagging, or pushing. Submit those
changes through a normal PR because direct pushes to `main` are not allowed.
