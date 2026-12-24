import { describe, expect, test } from "bun:test";
import type { AccountUsage } from "./accountUsage";
import {
  authWords,
  chipText,
  menuMeter,
  nameSession,
  nextInChain,
  ownReturn,
  periodStart,
  readingWords,
  shortCount,
  sortSessions,
  sourceWords,
  tightestWindow,
  warnLevel,
  type LivePane,
  type SessionRun,
  isOwnAgy,
  OWN_AGY_KEY,
  usageOf,
} from "./usageView";

const NOW = Date.parse("2026-11-27T12:00:00Z");
const later = "2026-11-27T15:00:00Z";
const past = "2026-11-27T10:00:00Z";

function reading(
  agent: string,
  id: string,
  windows: [string, number, string?][],
): AccountUsage {
  return {
    agent,
    id,
    status: "fresh",
    usage: {
      windows: windows.map(([label, utilization, resets_at]) => ({
        label,
        utilization,
        resets_at: resets_at ?? later,
      })),
    },
  };
}

const profiles = [
  { name: "Work", agent: "claude", account: { id: "work", auth: "signed_in" } },
  {
    name: "Perso",
    agent: "claude",
    account: { id: "perso", auth: "signed_in" },
  },
  { name: "Codex", agent: "codex", account: { id: "c", auth: "signed_out" } },
  { name: "GLM", agent: "claude" },
];

describe("usage view", () => {
  test("the tightest window is the most used of the live ones", () => {
    const usage = reading("claude", "work", [
      ["5h", 40],
      ["7d", 61],
      ["7d opus", 99, past],
    ]);
    expect(tightestWindow(usage, NOW)?.label).toBe("7d");
    expect(tightestWindow(undefined, NOW)).toBeNull();
    expect(warnLevel(79)).toBe("ok");
    expect(warnLevel(80)).toBe("warn");
    expect(warnLevel(95)).toBe("high");
  });

  test("the chip names the default account and its tightest window", () => {
    const board = new Map([
      ["claude/work", reading("claude", "work", [["5h", 82]])],
    ]);
    expect(chipText(profiles, "Work", board, NOW)).toEqual({
      name: "Work",
      window: { label: "5h", utilization: 82, resets_at: later },
      level: "warn",
    });
    expect(chipText(profiles, "GLM", board, NOW)).toBeNull();
    expect(chipText(profiles, "Perso", board, NOW)?.window).toBeNull();
  });

  test("the chain's next account has headroom and is signed in", () => {
    const board = new Map([
      ["claude/work", reading("claude", "work", [["5h", 96]])],
      ["claude/perso", reading("claude", "perso", [["7d", 98.5]])],
    ]);
    const chain = {
      accounts: ["Work", "Perso", "Codex"],
      auto_switch: true,
      five_hour_line: 95,
      weekly_line: 98,
      walk: "chain" as const,
    };
    expect(nextInChain(chain, profiles, "Work", board, NOW)).toBeNull();
    const roomy = new Map([
      ["claude/perso", reading("claude", "perso", [["7d", 50]])],
    ]);
    expect(nextInChain(chain, profiles, "Work", roomy, NOW)).toBe("Perso");
    expect(
      nextInChain(
        { ...chain, lines: { Perso: { weekly: 40 } } },
        profiles,
        "Work",
        roomy,
        NOW,
      ),
    ).toBeNull();
    expect(nextInChain(undefined, profiles, "Work", roomy, NOW)).toBeNull();
  });

  test("sessions are named by their pane, else their title, never their id", () => {
    const panes: LivePane[] = [
      {
        connectionId: "local",
        runtimeGeneration: 1,
        pane_id: "p1",
        workspace_id: "w1",
        serverLabel: "Desktop",
        workspaceLabel: "roamgate",
        tabLabel: "agents",
        terminal_title_stripped: "Fix the usage chip",
      },
    ];
    const run = (over: Partial<SessionRun>): SessionRun => ({
      session_id: "11111111-2222-4333-8444-555555555555",
      profile: "Work",
      started_at: NOW,
      ended_at: null,
      tokens: { input_tokens: 10, output_tokens: 2 },
      ...over,
    });
    const live = nameSession(
      run({ pane: { connection_id: "local", pane_id: "p1" } }),
      panes,
    );
    expect([live.name, live.place, !!live.live]).toEqual([
      "Fix the usage chip",
      "roamgate | Desktop",
      true,
    ]);
    const gone = nameSession(
      run({ title: "Port the chain", cwd: "/src/roamgate" }),
      panes,
    );
    expect([gone.name, gone.place, gone.live]).toEqual([
      "Port the chain",
      "roamgate",
      null,
    ]);
    expect(nameSession(run({}), panes).name).toBe("Session 11111111");
    const sorted = sortSessions([
      nameSession(
        run({ tokens: { input_tokens: 1, output_tokens: 1 } }),
        panes,
      ),
      nameSession(
        run({ tokens: { input_tokens: 500, output_tokens: 9 } }),
        panes,
      ),
    ]);
    expect(sorted[0]!.tokensIn).toBe(500);
    expect(shortCount(12_345)).toBe("12.3k");
    expect(shortCount(2_500_000)).toBe("2.5M");
  });

  test("a week starts on Monday", () => {
    const thursday = new Date(2026, 10, 26, 15, 0);
    expect(new Date(periodStart("week", thursday)).getDay()).toBe(1);
    expect(new Date(periodStart("today", thursday)).getDate()).toBe(26);
  });
});

describe("readingWords", () => {
  test("an account with no reading yet says why", () => {
    const none: AccountUsage = {
      agent: "claude",
      id: "work",
      status: "rate_limited",
    };
    expect(readingWords(none)).toBe(
      "Rate limited, waiting for a first reading",
    );
    expect(readingWords({ ...none, status: "unknown", source: "clauth" })).toBe(
      "Reading from clauth",
    );
  });

  test("a kept reading says it was rate limited, and where it comes from", () => {
    const kept: AccountUsage = {
      ...reading("claude", "work", [["5h", 8]]),
      status: "cached",
      error: "rate limited",
      source: "roamgate",
    };
    expect(readingWords(kept)).toBe("Last reading (rate limited)");
    expect(sourceWords(kept)).toBe("from Roamgate");
    expect(sourceWords({ ...kept, source: "clauth" })).toBe("from clauth");
    expect(sourceWords(undefined)).toBe("");
  });
});

test("the user's own agy reads as agy/own; an agy with an endpoint does not", () => {
  const own = { name: "Agy", agent: "agy" };
  const reading: AccountUsage = { agent: "agy", id: "own", status: "fresh" };
  const board = new Map([[OWN_AGY_KEY, reading]]);
  expect(isOwnAgy(own)).toBe(true);
  expect(usageOf(board, own)).toBe(reading);
  expect(isOwnAgy({ ...own, env: [] })).toBe(true);
  expect(isOwnAgy({ ...own, env: { HOME: "/x" } })).toBe(false);
  expect(isOwnAgy({ ...own, command: "agy-wrapper" })).toBe(false);
  expect(isOwnAgy({ ...own, account: { id: "a2" } })).toBe(false);
  expect(isOwnAgy({ name: "Claude", agent: "claude" })).toBe(false);
});

describe("menuMeter", () => {
  const now = new Date(NOW);
  test("the 5h and weekly use, the tightest of each, and the soonest reset", () => {
    const meter = menuMeter(
      reading("claude", "work", [
        ["5h", 34, later],
        ["7d", 61, "2026-11-30T09:00:00Z"],
        ["7d opus", 82, "2026-11-30T09:00:00Z"],
      ]),
      now,
    )!;
    expect(meter.text).toMatch(/^5h 34% \| 7d 82% \| resets /);
    expect(meter.level).toBe("warn");
    expect(meter.title).toContain("7d opus: 82%");
    expect(meter.title).toContain("Fresh");
  });

  test("agy's model groups fold into one 5h and one 7d figure", () => {
    const meter = menuMeter(
      reading("agy", "a", [
        ["5h Gemini", 10],
        ["5h Claude", 96],
        ["7d Gemini", 40],
      ]),
      now,
    )!;
    expect(meter.text.startsWith("5h 96% | 7d 40%")).toBe(true);
    expect(meter.level).toBe("high");
  });

  test("windows already reset are left out; no reading says why", () => {
    expect(
      menuMeter(reading("claude", "work", [["5h", 99, past]]), now),
    ).toBeNull();
    expect(
      menuMeter({ agent: "claude", id: "w", status: "rate_limited" }, now)
        ?.text,
    ).toBe("Rate limited, waiting for a first reading");
    expect(menuMeter(undefined, now)).toBeNull();
  });

  test("sign-ins read in words", () => {
    expect(authWords("signed_in")).toBe("signed in");
    expect(authWords("needs_relogin")).toBe("sign in again");
    expect(authWords("unknown")).toBe("");
  });
});

describe("ownReturn", () => {
  const profiles = [
    { name: "work", agent: "claude", account: { id: "work" } },
    { name: "spa", agent: "claude", account: { id: "spa" } },
    { name: "codex", agent: "codex", account: { id: "codex" } },
    { name: "perso", agent: "claude", account: { id: "perso" } },
  ];
  const chain = {
    accounts: ["work", "spa", "codex", "perso"],
    auto_switch: true,
    five_hour_line: 95,
    weekly_line: 98,
    walk: "chain" as const,
  };
  const moved = [
    { kind: "session", to: "codex", why: "account_line", ok: true },
    { kind: "own", to: "perso", why: "account_line", ok: true },
  ];

  test("the chain's own move goes back to the first earlier account, at its 5-hour reset", () => {
    const board = new Map([
      ["claude/work", reading("claude", "work", [["5h", 97]])],
    ]);
    expect(
      ownReturn(chain, profiles, "claude", "perso", moved, board, NOW),
    ).toEqual({ to: "work", at: Date.parse(later) });
    // Its window already reset: back at the next check.
    const reset = new Map([
      ["claude/work", reading("claude", "work", [["5h", 97, past]])],
    ]);
    expect(
      ownReturn(chain, profiles, "claude", "perso", moved, reset, NOW),
    ).toEqual({ to: "work", at: null });
  });

  test("the user's choice, the first account and no chain stay", () => {
    const board = new Map();
    const chosen = [{ kind: "own", to: "perso", why: "user", ok: true }];
    expect(
      ownReturn(chain, profiles, "claude", "perso", chosen, board, NOW),
    ).toBeNull();
    expect(
      ownReturn(chain, profiles, "claude", "work", moved, board, NOW),
    ).toBeNull();
    expect(
      ownReturn(undefined, profiles, "claude", "perso", moved, board, NOW),
    ).toBeNull();
    // Another agent's accounts are never its own sign-in's.
    expect(
      ownReturn(chain, profiles, "codex", "codex", moved, board, NOW),
    ).toBeNull();
  });
});
