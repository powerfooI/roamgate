/**
 * contract/vectors/mod-tool-requests.json: what the Claude mod's tools
 * (server/claude-mod/hooks/tools.ts) send for a call, its rules and its
 * end-of-turn reminder, as the mod gives them. The Rust side
 * (crates/roamgate-agent-client/src/mod_tools.rs, which AGY's MCP server
 * and Stop hook run) replays them.
 *
 *   bun scripts/contract/mod-tool-requests.ts --write   rewrites the file
 */

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  roamgateTool,
  rulesSection,
  stopCheckText,
  type ToolIdentity,
  ToolInputError,
  toolRequest,
} from "../../server/claude-mod/hooks/tools";

export const VECTORS_PATH = join(
  import.meta.dir,
  "../../contract/vectors/mod-tool-requests.json",
);

const IDENTITY: ToolIdentity = {
  pane: "p1",
  workspace: "w1",
  herdr_socket: "/run/herdr.sock",
  cwd: "/work",
  claude_session: "s-1",
};

/** Each call: a tool and the model's input. */
const CALLS: [string, Record<string, unknown>][] = [
  ["review_get", {}],
  ["review_get", { review: "abcd1234" }],
  ["review_get", { review: 5 }],
  ["review_reply", { comment_id: "c1", text: "Done." }],
  [
    "review_reply",
    {
      comment_id: "c1",
      text: "Which?",
      ask: "Keep it?",
      answers: ["Keep  it", "Drop\nit"],
    },
  ],
  ["review_reply", { comment_id: "c1", text: "x", answers: [] }],
  ["review_reply", { comment_id: "c1", text: "x", answers: "yes" }],
  ["review_reply", { comment_id: "c1", text: "x", answers: ["a", 1] }],
  ["review_reply", { comment_id: "  ", text: "x" }],
  ["review_reply", { text: "x" }],
  ["review_reply", { comment_id: "c1" }],
  [
    "review_add",
    { text: "Note", file: "a.rs", line: 3, end_line: "7", side: "old" },
  ],
  ["review_add", { text: "Fix", kind: "draft" }],
  ["review_add", { text: "x", kind: "thread" }],
  ["review_add", { text: "x", side: "left" }],
  ["review_add", { text: "x", on_comment: "d1" }],
  ["review_add", { text: "x", on_comment: "d1", quote: "the words" }],
  ["review_add", { text: "x", line: 0 }],
  ["review_add", { text: "x", line: 2.5 }],
  ["review_add", { text: "x", line: " 12 " }],
  ["review_add", { text: "x", line: "1e2" }],
  ["review_add", { text: "x", line: null, file: "" }],
  ["review_working", { comment_id: "c1", message: "On it" }],
  ["review_working", { done: true, message: "Done" }],
  ["review_working", { done: "yes" }],
  ["review_update", { message: "Pushed the fixes" }],
  ["review_update", {}],
  ["review_resolve", { comment_id: "c1" }],
  ["review_reopen", { comment_id: "c1", review: "r1" }],
  ["review_edit", { comment_id: "c1", text: "Better" }],
  ["review_notify", { text: "Decide", title: "Choice" }],
  ["review_notify", { text: "Decide" }],
  ["agent_message", { to: "desktop/w1:p2", text: "Hi" }],
  ["agent_message", { to: "desktop/w1:p2" }],
  ["agent_sessions", {}],
  ["review_open", {}],
  ["review_open", { path: "/repo", range: "a..b", title: "T" }],
  ["review_open", { path: "repo" }],
  ["review_open", { worktree: true, message: "Look" }],
  ["review_open", { last_step: true }],
  ["review_open", { compare_old: "v1", compare_new: "v2" }],
  ["review_open", { compare_old: "v1" }],
  ["review_open", { repos: ["/a", "/b"] }],
  ["review_open", { repos: ["/a", "b"] }],
  ["review_open", { repos: null }],
  ["review_open", { url: "HTTPS://example.com/x" }],
  ["review_open", { url: "ftp://example.com/x" }],
  ["review_open", { mr: "https://gitlab/x/-/merge_requests/1" }],
  ["review_open", { file: "README.md", range: "a..b" }],
  ["review_summary", { text: "Summary" }],
  ["review_threads", {}],
  ["reviews_board", { board_tool: "reviews_list" }],
  ["reviews_board", { board_tool: "effort_get", params: { effort: "x" } }],
  ["reviews_board", { params: {} }],
  ["work_list", {}],
  ["work_list", { state: "you", tags: ["a", "b"] }],
  ["work_update", { item: "abcd", state: "verify", ask: "Try it" }],
  ["work_project", { project: "roamgate" }],
  ["phone_devices", {}],
  ["phone_install", { apk_path: "/work/app/build/app-debug.apk" }],
  ["phone_install", { apk_path: "app-debug.apk", device: "Pixel 8", wait: 30 }],
  ["phone_install", { apk_path: "/x.apk", wait: "12" }],
  [
    "phone_install",
    {
      apk_path: "/work/app/build/app-783fbfc.apk",
      notes: "Faster start\nNew settings page",
      commit: "783fbfc",
      repo: "/work/app",
    },
  ],
  ["phone_install", { apk_path: "/x.apk", wait: -1 }],
  ["phone_install", { apk_path: "/x.apk", wait: "soon" }],
  ["phone_install", {}],
  ["phone_launch", { package: "net.example.app" }],
  [
    "phone_launch",
    { package: "net.example.app", activity: ".SettingsActivity" },
  ],
  ["phone_launch", { activity: ".Main" }],
  ["phone_screenshot", {}],
  ["phone_screenshot", { device: "pixel-8-0123", wait: 0 }],
  ["phone_logs", { package: "net.example.app", since: "10m" }],
  ["phone_logs", { package: 3 }],
  ["phone_job", { job: "0123abcd" }],
  ["phone_job", { job: "0123abcd", wait: 100 }],
  ["phone_job", {}],
];

/** A `stop_check` answer each. */
const STOP_ANSWERS: unknown[] = [
  {},
  null,
  { threads: [], triage: [] },
  {
    threads: [
      { id: "abcdef0123456789", review: "r1", title: "Fix   the\nheader" },
      { id: "zz", title: "skipped" },
      { id: "abc", title: "too short" },
      "not a thread",
      { id: "ABCD1234" },
    ],
  },
  {
    threads: [{ id: "1234abcd", title: "x".repeat(100) }],
    triage: [
      { item: "deadbeef00", title: "Add a thing" },
      { item: "nothex!!", title: "bad" },
      { item: "cafe" },
    ],
  },
];

/** How a session names its tools, each. */
const PREFIXES = ["mcp__roamgate__", ""];

export function renderVectors(): string {
  const requests = CALLS.map(([name, input]) => {
    const tool = roamgateTool(name);
    if (!tool) throw new Error(`no tool ${name}`);
    try {
      return { tool: name, input, result: toolRequest(tool, input, IDENTITY) };
    } catch (error) {
      if (!(error instanceof ToolInputError)) throw error;
      return { tool: name, input, throws: error.message };
    }
  });
  const stop = PREFIXES.flatMap((prefix) =>
    STOP_ANSWERS.map((answer) => ({
      prefix,
      answer,
      result: stopCheckText(answer, (name) => `${prefix}${name}`),
    })),
  );
  const rules = PREFIXES.map((prefix) => ({
    prefix,
    result: rulesSection((name) => `${prefix}${name}`),
  }));
  const doc = {
    description:
      "Not in the call format: the Claude mod's tools (server/claude-mod/hooks/tools.ts) as the Rust side (crates/roamgate-agent-client/src/mod_tools.rs, run by AGY's MCP server and Stop hook) must give them. requests: a tool, the model's input and the request it makes with the identity below (command and body) or the refusal it throws; stop_check: a stop_check answer and the reminder, tools named prefix + name; rules: the rules section, tools named the same way. Written by scripts/contract/mod-tool-requests.ts --write, checked by its test; replayed by crates/roamgate-agent-client/tests/mod_tools.rs.",
    identity: { ...IDENTITY, via: "claude-mod" },
    requests,
    stop_check: stop,
    rules,
  };
  return `${JSON.stringify(doc, null, 1)}\n`;
}

if (import.meta.main) {
  if (!process.argv.includes("--write")) {
    console.error("usage: bun scripts/contract/mod-tool-requests.ts --write");
    process.exit(2);
  }
  writeFileSync(VECTORS_PATH, renderVectors());
}
