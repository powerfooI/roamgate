import { inIsolatedChild } from "../testIsolated";
import { expect, test } from "bun:test";
import * as React from "react";
import type { AccountUsage, AccountUsageBoard } from "../accountUsage";
import type { SessionProfile } from "../sessionProfiles";
import type { SessionAccount } from "../sessionAccounts";

if (
  inIsolatedChild(
    import.meta.path,
    "the profile menu's redesigned sections and account states in an isolated browser runtime",
    "ROAMGATE_PROFILE_MENU_DOM_TEST",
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
    KeyboardEvent: browser.KeyboardEvent,
    localStorage: browser.localStorage,
    sessionStorage: browser.sessionStorage,
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });

  const { profileMenu } = await import("./ProfileChip");
  const { ActionsMenu } = await import("./ActionsMenu");
  const { createRoot } = await import("react-dom/client");

  const NOW = new Date("2026-11-27T12:00:00Z");

  function reading(
    agent: string,
    id: string,
    windows: [string, number, number][],
    extra: Partial<AccountUsage> = {},
  ): AccountUsage {
    const at = (hours: number) =>
      new Date(NOW.getTime() + hours * 3_600_000).toISOString();
    return {
      agent,
      id,
      status: "fresh",
      source: "roamgate",
      usage: {
        windows: windows.map(([label, utilization, hours]) => ({
          label,
          utilization,
          resets_at: at(hours),
        })),
      },
      ...extra,
    };
  }

  function buildFixture(): {
    data: SessionProfile;
    board: AccountUsageBoard;
    account: SessionAccount;
  } {
    const board = new Map<string, AccountUsage>(
      [
        reading("claude", "acme", [
          ["5h", 34, 2],
          ["7d", 61, 70],
        ]),
        reading("claude", "work", [
          ["5h", 98, 1],
          ["7d", 86, 40],
        ]),
        reading(
          "claude",
          "perso",
          [
            // Stale reading from before the clauth login expired: must not show.
            ["5h", 20, 2],
            ["7d", 40, 80],
          ],
          { status: "auth_expired", source: "clauth" },
        ),
        reading("claude", "capped", [
          ["5h", 100, 3],
          ["7d", 72, 60],
        ]),
        reading("codex", "codex", [
          ["5h", 0, 3],
          ["7d", 0, 40],
        ]),
        reading("agy", "own", [
          ["5h gemini models", 16, 1],
          ["7d gemini models", 11, 100],
        ]),
      ].map((usage) => [`${usage.agent}/${usage.id}`, usage]),
    );
    const data: SessionProfile = {
      session_id: "11111111-2222-4333-8444-555555555555",
      owner: "conversation",
      profile: "Claude",
      default: "Claude",
      pinned: false,
      profiles: [
        { name: "Claude", agent: "claude", label: "Claude", default: true },
        { name: "Proxy", agent: "claude", label: "GLM 5p3", default: false },
        {
          name: "work",
          agent: "claude",
          label: "work",
          default: false,
          account: { id: "work", auth: "signed_in" },
        },
        {
          name: "perso",
          agent: "claude",
          label: "perso",
          default: false,
          // Still looks signed_in on disk because clauth manages the file,
          // while usage board carries clauth's auth_expired status.
          account: { id: "perso", auth: "signed_in" },
        },
        {
          name: "capped",
          agent: "claude",
          label: "capped",
          default: false,
          account: { id: "capped", auth: "signed_in" },
        },
        {
          name: "draft",
          agent: "claude",
          label: "draft",
          default: false,
          account: { id: "draft", auth: "not_ready" },
        },
        {
          name: "Acme",
          agent: "claude",
          label: "Acme",
          default: false,
          account: { id: "acme", auth: "signed_in" },
        },
        {
          name: "codex",
          agent: "codex",
          label: "codex",
          default: false,
          account: { id: "codex", auth: "signed_in" },
        },
        { name: "Agy", agent: "agy", label: "Agy", default: false },
      ],
    };
    const account: SessionAccount = {
      connection_id: "local",
      pane_id: "p1",
      session_id: data.session_id!,
      agent: "claude",
      account: "Acme",
      via: "clauth",
    };
    return { data, board, account };
  }

  async function renderMenu(
    menu: ReturnType<typeof profileMenu>,
    fn: (helpers: {
      container: HTMLElement;
      group: (title: string) => Element;
      row: (label: string, scope?: ParentNode) => HTMLButtonElement;
      meters: (scope: ParentNode) => {
        label: string | null;
        now: string | null;
        level: string | null;
      }[];
    }) => Promise<void>,
  ) {
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () =>
      root.render(
        <ActionsMenu
          x={0}
          y={0}
          header={menu.header}
          groups={menu.groups}
          className="profile-menu"
          onClose={() => {}}
        />,
      ),
    );
    const group = (title: string) => {
      const found = [...container.querySelectorAll(".context-menu-group")].find(
        (each) =>
          each.querySelector(".context-menu-group-title")?.textContent ===
            title ||
          each.querySelector(
            ".context-menu-disclosure .context-menu-item-label",
          )?.textContent === title,
      );
      if (!found) throw new Error(`Group not found: ${title}`);
      return found;
    };
    const row = (label: string, scope: ParentNode = container) => {
      const found = [
        ...scope.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
      ].find(
        (item) =>
          item.querySelector(".context-menu-item-label")?.textContent === label,
      );
      if (!found) throw new Error(`Menu item not found: ${label}`);
      return found;
    };
    const meters = (scope: ParentNode) =>
      [...scope.querySelectorAll('[role="meter"]')].map((meter) => ({
        label: meter.getAttribute("aria-label"),
        now: meter.getAttribute("aria-valuenow"),
        level: meter.closest(".usage-meter")!.getAttribute("data-level"),
      }));
    try {
      await fn({ container, group, row, meters });
    } finally {
      await React.act(async () => root.unmount());
      container.remove();
    }
  }

  test("renders each redesigned section clearly in chat mode with no duplicate usage bars", async () => {
    const calls: string[] = [];
    const { data, board, account } = buildFixture();
    const menu = profileMenu({
      data,
      current: "Claude",
      usage: "",
      account,
      limitResets: null,
      switching: false,
      board,
      close: () => calls.push("close"),
      actions: {
        retry: () => calls.push("retry"),
        run: (name, afterLimit) => calls.push(`run ${name} ${afterLimit}`),
        pin: (pinned) => calls.push(`pin ${pinned}`),
        move: (name) => calls.push(`move ${name}`),
        openUsage: () => calls.push("usage"),
        signIn: (profile) => calls.push(`sign in ${profile.name}`),
      },
      now: NOW,
    });

    await renderMenu(menu, async ({ container, group, row, meters }) => {
      // 1. Header ("Running now"): shows agent, account, who chose it, and the ONLY full bars.
      const head = container.querySelector(".context-menu-header")!;
      expect(head.querySelector("strong")!.textContent).toBe("Running now");
      expect(head.querySelector("small")!.textContent).toBe(
        "Claude Code on Acme (chosen by clauth)",
      );
      expect(meters(head)).toEqual([
        { label: "Acme 5h", now: "34", level: "ok" },
        { label: "Acme 7d", now: "61", level: "ok" },
      ]);
      expect(head.querySelector(".usage-meter-reset")!.textContent).toMatch(
        /^resets /,
      );

      // 2. "Anthropic accounts": ONLY Claude accounts (never Codex/Agy/Proxy).
      const continueGroup = group("Anthropic accounts");
      expect(
        continueGroup.querySelector(".context-menu-group-desc")!.textContent,
      ).toBe("Same conversation, another Claude account.");
      const continueLabels = [
        ...continueGroup.querySelectorAll(".context-menu-item-label"),
      ].map((el) => el.textContent);
      expect(continueLabels).toEqual([
        "Acme",
        "work",
        "perso",
        "capped",
        "draft",
        "Keep this conversation on Acme",
      ]);

      // Current account: bullet, "current", compact "34% | 61%", disabled.
      const currentRow = row("Acme", continueGroup);
      expect(currentRow.disabled).toBe(true);
      expect(currentRow.querySelector(".profile-menu-dot")!.textContent).toBe(
        "●",
      );
      expect(currentRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "current",
      );
      expect(
        currentRow.querySelector(".profile-menu-compact-usage")!.textContent,
      ).toBe("34% | 61%");

      // Account near its limit (>=95% red, 7d >=80% warn): clickable move action.
      const workRow = row("work", continueGroup);
      expect(workRow.disabled).toBe(false);
      expect(workRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "near its limit",
      );
      expect(
        workRow.querySelector(".profile-menu-compact-usage")!.textContent,
      ).toBe("98% | 86%");
      expect(
        [...workRow.querySelectorAll(".profile-menu-usage-pct")].map((el) =>
          el.getAttribute("data-level"),
        ),
      ).toEqual(["high", "warn"]);
      expect(workRow.getAttribute("title")).toContain("5h: 98%");

      // Expired clauth login: "signed out: sign in again", no stale
      // percentages, and a click starts its sign-in (not a move).
      const persoRow = row("perso", continueGroup);
      expect(persoRow.disabled).toBe(false);
      expect(persoRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "signed out: sign in again",
      );
      expect(persoRow.querySelector(".profile-menu-compact-usage")).toBeNull();
      expect(persoRow.textContent).toContain("Opens its sign-in");
      await React.act(async () => persoRow.click());
      expect(calls).toContain("sign in perso");
      expect(calls).not.toContain("move perso");

      // At its limit (100%): "at its limit (resets …)", disabled, and
      // says why under the row.
      const cappedRow = row("capped", continueGroup);
      expect(cappedRow.disabled).toBe(true);
      expect(
        cappedRow.querySelector(".profile-menu-state")!.textContent,
      ).toMatch(/^at its limit \(resets .+\)$/);
      expect(
        cappedRow.querySelector(".profile-menu-item-sub")!.textContent,
      ).toMatch(/^At its usage limit until resets .+: nothing left to run on$/);
      expect(cappedRow.getAttribute("title")).toMatch(/^At its usage limit/);

      // Not ready: "not ready", disabled, with its reason.
      const draftRow = row("draft", continueGroup);
      expect(draftRow.disabled).toBe(true);
      expect(draftRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "not ready",
      );
      expect(
        draftRow.querySelector(".profile-menu-item-sub")!.textContent,
      ).toBe("Its sign-in is not ready (not ready)");

      // The current account needs no reason: "current" says it.
      expect(currentRow.querySelector(".profile-menu-item-sub")).toBeNull();

      // Pin toggle below the account list.
      const pinRow = row("Keep this conversation on Acme", continueGroup);
      expect(pinRow.disabled).toBe(false);
      expect(pinRow.querySelector(".profile-menu-item-sub")!.textContent).toBe(
        "Automatic switching won't move it.",
      );

      // 3. "Hand it to another agent…" (chat mode): lists Codex and Agy with compact usage.
      const handoffGroup = group("Hand it to another agent…");
      expect(
        handoffGroup.querySelector(".context-menu-group-desc")!.textContent,
      ).toBe("The conversation carries over; the agent changes.");
      const codexRow = row("Codex (codex)", handoffGroup);
      expect(codexRow.disabled).toBe(false);
      expect(
        codexRow.querySelector(".profile-menu-compact-usage")!.textContent,
      ).toBe("0% | 0%");
      const agyRow = row("Agy", handoffGroup);
      expect(agyRow.disabled).toBe(false);
      expect(
        agyRow.querySelector(".profile-menu-compact-usage")!.textContent,
      ).toBe("16% | 11%");

      // 4. "Start a new session with…": collapsed by default; expanding shows every profile with NO bars.
      const startGroup = group("Start a new session with…");
      const disclosure = row("Start a new session with…", startGroup);
      expect(disclosure.getAttribute("aria-expanded")).toBe("false");
      expect(
        disclosure.querySelector(".context-menu-disclosure-desc")!.textContent,
      ).toBe("Restarts the agent; the conversation starts fresh.");
      expect(startGroup.querySelector(".context-menu-subitems")).toBeNull();

      const before = calls.length;
      await React.act(async () => disclosure.click());
      expect(calls.slice(before)).toEqual([]);
      expect(disclosure.getAttribute("aria-expanded")).toBe("true");
      const subitems = startGroup.querySelector(".context-menu-subitems")!;
      expect(
        [...subitems.querySelectorAll(".context-menu-item-label")].map(
          (el) => el.textContent,
        ),
      ).toEqual([
        "Claude",
        "Proxy",
        "work",
        "perso",
        "capped",
        "draft",
        "Acme",
        "codex",
        "Agy",
      ]);
      // Zero bars and zero compact usage inside "Start a new session with…".
      expect(meters(startGroup)).toEqual([]);
      expect(
        startGroup.querySelectorAll(".profile-menu-compact-usage").length,
      ).toBe(0);

      // 5. Assert NO account appears twice with usage bars anywhere in the menu.
      // Only the header's two bars exist in the entire menu.
      expect(meters(container)).toEqual(meters(head));
      // Every account appears at most once with compact usage across the whole menu.
      const compactRows = [
        ...container.querySelectorAll(".context-menu-item"),
      ].filter((el) => el.querySelector(".profile-menu-compact-usage"));
      const compactNames = compactRows.map(
        (el) => el.querySelector(".context-menu-item-label")!.textContent,
      );
      expect(new Set(compactNames).size).toBe(compactNames.length);

      // 6. Verify actions map to the right RPC callbacks.
      await React.act(async () => workRow.click());
      expect(calls).toContain("move work");

      await React.act(async () => pinRow.click());
      expect(calls).toContain("pin true");

      await React.act(async () => agyRow.click());
      expect(calls).toContain("run Agy false");

      await React.act(async () => row("Proxy", subitems).click());
      expect(calls).toContain("run Proxy false");

      // 7. Bottom link: "Usage of all accounts" with shortcut.
      const usageRow = row("Usage of all accounts");
      expect(
        usageRow.querySelector(".context-menu-item-detail")!.textContent,
      ).toBeTruthy();
      await React.act(async () => usageRow.click());
      expect(calls).toContain("usage");
    });
  });

  test("terminal mode disables agent handoff with a muted explanation line", async () => {
    const { data, board, account } = buildFixture();
    const menu = profileMenu({
      data: { ...data, owner: "terminal" },
      current: "Claude",
      usage: "",
      account,
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        pin: () => {},
        move: () => {},
        openUsage: () => {},
        signIn: () => {},
      },
      now: NOW,
    });

    await renderMenu(menu, async ({ group }) => {
      const handoffGroup = group("Hand it to another agent…");
      expect(
        handoffGroup.querySelector(".context-menu-group-desc")!.textContent,
      ).toBe("Only chat sessions can change agent.");
      expect(handoffGroup.querySelectorAll('[role="menuitem"]').length).toBe(0);
    });
  });

  test("shows pinned state, signed_out/needs_relogin auth, and usage-limit Retry without duplicating bars", async () => {
    const calls: string[] = [];
    const { data, board } = buildFixture();
    const signedOutData: SessionProfile = {
      ...data,
      owner: "conversation",
      profile: "work",
      pinned: true,
      profiles: data.profiles.map((each) =>
        each.name === "perso"
          ? { ...each, account: { id: "perso", auth: "needs_relogin" } }
          : each.name === "codex"
            ? { ...each, account: { id: "codex", auth: "signed_out" } }
            : each,
      ),
    };
    const menu = profileMenu({
      data: signedOutData,
      current: "work",
      usage: "",
      limitResets: "5:20 PM",
      switching: false,
      board,
      close: () => calls.push("close"),
      actions: {
        retry: () => calls.push("retry"),
        run: (name, afterLimit) => calls.push(`run ${name} ${afterLimit}`),
        pin: (pinned) => calls.push(`pin ${pinned}`),
        move: (name) => calls.push(`move ${name}`),
        openUsage: () => calls.push("usage"),
        signIn: (profile) => calls.push(`sign in ${profile.name}`),
      },
      now: NOW,
    });

    await renderMenu(menu, async ({ container, group, row, meters }) => {
      const head = container.querySelector(".context-menu-header")!;
      expect(head.querySelector("small")!.textContent).toBe(
        "Claude Code on work (pinned)",
      );

      // Usage limit group has Retry and NO duplicate usage bars.
      const limitGroup = group("Usage limit | resets 5:20 PM");
      expect(meters(limitGroup)).toEqual([]);
      const retryRow = row("Retry with work", limitGroup);
      await React.act(async () => retryRow.click());
      expect(calls).toContain("retry");

      // Only the header has full usage bars even during a usage limit.
      expect(meters(container)).toEqual(meters(head));

      // Pin toggle offers Unpin when already pinned.
      const unpinRow = row("Unpin from work");
      await React.act(async () => unpinRow.click());
      expect(calls).toContain("pin false");

      // Both needs_relogin (perso) and signed_out (codex) show "signed
      // out: sign in again", and a click signs them in.
      const persoRow = row("perso", group("Anthropic accounts"));
      expect(persoRow.disabled).toBe(false);
      expect(persoRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "signed out: sign in again",
      );
      await React.act(async () => persoRow.click());
      expect(calls).toContain("sign in perso");
      const codexRow = row("Codex (codex)", group("Hand it to another agent…"));
      expect(codexRow.disabled).toBe(false);
      expect(codexRow.querySelector(".profile-menu-state")!.textContent).toBe(
        "signed out: sign in again",
      );
      await React.act(async () => codexRow.click());
      expect(calls).toContain("sign in codex");
      expect(calls.filter((each) => each.startsWith("run "))).toEqual([]);
    });
  });

  test("shows '(the default)' in header and honors chatMode fallback when owner is absent", async () => {
    const { data, board } = buildFixture();
    const defaultWork: SessionProfile = {
      ...data,
      owner: undefined,
      profile: "work",
      default: "work",
      pinned: false,
    };
    const menu = profileMenu({
      data: defaultWork,
      current: "work",
      usage: "",
      chatMode: true,
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        pin: () => {},
        move: () => {},
        openUsage: () => {},
        signIn: () => {},
      },
      now: NOW,
    });

    await renderMenu(menu, async ({ container, group }) => {
      const head = container.querySelector(".context-menu-header")!;
      expect(head.querySelector("small")!.textContent).toBe(
        "Claude Code on work (the default)",
      );
      const handoffGroup = group("Hand it to another agent…");
      expect(
        handoffGroup.querySelector(".context-menu-group-desc")!.textContent,
      ).toBe("The conversation carries over; the agent changes.");
      expect(
        handoffGroup.querySelectorAll('[role="menuitem"]').length,
      ).toBeGreaterThan(0);
    });
  });

  test("the header of a signed-out running account offers its sign-in", async () => {
    const calls: string[] = [];
    const { data, board } = buildFixture();
    const onPerso: SessionProfile = {
      ...data,
      profile: "perso",
      profiles: data.profiles.map((each) =>
        each.name === "perso"
          ? { ...each, account: { id: "perso", auth: "needs_relogin" } }
          : each,
      ),
    };
    const menu = profileMenu({
      data: onPerso,
      current: "perso",
      usage: "",
      limitResets: null,
      switching: false,
      board,
      close: () => calls.push("close"),
      actions: {
        retry: () => {},
        run: (name) => calls.push(`run ${name}`),
        pin: () => {},
        move: (name) => calls.push(`move ${name}`),
        openUsage: () => {},
        signIn: (profile) => calls.push(`sign in ${profile.name}`),
      },
      now: NOW,
    });
    await renderMenu(menu, async ({ container, group, row }) => {
      const head = container.querySelector(".context-menu-header")!;
      const button = head.querySelector<HTMLButtonElement>(
        'button[aria-label="Sign perso in"]',
      )!;
      expect(button.textContent).toBe("Sign in");
      await React.act(async () => button.click());
      expect(calls).toEqual(["close", "sign in perso"]);
      // The current row, signed out, signs it in too.
      const current = row("perso", group("Anthropic accounts"));
      expect(current.disabled).toBe(false);
      await React.act(async () => current.click());
      expect(calls.slice(2)).toEqual(["close", "sign in perso"]);
    });
  });

  test("a click on a signed-out account in the chip's menu starts its sign-in, and the menu says signed in after", async () => {
    const { ProfileChip } = await import("./ProfileChip");
    const { resetAccountUsageForTests, useAccountUsage } = await import(
      "../accountUsage"
    );
    const { data, board } = buildFixture();
    resetAccountUsageForTests(board);
    let auth = "needs_relogin";
    const calls: { method: string; params?: Record<string, unknown> }[] = [];
    const profileNow = (): SessionProfile => ({
      ...data,
      profiles: data.profiles.map((each) =>
        each.name === "perso"
          ? { ...each, account: { id: "perso", auth } }
          : each,
      ),
    });
    const client = {
      connectionId: "local",
      generation: 1,
      serverRuntimeGeneration: null,
      isCurrent: () => true,
      acceptsServerGeneration: () => true,
      call: async (method: string, params?: Record<string, unknown>) => {
        calls.push({ method, params });
        if (method === "agent_profile.get") return profileNow();
        if (method === "agent_profile.account.login.start")
          return {
            profile: "perso",
            kind: "link",
            login: "L1",
            url: "https://claude.com/cai/oauth/authorize?code=true",
            paste: "code",
          };
        if (method === "agent_profile.account.login.complete") {
          auth = "signed_in";
          return { profile: "perso", auth };
        }
        return {};
      },
    };
    let seen: string | undefined;
    function Probe() {
      seen = useAccountUsage().get("claude/perso")?.status;
      return null;
    }
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const element = (
      <>
        <ProfileChip
          client={client}
          paneId="p1"
          enabled
          agentStatus="idle"
          chatMode
        />
        <Probe />
      </>
    );
    try {
      await React.act(async () => root.render(element));
      await React.act(async () => {});
      const chip = container.querySelector<HTMLButtonElement>(".profile-chip")!;
      await React.act(async () => chip.click());
      const persoRow = [
        ...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
      ].find(
        (item) =>
          item.querySelector(".context-menu-item-label")?.textContent ===
          "perso",
      )!;
      expect(persoRow.disabled).toBe(false);
      await React.act(async () => persoRow.click());
      await React.act(async () => {});
      // The menu closed; the sign-in shows, started.
      expect(document.querySelector('[role="menuitem"]')).toBeNull();
      const dialog = document.querySelector(
        '[role="dialog"][aria-label="Sign perso in"]',
      )!;
      expect(dialog).not.toBeNull();
      expect(
        calls.filter((each) => each.method.startsWith("agent_profile.account")),
      ).toEqual([
        {
          method: "agent_profile.account.login.start",
          params: { profile: "perso" },
        },
      ]);
      const link = dialog.querySelector<HTMLAnchorElement>("a")!;
      expect(link.getAttribute("href")).toBe(
        "https://claude.com/cai/oauth/authorize?code=true",
      );
      expect(link.getAttribute("target")).toBe("_blank");
      // Paste the code and sign in.
      const input = dialog.querySelector<HTMLInputElement>("input")!;
      await React.act(async () => {
        const setter = Object.getOwnPropertyDescriptor(
          window.HTMLInputElement.prototype,
          "value",
        )!.set!;
        setter.call(input, "the-code");
        input.dispatchEvent(new window.Event("input", { bubbles: true }));
      });
      const form = dialog.querySelector("form")!;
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
      ).toEqual({ profile: "perso", login: "L1", code: "the-code" });
      // Closed; the profile asked again, its stale reading no longer says
      // signed out: the menu shows perso usable without a reload.
      expect(document.querySelector('[role="dialog"]')).toBeNull();
      expect(seen).toBe("cached");
      await React.act(async () => chip.click());
      const again = [
        ...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
      ].find(
        (item) =>
          item.querySelector(".context-menu-item-label")?.textContent ===
          "perso",
      )!;
      expect(again.textContent).not.toContain("signed out");
    } finally {
      await React.act(async () => root.unmount());
      container.remove();
      resetAccountUsageForTests();
    }
  });

  test("a switch waiting for background tasks shows on the pane, and Cancel drops it", async () => {
    const { ProfileChip } = await import("./ProfileChip");
    const { resetAccountUsageForTests } = await import("../accountUsage");
    const { data, board } = buildFixture();
    resetAccountUsageForTests(board);
    let queued: SessionProfile["queued"] = {
      profile: "perso",
      account: "perso",
      at: NOW.getTime(),
      waits: "background",
    };
    const calls: { method: string; params?: Record<string, unknown> }[] = [];
    const client = {
      connectionId: "local",
      generation: 1,
      serverRuntimeGeneration: null,
      isCurrent: () => true,
      acceptsServerGeneration: () => true,
      call: async (method: string, params?: Record<string, unknown>) => {
        calls.push({ method, params });
        if (method === "agent_profile.get") return { ...data, queued };
        if (method === "agent_profile.switch" && params?.cancel) {
          queued = null;
          return { ok: true, cancelled: true };
        }
        return {};
      },
    };
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    try {
      await React.act(async () =>
        root.render(
          <ProfileChip
            client={client}
            paneId="p9"
            enabled
            agentStatus="idle"
            chatMode
          />,
        ),
      );
      await React.act(async () => {});
      const notice = container.querySelector(".profile-queued")!;
      expect(notice).not.toBeNull();
      expect(notice.getAttribute("role")).toBe("status");
      expect(notice.textContent).toContain(
        "Switch to perso waits for background tasks",
      );
      const cancel = notice.querySelector<HTMLButtonElement>(
        ".profile-queued-cancel",
      )!;
      expect(cancel.getAttribute("aria-label")).toBe(
        "Cancel the switch to perso",
      );
      await React.act(async () => cancel.click());
      await React.act(async () => {});
      expect(
        calls.find((each) => each.method === "agent_profile.switch")?.params,
      ).toMatchObject({ pane_id: "p9", cancel: true });
      expect(container.querySelector(".profile-queued")).toBeNull();
    } finally {
      await React.act(async () => root.unmount());
      container.remove();
      resetAccountUsageForTests();
    }
  });

  test("a server that splits launch profiles from accounts: the header names both, and each changes alone", async () => {
    const calls: string[] = [];
    const { data, board } = buildFixture();
    const split: SessionProfile = {
      ...data,
      profile: "work",
      account: "work",
      launch: "Proxy",
      default_launch: "Proxy",
      profiles: data.profiles.map((each) => ({
        ...each,
        kind:
          each.account || each.agent === "agy"
            ? ("account" as const)
            : ("launch" as const),
        ...(each.name === "Proxy" ? { default_launch: true } : {}),
      })),
    };
    const account: SessionAccount = {
      connection_id: "local",
      pane_id: "p1",
      session_id: data.session_id!,
      agent: "claude",
      account: "work",
    };
    const menu = profileMenu({
      data: split,
      current: "work",
      usage: "",
      account,
      limitResets: null,
      switching: false,
      board,
      close: () => calls.push("close"),
      actions: {
        retry: () => calls.push("retry"),
        run: (name, afterLimit) => calls.push(`run ${name} ${afterLimit}`),
        launch: (name) => calls.push(`launch ${name}`),
        ownSignIn: () => calls.push("own"),
        pin: (pinned) => calls.push(`pin ${pinned}`),
        move: (name) => calls.push(`move ${name}`),
        openUsage: () => calls.push("usage"),
        signIn: (profile) => calls.push(`sign in ${profile.name}`),
      },
      now: NOW,
    });

    await renderMenu(menu, async ({ container, group, row }) => {
      const head = container.querySelector(".context-menu-header")!;
      expect(head.querySelector("small")!.textContent).toBe(
        "Claude Code on work (through Proxy)",
      );
      // The launch profiles: the current one marked, the other a click away.
      const launchGroup = group("Launch it with…");
      expect(
        [...launchGroup.querySelectorAll(".context-menu-item-label")].map(
          (el) => el.textContent,
        ),
      ).toEqual(["Claude, as installed", "Proxy"]);
      expect(row("Proxy", launchGroup).disabled).toBe(true);
      await React.act(async () =>
        row("Claude, as installed", launchGroup).click(),
      );
      expect(calls).toContain("launch Claude");
      // On an account of its own: back to the user's own sign-in.
      const continueGroup = group("Anthropic accounts");
      await React.act(async () =>
        row("Your own sign-in", continueGroup).click(),
      );
      expect(calls).toContain("own");
      // Launch profiles are not offered again as new sessions.
      const labels = menu.groups
        .find((each) => each.key === "start-new")!
        .items.map((item) => item.label);
      expect(labels).not.toContain("Proxy");
      expect(labels).toContain("work");
    });
  });

  test("a conversation moved to AGY never says the Claude launch profile it was started through", async () => {
    const { data, board } = buildFixture();
    const moved: SessionProfile = {
      ...data,
      profile: "work",
      account: "work",
      launch: "Proxy",
      default_launch: "Proxy",
    };
    const account: SessionAccount = {
      connection_id: "local",
      pane_id: "p1",
      session_id: data.session_id!,
      agent: "agy",
      account: "",
    };
    const menu = profileMenu({
      data: moved,
      current: "work",
      usage: "",
      account,
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        launch: () => {},
        ownSignIn: () => {},
        pin: () => {},
        move: () => {},
        openUsage: () => {},
        signIn: () => {},
      },
      now: NOW,
    });
    await renderMenu(menu, async ({ container }) => {
      const head = container.querySelector(".context-menu-header")!;
      expect(head.querySelector("small")!.textContent).not.toContain("through");
    });
  });
  test("the chain's model steps are models Claude Code runs on, not accounts", async () => {
    const calls: string[] = [];
    const { data, board, account } = buildFixture();
    const steps: NonNullable<SessionProfile["model_steps"]> = {
      bills: { profile: "codex", usage_key: "codex/codex" },
      proxy: true,
      conversation: true,
      chained: ["model:astra"],
      on: null,
      steps: [
        {
          step: "model:astra",
          family: "astra",
          model: "gpt-6.3-astra",
          provider: "codex",
        },
      ],
    };
    const input = (model_steps: typeof steps, model = "claude-opus-5-5") => ({
      data: { ...data, model, model_steps },
      current: "Claude",
      usage: "",
      account,
      limitResets: null,
      switching: false,
      board,
      close: () => {},
      actions: {
        retry: () => {},
        run: () => {},
        pin: () => {},
        move: (name: string) => calls.push(`move ${name}`),
        modelStep: (step: string | null) => calls.push(`step ${step}`),
        openUsage: () => {},
        signIn: () => {},
      },
      now: NOW,
    });
    // On an account: the model first, then the account.
    await renderMenu(
      profileMenu(input(steps)),
      async ({ container, group }) => {
        const head = container.querySelector(".context-menu-header")!;
        expect(head.querySelector("small")!.textContent).toBe(
          "Claude Code | Opus 5.5 on Acme (chosen by clauth)",
        );
        const models = group("Other models (Claude Code stays)");
        const item =
          models.querySelector<HTMLButtonElement>('[role="menuitem"]')!;
        expect(item.querySelector(".model-step-chip-name")!.textContent).toBe(
          "GPT 6.3 astra",
        );
        expect(
          item.querySelector(".model-step-chip-provider")!.textContent,
        ).toBe("Codex");
        expect(item.querySelector(".profile-menu-item-sub")!.textContent).toBe(
          "Claude Code, answered by GPT 6.3 astra",
        );
        // The usage of the sign-in it bills.
        expect(
          item.querySelector(".profile-menu-compact-usage")!.textContent,
        ).toBe("0% | 0%");
        item.click();
      },
    );
    expect(calls).toEqual(["step model:astra"]);
    calls.length = 0;
    // On the step: the header names the model and who answers it; the
    // account's row takes it back to Claude.
    await renderMenu(
      profileMenu(input({ ...steps, on: "model:astra" }, "gpt-6.3-astra")),
      async ({ container, group, row }) => {
        const head = container.querySelector(".context-menu-header")!;
        expect(head.querySelector("small")!.textContent).toBe(
          "Claude Code | GPT 6.3 astra via Codex (chosen by clauth)",
        );
        const models = group("Other models (Claude Code stays)");
        const item =
          models.querySelector<HTMLButtonElement>('[role="menuitem"]')!;
        expect(item.disabled).toBe(true);
        const acme = row("Acme", group("Anthropic accounts"));
        expect(acme.disabled).toBe(false);
        acme.click();
      },
    );
    expect(calls).toEqual(["step null"]);
    // Without the proxy: a one-line note, no rows.
    await renderMenu(
      profileMenu(input({ ...steps, proxy: false })),
      async ({ container }) => {
        const note = [
          ...container.querySelectorAll(".context-menu-group"),
        ].find(
          (each) =>
            each.querySelector(".context-menu-group-desc")?.textContent ===
            "Other models need the proxy.",
        )!;
        expect(note).toBeDefined();
        expect(note.querySelector(".context-menu-group-title")).toBeNull();
        expect(note.querySelectorAll('[role="menuitem"]').length).toBe(0);
      },
    );
  });
}
