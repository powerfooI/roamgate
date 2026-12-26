# Server contract

Everything the Roamgate server exposes, written down: the server (the Rust
crates under `crates/`) is held to it by its own tests and by the parity
suite (`parity/`), which drives it from outside and checks every recorded
exchange against these files. `contract.json` carries the contract's
version, the digest of its names and the pinned protocol versions and
limits; `CHANGES.md` logs every change.

| Surface              | Where                                                        | What an entry holds                                                                                                                                                                                                         |
| -------------------- | ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Browser RPC on `/ws` | `rpc/<family>/<method>.json`                                 | `params`, `reply` and optional `error` JSON Schemas, scope (`bridge` or `connection`), handler, whether Herdr sees it; `rpc/herdr/passthrough.json` is every other method, forwarded to Herdr                               |
| Pushes on `/ws`      | `push/<name>.json`                                           | the message's JSON Schema itself (an event by its name, a keyed push by its key), with `x-inventory`, `x-sent-by` and `x-coalescing`                                                                                        |
| HTTP routes          | `http/openapi.yaml`                                          | OpenAPI 3.1 path items; a last `{static}` or `{path}` segment stands for the rest of the path, empty or with slashes                                                                                                        |
| Other WebSockets     | `ws/asyncapi.yaml`                                           | AsyncAPI 3 messages of the notification feed, the voice socket and call signalling, each with its `x-inventory` name                                                                                                        |
| Agent socket         | `agent-socket/openapi.yaml`                                  | `POST /v1/<command>` operations                                                                                                                                                                                             |
| CLI                  | `cli/commands.json`, `cli/help/`                             | commands, actions, flags, server flags; the help each prints, byte for byte                                                                                                                                                 |
| Environment          | `env.md`                                                     | every variable read, its meaning and readers                                                                                                                                                                                |
| Storage              | `storage/index.json`, `storage/sqlite/`, `schemas/`          | files under the data root, named files, SQLite tables and the SQL each database runs                                                                                                                                        |
| Processes            | `exec.md`                                                    | every place a process starts and the programs named there                                                                                                                                                                   |
| Wire protocols       | `wire/`                                                      | protocols with no other home: the test clock, the internal channel between the front and the core, and the families it routes to (`wire/families.json`: their methods, paths and the files each writes)                     |
| Performance          | `perf/baseline.json`                                         | the Bun server's measurements of the migration plan's section 5.9, per machine, and the gate each metric sets for the Rust server                                                                                           |
| Types                | `schemas/shared/*.schema.json`, `schemas/server.schema.json` | JSON Schema 2020-12 of `shared/*.ts`, generated, then reconciled through `schemas/reconcile.json`; and of the server's own types, written by hand and held to the Rust types by roamgate-protocol's `contract_schemas` test |

An entry whose `status` (or `x-status`) is `inventoried` is known by name
only; record mode (`bun run contract:record check`, which reads this
directory through `record-check.ts`) and the parity suite tighten it into a
`typed` one.

## Local chats

The default local terminal connection starts on the browser's first
`connections.list` call on a fresh installation. `roamgate doctor` skips an
absent optional terminal server. A broken explicit socket or managed Herdr
service still fails the check.

The home bridge forwards [bridge.native](rpc/bridge.native/bridge.native.json) to
the front. It takes no connection or pane. `list` returns driver choices,
`worktrees` and unarchived `chats` in creation order. Each checkout has a
canonical `workspace` root, `cwd`, default `agent` and nullable `branch` label.
A workspace's main checkout has `workspace == cwd`. Group tabs by `cwd`.
`folders` inspects a local directory and returns its parent and subdirectories.

All three creation operations take an `agent` key and return a new chat state
with its `checkout`. The first send or settings request starts the CLI.

- `create` takes an absolute `cwd` and registers a main checkout if needed.
- `create_worktree` takes a registered `workspace` and either a new `branch`
  from its HEAD or an existing checkout `cwd` of the same Git repository.
  The selected agent becomes the checkout default.
- `create_tab` takes a registered checkout's `cwd`. Its agent selection applies
  only to that chat.

Other operations take the chat's `id`. On supported agents, `state` includes
`settings` with nullable `model`, `effort` and `mode` strings. While idle,
`options` returns those settings and an `options` object containing the
driver's selectable `models`, allowed permission `modes`, current model
and effort when known. `configure` takes the full `settings`, validates
against these options and returns the saved settings. Replace previously
selected overrides explicitly. The front applies them before sending.

Pi, Kimi Code and DeepSeek Harness (`dsh acp`) return
`options.active_model_only`. The current model row carries its available
`efforts`. To change models, first call `configure` with the opaque model
value and null effort. The reply also includes the new `options`. Select
an effort from that model if available. Kimi Code may offer `default`
and `plan`. Pi and dsh have no selectable permission mode. Native Chat
starts Pi with `pi --mode rpc --session-id <id>`, leaving tool selection,
extension discovery, MCP and project trust to Pi.

Tool messages retain their `text` name and `id`. New calls include
`started_at` (epoch milliseconds), `status` (running, done, failed,
interrupted or incomplete), optional `input`, `output`, `duration_ms`,
`input_truncated` and `output_truncated`. Repeated calls with the same id
in one turn update that row. Older rows may only carry `error`.

`files` lists a directory, `preview` returns file text,
`changes` lists Git entries, and `diff` returns the selected entry's patch.
Paths are relative to the saved root. Diff requests use the entry's `kind`,
`path` and optional `old_path`. Text or directory replies can be truncated.

`send` takes text and a stable `message_id` for retries. Text may be empty
when `attachments` lists up to eight nonempty files as ordered `{name,size}`
pairs. Each file is limited to 5 MiB and the whole message to 8 MiB of files.
Concatenate the file bytes in order, sending chunks of at most 384 KiB.
Every chunk carries `id`, `message_id`, decoded byte `offset` and base64 `data`.
Use `attachment_chunk` for all but the last chunk and `send` for the last.
Offset zero starts the batch. Retry from zero with the same message id.
The front accepts four concurrent partial batches and expires them after
two minutes of inactivity. Message retries must match the original text,
filenames and file digests. `attachment` takes `id` and `attachment_id` and
returns the saved image's `mime` and base64 `data` for that chat.

`state` returns the status, prompts, revision and messages. With the previous
`revision` and message count `since`, an unchanged reply has only
`unchanged: true`. Otherwise replace the messages starting at the returned
zero-based `from`. `answer` consumes a live `prompt_id` once, with a one-time
approval, denial, dismissal or question answers. `interrupt` requests a stop.
`archive` closes an idle chat and removes it from the list. Its checkout,
branch and files remain in place.

A browser may include a unique string `watch` in `state`. The echo confirms a
subscription to [native_chat](push/native_chat.json) for that socket. A new
watch replaces the previous one. Closing the socket or calling `unwatch` with
the matching token ends it. The receiver checks the chat id, watch token and
`base` revision. Replace the suffix at `from` with `messages`. An optional
`append` extends the assistant text at `from - 1`. Apply both changes together
and advance to `revision`. On a gap, reconnect or coalesced update, read
`state` again with the previous turn's starting index as `since`.

## Ranger tool paging

`tools/catalog.json` is the canonical Ranger tool schema and paging guidance.
Large reads return pages bounded to 12,000 serialized bytes, with `format`
(`path-records` or `text`), `prefix`, `part`, `data`, `next_cursor` and `done`.
Repeat the same tool and arguments with `cursor=next_cursor` until `done=true`;
concatenate `data` in `part` order, then reconstruct path records or read the
text. Small results retain their original shape. Continuations serve a stable
snapshot while revalidating access; expired cursors or changed authorization
scope require restarting the read without a cursor.

## The checks

`scripts/contract/check.test.ts` runs with the rest of `bun test` and fails
when:

- an entry is malformed (a file that names something else than its path
  says, a missing golden or schema it refers to);
- the digest of the contract's names (every RPC method, push, HTTP
  operation, socket message, agent socket command, CLI command, variable,
  storage entry and process) differs from `contract.json`, or `CHANGES.md`
  has no section for the current version with that digest;
- a schema generated from `shared/`'s types differs from the file here;
- a `$ref` leads nowhere, or an OpenAPI document has keys OpenAPI does not.

The Rust side holds the server to the rest: the CLI help goldens
(roamgate-cli's tests), the SQL each database runs (the crates open them
from `storage/sqlite`), the wire and storage types (roamgate-protocol's
`contract_schemas`), the vectors (each crate replays its files), and the
parity suite's gate (`parity/tests/gate.rs`): every entry covered by a
scenario, `env.md` against the variables the crates read, every recorded
exchange of a scenario run checked against the entries.

## Changing the surface

A change that adds, removes or renames anything observable ships its contract
update in the same commit:

1. Add, change or delete the entries of the names concerned (and a
   scenario that covers a new one).
2. `bun scripts/contract/schemas.ts --write` rewrites the generated
   schemas when a type of `shared/` changed; review the diff.
3. Bump `version` in `contract.json`, set `inventory_sha256` to the digest
   `bun test scripts/contract` prints as expected, and add a section to the
   top of `CHANGES.md`: `## <version>`, a blank line, `inventory: <digest>`,
   then what changed and for which family.

## Performance baselines

`scripts/bench/run.ts` measures a server in a world of its own (scratch
HOME, two Herdr servers, fixture repositories at the `v0.8.15` tag, copies
of the user's review and work stores, fake ssh, glab, gh and headless
Claude that count what they are asked): start time, RSS idle and with 3
connections and 20 warm terminals, RPC latency per family, terminal
throughput, echo latency and bytes on the wire, git status over ssh, inbox
forge calls (on the test clock), archive ingest and search, conversation
streaming, and voice latency: the final transcript to the first audio of
the reply, and the helper ping round trip, both against the parity suite's
fake voice helper (`parity-fake`, built by the run unless
`BENCH_PARITY_FAKE` names it), which logs when it reads and writes each
frame. It waits while GameMode reports a game and deletes the world after.

```sh
# This checkout's release server, then its gates against the baseline:
cargo build --release -p roamgate
bun scripts/bench/run.ts --out run.json
bun scripts/bench/run.ts compare contract/perf/baseline.json run.json --machine desktop
# Another server in the same world:
BENCH_SERVER_CMD="path/to/roamgate" bun scripts/bench/run.ts --out other.json
# Some metrics again (--only), replacing only those of the machine's baseline:
bun scripts/bench/run.ts --only voice --baseline contract/perf/baseline.json --machine desktop
```

The stored baseline is the Bun server's, measured before the cut-over; a
run records its server command, and `compare` prints it for both sides.

Compare only runs of the same machine, under the same conditions (each
metric records the load average around it and whether a game ran).
