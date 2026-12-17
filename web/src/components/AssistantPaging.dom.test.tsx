import { inIsolatedChild } from "../testIsolated";
import { expect, spyOn, test } from "bun:test";
import * as React from "react";
import type {
  AssistantMessage,
  AssistantSnapshot,
} from "../../../shared/assistant";

const message = (id: string, extra: Partial<AssistantMessage> = {}) =>
  ({
    id,
    role: "assistant",
    text: `Text ${id}`,
    sent_at: "2026-12-14T10:00:00Z",
    tools: [],
    sources: [],
    ...extra,
  }) as AssistantMessage;

const state = (
  messages: AssistantMessage[],
  earlier?: number,
  session = "11111111-1111-4111-8111-111111111111",
) =>
  ({
    instance_id: "bridge",
    revision: 1,
    session_id: session,
    sessions: [],
    config: {
      provider: "claude-code",
      model: "sonnet",
      credential_source: "assistant",
      allowed_workspaces: [],
    },
    providers: [],
    models: [],
    messages,
    ...(earlier ? { earlier_messages: earlier } : {}),
    running: false,
    error: null,
    auth: null,
  }) as unknown as AssistantSnapshot;

if (
  inIsolatedChild(
    import.meta.path,
    "Ranger's earlier messages and long tool calls in an isolated browser runtime",
    "ROAMGATE_ASSISTANT_PAGING_DOM_TEST",
    20_000,
  )
) {
  test("earlier messages load a page at a time and long calls read their details on open", async () => {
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
      MutationObserver: browser.MutationObserver,
      getComputedStyle: browser.getComputedStyle.bind(browser),
      IS_REACT_ACT_ENVIRONMENT: true,
    }))
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    const { bridge } = await import("../api");
    const { useEarlierAssistantMessages } = await import("../assistantPaging");
    const { AssistantMessageActivity } = await import("./AssistantPanel");
    const { createRoot } = await import("react-dom/client");
    const calls: [string, unknown][] = [];
    let pendingPage: Promise<unknown> | undefined;
    const call = spyOn(bridge, "call").mockImplementation((async (
      method: string,
      params: unknown,
    ) => {
      calls.push([method, params]);
      if (method === "bridge.assistant.messages")
        return (
          pendingPage ?? {
            session_id: "11111111-1111-4111-8111-111111111111",
            messages: [message("m1"), message("m2")],
            earlier_messages: 1,
          }
        );
      if (method === "bridge.assistant.tool")
        return {
          tool: {
            id: "big",
            name: "workspace_history",
            status: "completed",
            arguments: "{}",
            output: "The whole history",
          },
        };
      throw new Error(`unexpected ${method}`);
    }) as never);

    let errors: string[] = [];
    let held: AssistantSnapshot | null = null;
    let load: () => Promise<void> = async () => {};
    function Chat({ snapshot }: { snapshot: AssistantSnapshot }) {
      const paged = useEarlierAssistantMessages(snapshot, (error) => {
        errors = [...errors, error];
      });
      held = paged.snapshot;
      load = paged.loadEarlier;
      return (
        <ul>
          {paged.snapshot?.messages.map((m) => (
            <li key={m.id}>{m.text}</li>
          ))}
        </ul>
      );
    }
    const host = document.createElement("div");
    document.body.append(host);
    const root = createRoot(host);
    const texts = () =>
      [...host.querySelectorAll("li")].map((item) => item.textContent);

    await React.act(async () =>
      root.render(<Chat snapshot={state([message("m3"), message("m4")], 3)} />),
    );
    expect(texts()).toEqual(["Text m3", "Text m4"]);
    expect(held!.earlier_messages).toBe(3);

    await React.act(async () => load());
    expect(calls[0]).toEqual([
      "bridge.assistant.messages",
      {
        session_id: "11111111-1111-4111-8111-111111111111",
        before: "m3",
        limit: 30,
      },
    ]);
    expect(texts()).toEqual(["Text m1", "Text m2", "Text m3", "Text m4"]);
    expect(held!.earlier_messages).toBe(1);

    // A new reply moves the window: what it moved past stays on screen.
    await React.act(async () =>
      root.render(<Chat snapshot={state([message("m4"), message("m5")], 4)} />),
    );
    expect(texts()).toEqual([
      "Text m1",
      "Text m2",
      "Text m3",
      "Text m4",
      "Text m5",
    ]);
    expect(held!.earlier_messages).toBe(1);

    // A page for an old anchor must not appear before a disjoint live window.
    let finishPage!: (page: unknown) => void;
    pendingPage = new Promise((resolve) => {
      finishPage = resolve;
    });
    let loading!: Promise<void>;
    await React.act(async () => {
      loading = load();
    });
    await React.act(async () =>
      root.render(
        <Chat snapshot={state([message("m20"), message("m21")], 20)} />,
      ),
    );
    await React.act(async () => {
      finishPage({ messages: [message("m0")] });
      await loading;
    });
    pendingPage = undefined;
    expect(texts()).toEqual(["Text m20", "Text m21"]);
    expect(held!.earlier_messages).toBe(20);

    // Another chat starts from its own window.
    await React.act(async () =>
      root.render(
        <Chat
          snapshot={state(
            [message("n1")],
            undefined,
            "22222222-2222-4222-8222-222222222222",
          )}
        />,
      ),
    );
    expect(texts()).toEqual(["Text n1"]);
    expect(held!.earlier_messages).toBeUndefined();
    expect(errors).toEqual([]);

    // A long finished call: its card reads arguments and output on open.
    await React.act(async () =>
      root.render(
        <AssistantMessageActivity
          message={message("m9", {
            tools: [
              {
                id: "big",
                name: "workspace_history",
                status: "completed",
                details: true,
              },
            ],
          })}
          running={false}
          onOpenSource={() => {}}
        />,
      ),
    );
    const card = host.querySelector<HTMLDetailsElement>(
      ".assistant-tool-details",
    )!;
    expect(card.textContent).not.toContain("The whole history");
    expect(calls.some(([method]) => method === "bridge.assistant.tool")).toBe(
      false,
    );
    await React.act(async () => {
      card.open = true;
      card.dispatchEvent(new Event("toggle"));
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(calls[calls.length - 1]).toEqual([
      "bridge.assistant.tool",
      { message_id: "m9", tool_id: "big" },
    ]);
    expect(card.textContent).toContain("The whole history");
    await React.act(async () => root.unmount());
    call.mockRestore();
  });
}
