import { inIsolatedChild } from "../testIsolated";
import { afterAll, afterEach, expect, mock, test } from "bun:test";
import { Window } from "happy-dom";
import type { Root } from "react-dom/client";
import type {
  AgentChatResumeResult,
  AgentChatSession,
  AgentChatSessions,
} from "../../../shared/agentChat";
import {
  resumeSessionLabel,
  resumeSheetRows,
  resumeTarget,
} from "./AgentResumeSheet";

const session = (
  id: string,
  title: string | null,
  prompt: string | null,
  current = false,
): AgentChatSession => ({
  agent: "claude",
  session_id: id,
  title,
  prompt,
  updated_at: current ? null : "2026-11-30T10:00:00.000Z",
  size: current ? null : 2048,
  current,
});

const CURRENT = session("11111111-aaaa", null, null, true);
const PLAN = session("22222222-bbbb", "Transactions plan", "Plan the feature");
const BUG = session("33333333-cccc", null, "Fix the login bug");
const SESSIONS = [CURRENT, PLAN, BUG];

test("a row says its title, else its first prompt, else what it is", () => {
  expect(resumeSessionLabel(PLAN)).toBe("Transactions plan");
  expect(resumeSessionLabel(BUG)).toBe("Fix the login bug");
  expect(resumeSessionLabel(CURRENT)).toBe("This conversation");
  expect(resumeSessionLabel(session("44444444", null, null))).toBe("44444444");
});

test("the filter keeps the rows with every word, or whose id it starts", () => {
  expect(resumeSheetRows(SESSIONS, "")).toEqual(SESSIONS);
  expect(resumeSheetRows(SESSIONS, "plan FEATURE")).toEqual([PLAN]);
  expect(resumeSheetRows(SESSIONS, "the")).toEqual([PLAN, BUG]);
  expect(resumeSheetRows(SESSIONS, "3333")).toEqual([BUG]);
  expect(resumeSheetRows(SESSIONS, "bbbb")).toEqual([]);
});

test("/resume's words name a session only when one matches", () => {
  expect(resumeTarget(SESSIONS, "")).toBeNull();
  expect(resumeTarget(SESSIONS, "22222222-bbbb")).toBe(PLAN);
  expect(resumeTarget(SESSIONS, "login")).toBe(BUG);
  expect(resumeTarget(SESSIONS, "the")).toBeNull();
  expect(resumeTarget(SESSIONS, "nothing")).toBeNull();
});

if (
  inIsolatedChild(
    import.meta.path,
    "resume sheet interactions in an isolated DOM runtime",
    "ROAMGATE_RESUME_SHEET_DOM_TEST",
    15_000,
  )
) {
  await registerTests();
}

async function registerTests() {
  const browser = new Window({ url: "http://localhost" });
  for (const key of [
    "window",
    "document",
    "navigator",
    "HTMLElement",
    "HTMLInputElement",
    "Element",
    "Node",
    "Event",
    "KeyboardEvent",
    "MouseEvent",
    "PointerEvent",
  ] as const) {
    Object.defineProperty(globalThis, key, {
      value: key === "window" ? browser : browser[key],
      writable: true,
      configurable: true,
    });
  }
  Object.assign(globalThis, {
    getComputedStyle: browser.getComputedStyle.bind(browser),
    requestAnimationFrame: browser.requestAnimationFrame.bind(browser),
    cancelAnimationFrame: browser.cancelAnimationFrame.bind(browser),
    IS_REACT_ACT_ENVIRONMENT: true,
  });
  // happy-dom has no layout: nothing to scroll to.
  Object.defineProperty(browser.HTMLElement.prototype, "scrollIntoView", {
    value: () => {},
    configurable: true,
  });
  const { act, createElement: h } = await import("react");
  const { createRoot } = await import("react-dom/client");
  const { AgentResumeSheet } = await import("./AgentResumeSheet");

  let root: Root | null = null;
  afterEach(async () => {
    if (root) await act(async () => root?.unmount());
    root = null;
    document.body.replaceChildren();
    await browser.happyDOM.whenAsyncComplete();
  });
  afterAll(async () => browser.happyDOM.close());

  const LISTED: AgentChatSessions = {
    agent: "claude",
    current: CURRENT.session_id,
    sessions: SESSIONS,
  };

  async function open(
    resume: (sessionId: string) => Promise<AgentChatResumeResult>,
    initialQuery = "",
    listed: AgentChatSessions = LISTED,
  ) {
    const onResume = mock(resume);
    const onClose = mock(() => {});
    const container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    await act(async () =>
      root!.render(
        h(AgentResumeSheet, {
          load: async () => listed,
          onResume,
          onClose,
          initialQuery,
        }),
      ),
    );
    await act(async () => browser.happyDOM.whenAsyncComplete());
    const rows = () => [
      ...container.querySelectorAll<HTMLButtonElement>(
        ".agent-model-list button",
      ),
    ];
    const press = async (key: string) =>
      act(async () => {
        container
          .querySelector(".agent-model-sheet")!
          .dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        await browser.happyDOM.whenAsyncComplete();
      });
    return { container, rows, onResume, onClose, press };
  }

  test("the sessions are listed newest first, the current one marked; Enter resumes and closes", async () => {
    const { container, rows, onResume, onClose, press } = await open(
      async (id) => ({ ok: true, session_id: id }),
    );
    expect(rows().map((row) => row.getAttribute("aria-current"))).toEqual([
      "true",
      null,
      null,
    ]);
    expect(rows()[1]!.textContent).toContain("Transactions plan");
    expect(rows()[1]!.textContent).toContain("Plan the feature");
    expect(rows()[1]!.textContent).toContain("2.0 KB");
    expect(container.querySelector(".agent-model-current")?.textContent).toBe(
      "current",
    );
    await press("ArrowDown");
    await press("Enter");
    expect(onResume).toHaveBeenCalledWith("22222222-bbbb");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  test("picking the current session only closes the sheet", async () => {
    const { rows, onResume, onClose } = await open(async (id) => ({
      ok: true,
      session_id: id,
    }));
    await act(async () => rows()[0]!.click());
    expect(onResume).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  test("a refusal while a turn runs stays in the sheet; Escape closes it", async () => {
    const reason =
      "A turn is running; resume another session once it ends, or stop it first";
    const { container, rows, onClose, press } = await open(async () => ({
      ok: false,
      busy: true,
      reason,
    }));
    await act(async () => rows()[2]!.click());
    await act(async () => browser.happyDOM.whenAsyncComplete());
    expect(container.querySelector(".agent-model-refusal")?.textContent).toBe(
      reason,
    );
    expect(onClose).not.toHaveBeenCalled();
    await press("Escape");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  test("/resume's words resume the one session they name at once", async () => {
    const { onResume, onClose } = await open(
      async (id) => ({ ok: true, session_id: id }),
      "login",
    );
    expect(onResume).toHaveBeenCalledWith("33333333-cccc");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  test("words that match several sessions open the sheet filtered", async () => {
    const { container, rows, onResume } = await open(
      async (id) => ({ ok: true, session_id: id }),
      "the",
    );
    expect(onResume).not.toHaveBeenCalled();
    expect(rows()).toHaveLength(2);
    expect(
      container.querySelector<HTMLInputElement>(".agent-model-filter")?.value,
    ).toBe("the");
  });

  test("a folder with no earlier session says so", async () => {
    const { container } = await open(
      async (id) => ({ ok: true, session_id: id }),
      "",
      {
        ...LISTED,
        sessions: [],
      },
    );
    expect(container.querySelector(".agent-model-note")?.textContent).toBe(
      "This folder has no earlier session.",
    );
  });
}
