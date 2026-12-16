import { expect, test } from "bun:test";
import * as React from "react";

if (process.env.ROAMGATE_CHAT_RENDERS_DOM_TEST !== "1") {
  test("chat refresh renders in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_CHAT_RENDERS_DOM_TEST: "1" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [stdout, stderr, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    if (code !== 0) throw new Error(`${stdout}\n${stderr}`);
    expect(code).toBe(0);
  }, 30_000);
} else {
  const { Window } = await import("happy-dom");
  const browser = new Window({ url: "http://localhost/" });
  for (const [key, value] of Object.entries({
    window: browser,
    document: browser.document,
    navigator: browser.navigator,
    HTMLElement: browser.HTMLElement,
    HTMLDialogElement: browser.HTMLDialogElement,
    Element: browser.Element,
    Node: browser.Node,
    DOMParser: browser.DOMParser,
    NodeFilter: browser.NodeFilter,
    ResizeObserver: browser.ResizeObserver,
    Event: browser.Event,
    MouseEvent: browser.MouseEvent,
    KeyboardEvent: browser.KeyboardEvent,
    matchMedia: () => ({ matches: false }),
    requestAnimationFrame: (callback: FrameRequestCallback) =>
      setTimeout(() => callback(0), 0),
    cancelAnimationFrame: (id: number) => clearTimeout(id),
    IS_REACT_ACT_ENVIRONMENT: true,
  }))
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });

  test("a history refresh draws only the bubbles and blocks that changed", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    const { mergeAgentHistory } = await import("./agentHistory");
    type Entry = import("./agentHistory").HistoryEntry;
    const { takeRenderCounts } = await import("../renderTrace");
    const { createRoot } = await import("react-dom/client");

    // A full window: 200 messages, a tool call and result after each tenth.
    const entries = (from: number, to: number): Entry[] =>
      Array.from({ length: to - from }, (_, index) => from + index).flatMap(
        (n): Entry[] => [
          {
            id: `m${n}`,
            role: n % 2 ? "assistant" : "user",
            kind: "message",
            text: `message ${n}`,
            sent_at: "2026-01-01T00:00:00Z",
          },
          ...(n % 10 === 0
            ? ([
                {
                  id: `c${n}`,
                  role: "tool",
                  kind: "tool_call",
                  tool_name: "Bash",
                  source_call_id: `t${n}`,
                  text: "{}",
                  sent_at: "2026-01-01T00:00:00Z",
                },
                {
                  id: `r${n}`,
                  role: "tool",
                  kind: "tool_result",
                  tool_name: "Bash",
                  source_call_id: `t${n}`,
                  text: "done",
                  sent_at: "2026-01-01T00:00:00Z",
                },
              ] as Entry[])
            : []),
        ],
      );
    const snapshot = (list: Entry[], revision: number) => ({
      history_version: 2 as const,
      mode: "snapshot" as const,
      cursor: { epoch: "e", revision },
      window_limit: 200,
      // Every entry a new object, as a reply parsed from JSON is.
      entries: structuredClone(list),
      agent: "claude",
      pane_id: "p",
      workspace_id: "w",
      tab_id: "t",
      updated_at: "2026-01-01T00:00:00Z",
      path: "/s.jsonl",
    });
    const first = mergeAgentHistory(null, snapshot(entries(0, 200), 1), null)!;

    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const listRef = React.createRef<HTMLDivElement>();
    const contentRef = React.createRef<HTMLDivElement>();
    const onOpen = () => {};
    const render = (messages: Entry[]) =>
      React.act(async () =>
        root.render(
          <AgentHistoryChat
            items={groupHistoryChatItems(messages)}
            listRef={listRef}
            contentRef={contentRef}
            onOpen={onOpen}
          />,
        ),
      );
    await render(first.messages);
    const counts = () =>
      Object.fromEntries(
        takeRenderCounts()
          .split(", ")
          .filter(Boolean)
          .map((part) => {
            const [name, count] = part.split(" ");
            return [name, Number(count)];
          }),
      ) as Record<string, number>;
    expect(counts().ChatBubble).toBe(200);

    // One message more: the window slides, the oldest one leaves it and
    // every bubble's sequence moves by one.
    const next = mergeAgentHistory(
      first,
      snapshot(entries(1, 201), 2),
      first.cursor,
    )!;
    expect(next.messages[0]!.id).toBe("m1");
    await render(next.messages);
    const after = counts();
    expect(after.ChatBubble).toBe(1);
    // The block the new message brought, none of the others.
    expect(after.ToolBlock).toBe(1);

    // The bubbles carry their new place for the minimap and its jumps.
    const content = contentRef.current!;
    const first2 = content.querySelector<HTMLElement>('[data-bubble-id="m1"]');
    const last = content.querySelector<HTMLElement>('[data-bubble-id="m200"]');
    expect(first2?.dataset.sequence).toBe("1");
    expect(last?.dataset.sequence).toBe("200");
    expect(content.querySelector('[data-sequence="1"]')).toBe(first2);
    await React.act(async () => root.unmount());
  }, 20_000);

  test("a long chat draws only its newest items and those near the view", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    const { MOUNT_TAIL } = await import("./chatMountWindow");
    type Entry = import("./agentHistory").HistoryEntry;
    const { takeRenderCounts } = await import("../renderTrace");
    const { createRoot } = await import("react-dom/client");

    // An observer the test drives: what is near the view is said by hand.
    let observer: {
      callback: IntersectionObserverCallback;
      targets: Set<Element>;
    } | null = null;
    class DrivenIntersectionObserver {
      targets = new Set<Element>();
      constructor(public callback: IntersectionObserverCallback) {}
      observe(target: Element) {
        this.targets.add(target);
      }
      unobserve(target: Element) {
        this.targets.delete(target);
      }
      disconnect() {
        this.targets.clear();
      }
    }
    Object.defineProperty(globalThis, "IntersectionObserver", {
      value: class extends DrivenIntersectionObserver {
        constructor(callback: IntersectionObserverCallback) {
          super(callback);
          observer = { callback, targets: this.targets };
        }
      },
      configurable: true,
      writable: true,
    });
    const near = (id: string, isIntersecting = true) => {
      const target = [...observer!.targets].find(
        (element) => (element as HTMLElement).dataset.bubbleId === id,
      )!;
      observer!.callback(
        [
          {
            target,
            isIntersecting,
            boundingClientRect: { height: 300 },
          } as unknown as IntersectionObserverEntry,
        ],
        observer as unknown as IntersectionObserver,
      );
    };

    try {
      const entries: Entry[] = Array.from({ length: 200 }, (_, n) => ({
        id: `m${n}`,
        role: n % 2 ? "assistant" : "user",
        kind: "message",
        text: `message ${n}`,
        sent_at: "2026-01-01T00:00:00Z",
      }));
      const items = groupHistoryChatItems(entries);
      const container = document.createElement("div");
      document.body.append(container);
      const root = createRoot(container);
      const listRef = React.createRef<HTMLDivElement>();
      const contentRef = React.createRef<HTMLDivElement>();
      const onOpen = () => {};
      const render = (highlightedSequence: number | null = null) =>
        React.act(async () =>
          root.render(
            <AgentHistoryChat
              items={items}
              listRef={listRef}
              contentRef={contentRef}
              onOpen={onOpen}
              highlightedSequence={highlightedSequence}
            />,
          ),
        );
      takeRenderCounts();
      await render();
      const bubbles = () =>
        contentRef.current!.querySelectorAll(
          ":scope > [data-bubble-id]:not([data-mount-placeholder])",
        );
      // The newest items only; the others are boxes the place, the
      // minimap and the jumps still find by id and sequence.
      expect(bubbles().length).toBe(MOUNT_TAIL);
      expect(takeRenderCounts()).toStartWith(`ChatBubble ${MOUNT_TAIL} `);
      const away = contentRef.current!.querySelector<HTMLElement>(
        '[data-bubble-id="m10"]',
      )!;
      expect(away.dataset.mountPlaceholder).toBe("true");
      expect(away.dataset.sequence).toBe("11");
      expect(away.textContent).toBe("");

      // Scrolled near: drawn, and only it.
      await React.act(async () => near("m10"));
      expect(bubbles().length).toBe(MOUNT_TAIL + 1);
      expect(
        contentRef.current!.querySelector('[data-bubble-id="m10"]')
          ?.textContent,
      ).toContain("message 10");
      expect(takeRenderCounts()).toMatch(/^AgentHistoryChat 1 .*ChatBubble 1 /);

      // Gone far again: it stays drawn while few are.
      await React.act(async () => near("m10", false));
      expect(bubbles().length).toBe(MOUNT_TAIL + 1);

      // The message a search goes to is drawn wherever it is.
      await render(4);
      expect(
        contentRef.current!.querySelector('[data-bubble-id="m3"]')?.textContent,
      ).toContain("message 3");
      await React.act(async () => root.unmount());
    } finally {
      Reflect.deleteProperty(globalThis, "IntersectionObserver");
    }
  }, 20_000);

  test("a turn's tool block stays, open, as the transcript replaces the streamed calls", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    type Entry = import("./agentHistory").HistoryEntry;
    const { createRoot } = await import("react-dom/client");
    const at = "2026-01-01T00:00:00Z";
    const question: Entry = {
      id: "q",
      role: "user",
      kind: "message",
      text: "Is it running?",
      sent_at: at,
    };
    // As a conversation streams them: arguments and output in full.
    const live = (id: string, result: boolean): Entry[] => [
      {
        id: `live:tool:${id}`,
        role: "tool",
        kind: "tool_call",
        tool_name: "Bash",
        source_call_id: id,
        text: JSON.stringify({ command: "ls", description: `List ${id}` }),
        sent_at: at,
      },
      ...(result
        ? [
            {
              id: `live:result:${id}`,
              role: "tool" as const,
              kind: "tool_result" as const,
              source_call_id: id,
              text: "a\nb",
              sent_at: at,
            },
          ]
        : []),
    ];
    // As the transcript has them: payloads withheld.
    const saved = (id: string): Entry[] => [
      {
        id: `${id}-call:0`,
        role: "tool",
        kind: "tool_call",
        tool_name: "Bash",
        source_call_id: id,
        text: "",
        text_bytes: 40,
        text_hash: `${id}-call`,
        sent_at: at,
      },
      {
        id: `${id}-result:0`,
        role: "tool",
        kind: "tool_result",
        tool_name: "Bash",
        source_call_id: id,
        text: "",
        text_bytes: 3,
        text_hash: `${id}-result`,
        sent_at: at,
      },
    ];
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const listRef = React.createRef<HTMLDivElement>();
    const contentRef = React.createRef<HTMLDivElement>();
    const onOpen = () => {};
    const render = (entries: Entry[]) =>
      React.act(async () =>
        root.render(
          <AgentHistoryChat
            items={groupHistoryChatItems(entries)}
            listRef={listRef}
            contentRef={contentRef}
            onOpen={onOpen}
          />,
        ),
      );
    const blocks = () =>
      container.querySelectorAll<HTMLElement>(".agent-history-chat-tools");
    await render([question, ...live("c1", true), ...live("c2", false)]);
    const block = blocks()[0]!;
    // Opened, and a step in it.
    await React.act(async () =>
      block
        .querySelector<HTMLButtonElement>(".agent-history-chat-tools-toggle")!
        .click(),
    );
    await React.act(async () =>
      block
        .querySelector<HTMLButtonElement>(".agent-history-chat-step-row")!
        .click(),
    );
    const step = block.querySelector(".agent-history-chat-step.is-expanded");
    expect(step).not.toBeNull();

    // The first call is saved, then both.
    await render([question, ...saved("c1"), ...live("c2", true)]);
    expect(blocks().length).toBe(1);
    expect(blocks()[0]).toBe(block);
    await render([question, ...saved("c1"), ...saved("c2")]);
    expect(blocks().length).toBe(1);
    expect(blocks()[0]).toBe(block);
    expect(block.classList.contains("is-open")).toBe(true);
    expect(block.querySelector(".agent-history-chat-step.is-expanded")).toBe(
      step,
    );
    await React.act(async () => root.unmount());
  });

  test("what the drawer redoes on its own (tasks read, new callbacks, a load) draws no bubble or block again", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    type Entry = import("./agentHistory").HistoryEntry;
    type Task = import("../agentTasks").AgentTask;
    const { takeRenderCounts } = await import("../renderTrace");
    const { createRoot } = await import("react-dom/client");
    const at = "2026-01-01T00:00:00Z";
    const entries: Entry[] = Array.from({ length: 30 }, (_, n): Entry[] => [
      {
        id: `m${n}`,
        role: n % 2 ? "assistant" : "user",
        kind: "message",
        text: `message ${n}`,
        sent_at: at,
      },
      {
        id: `c${n}`,
        role: "tool",
        kind: "tool_call",
        tool_name: "Bash",
        source_call_id: `t${n}`,
        text: "{}",
        sent_at: at,
      },
    ]).flat();
    const items = groupHistoryChatItems(entries);
    // The session's tasks as each read of them brings them: new objects.
    const tasks = (status: Task["status"]) =>
      new Map<string, Task>(
        Array.from({ length: 30 }, (_, n) => [
          `t${n}`,
          {
            id: `t${n}`,
            kind: "command",
            title: `task ${n}`,
            status: n === 3 ? status : "completed",
          },
        ]),
      );
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const listRef = React.createRef<HTMLDivElement>();
    const contentRef = React.createRef<HTMLDivElement>();
    const render = (props: {
      tasks: Map<string, Task>;
      loading?: ReadonlySet<string>;
    }) =>
      React.act(async () =>
        root.render(
          <AgentHistoryChat
            items={items}
            listRef={listRef}
            contentRef={contentRef}
            tasks={props.tasks}
            toolLoading={props.loading}
            // New callbacks on every render, as the drawer's state moves.
            onOpen={() => {}}
            onRewind={() => {}}
            onRewindCheck={async () => ({}) as never}
            onSendAgain={() => {}}
            onEditAgain={() => {}}
            onRemoveQueued={() => {}}
            onEditQueued={() => {}}
          />,
        ),
      );
    const counts = () =>
      Object.fromEntries(
        takeRenderCounts()
          .split(", ")
          .filter(Boolean)
          .map((part) => {
            const [name, count] = part.split(" ");
            return [name, Number(count)];
          }),
      ) as Record<string, number>;
    takeRenderCounts();
    await render({ tasks: tasks("running") });
    expect(counts().ChatBubble).toBe(30);

    // The tasks read again, unchanged, and the callbacks made anew.
    await render({ tasks: tasks("running") });
    let after = counts();
    expect(after.ChatBubble).toBeUndefined();
    expect(after.ToolBlock).toBeUndefined();

    // One task ends: its block only.
    await render({ tasks: tasks("completed") });
    after = counts();
    expect(after.ChatBubble).toBeUndefined();
    expect(after.ToolBlock).toBe(1);

    // A payload starts loading: the block it is in only.
    await render({ tasks: tasks("completed"), loading: new Set(["c7"]) });
    after = counts();
    expect(after.ChatBubble).toBeUndefined();
    expect(after.ToolBlock).toBe(1);
    await React.act(async () => root.unmount());
  });

  test("a running command or subagent offers Background, and only its block draws again", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    type Entry = import("./agentHistory").HistoryEntry;
    const { takeRenderCounts } = await import("../renderTrace");
    const { createRoot } = await import("react-dom/client");
    const at = "2026-01-01T00:00:00Z";
    const call = (n: number, tool: string): Entry[] => [
      {
        id: `m${n}`,
        role: "assistant",
        kind: "message",
        text: `step ${n}`,
        sent_at: at,
      },
      {
        id: `c${n}`,
        role: "tool",
        kind: "tool_call",
        tool_name: tool,
        source_call_id: `t${n}`,
        text: JSON.stringify({ command: `cmd ${n}`, description: `Run ${n}` }),
        sent_at: at,
      },
    ];
    const items = groupHistoryChatItems([
      ...call(1, "Bash"),
      ...call(2, "Read"),
      ...call(3, "Agent"),
    ]);
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const listRef = React.createRef<HTMLDivElement>();
    const contentRef = React.createRef<HTMLDivElement>();
    const asked: string[] = [];
    const render = (running: string[]) =>
      React.act(async () =>
        root.render(
          <AgentHistoryChat
            items={items}
            listRef={listRef}
            contentRef={contentRef}
            onOpen={() => {}}
            running={new Set(running)}
            onBackground={async (id) => {
              asked.push(id);
              return true;
            }}
          />,
        ),
      );
    const offered = () =>
      [
        ...container.querySelectorAll(".agent-history-chat-task.is-foreground"),
      ].map((button) => button.textContent);
    takeRenderCounts();
    await render(["t1", "t2"]);
    // A Read is not something to move; the subagent does not run.
    expect(offered()).toEqual(["Run 1Background"]);
    takeRenderCounts();
    await render(["t1", "t2", "t3"]);
    expect(offered()).toEqual(["Run 1Background", "Run 3Background"]);
    const drawn = takeRenderCounts();
    expect(drawn).toContain("ToolBlock 1 ");
    expect(drawn).not.toContain("ChatBubble");
    const button = container.querySelector<HTMLButtonElement>(
      ".agent-history-chat-task.is-foreground",
    )!;
    await React.act(async () => button.click());
    expect(asked).toEqual(["t1"]);
    expect(button.disabled).toBe(true);
    expect(button.textContent).toBe("Run 1Moving…");
    // Its call returned: nothing to offer.
    await render(["t3"]);
    expect(offered()).toEqual(["Run 3Background"]);
    await React.act(async () => root.unmount());
  });

  test("standalone injected notices mark themselves full while expandable notices keep Show it", async () => {
    const { AgentHistoryChat } = await import("./AgentHistoryChat");
    const { groupHistoryChatItems } = await import("./agentHistoryView");
    type Entry = import("./agentHistory").HistoryEntry;
    const { createRoot } = await import("react-dom/client");

    const noticeText =
      "Reviewer could not decide (it failed: You've hit your limit), so you are asked";
    const entries: Entry[] = [
      {
        id: "rev-1",
        role: "user",
        kind: "message",
        text: noticeText,
        sent_at: "2026-01-01T00:00:00Z",
        injected: { kind: "reviewer", label: noticeText },
      },
      {
        id: "exp-1",
        role: "user",
        kind: "message",
        text: "Full expanded body",
        sent_at: "2026-01-01T00:00:01Z",
        injected: { kind: "task", label: "Short label" },
      },
    ];
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const listRef = React.createRef<HTMLDivElement>();
    const contentRef = React.createRef<HTMLDivElement>();
    await React.act(async () =>
      root.render(
        <AgentHistoryChat
          items={groupHistoryChatItems(entries)}
          listRef={listRef}
          contentRef={contentRef}
          onOpen={() => {}}
        />,
      ),
    );
    const reviewer = container.querySelector('[data-entry-id="rev-1"]')!;
    const expandable = container.querySelector('[data-entry-id="exp-1"]')!;
    expect(reviewer.classList.contains("is-full")).toBe(true);
    expect(reviewer.querySelector("button")).toBeNull();
    expect(expandable.classList.contains("is-full")).toBe(false);
    expect(expandable.querySelector("button")?.textContent).toBe("Show it");
    await React.act(async () => root.unmount());
  });
}
