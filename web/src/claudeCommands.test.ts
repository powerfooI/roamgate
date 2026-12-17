import { expect, test } from "bun:test";
import {
  CLAUDE_BUILTIN_COMMANDS,
  conversationCommands,
  conversationRefusal,
  isMcpCommand,
  matchCommands,
  parseResumeCommand,
} from "./claudeCommands";

const commands = ["clear", "compact", "commit", "codex:rescue", "context"].map(
  (name) => ({ name, description: "" }),
);

test("a command being typed lists the matches, prefix first", () => {
  expect(matchCommands("/co", commands).map((c) => c.name)).toEqual([
    "compact",
    "commit",
    "codex:rescue",
    "context",
  ]);
  expect(matchCommands("/resc", commands).map((c) => c.name)).toEqual([
    "codex:rescue",
  ]);
  expect(matchCommands("/", commands, 2).map((c) => c.name)).toEqual([
    "clear",
    "compact",
  ]);
});

test("anything but a command being typed lists nothing", () => {
  expect(matchCommands("/compact now", commands)).toEqual([]);
  expect(matchCommands("hi /co", commands)).toEqual([]);
  expect(matchCommands("", commands)).toEqual([]);
});

test("a command's values are offered once its name and a space are typed", () => {
  const names = (draft: string) =>
    matchCommands(draft, CLAUDE_BUILTIN_COMMANDS).map((c) => c.name);
  expect(names("/advisor ")).toEqual([
    "advisor fable",
    "advisor opus",
    "advisor sonnet",
    "advisor off",
  ]);
  expect(names("/advisor o")).toEqual(["advisor opus", "advisor off"]);
  expect(names("/advisor OP")).toEqual(["advisor opus"]);
  expect(names("/effort x")).toEqual(["effort xhigh"]);
  // The name alone is still the command (sent bare, it says the advisor).
  expect(names("/advisor")).toEqual(["advisor"]);
  // A value typed whole, then a space, is done; nor do others take values.
  expect(names("/advisor opus ")).toEqual([]);
  expect(names("/compact now")).toEqual([]);
  expect(names("/nothing o")).toEqual([]);
});

test("conversation mode offers no TUI-only commands", () => {
  const offered = conversationCommands([
    { name: "clear", description: "" },
    { name: "vim", description: "" },
    { name: "advisor", description: "" },
    { name: "compact", description: "" },
    { name: "rewind", description: "" },
    { name: "model", description: "" },
    { name: "mcp", description: "" },
    { name: "my-skill", description: "" },
  ]).map((c) => c.name);
  expect(offered).toEqual([
    "clear",
    "advisor",
    "compact",
    "rewind",
    "model",
    "mcp",
    "my-skill",
  ]);
});

test("conversation mode refuses TUI-only commands, not shell lines", () => {
  // A `!` line runs, as Claude Code's bash mode does (shellLine).
  expect(conversationRefusal("!ls")).toBeNull();
  expect(conversationRefusal("/vim")).toContain("/vim");
  expect(conversationRefusal("/compact now")).toBeNull();
  // Claude Code runs these headless as the terminal does, its setting kept.
  for (const line of [
    "/advisor",
    "/advisor opus",
    "/advisor off",
    "/effort high",
    "/output-style",
    "/autocompact auto",
    "/usage",
    "/config autoCompact=true",
    "/init",
  ])
    expect(conversationRefusal(line)).toBeNull();
  // The chat's own picker, or a switch the bridge makes.
  expect(conversationRefusal("/model")).toBeNull();
  expect(conversationRefusal("/model sonnet")).toBeNull();
  // The chat's own sheet.
  expect(conversationRefusal("/mcp")).toBeNull();
  expect(conversationRefusal("/my-skill do it")).toBeNull();
  expect(conversationRefusal("Hello")).toBeNull();
});

test("an AGY conversation offers and refuses AGY's own commands", () => {
  const offered = conversationCommands(
    [
      { name: "usage", description: "" },
      { name: "config", description: "" },
      { name: "mode", description: "" },
      { name: "my-skill", description: "" },
    ],
    "agy",
  ).map((c) => c.name);
  expect(offered).toEqual(["usage", "mode", "my-skill"]);
  expect(conversationRefusal("/config", "agy")).toContain("/config");
  expect(conversationRefusal("/usage", "agy")).toBeNull();
  expect(conversationRefusal("/mode plan", "agy")).toBeNull();
  // Claude's own TUI command is AGY's to say.
  expect(conversationRefusal("/vim", "agy")).toBeNull();
  expect(conversationRefusal("Hello", "agy")).toBeNull();
});

test("/mcp opens the sheet, with or without Claude Code's arguments", () => {
  expect(isMcpCommand("/mcp")).toBe(true);
  expect(isMcpCommand("  /mcp \n")).toBe(true);
  expect(isMcpCommand("/mcp reconnect docs")).toBe(true);
  expect(isMcpCommand("/mcps")).toBe(false);
  expect(isMcpCommand("use /mcp please")).toBe(false);
});

test("/resume opens the session sheet for either agent, its words naming one", () => {
  expect(conversationRefusal("/resume")).toBeNull();
  expect(conversationRefusal("/resume", "agy")).toBeNull();
  expect(
    conversationCommands([{ name: "resume", description: "" }], "agy").map(
      (c) => c.name,
    ),
  ).toEqual(["resume"]);
  expect(parseResumeCommand("/resume")).toEqual({ query: "" });
  expect(parseResumeCommand("  /resume  the plan \n")).toEqual({
    query: "the plan",
  });
  expect(parseResumeCommand("/resume 1111")).toEqual({ query: "1111" });
  expect(parseResumeCommand("/resumes")).toBeNull();
  expect(parseResumeCommand("please /resume")).toBeNull();
});

test("a maki chat offers Roamgate's /mode and /model, its TUI's commands stay there", () => {
  expect(
    conversationCommands([{ name: "yolo", description: "" }], "maki").map(
      (c) => c.name,
    ),
  ).toEqual(["mode", "model"]);
  expect(conversationRefusal("/mode auto", "maki")).toBeNull();
  expect(conversationRefusal("/model", "maki")).toBeNull();
  expect(conversationRefusal("/yolo", "maki")).toContain("/yolo");
  expect(conversationRefusal("/my-command", "maki")).toBeNull();
  expect(conversationRefusal("Hello", "maki")).toBeNull();
});

test("a Codex chat offers Roamgate's /mode, /model, /effort and /compact, its TUI's commands stay there", () => {
  expect(
    conversationCommands([{ name: "diff", description: "" }], "codex").map(
      (c) => c.name,
    ),
  ).toEqual(["mode", "model", "effort", "compact"]);
  expect(conversationRefusal("/mode auto", "codex")).toBeNull();
  expect(conversationRefusal("/effort high", "codex")).toBeNull();
  expect(conversationRefusal("/compact", "codex")).toBeNull();
  expect(conversationRefusal("/diff", "codex")).toContain("/diff");
  expect(conversationRefusal("/permissions", "codex")).toContain("terminal");
  expect(conversationRefusal("/my-prompt", "codex")).toBeNull();
  expect(conversationRefusal("Hello", "codex")).toBeNull();
});
