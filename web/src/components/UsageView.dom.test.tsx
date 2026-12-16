import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";

if (
  inIsolatedChild(
    import.meta.path,
    "the Usage view and its header chip in an isolated browser runtime",
    "ROAMGATE_USAGE_VIEW_DOM_TEST",
    30_000,
  )
) {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    Element: browser.Element,
    Node: browser.Node,
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  const { UsageView, UsageViewBody, clearUsageViewCache } = await import(
    "./UsageView"
  );
  const { UsageChipView } = await import("./UsageChip");
  const { resetAccountUsageForTests } = await import("../accountUsage");
  const { bridge } = await import("../api");
  const { usageFixture } = await import("../usageViewFixture");
  const { chipText, periodStart } = await import("../usageView");
  const { createRoot } = await import("react-dom/client");

  function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<T>((res, rej) => {
      resolve = res;
      reject = rej;
    });
    return { promise, resolve, reject };
  }

  const mount = async (element: React.ReactElement) => {
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () => root.render(element));
    return { container, root };
  };

  test("empty usage offers account setup without inactive period filters", async () => {
    let opened = false;
    const { container, root } = await mount(
      <UsageViewBody
        data={{
          ...usageFixture(Date.now()),
          profiles: [],
          chain: undefined,
          own: undefined,
          switches: [],
        }}
        actions={{
          onPeriod: () => {},
          onMakeDefault: () => {},
          onOpenSession: () => {},
          onOpenSettings: () => {
            opened = true;
          },
        }}
      />,
    );
    try {
      expect(container.querySelector(".usage-period")).toBeNull();
      const button = container.querySelector("button")!;
      expect(button.textContent).toBe("Open profiles & accounts");
      button.click();
      expect(opened).toBe(true);
    } finally {
      await React.act(async () => root.unmount());
    }
  });

  test("one card per account, its meters, its sessions by name, the chain and its switches", async () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    const data = usageFixture(now);
    const calls: string[] = [];
    const { container, root } = await mount(
      <UsageViewBody
        data={data}
        actions={{
          onPeriod: (period) => calls.push(`period ${period}`),
          onMakeDefault: (name) => calls.push(`default ${name}`),
          onOpenSession: (session) => calls.push(`open ${session.name}`),
          onOpenSettings: () => calls.push("settings"),
        }}
      />,
    );
    try {
      const cards = [...container.querySelectorAll(".usage-card")];
      expect(cards.map((card) => card.getAttribute("aria-label"))).toEqual([
        "work",
        "perso",
        "codex",
        "Agy 2",
      ]);
      const work = cards[0]!;
      expect(work.textContent).toContain("Default");
      expect(work.textContent).toContain("#1 in chain");
      expect(work.textContent).toContain("clauth manages this sign-in");
      const meters = [...work.querySelectorAll('[role="meter"]')];
      expect(meters.map((meter) => meter.getAttribute("aria-label"))).toEqual([
        "work 5h",
        "work 7d",
        "work 7d opus",
      ]);
      expect(meters[2]!.getAttribute("aria-valuenow")).toBe("96");
      expect(
        work.querySelector(".usage-meter[data-level='warn']")?.textContent,
      ).toContain("7d");
      // Sessions by name, the most spent first; never their ids.
      const names = [...work.querySelectorAll(".usage-session-name")].map(
        (each) => each.textContent,
      );
      expect(names).toEqual([
        "Review the usage view",
        "Port the account chain",
      ]);
      expect(work.textContent).not.toContain("a1");
      expect(work.textContent).toContain("pinned");
      // The chain's summary.
      const summary = container.querySelector(".usage-summary")!.textContent;
      expect(summary).toContain("Auto-switch on");
      expect(summary).toContain("next: perso");
      expect(container.querySelector(".usage-switches")?.textContent).toContain(
        "perso → work",
      );
      // Its actions, from the keyboard's buttons.
      const button = (label: string) =>
        [...container.querySelectorAll("button")].find(
          (each) => each.textContent?.trim() === label,
        )!;
      await React.act(async () => {
        button("Port the account chain").click();
        [...container.querySelectorAll("button")]
          .find((each) => each.textContent === "Make default")!
          .click();
        button("Edit the chain").click();
      });
      expect(calls).toEqual([
        "open Port the account chain",
        "default perso",
        "settings",
      ]);
    } finally {
      await React.act(async () => root.unmount());
    }
  });

  test("the chip says the default account's tightest window, and nothing without one", async () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    const data = usageFixture(now);
    let opened = 0;
    const text = chipText(data.profiles, data.defaultName, data.board, now);
    const { container, root } = await mount(
      <UsageChipView text={text} onOpen={() => opened++} />,
    );
    try {
      const chip = container.querySelector("button")!;
      expect(chip.textContent).toBe("work96% 7d opus");
      expect(chip.getAttribute("data-level")).toBe("high");
      expect(chip.getAttribute("aria-label")).toContain("96% of 7d opus used");
      await React.act(async () => chip.click());
      expect(opened).toBe(1);
      await React.act(async () =>
        root.render(<UsageChipView text={text} compact onOpen={() => {}} />),
      );
      expect(container.textContent).toBe("96%");
      await React.act(async () =>
        root.render(<UsageChipView text={null} onOpen={() => {}} />),
      );
      expect(container.textContent).toBe("");
    } finally {
      await React.act(async () => root.unmount());
    }
  });

  test("opening UsageView renders accounts immediately without scanning sessions, and reopens from cache on frame 1", async () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    const fixture = usageFixture(now);
    clearUsageViewCache();
    resetAccountUsageForTests(fixture.board);

    const calls: { method: string; params?: Record<string, unknown> }[] = [];
    const originalCall = bridge.call.bind(bridge);
    let holdMetadata = false;
    let pendingProfiles = deferred<unknown>();
    let pendingSwitches = deferred<unknown>();

    bridge.call = ((method: string, params?: Record<string, unknown>) => {
      calls.push({ method, params });
      if (method === "settings.profiles.get") {
        if (holdMetadata) return pendingProfiles.promise;
        return Promise.resolve({
          profiles: fixture.profiles,
          default: fixture.defaultName,
          return_after_reset: true,
          chain: fixture.chain,
        });
      }
      if (method === "agent_profile.account.switches") {
        if (holdMetadata) return pendingSwitches.promise;
        return Promise.resolve({ switches: fixture.switches });
      }
      if (method === "agent_profile.account.sessions") {
        return Promise.reject(
          new Error("sessions must not be scanned on open"),
        );
      }
      return Promise.resolve({});
    }) as typeof bridge.call;

    try {
      const first = await mount(<UsageView onClose={() => {}} />);
      try {
        // Initial open fetches only fast metadata, never per-session reports.
        expect(
          calls.filter((c) => c.method === "agent_profile.account.sessions"),
        ).toEqual([]);
        expect(
          calls.filter((c) => c.method === "connections.agent_sessions"),
        ).toEqual([]);
        expect(calls.map((c) => c.method).sort()).toEqual([
          "agent_profile.account.switches",
          "settings.profiles.get",
        ]);

        const cards = [...first.container.querySelectorAll(".usage-card")];
        expect(cards.map((card) => card.getAttribute("aria-label"))).toEqual([
          "work",
          "perso",
          "codex",
          "Agy 2",
        ]);
        const work = cards[0]!;
        expect(work.querySelectorAll('[role="meter"]').length).toBe(3);
        const toggle = work.querySelector(
          ".usage-sessions-toggle",
        ) as HTMLButtonElement;
        expect(toggle.textContent?.trim()).toBe("Show sessions");
        expect(toggle.getAttribute("aria-expanded")).toBe("false");
        expect(first.container.textContent).not.toContain("Loading...");
      } finally {
        await React.act(async () => first.root.unmount());
      }

      // Reopen while fast refresh RPCs are still pending: frame 1 renders
      // accounts, meters, chain, and switches immediately from module cache.
      holdMetadata = true;
      pendingProfiles = deferred<unknown>();
      pendingSwitches = deferred<unknown>();
      const second = await mount(<UsageView onClose={() => {}} />);
      try {
        expect(second.container.textContent).not.toContain("Loading...");
        expect(second.container.querySelectorAll(".usage-card").length).toBe(4);
        expect(
          second.container.querySelector(".usage-summary")?.textContent,
        ).toContain("1. work → 2. perso → 3. codex → 4. Agy 2");
        expect(
          second.container.querySelector(".usage-switches")?.textContent,
        ).toContain("perso → work");
        await React.act(async () => {
          pendingProfiles.resolve({
            profiles: fixture.profiles,
            default: fixture.defaultName,
            return_after_reset: true,
            chain: fixture.chain,
          });
          pendingSwitches.resolve({ switches: fixture.switches });
        });
      } finally {
        await React.act(async () => second.root.unmount());
      }
    } finally {
      bridge.call = originalCall;
      clearUsageViewCache();
      resetAccountUsageForTests();
    }
  });

  test("a signed-out account's card signs it in from its state, and says signed in after without a reload", async () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    const fixture = usageFixture(now);
    clearUsageViewCache();
    const board = new Map(fixture.board);
    board.set("claude/perso", {
      ...board.get("claude/perso")!,
      status: "auth_expired",
    });
    resetAccountUsageForTests(board);
    let auth = "needs_relogin";
    const calls: { method: string; params?: Record<string, unknown> }[] = [];
    const originalCall = bridge.call.bind(bridge);
    bridge.call = ((method: string, params?: Record<string, unknown>) => {
      calls.push({ method, params });
      if (method === "settings.profiles.get")
        return Promise.resolve({
          profiles: fixture.profiles.map((profile) =>
            profile.name === "perso"
              ? { ...profile, account: { id: "perso", auth } }
              : profile,
          ),
          default: fixture.defaultName,
          return_after_reset: true,
          chain: fixture.chain,
        });
      if (method === "agent_profile.account.switches")
        return Promise.resolve({ switches: [] });
      if (method === "agent_profile.account.login.start")
        return Promise.resolve({
          profile: "perso",
          kind: "link",
          login: "L2",
          url: "https://claude.com/cai/oauth/authorize?code=true",
          paste: "code",
        });
      if (method === "agent_profile.account.login.complete") {
        auth = "signed_in";
        return Promise.resolve({ profile: "perso", auth });
      }
      return Promise.resolve({});
    }) as typeof bridge.call;
    const view = await mount(<UsageView onClose={() => {}} />);
    try {
      await React.act(async () => {});
      const card = () =>
        view.container.querySelector('.usage-card[aria-label="perso"]')!;
      const button = card().querySelector<HTMLButtonElement>(
        'button[aria-label="Sign perso in"]',
      )!;
      expect(button.textContent).toBe("Sign in again");
      // Signed-in accounts say so as plain words.
      expect(
        view.container.querySelector(
          '.usage-card[aria-label="codex"] button[aria-label="Sign codex in"]',
        ),
      ).toBeNull();
      await React.act(async () => button.click());
      await React.act(async () => {});
      expect(
        calls.filter((each) =>
          each.method.startsWith("agent_profile.account.login"),
        ),
      ).toEqual([
        {
          method: "agent_profile.account.login.start",
          params: { profile: "perso" },
        },
      ]);
      const form = card().querySelector<HTMLFormElement>(
        'form[aria-label="Sign perso in"]',
      )!;
      expect(form.querySelector("a")!.getAttribute("href")).toBe(
        "https://claude.com/cai/oauth/authorize?code=true",
      );
      const input = form.querySelector<HTMLInputElement>("input")!;
      await React.act(async () => {
        Object.getOwnPropertyDescriptor(
          window.HTMLInputElement.prototype,
          "value",
        )!.set!.call(input, "the-code");
        input.dispatchEvent(new window.Event("input", { bubbles: true }));
      });
      await React.act(async () => {
        form.dispatchEvent(
          new window.Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await React.act(async () => {});
      expect(
        calls.find(
          (each) => each.method === "agent_profile.account.login.complete",
        )?.params,
      ).toEqual({ profile: "perso", login: "L2", code: "the-code" });
      // The view read the accounts again: perso says signed in.
      expect(card().querySelector("form")).toBeNull();
      expect(
        card().querySelector('button[aria-label="Sign perso in"]'),
      ).toBeNull();
      expect(card().textContent).toContain("Signed in");
    } finally {
      await React.act(async () => view.root.unmount());
      bridge.call = originalCall;
      clearUsageViewCache();
      resetAccountUsageForTests();
    }
  });

  test("Show sessions loads lazily with local status, caches across toggle/reopen/period, refreshes on demand, and handles errors", async () => {
    const now = Date.parse("2026-11-27T12:00:00Z");
    const fixture = usageFixture(now);
    clearUsageViewCache();
    resetAccountUsageForTests(fixture.board);

    const sessionCalls: { profile: string; since: number }[] = [];
    let currentDefault = fixture.defaultName;
    const weekPending = deferred<{ sessions: unknown[] }>();
    const todayPending = deferred<{ sessions: unknown[] }>();
    const refreshPending = deferred<{ sessions: unknown[] }>();
    const persoPending = deferred<{ sessions: unknown[] }>();
    let workCallIndex = 0;
    let persoAttempts = 0;
    const originalCall = bridge.call.bind(bridge);

    bridge.call = ((method: string, params?: Record<string, unknown>) => {
      if (method === "settings.profiles.get") {
        return Promise.resolve({
          profiles: fixture.profiles,
          default: currentDefault,
          return_after_reset: true,
          chain: fixture.chain,
        });
      }
      if (method === "settings.profiles.update") {
        currentDefault = String(params?.default ?? currentDefault);
        return Promise.resolve({
          profiles: fixture.profiles,
          default: currentDefault,
          return_after_reset: true,
          chain: fixture.chain,
        });
      }
      if (method === "agent_profile.account.switches") {
        return Promise.resolve({ switches: fixture.switches });
      }
      if (method === "agent_profile.account.sessions") {
        const profile = String(params?.profile ?? "");
        const since = Number(params?.since ?? 0);
        sessionCalls.push({ profile, since });
        if (profile === "work") {
          workCallIndex++;
          if (workCallIndex === 1) return weekPending.promise;
          if (workCallIndex === 2) return todayPending.promise;
          return refreshPending.promise;
        }
        if (profile === "perso") {
          persoAttempts++;
          if (persoAttempts === 1)
            return Promise.reject(new Error("transcript disk busy"));
          return persoPending.promise;
        }
        return Promise.resolve({ sessions: [] });
      }
      return Promise.resolve({});
    }) as typeof bridge.call;

    const cardOf = (container: HTMLElement, name: string) =>
      container.querySelector(`.usage-card[aria-label="${name}"]`)!;

    try {
      const first = await mount(<UsageView onClose={() => {}} />);
      try {
        expect(sessionCalls).toEqual([]);
        const workCard = cardOf(first.container, "work");
        const persoCard = cardOf(first.container, "perso");

        // Expand work sessions: triggers fetch and displays local loading indicator.
        const workToggle = workCard.querySelector(
          ".usage-sessions-toggle",
        ) as HTMLButtonElement;
        await React.act(async () => workToggle.click());

        expect(sessionCalls.length).toBe(1);
        expect(sessionCalls[0]).toEqual({
          profile: "work",
          since: periodStart("week"),
        });
        expect(workToggle.getAttribute("aria-expanded")).toBe("true");
        expect(workToggle.textContent?.trim()).toBe("Hide sessions");
        expect(workCard.querySelector('[role="status"]')?.textContent).toBe(
          "Loading sessions…",
        );
        // Other cards remain interactive and unaffected.
        expect(persoCard.querySelector('[role="status"]')).toBeNull();
        expect(
          persoCard
            .querySelector(".usage-sessions-toggle")
            ?.getAttribute("aria-expanded"),
        ).toBe("false");

        // Resolve week sessions for work.
        await React.act(async () => {
          weekPending.resolve({
            sessions: [
              {
                session_id: "s-small",
                profile: "work",
                started_at: now - 3_600_000,
                ended_at: null,
                tokens: { input_tokens: 182_000, output_tokens: 24_500 },
                title: "Port the account chain",
                cwd: "/src/roamgate",
                pinned: true,
              },
              {
                session_id: "s-big",
                profile: "work",
                started_at: now - 7_200_000,
                ended_at: now - 1_800_000,
                tokens: { input_tokens: 1_250_000, output_tokens: 98_000 },
                title: "Review the usage view",
                cwd: "/src/roamgate",
              },
            ],
          });
        });

        expect(workCard.querySelector('[role="status"]')).toBeNull();
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Review the usage view", "Port the account chain"]);

        // Collapse and re-expand: reuses cached data with zero extra RPCs.
        await React.act(async () => workToggle.click());
        expect(workCard.querySelectorAll(".usage-session-name").length).toBe(0);
        await React.act(async () => workToggle.click());
        expect(sessionCalls.length).toBe(1);
        expect(workCard.querySelectorAll(".usage-session-name").length).toBe(2);

        // Switch period to Today while work is expanded: fetches Today sessions.
        const todayRadio = [...first.container.querySelectorAll("label")]
          .find((label) => label.textContent?.includes("Today"))!
          .querySelector("input") as HTMLInputElement;
        await React.act(async () => todayRadio.click());
        expect(sessionCalls.length).toBe(2);
        expect(sessionCalls[1]).toEqual({
          profile: "work",
          since: periodStart("today"),
        });
        expect(workCard.querySelector('[role="status"]')?.textContent).toBe(
          "Loading sessions…",
        );

        await React.act(async () => {
          todayPending.resolve({
            sessions: [
              {
                session_id: "s-today",
                profile: "work",
                started_at: now - 600_000,
                ended_at: null,
                tokens: { input_tokens: 5_000, output_tokens: 1_000 },
                title: "Morning triage",
                cwd: "/src/roamgate",
              },
            ],
          });
        });
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Morning triage"]);

        // Switch back to This week: served from cache with zero extra RPCs.
        const weekRadio = [...first.container.querySelectorAll("label")]
          .find((label) => label.textContent?.includes("This week"))!
          .querySelector("input") as HTMLInputElement;
        await React.act(async () => weekRadio.click());
        expect(sessionCalls.length).toBe(2);
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Review the usage view", "Port the account chain"]);

        // Explicit Refresh bypasses cache and updates the list.
        const refreshBtn = workCard.querySelector(
          ".usage-sessions-refresh",
        ) as HTMLButtonElement;
        await React.act(async () => refreshBtn.click());
        expect(sessionCalls.length).toBe(3);
        await React.act(async () => {
          refreshPending.resolve({
            sessions: [
              {
                session_id: "s-fresh",
                profile: "work",
                started_at: now - 60_000,
                ended_at: null,
                tokens: { input_tokens: 9_000, output_tokens: 2_000 },
                title: "Refreshed session",
                cwd: "/src/roamgate",
              },
            ],
          });
        });
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Refreshed session"]);

        // Make default updates metadata without scanning sessions.
        const makeDefault = [...persoCard.querySelectorAll("button")].find(
          (btn) => btn.textContent?.trim() === "Make default",
        )!;
        await React.act(async () => makeDefault.click());
        expect(sessionCalls.length).toBe(3);
        expect(persoCard.textContent).toContain("Default");

        // Error on perso stays local to perso and supports Retry.
        const persoToggle = persoCard.querySelector(
          ".usage-sessions-toggle",
        ) as HTMLButtonElement;
        await React.act(async () => persoToggle.click());
        expect(
          persoCard.querySelector('[role="alert"]')?.textContent,
        ).toContain("transcript disk busy");
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Refreshed session"]);

        const retryBtn = [...persoCard.querySelectorAll("button")].find(
          (btn) => btn.textContent?.trim() === "Retry",
        )!;
        await React.act(async () => retryBtn.click());
        await React.act(async () => {
          persoPending.resolve({
            sessions: [
              {
                session_id: "p-1",
                profile: "perso",
                started_at: now - 300_000,
                ended_at: null,
                tokens: { input_tokens: 12_000, output_tokens: 3_000 },
                title: "Recovered run",
                cwd: "/home/me/notes",
              },
            ],
          });
        });
        expect(persoCard.querySelector('[role="alert"]')).toBeNull();
        expect(
          [...persoCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Recovered run"]);
      } finally {
        await React.act(async () => first.root.unmount());
      }

      // Reopen dialog: expanding work reuses module cache with zero extra RPCs.
      const callsBeforeReopen = sessionCalls.length;
      const reopened = await mount(<UsageView onClose={() => {}} />);
      try {
        const workCard = cardOf(reopened.container, "work");
        const workToggle = workCard.querySelector(
          ".usage-sessions-toggle",
        ) as HTMLButtonElement;
        await React.act(async () => workToggle.click());
        expect(sessionCalls.length).toBe(callsBeforeReopen);
        expect(
          [...workCard.querySelectorAll(".usage-session-name")].map(
            (el) => el.textContent,
          ),
        ).toEqual(["Refreshed session"]);
      } finally {
        await React.act(async () => reopened.root.unmount());
      }
    } finally {
      bridge.call = originalCall;
      clearUsageViewCache();
      resetAccountUsageForTests();
    }
  });
}
