import { expect, mock, spyOn, test } from "bun:test";
import * as React from "react";
import {
  ASSISTANT_MAX_CUSTOM_MODELS,
  ASSISTANT_MAX_WORKSPACES,
  type AssistantAction,
  type AssistantSnapshot,
  type AssistantWorkspaceCatalog,
} from "../../../shared/assistant";
import * as assistant from "../assistant";
import { bridge, type ConnectionSummary } from "../api";
import * as storeModule from "../store";
import * as systemBack from "../systemBack";
import type { RangerTaskNotificationTarget } from "../taskNotifications";
import { terminalFocusBlockedByOverlay } from "../terminalFocus";
import { writeTerminalComposerDraft } from "../terminalComposer";
import type { AssistantSection } from "./AssistantSettings";

// Radix chooses its layout effect at import time; DOM tests need the browser path.
const bootstrapBrowser =
  process.env.ROAMGATE_ASSISTANT_ACTION_DOM_TEST === "1"
    ? new (await import("happy-dom")).Window()
    : null;
if (bootstrapBrowser)
  Object.defineProperty(globalThis, "document", {
    value: bootstrapBrowser.document,
    configurable: true,
    writable: true,
  });
const { AssistantPanel } = await import("./AssistantPanel");
const { AssistantSettings } = await import("./AssistantSettings");
const { AssistantModelSettings, assistantAuthUrl } = await import(
  "./AssistantModelSettings"
);
const { AssistantWorkspaceAccess } = await import("./AssistantWorkspaceAccess");
const { AssistantChatControls } = await import("./AssistantChatControls");
const { RangerChat } = await import("./RangerChat");
const taskControls = await import("./AssistantTasks");
if (bootstrapBrowser) {
  Reflect.deleteProperty(globalThis, "document");
  await bootstrapBrowser.happyDOM.close();
}

test("assistant sign-in links only open explicit http or https destinations", () => {
  expect(assistantAuthUrl("https://example.com/device?code=test")).toBe(
    "https://example.com/device?code=test",
  );
  expect(assistantAuthUrl("http://localhost:1455/callback")).toBe(
    "http://localhost:1455/callback",
  );
  for (const value of [
    undefined,
    "",
    "/login",
    "//example.com",
    "javascript:alert(1)",
    "data:text/html,test",
    "https://password@example.com/",
  ])
    expect(assistantAuthUrl(value)).toBeNull();
});

// Keep real DOM focus and React effects isolated from the hook spies above.
if (process.env.ROAMGATE_ASSISTANT_ACTION_DOM_TEST !== "1") {
  test("assistant action interactions in an isolated DOM runtime", async () => {
    const child = Bun.spawn([process.execPath, "test", import.meta.path], {
      env: { ...process.env, ROAMGATE_ASSISTANT_ACTION_DOM_TEST: "1" },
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
  }, 15_000);
} else {
  test("task notification requests switch Ranger from chat or history and reopen repeated targets", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: browser.ResizeObserver,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      Event: browser.Event,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    const { createRoot } = await import("react-dom/client");
    const { bridge } = await import("../api");
    const snapshot: AssistantSnapshot = {
      instance_id: "bridge",
      revision: 1,
      session_id: "session-one",
      sessions: [
        {
          id: "session-one",
          title: "Current chat",
          created_at: "2026-10-04T00:00:00Z",
          updated_at: "2026-10-04T00:00:00Z",
          message_count: 0,
        },
      ],
      config: {
        provider: "provider",
        model: "model",
        credential_source: "assistant",
        allowed_workspaces: [],
      },
      providers: [
        {
          id: "provider",
          label: "Provider",
          methods: [],
          configured: true,
        },
      ],
      models: [{ provider: "provider", id: "model", label: "Model" }],
      messages: [],
      running: false,
      error: null,
      auth: null,
      tasks: [],
    };
    const clientState: ReturnType<typeof assistant.useAssistantState> = {
      snapshot,
      loading: false,
      error: null,
      connectionStatus: "connected",
      supported: true,
      draft: "",
      draftMentions: [],
    };
    const state = spyOn(assistant, "useAssistantState").mockImplementation(
      () => clientState,
    );
    const context = spyOn(bridge, "call").mockResolvedValue({ workspaces: [] });
    const handled = mock(() => {});
    const tasks = spyOn(taskControls, "AssistantTasks").mockImplementation(
      ({ active, requestedTask, onRequestedTaskHandled }) => {
        React.useEffect(() => {
          if (requestedTask) onRequestedTaskHandled?.();
        }, [requestedTask, onRequestedTaskHandled]);
        return React.createElement("div", {
          "aria-label": "Ranger tasks",
          hidden: !active,
          "data-task": requestedTask?.taskId,
          "data-run": requestedTask?.runId,
        });
      },
    );
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const openSettings = mock(() => {});
    const render = async (
      requestedTask: RangerTaskNotificationTarget | null = null,
    ) => {
      await React.act(async () =>
        root.render(
          React.createElement(AssistantPanel, {
            onOpenSettings: openSettings,
            open: true,
            floating: true,
            mobile: false,
            requestedTask,
            onRequestedTaskHandled: handled,
            onClose() {},
            onToggleFloating() {},
            onOpenSource() {},
          }),
        ),
      );
    };
    const button = (label: string) => {
      const found = Array.from(
        container.querySelectorAll<HTMLButtonElement>("button"),
      ).find(
        (item) =>
          item.getAttribute("aria-label") === label ||
          item.textContent?.trim() === label,
      );
      if (!found) throw new Error(`Missing button ${label}`);
      return found;
    };
    const click = async (label: string) => {
      await React.act(async () => button(label).click());
    };
    const target: RangerTaskNotificationTarget = {
      type: "ranger_task",
      taskId: "task-one",
      runId: "old-run",
    };
    const taskView = () =>
      container.querySelector<HTMLElement>('[aria-label="Ranger tasks"]')!;
    try {
      await render();
      await click("Ranger settings");
      expect(openSettings).toHaveBeenLastCalledWith(
        "Models & credentials",
        button("Ranger settings"),
      );
      expect(
        container.querySelector(".assistant-panel-title strong")?.textContent,
      ).toBe("Ranger");
      expect(
        container.querySelector(".assistant-panel-experimental")?.textContent,
      ).toBe("Experimental");
      await render(target);
      expect(button("Tasks").getAttribute("aria-pressed")).toBe("true");
      expect(taskView().hidden).toBe(false);
      expect(taskView().dataset.task).toBe("task-one");
      expect(taskView().dataset.run).toBe("old-run");

      await click("Chat");
      await click("Ranger chat history");
      expect(container.querySelector(".assistant-chat-history")).not.toBeNull();
      expect(container.querySelector(".assistant-chat-toolbar")).toBeNull();
      expect(container.querySelector(".assistant-setup-notice")).toBeNull();
      expect(container.querySelector(".assistant-conversation")).toBeNull();
      expect(container.querySelector(".assistant-panel-footer")).toBeNull();
      expect(document.activeElement).toBe(
        container.querySelector(".assistant-history-heading h3"),
      );
      await render({ ...target });
      expect(container.querySelector(".assistant-chat-history")).toBeNull();
      expect(button("Tasks").getAttribute("aria-pressed")).toBe("true");
      await click("Chat");
      expect(container.querySelector(".assistant-chat-history")).toBeNull();
      expect(button("Ranger chat history").disabled).toBe(false);
      await click("Ranger settings");
      await render({ ...target, taskId: "task-two", runId: "new-run" });
      expect(taskView().hidden).toBe(false);
      expect(taskView().dataset.task).toBe("task-two");
      expect(taskView().dataset.run).toBe("new-run");

      const consumed = handled.mock.calls.length;
      const pendingTarget: RangerTaskNotificationTarget = {
        type: "ranger_task",
        taskId: "fresh-task",
        runId: "fresh-run",
      };
      clientState.loading = true;
      await render(pendingTarget);
      expect(taskView().dataset.task).toBeUndefined();
      expect(handled).toHaveBeenCalledTimes(consumed);
      clientState.loading = false;
      clientState.connectionStatus = "disconnected";
      await render(pendingTarget);
      expect(taskView().dataset.task).toBeUndefined();
      expect(handled).toHaveBeenCalledTimes(consumed);
      clientState.connectionStatus = "connected";
      clientState.loading = true;
      await render(pendingTarget);
      expect(taskView().dataset.task).toBeUndefined();
      expect(handled).toHaveBeenCalledTimes(consumed);
      const refreshed = { ...snapshot, revision: 2 };
      clientState.snapshot = refreshed;
      clientState.loading = false;
      await render(pendingTarget);
      expect(taskView().hidden).toBe(false);
      expect(taskView().dataset.task).toBe("fresh-task");
      expect(taskView().dataset.run).toBe("fresh-run");
      expect(tasks.mock.calls[tasks.mock.calls.length - 1]?.[0].snapshot).toBe(
        refreshed,
      );
      expect(handled).toHaveBeenCalledTimes(consumed + 1);
    } finally {
      await React.act(async () => root.unmount());
      tasks.mockRestore();
      context.mockRestore();
      state.mockRestore();
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });

  test("Ranger refreshes workspace context when a host becomes ready without resetting edits", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: browser.ResizeObserver,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      Event: browser.Event,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    const { createRoot } = await import("react-dom/client");
    const { bridge } = await import("../api");
    const previousStore = storeModule.store.get();
    const local: ConnectionSummary = {
      id: "local",
      label: "Local",
      source: "saved",
      is_default: true,
      state: "ready",
      generation: 1,
    };
    const ssh: ConnectionSummary = {
      ...local,
      id: "sshtx1",
      label: "SSH host",
      is_default: false,
      state: "connecting",
      generation: 0,
    };
    storeModule.__storeTesting.replaceState({
      ...previousStore,
      activeConnectionId: local.id,
      defaultConnectionId: local.id,
      connectionGeneration: local.generation,
      connections: [local, ssh],
    });
    const localWorkspace = {
      connection_id: local.id,
      workspace_id: "local-project",
      connection_label: local.label,
      label: "Local project",
      runtime_generation: local.generation,
    };
    const remoteWorkspace = {
      ...localWorkspace,
      connection_id: ssh.id,
      connection_label: ssh.label,
      workspace_id: "remote-project",
      label: "Remote project",
    };
    const snapshot: AssistantSnapshot = {
      instance_id: "bridge",
      revision: 1,
      config: {
        provider: "",
        model: "",
        credential_source: "assistant",
        allowed_workspaces: [],
      },
      providers: [],
      models: [],
      messages: [],
      running: false,
      error: null,
      auth: null,
    };
    const state = spyOn(assistant, "useAssistantState").mockReturnValue({
      snapshot,
      loading: false,
      error: null,
      connectionStatus: "connected",
      supported: true,
      draft: "",
      draftMentions: [],
    });
    const unavailable = "Connection sshtx1 is not ready.";
    let contextResult: AssistantWorkspaceCatalog = {
      workspaces: [localWorkspace],
      errors: [unavailable],
    };
    let deferNext = false;
    let resolveStale: (result: typeof contextResult) => void = () => {};
    const context = spyOn(bridge, "call").mockImplementation(async (method) => {
      expect(method).toBe("bridge.assistant.context");
      if (deferNext) {
        deferNext = false;
        return await new Promise<typeof contextResult>((resolve) => {
          resolveStale = resolve;
        });
      }
      return contextResult;
    });
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const checkbox = (label: string) =>
      Array.from(
        container.querySelectorAll<HTMLLabelElement>(
          ".assistant-workspace-choice",
        ),
      )
        .find((item) => item.textContent?.includes(label))
        ?.querySelector<HTMLInputElement>("input");
    const catalog = async (remote: ConnectionSummary) => {
      await React.act(async () =>
        storeModule.__storeTesting.applyCatalog([local, remote], local.id),
      );
    };
    try {
      await React.act(async () =>
        root.render(
          React.createElement(AssistantSettings, {
            section: "Workspace access",
          }),
        ),
      );
      expect(context).toHaveBeenCalledTimes(1);
      expect(container.textContent).toContain(unavailable);
      expect(checkbox("Remote project")).toBeUndefined();
      await React.act(async () => checkbox("Local project")!.click());
      expect(checkbox("Local project")?.checked).toBe(true);

      // Catalog polls may rebuild and reorder DTOs without changing runtime state.
      await React.act(async () =>
        storeModule.__storeTesting.applyCatalog(
          [{ ...ssh, label: "SSH metadata refreshed" }, { ...local }],
          local.id,
        ),
      );
      expect(context).toHaveBeenCalledTimes(1);
      contextResult = {
        workspaces: [localWorkspace, remoteWorkspace],
        errors: [],
      };
      await catalog({ ...ssh, state: "ready", generation: 1 });
      expect(context).toHaveBeenCalledTimes(2);
      expect(container.textContent).not.toContain(unavailable);
      expect(checkbox("Remote project")?.checked).toBe(false);
      expect(checkbox("Local project")?.checked).toBe(true);
      expect(snapshot.config.allowed_workspaces).toEqual([]);

      // A replacement runtime refreshes again, and its response wins over older reads.
      deferNext = true;
      await catalog({ ...ssh, state: "ready", generation: 2 });
      expect(context).toHaveBeenCalledTimes(3);
      contextResult = {
        workspaces: [
          localWorkspace,
          {
            ...remoteWorkspace,
            label: "Latest remote project",
            runtime_generation: 3,
          },
        ],
        errors: [],
      };
      await catalog({ ...ssh, state: "ready", generation: 3 });
      expect(context).toHaveBeenCalledTimes(4);
      await React.act(async () =>
        resolveStale({ workspaces: [localWorkspace], errors: [unavailable] }),
      );
      expect(container.textContent).not.toContain(unavailable);
      expect(checkbox("Latest remote project")?.checked).toBe(false);
      expect(checkbox("Local project")?.checked).toBe(true);

      // A saved permission update preserves the user's unchecked/checked draft.
      snapshot.config.allowed_workspaces = [remoteWorkspace];
      await catalog({ ...ssh, state: "ready", generation: 4 });
      expect(checkbox("Latest remote project")?.checked).toBe(true);
      expect(checkbox("Local project")?.checked).toBe(true);
      const retainedPeer = {
        ...remoteWorkspace,
        workspace_id: "retained-peer",
        label: "Peer remote project",
      };
      snapshot.config.allowed_workspaces = [remoteWorkspace, retainedPeer];
      contextResult = {
        workspaces: [localWorkspace],
        errors: [unavailable],
        connection_ids: [local.id, ssh.id],
        complete_connection_ids: [local.id],
      };
      await catalog({ ...ssh, state: "disconnected", generation: 5 });
      expect(checkbox("Latest remote project")).toBeUndefined();
      expect(container.textContent).toContain("remote-project");
      expect(
        container.querySelector<HTMLButtonElement>(
          `button[aria-label="Remove unavailable workspace ${remoteWorkspace.workspace_id} on ${remoteWorkspace.connection_id}"]`,
        )?.disabled,
      ).toBe(false);
      await React.act(async () =>
        container
          .querySelector<HTMLButtonElement>(
            `button[aria-label="Remove unavailable workspace ${remoteWorkspace.workspace_id} on ${remoteWorkspace.connection_id}"]`,
          )!
          .click(),
      );
      expect(
        container.querySelector(
          `button[aria-label="Remove unavailable workspace ${remoteWorkspace.workspace_id} on ${remoteWorkspace.connection_id}"]`,
        ),
      ).toBeNull();
      expect(
        container.querySelector(
          `button[aria-label="Remove unavailable workspace retained-peer on ${remoteWorkspace.connection_id}"]`,
        ),
      ).not.toBeNull();
      expect(checkbox("Local project")?.checked).toBe(true);
      contextResult = {
        workspaces: [localWorkspace, remoteWorkspace, retainedPeer],
        errors: [],
        connection_ids: [local.id, ssh.id],
        complete_connection_ids: [local.id, ssh.id],
      };
      await catalog({ ...ssh, state: "ready", generation: 6 });
      expect(checkbox("Remote project")?.checked).toBe(false);
      expect(checkbox("Peer remote project")?.checked).toBe(true);

      // Successful complete inventory removes the deleted saved grant, while
      // an unrelated unsaved local selection survives the pushed snapshot.
      snapshot.config.allowed_workspaces = [];
      contextResult = { ...contextResult, workspaces: [localWorkspace] };
      await catalog({ ...ssh, state: "ready", generation: 7 });
      expect(checkbox("Remote project")).toBeUndefined();
      expect(checkbox("Local project")?.checked).toBe(true);
      contextResult = {
        ...contextResult,
        workspaces: [localWorkspace, remoteWorkspace],
      };
      await catalog({ ...ssh, state: "ready", generation: 8 });
      expect(checkbox("Remote project")?.checked).toBe(false);
      expect(checkbox("Local project")?.checked).toBe(true);
    } finally {
      await React.act(async () => root.unmount());
      context.mockRestore();
      state.mockRestore();
      storeModule.__storeTesting.replaceState(previousStore);
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });

  test("Ranger ignores stale pruning after local or saved workspace grants change", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: browser.ResizeObserver,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      Event: browser.Event,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    const { createRoot } = await import("react-dom/client");
    const workspaceA = {
      connection_id: "local",
      workspace_id: "a",
      connection_label: "Local",
      label: "Project A",
      runtime_generation: 1,
    };
    const workspaceB = { ...workspaceA, workspace_id: "b", label: "Project B" };
    const refA = { connection_id: "local", workspace_id: "a" };
    const refB = { connection_id: "local", workspace_id: "b" };
    const snapshot: AssistantSnapshot = {
      instance_id: "bridge",
      revision: 1,
      config: {
        provider: "",
        model: "",
        credential_source: "assistant",
        allowed_workspaces: [refA],
      },
      providers: [],
      models: [],
      messages: [],
      running: false,
      error: null,
      auth: null,
    };
    const clientState: ReturnType<typeof assistant.useAssistantState> = {
      snapshot,
      loading: false,
      error: null,
      connectionStatus: "connected",
      supported: true,
      draft: "",
      draftMentions: [],
    };
    const state = spyOn(assistant, "useAssistantState").mockImplementation(
      () => clientState,
    );
    const readState = spyOn(assistant, "readAssistantState").mockImplementation(
      () => clientState,
    );
    const complete: AssistantWorkspaceCatalog = {
      workspaces: [workspaceA, workspaceB],
      errors: [],
      connection_ids: ["local"],
      complete_connection_ids: ["local"],
    };
    const oldListing = { ...complete, workspaces: [workspaceA] };
    const context = spyOn(bridge, "call").mockResolvedValue(complete);
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const render = async () => {
      await React.act(async () =>
        root.render(
          React.createElement(AssistantSettings, {
            section: "Workspace access",
          }),
        ),
      );
    };
    const checkboxB = () =>
      Array.from(
        container.querySelectorAll<HTMLLabelElement>(
          ".assistant-workspace-choice",
        ),
      )
        .find((label) => label.textContent?.includes("Project B"))
        ?.querySelector<HTMLInputElement>("input");
    const refresh = async () => {
      await React.act(async () =>
        container
          .querySelector<HTMLButtonElement>(
            '[aria-label="Refresh Ranger workspaces"]',
          )!
          .click(),
      );
    };
    const startOldRefresh = async () => {
      const pending = Promise.withResolvers<AssistantWorkspaceCatalog>();
      context.mockImplementationOnce(() => pending.promise);
      await refresh();
      return pending;
    };
    try {
      await render();
      expect(checkboxB()?.checked).toBe(false);
      const localRefresh = await startOldRefresh();
      await React.act(async () => checkboxB()!.click());
      expect(checkboxB()?.checked).toBe(true);
      await React.act(async () => localRefresh.resolve(oldListing));
      expect(checkboxB()).toBeUndefined();
      await refresh();
      expect(checkboxB()?.checked).toBe(true);
      expect(snapshot.config.allowed_workspaces).toEqual([refA]);

      // The draft already includes B, so this independently checks the saved
      // grants token rather than relying on a local draft change.
      const savedRefresh = await startOldRefresh();
      clientState.snapshot = {
        ...snapshot,
        revision: 2,
        config: { ...snapshot.config, allowed_workspaces: [refA, refB] },
      };
      await render();
      await React.act(async () => savedRefresh.resolve(oldListing));
      expect(checkboxB()).toBeUndefined();
      await refresh();
      expect(checkboxB()?.checked).toBe(true);
      expect(clientState.snapshot.config.allowed_workspaces).toEqual([
        refA,
        refB,
      ]);

      // A later complete listing may still prune an unchanged draft.
      context.mockResolvedValueOnce(oldListing);
      await refresh();
      await refresh();
      expect(checkboxB()?.checked).toBe(false);
    } finally {
      await React.act(async () => root.unmount());
      context.mockRestore();
      readState.mockRestore();
      state.mockRestore();
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });

  test("conversation map follows visible messages and preserves reading position across streamed updates", async () => {
    // Ranger's conversation is drawn by the agent chats' pieces (RangerChat):
    // its list is the shared .agent-history-chat, its messages are chat
    // bubbles; the map's jumps scroll that list alone, as before.
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const frames = new Map<number, FrameRequestCallback>();
    let frameId = 0;
    const requestFrame = (callback: FrameRequestCallback) => {
      frames.set(++frameId, callback);
      return frameId;
    };
    const cancelFrame = (id: number) => frames.delete(id);
    const observers = new Set<ResizeObserverStub>();
    class ResizeObserverStub {
      targets = new Set<Element>();
      constructor(public callback: () => void) {
        observers.add(this);
      }
      observe(target: Element) {
        this.targets.add(target);
      }
      unobserve(target: Element) {
        this.targets.delete(target);
      }
      disconnect() {
        observers.delete(this);
      }
    }
    Object.defineProperties(browser, {
      requestAnimationFrame: { value: requestFrame },
      cancelAnimationFrame: { value: cancelFrame },
      ResizeObserver: { value: ResizeObserverStub },
    });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: ResizeObserverStub,
      requestAnimationFrame: requestFrame,
      cancelAnimationFrame: cancelFrame,
      getComputedStyle: browser.getComputedStyle.bind(browser),
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      NodeFilter: browser.NodeFilter,
      Event: browser.Event,
      CustomEvent: browser.CustomEvent,
      DOMParser: browser.DOMParser,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    // A plain message box (no Vim editor to load).
    browser.localStorage.setItem("roamgate:vimKeys", "false");
    const flushFrames = async () => {
      for (let round = 0; round < 3; round += 1)
        await React.act(async () => {
          const pending = [...frames.values()];
          frames.clear();
          pending.forEach((callback) => callback(0));
        });
    };
    const { createRoot } = await import("react-dom/client");
    const { bridge } = await import("../api");
    const message = (id: string, text = id) => ({
      id,
      role: "user" as const,
      text,
      sent_at: "2026-10-04T00:00:00Z",
      tools: [],
      sources: [],
    });
    const clientState = {
      snapshot: {
        instance_id: "bridge",
        session_id: "session-one",
        revision: 1,
        config: {
          provider: "provider",
          model: "model",
          credential_source: "assistant",
          allowed_workspaces: [],
        },
        providers: [
          { id: "provider", label: "Provider", methods: [], configured: true },
        ],
        models: [{ id: "model", label: "Model", provider: "provider" }],
        messages: [
          message("short"),
          message("long"),
          message("third"),
          { ...message("last"), role: "assistant" },
        ],
        running: false,
        error: null,
        auth: null,
      } as AssistantSnapshot,
      loading: false,
      error: null,
      connectionStatus: "connected" as const,
      supported: true,
      draft: "",
      draftMentions: [],
    };
    const state = spyOn(assistant, "useAssistantState").mockImplementation(
      () => clientState,
    );
    const context = spyOn(bridge, "call").mockResolvedValue({ workspaces: [] });
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const bounds = new Map([
      ["short", { top: 0, height: 60 }],
      ["long", { top: 78, height: 480 }],
      ["third", { top: 576, height: 80 }],
      ["last", { top: 674, height: 220 }],
    ]);
    let position = 0;
    let panelMobile = false;
    let conversationWidth = 380;
    const listHeight = () => 200;
    const scrollHeight = () =>
      Math.max(
        listHeight(),
        ...[...bounds.values()].map((rect) => rect.top + rect.height + 12),
      );
    const list = () =>
      container.querySelector<HTMLDivElement>(
        ".assistant-panel .agent-history-chat",
      )!;
    const wave = () =>
      container.querySelector<HTMLDivElement>(".conversation-minimap-track")!;
    const layout = () => {
      const scroller = list();
      if (!scroller) return;
      const frame = scroller.parentElement!;
      Object.defineProperty(frame, "clientWidth", {
        configurable: true,
        get: () => conversationWidth,
      });
      Object.defineProperties(scroller, {
        clientHeight: { configurable: true, get: listHeight },
        offsetHeight: { configurable: true, get: listHeight },
        scrollHeight: { configurable: true, get: scrollHeight },
        scrollTop: {
          configurable: true,
          get: () => Math.min(position, scrollHeight() - listHeight()),
          set: (next: number) => {
            position = Math.max(
              0,
              Math.min(next, scrollHeight() - listHeight()),
            );
          },
        },
      });
      scroller.getBoundingClientRect = () =>
        new browser.DOMRect(100, 200, 300, listHeight()) as DOMRect;
      scroller
        .querySelectorAll<HTMLElement>(".agent-history-chat-message")
        .forEach((section) => {
          const id = section.dataset.entryId!;
          section.getBoundingClientRect = () => {
            const rect = bounds.get(id)!;
            return new browser.DOMRect(
              100,
              200 + rect.top - position,
              300,
              rect.height,
            ) as DOMRect;
          };
        });
      if (wave())
        wave().getBoundingClientRect = () =>
          (wave().getAttribute("aria-orientation") === "horizontal"
            ? new browser.DOMRect(100, 410, 300, 32)
            : new browser.DOMRect(410, 250, 26, 160)) as DOMRect;
    };
    const render = async () => {
      await React.act(async () =>
        root.render(
          React.createElement(AssistantPanel, {
            onOpenSettings() {},
            open: true,
            floating: true,
            mobile: panelMobile,
            onClose() {},
            onToggleFloating() {},
            onOpenSource() {},
          }),
        ),
      );
      layout();
      // As a browser does once observed elements are laid out.
      await React.act(async () =>
        observers.forEach((observer) => observer.callback()),
      );
      await flushFrames();
      layout();
    };
    const scroll = async (top: number) => {
      await React.act(async () => {
        list().scrollTop = top;
        list().dispatchEvent(new browser.Event("scroll") as unknown as Event);
      });
      await flushFrames();
    };
    const resize = async (width: number) => {
      conversationWidth = width;
      await React.act(async () =>
        observers.forEach((observer) => observer.callback()),
      );
      await flushFrames();
      layout();
    };
    const key = async (value: string) => {
      const event = new browser.KeyboardEvent("keydown", {
        key: value,
        bubbles: true,
        cancelable: true,
      });
      await React.act(async () =>
        wave().dispatchEvent(event as unknown as Event),
      );
      expect(event.defaultPrevented).toBe(true);
      await scroll(position);
    };
    const visible = () =>
      Array.from(
        container.querySelectorAll<HTMLElement>(
          ".conversation-minimap-mark.is-visible",
        ),
        (mark) => mark.dataset.entryId,
      );
    const stream = async () => {
      clientState.snapshot = {
        ...clientState.snapshot,
        running: true,
        messages: clientState.snapshot.messages.map((entry, index, all) =>
          index === all.length - 1
            ? { ...entry, text: `${entry.text} streamed` }
            : entry,
        ),
      };
      await render();
      await React.act(async () =>
        observers.forEach((observer) => observer.callback()),
      );
      await flushFrames();
    };
    const pointAt = (index: number) =>
      250 + ((index + 0.5) / clientState.snapshot.messages.length) * 160;
    const horizontalPointAt = (index: number) =>
      100 + ((index + 0.5) / clientState.snapshot.messages.length) * 300;
    try {
      await render();
      // A narrow conversation lays the map flat; it opens at the end.
      expect(wave().getAttribute("aria-orientation")).toBe("horizontal");
      expect(position).toBe(scrollHeight() - listHeight());
      await resize(800);
      expect(wave().getAttribute("aria-orientation")).toBe("vertical");
      await scroll(200);
      expect(visible()).toEqual(["long"]);
      expect(wave().getAttribute("aria-valuenow")).toBe("2");

      // A mark jumps to its message, the map keeping the focus.
      await React.act(async () =>
        wave().dispatchEvent(
          new browser.MouseEvent("click", {
            clientY: pointAt(1),
            bubbles: true,
          }) as unknown as Event,
        ),
      );
      await scroll(position);
      expect(position).toBe(66);
      expect(document.activeElement).toBe(wave());
      // A reply streaming under the reader does not move what is read.
      bounds.get("last")!.height += 100;
      await stream();
      expect(position).toBe(66);
      expect(visible()).toEqual(["long"]);
      await key("Home");
      expect(position).toBe(0);
      await key("ArrowDown");
      expect(position).toBe(66);
      await key("End");
      expect(position).toBe(662);
      // At the end, the streamed reply is followed.
      await scroll(scrollHeight());
      bounds.get("last")!.height += 100;
      await stream();
      expect(position).toBe(scrollHeight() - listHeight());
      expect(visible()).toEqual(["last"]);

      // Narrow again: flat, and the place is kept.
      await resize(600);
      expect(wave().getAttribute("aria-orientation")).toBe("horizontal");
      expect(
        container.querySelector(".conversation-minimap.is-horizontal"),
      ).not.toBeNull();
      expect(position).toBe(scrollHeight() - listHeight());
      await resize(601);
      expect(wave().getAttribute("aria-orientation")).toBe("vertical");
      await scroll(66);
      await resize(600);
      expect(position).toBe(66);
      await React.act(async () =>
        wave().dispatchEvent(
          new browser.PointerEvent("pointermove", {
            clientX: horizontalPointAt(2),
            clientY: 425,
            pointerType: "mouse",
            bubbles: true,
          }) as unknown as Event,
        ),
      );
      expect(
        container.querySelector("[role='tooltip']")?.textContent,
      ).toContain("third");
      // The flat strip centers its preview instead of tracking the mark.
      expect(
        container
          .querySelector<HTMLElement>("[role='tooltip']")
          ?.style.getPropertyValue("--preview-position"),
      ).toBe("");

      // A phone always lays the map flat.
      await resize(601);
      expect(wave().getAttribute("aria-orientation")).toBe("vertical");
      panelMobile = true;
      await render();
      expect(wave().getAttribute("aria-orientation")).toBe("horizontal");
      panelMobile = false;
      await render();
      await flushFrames();
      expect(wave().getAttribute("aria-orientation")).toBe("vertical");

      // A new session starts at its end, its map its own.
      clientState.snapshot = {
        ...clientState.snapshot,
        running: false,
        session_id: "session-two",
        messages: [
          message("new-session", "New session message"),
          { ...message("new-reply", "New reply"), role: "assistant" },
        ],
      };
      bounds.clear();
      bounds.set("new-session", { top: 0, height: 300 });
      bounds.set("new-reply", { top: 318, height: 100 });
      await render();
      expect(position).toBe(scrollHeight() - listHeight());
      expect(
        Array.from(
          container.querySelectorAll<HTMLElement>(".conversation-minimap-mark"),
          (mark) => mark.dataset.entryId,
        ),
      ).toEqual(["new-session", "new-reply"]);
      expect(container.querySelector("[role='tooltip']")).toBeNull();
      // No conversation, no map.
      clientState.snapshot = { ...clientState.snapshot, messages: [] };
      await render();
      expect(wave()).toBeNull();
    } finally {
      await React.act(async () => root.unmount());
      state.mockRestore();
      context.mockRestore();
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });

  test("a sent message's @mentions show as text and open what they name, or say it is gone", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      navigator: browser.navigator,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: class {
        observe() {}
        disconnect() {}
      },
      requestAnimationFrame: (callback: FrameRequestCallback) =>
        setTimeout(() => callback(0), 0),
      cancelAnimationFrame: (id: number) => clearTimeout(id),
      getComputedStyle: browser.getComputedStyle.bind(browser),
      HTMLElement: browser.HTMLElement,
      Element: browser.Element,
      Node: browser.Node,
      NodeFilter: browser.NodeFilter,
      Event: browser.Event,
      CustomEvent: browser.CustomEvent,
      DOMParser: browser.DOMParser,
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    browser.localStorage.setItem("roamgate:vimKeys", "false");
    const { createRoot } = await import("react-dom/client");
    const workspace = {
      connection_id: "local",
      workspace_id: "project",
      runtime_generation: 1,
      connection_label: "Mac",
      label: "Project",
    };
    const agent = {
      ...workspace,
      kind: "agent" as const,
      workspace_label: workspace.label,
      label: "Codex / Project",
      agent: "codex",
      pane_id: "pane-one",
      terminal_id: "terminal-one",
      agent_identity: "a".repeat(64),
    };
    const unsafe = {
      ...workspace,
      kind: "workspace" as const,
      workspace_label: workspace.label,
      label: "<script>unsafe</script>",
    };
    const text = `Explain @${unsafe.label} and @${agent.label}`;
    const unsafeStart = text.indexOf("@<");
    const agentStart = text.indexOf("@Codex");
    const snapshot = {
      instance_id: "bridge",
      revision: 1,
      session_id: "session-one",
      config: {
        provider: "provider",
        model: "model",
        credential_source: "assistant",
        allowed_workspaces: [workspace],
      },
      providers: [
        { id: "provider", label: "Provider", configured: true, methods: [] },
      ],
      models: [{ id: "model", provider: "provider", label: "Model" }],
      running: false,
      error: null,
      auth: null,
      messages: [
        {
          id: "message",
          role: "user",
          text,
          sent_at: "2026-10-08T00:00:00Z",
          tools: [],
          sources: [],
          mentions: [
            {
              ...unsafe,
              start: unsafeStart,
              end: unsafeStart + unsafe.label.length + 1,
            },
            {
              ...agent,
              start: agentStart,
              end: agentStart + agent.label.length + 1,
            },
          ],
        },
      ],
    } as AssistantSnapshot;
    const spies: { mockRestore: () => void }[] = [
      spyOn(assistant, "useAssistantState").mockReturnValue({
        snapshot,
        draft: "",
        draftMentions: [],
        loading: false,
        supported: true,
        connectionStatus: "connected",
        error: null,
      }),
      spyOn(bridge, "call").mockResolvedValue({
        workspaces: [workspace],
        errors: [],
      }),
    ];
    const catalog = spyOn(assistant, "getAssistantMentions");
    spies.push(catalog);
    const opened = mock(() => {});
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    try {
      await React.act(async () =>
        root.render(
          React.createElement(AssistantPanel, {
            onOpenSettings() {},
            open: true,
            floating: true,
            mobile: false,
            onClose() {},
            onToggleFloating() {},
            onOpenSource: opened,
          }),
        ),
      );
      await React.act(
        async () => new Promise((resolve) => setTimeout(resolve, 0)),
      );
      // What was typed shows as typed: a label is never markup.
      expect(container.querySelector("script")).toBeNull();
      expect(
        container.querySelector(".agent-history-chat-message.is-user")
          ?.textContent,
      ).toContain(text);
      const mentions = () =>
        Array.from(
          container.querySelectorAll<HTMLButtonElement>(
            ".assistant-message-mention",
          ),
        );
      expect(mentions().map((button) => button.textContent)).toEqual([
        `@${unsafe.label}`,
        `@${agent.label}`,
      ]);
      // A reference that no longer matches what is there opens nothing.
      catalog.mockResolvedValue({
        targets: [{ ...agent, agent_identity: "b".repeat(64) }],
        errors: [],
      });
      await React.act(async () => mentions()[1]!.click());
      await React.act(
        async () => new Promise((resolve) => setTimeout(resolve, 0)),
      );
      expect(opened).not.toHaveBeenCalled();
      expect(container.querySelector('[role="alert"]')?.textContent).toContain(
        "reference is no longer available",
      );
      catalog.mockResolvedValue({ targets: [agent], errors: [] });
      await React.act(async () => mentions()[1]!.click());
      await React.act(
        async () => new Promise((resolve) => setTimeout(resolve, 0)),
      );
      expect(opened).toHaveBeenCalledWith(
        expect.objectContaining({
          kind: "history",
          connection_id: "local",
          workspace_id: "project",
          runtime_generation: 1,
          pane_id: "pane-one",
        }),
      );
    } finally {
      await React.act(async () => root.unmount());
      for (const spy of spies.reverse()) spy.mockRestore();
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  });

  test("action cards preserve proposals, focus, confirmation guards and terminal results", async () => {
    const { Window } = await import("happy-dom");
    const browser = new Window({ url: "http://localhost" });
    const originals = new Map<string, PropertyDescriptor | undefined>();
    for (const [key, value] of Object.entries({
      window: browser,
      document: browser.document,
      localStorage: browser.localStorage,
      sessionStorage: browser.sessionStorage,
      MutationObserver: browser.MutationObserver,
      ResizeObserver: browser.ResizeObserver,
      navigator: browser.navigator,
      HTMLElement: browser.HTMLElement,
      HTMLButtonElement: browser.HTMLButtonElement,
      HTMLInputElement: browser.HTMLInputElement,
      HTMLTextAreaElement: browser.HTMLTextAreaElement,
      Element: browser.Element,
      Node: browser.Node,
      Event: browser.Event,
      NodeFilter: browser.NodeFilter,
      CustomEvent: browser.CustomEvent,
      getComputedStyle: browser.getComputedStyle.bind(browser),
      requestAnimationFrame: browser.requestAnimationFrame.bind(browser),
      cancelAnimationFrame: browser.cancelAnimationFrame.bind(browser),
      IS_REACT_ACT_ENVIRONMENT: true,
    })) {
      originals.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
    const { createRoot } = await import("react-dom/client");
    const { bridge } = await import("../api");
    const workspace = {
      connection_id: "local",
      workspace_id: "project",
      connection_label: "Local host",
      label: "Project",
      runtime_generation: 2,
    };
    const unsafe = '<img src=x onerror="bad()">\n<script>bad()</script>\nEND';
    const proposal: AssistantAction = {
      connection_id: workspace.connection_id,
      workspace_id: workspace.workspace_id,
      connection_label: workspace.connection_label,
      workspace_label: workspace.label,
      runtime_generation: workspace.runtime_generation,
      id: "prompt-action",
      kind: "send_prompt",
      status: "pending",
      created_at: "2026-10-03T00:00:00Z",
      params: {
        pane_id: "pane-one",
        terminal_id: "internal-terminal",
        prompt: unsafe,
        ["__proto__"]: "Unknown field value",
      },
      summary: "Send the following text to the selected agent",
      detail: "",
    };
    const proposals: AssistantAction[] = [
      proposal,
      {
        ...proposal,
        id: "workspace-action",
        kind: "create_workspace",
        params: { cwd: "/projects/new", label: "New project" },
      },
      {
        ...proposal,
        id: "worktree-action",
        kind: "create_worktree",
        status: "uncertain",
        params: {
          cwd: "/projects/repo",
          branch: "review/change",
          base: "Latest origin default branch",
          setup_hook: unsafe,
          setup_hook_enabled: "true",
        },
        detail: "Connection lost. Check the target before proposing again.",
      },
      {
        ...proposal,
        id: "tab-action",
        kind: "create_tab",
        params: {
          cwd: "/projects/repo",
          tab_id: "tab-original",
          pane_id: "pane-original",
          terminal_id: "terminal-original",
        },
        summary: "Create a terminal tab in Project",
      },
      {
        ...proposal,
        id: "split-action",
        kind: "split_pane",
        status: "succeeded",
        params: {
          cwd: "/projects/repo",
          tab_id: "tab-original",
          pane_id: "pane-original",
          terminal_id: "terminal-original",
          direction: "right",
        },
        summary: "Split the source pane to the right",
        detail:
          "Created pane pane-new with terminal terminal-new in tab tab-original.",
      },
      {
        ...proposal,
        id: "agent-action",
        kind: "start_agent",
        status: "failed",
        params: { agent: "pi", pane_id: "pane-two", prompt: "Review now" },
        detail: "Agent could not start: <b>unavailable</b>",
      },
    ];
    const snapshot: AssistantSnapshot = {
      instance_id: "bridge",
      revision: 1,
      config: {
        provider: "provider",
        model: "model",
        credential_source: "assistant",
        allowed_workspaces: [workspace],
      },
      providers: [
        { id: "provider", label: "Provider", methods: [], configured: true },
      ],
      models: [{ id: "model", label: "Model", provider: "provider" }],
      messages: [
        {
          id: "answer",
          role: "assistant",
          text: "",
          sent_at: proposal.created_at,
          tools: [
            { id: "read", name: "workspace_status", status: "completed" },
          ],
          sources: [
            {
              ...workspace,
              id: "source",
              kind: "status",
              title: "Project status",
              read_at: proposal.created_at,
            },
          ],
          actions: proposals,
        },
      ],
      running: false,
      error: null,
      auth: null,
    };
    const clientState = {
      snapshot,
      loading: false,
      error: null,
      connectionStatus: "connected",
      supported: true,
      draft: "Next question",
      draftMentions: [],
    };
    // The chat's box: a plain one (no Vim keys), holding the next question
    // in this chat and the one it becomes once saved.
    window.localStorage.setItem("roamgate:vimKeys", "false");
    for (const session of ["", "00000000-0000-4000-8000-000000000001"])
      writeTerminalComposerDraft(
        `ranger:${snapshot.instance_id}:${session}`,
        "Next question",
      );
    let contextWorkspaces = [workspace];
    let acknowledge: (snapshot: AssistantSnapshot) => void = () => {};
    const call = spyOn(assistant, "callAssistant").mockImplementation(
      async (action) => {
        if (action === "action.confirm")
          return new Promise<AssistantSnapshot>((resolve) => {
            acknowledge = resolve;
          });
        return clientState.snapshot;
      },
    );
    const send = spyOn(assistant, "sendAssistant").mockResolvedValue();
    const state = spyOn(assistant, "useAssistantState").mockImplementation(
      () => clientState as ReturnType<typeof assistant.useAssistantState>,
    );
    const readState = spyOn(assistant, "readAssistantState").mockImplementation(
      () => clientState as ReturnType<typeof assistant.readAssistantState>,
    );
    const context = spyOn(bridge, "call").mockImplementation(async (method) => {
      expect(method).toBe("bridge.assistant.context");
      return { workspaces: contextWorkspaces };
    });
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    const terminal = document.createElement("textarea");
    document.body.append(terminal);
    const terminalFrame = () => {
      if (!terminalFocusBlockedByOverlay(document.activeElement, document))
        terminal.focus();
    };
    let panelOpen = true;
    let panelFloating = true;
    let panelMobile = false;
    let panelKey = "configured";
    let panelInputTarget: HTMLElement | null = null;
    const close = mock(() => {
      panelOpen = false;
    });
    const toggleFloating = mock(() => {
      panelFloating = !panelFloating;
    });
    const openSource = mock(() => {});
    const openSettings = mock(() => {});
    let preferences: AssistantSection | null = null;
    const render = async () => {
      await React.act(async () =>
        root.render(
          React.createElement(
            React.Fragment,
            null,
            React.createElement(AssistantPanel, {
              onOpenSettings: openSettings,
              preferencesOpen: !!preferences,
              key: panelKey,
              open: panelOpen,
              floating: panelFloating,
              mobile: panelMobile,
              mobileInputTarget: panelInputTarget,
              onClose: close,
              onToggleFloating: toggleFloating,
              onOpenSource: openSource,
            }),
            preferences
              ? React.createElement(
                  "div",
                  { className: "configuration-page" },
                  React.createElement(AssistantSettings, {
                    section: preferences,
                  }),
                )
              : null,
          ),
        ),
      );
    };
    const showPreferences = async (section: AssistantSection | null) => {
      preferences = section;
      await render();
    };
    const button = (label: string, parent: ParentNode = container) => {
      const found = Array.from(
        parent.querySelectorAll<HTMLButtonElement>("button"),
      ).find(
        (item) =>
          item.getAttribute("aria-label") === label ||
          item.textContent?.trim() === label,
      );
      if (!found) throw new Error(`Missing button ${label}`);
      return found;
    };
    const card = (name: string) =>
      container.querySelector<HTMLElement>(`[aria-label="${name} proposal"]`)!;
    const setStatus = (id: string, status: AssistantAction["status"]) => {
      clientState.snapshot = {
        ...clientState.snapshot,
        messages: clientState.snapshot.messages.map((message) => ({
          ...message,
          actions: message.actions?.map((action) =>
            action.id === id ? { ...action, status } : action,
          ),
        })),
      };
    };
    try {
      await render();
      const activity = () =>
        container.querySelector<HTMLDetailsElement>(".assistant-tools")!;
      const toggleActivity = () => activity().querySelector("summary")!.click();
      expect(activity().open).toBe(false);
      expect(
        activity().querySelector(".assistant-sources button"),
      ).not.toBeNull();
      await React.act(async () => toggleActivity());
      expect(activity().open).toBe(true);
      const recorded = clientState.snapshot.messages[0];
      const originalTools = recorded.tools;
      const originalSources = recorded.sources;
      const toolDetails = () =>
        activity().querySelector<HTMLDetailsElement>(
          ".assistant-tool-details",
        )!;
      expect(toolDetails().open).toBe(false);
      await React.act(async () =>
        toolDetails().querySelector("summary")!.click(),
      );
      expect(toolDetails().open).toBe(true);
      expect(toolDetails().textContent).toContain(
        "Call details are unavailable.",
      );
      recorded.tools = [
        {
          ...originalTools[0],
          arguments: JSON.stringify(
            { connection_id: "local", workspace_id: "w1" },
            null,
            2,
          ),
          output: unsafe,
        },
        {
          id: "tasks",
          name: "list_ranger_tasks",
          status: "completed",
          arguments: "{}",
          output: "[]",
        },
      ];
      await render();
      expect(toolDetails().open).toBe(true);
      expect(
        Array.from(
          toolDetails().querySelectorAll("pre"),
          (item) => item.textContent,
        ),
      ).toEqual([recorded.tools[0].arguments!, unsafe]);
      expect(toolDetails().querySelector("img, script")).toBeNull();
      expect(toolDetails().textContent).toContain("Arguments");
      expect(toolDetails().textContent).toContain("Result");
      const taskDetails = activity().querySelectorAll<HTMLDetailsElement>(
        ".assistant-tool-details",
      )[1];
      expect(taskDetails.open).toBe(false);
      await React.act(async () =>
        taskDetails.querySelector("summary")!.click(),
      );
      expect(taskDetails.open).toBe(true);
      expect(toolDetails().open).toBe(true);
      recorded.tools[0].status = "failed";
      await render();
      expect(toolDetails().open).toBe(true);
      expect(toolDetails().textContent).toContain("Error");
      expect(toolDetails().querySelector(".assistant-hint")).toBeNull();
      recorded.tools[0].output = undefined;
      await render();
      expect(toolDetails().textContent).toContain("Result unavailable.");
      recorded.tools[0].status = "running";
      await render();
      expect(toolDetails().textContent).toContain("Result pending.");
      for (const [kind, label] of [
        ["status", "Workspace status"],
        ["diff", "Workspace changes"],
        ["terminal", "Terminal output"],
        ["history", "Agent history"],
      ] as const) {
        recorded.tools = [
          { id: "read", name: `workspace_${kind}`, status: "completed" },
        ];
        recorded.sources = [{ ...originalSources[0], kind }];
        await render();
        expect(activity().querySelector("li")!.textContent).toContain(label);
        const sourceButton = activity().querySelector<HTMLButtonElement>(
          ".assistant-sources button",
        )!;
        expect(sourceButton.textContent).toContain(label);
        await React.act(async () => sourceButton.click());
        expect(openSource).toHaveBeenLastCalledWith(recorded.sources[0]);
      }
      recorded.tools = [{ ...originalTools[0], status: "failed" }];
      recorded.sources = [];
      await render();
      expect(activity().querySelector(".is-failed")!.textContent).toBe(
        "failed",
      );
      expect(activity().querySelector(".assistant-sources")).toBeNull();
      const unknownTools = [
        "__proto__",
        "constructor",
        "toString",
        "unknown_tool",
      ];
      recorded.tools = unknownTools.map((name) => ({
        id: name,
        name,
        status: "failed",
      }));
      await render();
      expect(
        Array.from(
          activity().querySelectorAll("li"),
          (item) => item.querySelector("span")!.textContent,
        ),
      ).toEqual(unknownTools);
      recorded.tools = ["list_ranger_tasks", "send_user_notification"].map(
        (name) => ({ id: name, name, status: "completed" }),
      );
      await render();
      expect(
        Array.from(
          activity().querySelectorAll("li"),
          (item) => item.querySelector("span")!.textContent,
        ),
      ).toEqual(["Ranger tasks", "Notification"]);
      recorded.tools = originalTools;
      recorded.sources = originalSources;
      await render();
      expect(activity().open).toBe(true);
      clientState.snapshot.running = true;
      await render();
      await React.act(async () => toggleActivity());
      expect(activity().open).toBe(false);
      await React.act(async () => toggleActivity());
      expect(activity().open).toBe(true);
      clientState.snapshot.running = false;
      await render();
      expect(activity().open).toBe(false);
      await React.act(async () => toggleActivity());
      await render();
      expect(activity().open).toBe(true);
      await React.act(async () =>
        activity()
          .querySelector<HTMLButtonElement>(".assistant-sources button")!
          .click(),
      );
      expect(openSource).toHaveBeenCalledWith(snapshot.messages[0].sources[0]);
      clientState.snapshot.messages[0].tools = [];
      await render();
      expect(activity().querySelector("summary")!.textContent).toContain(
        "Work performed (1)",
      );
      await React.act(async () => toggleActivity());
      await React.act(async () => button("Maximize Ranger").click());
      expect(
        container.querySelector(".assistant-panel.is-maximized"),
      ).not.toBeNull();
      expect(button("Restore Ranger").getAttribute("aria-pressed")).toBe(
        "true",
      );
      expect(container.querySelector('[aria-label="Pin Ranger"]')).toBeNull();
      expect(container.querySelector('[aria-label="Float Ranger"]')).toBeNull();
      expect(container.querySelector("textarea")?.value).toBe("Next question");
      expect(call).not.toHaveBeenCalled();
      expect(send).not.toHaveBeenCalled();
      await React.act(async () => button("Close Ranger").click());
      await render();
      expect(container.querySelector(".assistant-panel")).toBeNull();
      panelOpen = true;
      await render();
      expect(
        container.querySelector(".assistant-panel.is-maximized"),
      ).not.toBeNull();
      expect(container.querySelector("textarea")?.value).toBe("Next question");
      await React.act(async () => button("Restore Ranger").click());
      expect(
        container.querySelector(".assistant-panel.is-floating"),
      ).not.toBeNull();
      expect(
        container.querySelector(".assistant-panel.is-maximized"),
      ).toBeNull();
      expect(button("Pin Ranger")).toBeDefined();

      panelFloating = false;
      Object.defineProperty(container, "clientWidth", { value: 1280 });
      await render();
      const panel = container.querySelector<HTMLElement>(".assistant-panel")!;
      const panelWidth = () =>
        Number.parseFloat(
          panel.style.getPropertyValue("--assistant-panel-width"),
        );
      const resizer = () =>
        container.querySelector<HTMLElement>('[aria-label="Resize Ranger"]');
      expect(panelWidth()).toBe(380);
      const handle = resizer()!;
      const capture = new Set<number>();
      handle.setPointerCapture = (id) => {
        capture.add(id);
      };
      handle.hasPointerCapture = (id) => capture.has(id);
      handle.releasePointerCapture = (id) => {
        capture.delete(id);
      };
      Object.defineProperty(panel, "offsetWidth", { get: panelWidth });
      panel.getBoundingClientRect = () =>
        ({ width: panelWidth() * 1.5 }) as DOMRect;
      const pointer = async (type: string, x: number) => {
        await React.act(async () => {
          handle.dispatchEvent(
            new window.PointerEvent(type, {
              bubbles: true,
              pointerId: 1,
              button: 0,
              clientX: x,
            }),
          );
        });
      };
      await pointer("pointerdown", 900);
      await pointer("pointermove", 720);
      expect(panelWidth()).toBe(500);
      await pointer("pointerup", 720);
      expect(capture.size).toBe(0);
      await pointer("pointermove", 0);
      expect(panelWidth()).toBe(500);
      await pointer("pointerdown", 720);
      capture.clear();
      await pointer("pointermove", 0);
      expect(panelWidth()).toBe(500);
      await pointer("pointerdown", 720);
      await pointer("pointercancel", 720);
      await pointer("pointermove", 0);
      expect(panelWidth()).toBe(500);
      const resizeKey = async (key: string) => {
        await React.act(async () => {
          handle.dispatchEvent(
            new window.KeyboardEvent("keydown", {
              bubbles: true,
              cancelable: true,
              key,
            }),
          );
        });
      };
      await resizeKey("Home");
      expect(panelWidth()).toBe(300);
      await resizeKey("ArrowRight");
      expect(panelWidth()).toBe(300);
      await resizeKey("End");
      expect(panelWidth()).toBe(1032);
      await resizeKey("ArrowLeft");
      expect(panelWidth()).toBe(1032);
      await resizeKey("ArrowRight");
      expect(panelWidth()).toBe(1008);
      panelFloating = true;
      await render();
      expect(panelWidth()).toBe(1008);
      expect(resizer()).toBeNull();
      panelFloating = false;
      await render();
      expect(panelWidth()).toBe(1008);
      await React.act(async () =>
        resizer()!.dispatchEvent(
          new window.MouseEvent("dblclick", { bubbles: true }),
        ),
      );
      expect(panelWidth()).toBe(380);
      await React.act(async () => button("Maximize Ranger").click());
      expect(resizer()).toBeNull();
      await React.act(async () =>
        button("Restore Ranger").dispatchEvent(
          new window.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
          }),
        ),
      );
      expect(
        container.querySelector(".assistant-panel.is-maximized"),
      ).toBeNull();
      expect(
        container.querySelector(".assistant-panel.is-floating"),
      ).toBeNull();
      expect(close).toHaveBeenCalledTimes(1);
      await React.act(async () => button("Maximize Ranger").click());
      expect(container.querySelector('[aria-label="Float Ranger"]')).toBeNull();
      await React.act(async () => button("Restore Ranger").click());
      await React.act(async () => button("Float Ranger").click());
      await render();
      expect(toggleFloating).toHaveBeenCalledTimes(1);
      expect(
        container.querySelector(".assistant-panel.is-maximized"),
      ).toBeNull();
      expect(
        container.querySelector(".assistant-panel.is-floating"),
      ).not.toBeNull();
      panelMobile = true;
      await render();
      expect(resizer()).toBeNull();
      expect(
        container.querySelector('[aria-label="Maximize Ranger"]'),
      ).toBeNull();
      expect(
        container.querySelector(".assistant-panel.is-mobile"),
      ).not.toBeNull();
      const headerControls = () =>
        container.querySelector<HTMLElement>(".assistant-panel-meta")!;
      expect(headerControls().hidden).toBe(false);
      expect(container.querySelector(".assistant-chat-toolbar")).toBeNull();
      await React.act(async () => button("Ranger settings").click());
      expect(openSettings).toHaveBeenLastCalledWith(
        "Models & credentials",
        button("Ranger settings"),
      );
      expect(container.querySelector(".assistant-settings")).toBeNull();
      expect(headerControls().hidden).toBe(false);

      const composer = container.querySelector<HTMLTextAreaElement>(
        '[aria-label="Message Ranger"]',
      )!;
      composer.focus();
      composer.setSelectionRange(2, 5);
      expect(container.querySelector('[aria-label="Chat model"]')).toBeNull();
      await React.act(async () => button("Ranger model settings").click());
      const modelPopup = document.querySelector(".assistant-model-popover")!;
      expect(modelPopup).not.toBeNull();
      expect(container.contains(modelPopup)).toBe(false);
      expect(
        modelPopup.querySelector('[aria-label="Chat model"]'),
      ).not.toBeNull();
      expect(
        modelPopup.querySelector('[aria-label="Thinking effort"]'),
      ).not.toBeNull();
      const closesBeforeModelEscape = close.mock.calls.length;
      await React.act(async () =>
        button("Chat model", modelPopup).dispatchEvent(
          new window.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
          }),
        ),
      );
      expect(document.querySelector(".assistant-model-popover")).toBeNull();
      // Radix restores focus after the closing portal has unmounted.
      await React.act(async () => {
        await new Promise((resolve) => window.setTimeout(resolve, 0));
      });
      expect(container.querySelector('[aria-label="Message Ranger"]')).toBe(
        composer,
      );
      expect(composer.value).toBe("Next question");
      expect(composer.selectionStart).toBe(2);
      expect(composer.selectionEnd).toBe(5);
      expect(document.activeElement === composer).toBe(true);
      expect(close).toHaveBeenCalledTimes(closesBeforeModelEscape);
      panelInputTarget = document.createElement("div");
      document.body.append(panelInputTarget);
      await render();
      expect(
        container.querySelector('[aria-label="Message Ranger"]'),
      ).toBeNull();
      expect(
        panelInputTarget.querySelector<HTMLTextAreaElement>(
          '[aria-label="Message Ranger"]',
        )?.value,
      ).toBe("Next question");
      await React.act(async () => button("Tasks").click());
      expect(panelInputTarget.childElementCount).toBe(0);
      await React.act(async () => button("Chat").click());
      expect(
        panelInputTarget.querySelector<HTMLTextAreaElement>(
          '[aria-label="Message Ranger"]',
        )?.value,
      ).toBe("Next question");
      await React.act(async () => button("Send", panelInputTarget!).click());
      expect(send).toHaveBeenLastCalledWith("Next question", [
        {
          connection_id: workspace.connection_id,
          workspace_id: workspace.workspace_id,
        },
      ]);
      send.mockClear();
      panelOpen = false;
      await render();
      expect(panelInputTarget.childElementCount).toBe(0);
      panelOpen = true;
      panelInputTarget.remove();
      panelInputTarget = null;
      panelMobile = false;
      await render();
      clientState.snapshot = {
        ...clientState.snapshot,
        tasks: [],
        session_id: "00000000-0000-4000-8000-000000000001",
        sessions: [
          {
            id: "00000000-0000-4000-8000-000000000001",
            title: "Current chat",
            created_at: proposal.created_at,
            updated_at: proposal.created_at,
            message_count: 1,
          },
        ],
      };
      await render();
      // Search, History and New chat.
      expect(
        container.querySelectorAll(".assistant-chat-toolbar button"),
      ).toHaveLength(3);
      await React.act(async () => button("Ranger chat history").click());
      expect(
        container.querySelector('[aria-label="Saved Ranger chats"]'),
      ).not.toBeNull();
      expect(container.querySelector(".assistant-chat-toolbar")).toBeNull();
      expect(
        container.querySelector('[aria-label="Message Ranger"]'),
      ).toBeNull();
      await React.act(async () => button("Close Ranger chat history").click());
      expect(
        container.querySelector('[aria-label="Message Ranger"]')?.textContent,
      ).toBe("Next question");
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Message Ranger",
      );
      await React.act(async () => button("Ranger chat history").click());
      await React.act(async () =>
        document.activeElement!.dispatchEvent(
          new window.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
          }),
        ),
      );
      expect(container.querySelector(".assistant-chat-history")).toBeNull();
      expect(close).toHaveBeenCalledTimes(1);
      await React.act(async () => button("Ranger chat history").click());
      await React.act(async () => button("Chat").click());
      expect(container.querySelector(".assistant-chat-history")).toBeNull();
      await React.act(async () => button("Tasks").click());
      expect(
        container.querySelector('[aria-label="Ranger tasks"]'),
      ).not.toBeNull();
      expect(
        container.querySelector('[aria-label="Message Ranger"]'),
      ).toBeNull();
      await React.act(async () => button("New task").click());
      const taskForm = container.querySelector<HTMLFormElement>(
        '[aria-label="Create task"]',
      )!;
      const taskName = taskForm.querySelector<HTMLInputElement>(
        '[aria-label="Task name"]',
      )!;
      const taskPrompt = taskForm.querySelector<HTMLTextAreaElement>(
        '[aria-label="Task prompt"]',
      )!;
      await React.act(async () => {
        Object.getOwnPropertyDescriptor(
          browser.HTMLInputElement.prototype,
          "value",
        )!.set!.call(taskName, "Keep my task draft");
        taskName.dispatchEvent(new Event("input", { bubbles: true }));
        Object.getOwnPropertyDescriptor(
          browser.HTMLTextAreaElement.prototype,
          "value",
        )!.set!.call(taskPrompt, "Read status tomorrow");
        taskPrompt.dispatchEvent(new Event("input", { bubbles: true }));
      });
      await React.act(async () => button("Chat").click());
      expect(
        container.querySelector('[aria-label="Message Ranger"]')?.textContent,
      ).toBe("Next question");
      expect(taskForm.closest<HTMLElement>(".assistant-tasks")!.hidden).toBe(
        true,
      );
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Message Ranger",
      );
      await React.act(async () => button("Tasks").click());
      expect(container.querySelector('[aria-label="Create task"]')).toBe(
        taskForm,
      );
      expect(taskName.value).toBe("Keep my task draft");
      expect(taskPrompt.value).toBe("Read status tomorrow");
      expect(document.activeElement).toBe(taskName);
      await React.act(async () => button("Ranger settings").click());
      await showPreferences("Models & credentials");
      await showPreferences(null);
      expect(taskForm.closest<HTMLElement>(".assistant-tasks")!.hidden).toBe(
        false,
      );
      expect(container.querySelector('[aria-label="Create task"]')).toBe(
        taskForm,
      );
      expect(taskName.value).toBe("Keep my task draft");
      expect(taskPrompt.value).toBe("Read status tomorrow");
      await React.act(async () => button("Cancel", taskForm).click());
      await React.act(async () => button("Chat").click());
      const input = container.querySelector<HTMLTextAreaElement>("textarea")!;
      expect(document.activeElement).toBe(input);
      terminalFrame();
      expect(document.activeElement).toBe(input);
      expect(container.querySelectorAll(".assistant-action-card")).toHaveLength(
        6,
      );
      expect(card("Send prompt").textContent).toContain("Local hostlocal");
      expect(card("Send prompt").textContent).toContain("Projectproject");
      expect(card("Send prompt").textContent).not.toContain(
        "Runtime generation",
      );
      expect(card("Send prompt").textContent).not.toContain(
        "internal-terminal",
      );
      expect(card("Send prompt").textContent).toContain("pane-one");
      expect(
        card("Send prompt").querySelector('[aria-label="Exact prompt"]')
          ?.textContent,
      ).toBe(unsafe);
      expect(container.querySelector("img, script, b")).toBeNull();
      expect(card("Send prompt").textContent).toContain(
        "__proto__Unknown field value",
      );
      expect(card("Create worktree").textContent).toContain("review/change");
      expect(card("Create worktree").textContent).toContain(
        "Base branchLatest origin default branch",
      );
      expect(card("Create worktree").textContent).toContain(
        `Setup command${unsafe}`,
      );
      expect(card("Create worktree").textContent).toContain(
        "Run setup commandEnabled",
      );
      expect(card("Create worktree").textContent).toContain(
        "Outcome uncertain",
      );
      expect(card("Create worktree").querySelector("button")).toBeNull();
      expect(card("Start agent").textContent).toContain("<b>unavailable</b>");
      expect(card("Start agent").querySelector("button")).toBeNull();
      for (const name of ["Create tab", "Split pane"]) {
        expect(card(name).textContent).toContain(
          "Working directory/projects/repo",
        );
        expect(card(name).textContent).toContain("Source tabtab-original");
        expect(card(name).textContent).toContain("Source panepane-original");
        expect(card(name).textContent).toContain(
          "Source terminalterminal-original",
        );
      }
      expect(card("Split pane").textContent).toContain("Split directionRight");
      expect(card("Split pane").textContent).toContain("pane-new");
      expect(card("Split pane").textContent).toContain("terminal-new");
      expect(card("Split pane").querySelector("button")).toBeNull();
      expect(card("Send prompt").querySelector("dl")?.tabIndex).toBe(0);
      clientState.snapshot = {
        ...clientState.snapshot,
        messages: clientState.snapshot.messages.map((message) => ({
          ...message,
          actions: message.actions?.map((action) =>
            action.kind === "create_worktree"
              ? {
                  ...action,
                  params: { ...action.params, setup_hook_enabled: "false" },
                }
              : action.kind === "split_pane"
                ? { ...action, params: { ...action.params, direction: "down" } }
                : action,
          ),
        })),
      };
      await render();
      expect(card("Create worktree").textContent).toContain(
        "Run setup commandDisabled",
      );
      expect(card("Split pane").textContent).toContain("Split directionDown");
      expect(button("Send").disabled).toBe(false);
      clientState.snapshot = { ...clientState.snapshot, running: true };
      await render();
      expect(document.activeElement).toBe(input);
      expect(button("Confirm action", card("Send prompt")).disabled).toBe(true);
      expect(button("Confirm action", card("Create tab")).disabled).toBe(true);
      expect(button("Cancel", card("Send prompt")).disabled).toBe(true);
      expect(button("Stop").title).toContain("confirmed actions continue");
      await React.act(async () =>
        button("Confirm action", card("Send prompt")).click(),
      );
      expect(call).not.toHaveBeenCalled();

      clientState.snapshot = { ...clientState.snapshot, running: false };
      await render();
      const confirm = button("Confirm action", card("Send prompt"));
      await React.act(async () => {
        confirm.click();
        confirm.click();
      });
      expect(call).toHaveBeenCalledTimes(1);
      expect(call).toHaveBeenCalledWith("action.confirm", {
        action_id: proposal.id,
      });
      expect(document.activeElement).toBe(card("Send prompt"));
      terminalFrame();
      expect(document.activeElement).toBe(card("Send prompt"));
      expect(button("Confirm action", card("Create workspace")).disabled).toBe(
        true,
      );
      setStatus(proposal.id, "executing");
      await React.act(async () => acknowledge(clientState.snapshot));
      await render();
      expect(card("Send prompt").querySelector("button")).toBeNull();
      expect(document.activeElement).toBe(card("Send prompt"));
      expect(button("Send").disabled).toBe(true);
      expect(button("New chat").disabled).toBe(true);
      expect(button("Confirm action", card("Create workspace")).disabled).toBe(
        true,
      );
      expect(button("Cancel", card("Create workspace")).disabled).toBe(true);
      expect(button("Confirm action", card("Create tab")).disabled).toBe(true);
      expect(
        container
          .querySelector('[aria-label="Ranger conversation"]')
          ?.getAttribute("aria-busy"),
      ).toBe("true");
      await React.act(async () => button("Send").click());
      expect(send).not.toHaveBeenCalled();
      await showPreferences("Workspace access");
      expect(button("Save settings").disabled).toBe(true);
      expect(container.querySelector("fieldset:disabled")).not.toBeNull();
      button("Refresh Ranger workspaces").focus();
      terminalFrame();
      expect(document.activeElement).toBe(button("Refresh Ranger workspaces"));
      await showPreferences(null);
      card("Send prompt").focus();

      const callsBeforeCompletion = context.mock.calls.length;
      contextWorkspaces = [
        workspace,
        { ...workspace, workspace_id: "new", label: "New project" },
      ];
      setStatus(proposal.id, "succeeded");
      await render();
      expect(context.mock.calls.length).toBe(callsBeforeCompletion + 1);
      terminalFrame();
      expect(document.activeElement).toBe(card("Send prompt"));
      terminal.focus();
      terminalFrame();
      expect(document.activeElement).toBe(terminal);
      await showPreferences("Workspace access");
      const newWorkspace = Array.from(container.querySelectorAll("label")).find(
        (item) => item.textContent?.includes("New project"),
      );
      expect(
        newWorkspace?.querySelector<HTMLInputElement>("input")?.checked,
      ).toBe(false);
      expect(clientState.snapshot.config.allowed_workspaces).toEqual([
        workspace,
      ]);
      await showPreferences(null);
      expect(card("Send prompt").textContent).toContain("Succeeded");
      await React.act(async () =>
        button("Cancel", card("Create workspace")).click(),
      );
      expect(call).toHaveBeenLastCalledWith("action.cancel", {
        action_id: "workspace-action",
      });
      setStatus("workspace-action", "cancelled");
      await render();
      expect(card("Create workspace").textContent).toContain("Cancelled");
      expect(card("Create workspace").querySelector("button")).toBeNull();
      expect(proposal.params.prompt).toBe(unsafe);
      await React.act(async () =>
        button("Confirm action", card("Create tab")).click(),
      );
      expect(call).toHaveBeenLastCalledWith("action.confirm", {
        action_id: "tab-action",
      });
      setStatus("tab-action", "succeeded");
      await React.act(async () => acknowledge(clientState.snapshot));
      await render();
      expect(card("Create tab").textContent).toContain("Succeeded");
      expect(card("Create tab").querySelector("button")).toBeNull();
      clientState.snapshot = {
        ...clientState.snapshot,
        messages: clientState.snapshot.messages.map((message) => {
          const legacy = { ...message };
          delete legacy.actions;
          return legacy;
        }),
      };
      await render();
      expect(container.querySelector(".assistant-action-card")).toBeNull();
      expect(button("Send").disabled).toBe(false);
      let resolveContext!: (result: {
        workspaces: typeof contextWorkspaces;
      }) => void;
      const callsBeforeSend = context.mock.calls.length;
      context.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveContext = resolve;
          }),
      );
      const pendingInput = container.querySelector<HTMLTextAreaElement>(
        '[aria-label="Message Ranger"]',
      )!;
      await React.act(async () => {
        for (const repeat of [false, false, true])
          pendingInput.dispatchEvent(
            new window.KeyboardEvent("keydown", {
              key: "Enter",
              repeat,
              bubbles: true,
              cancelable: true,
            }),
          );
      });
      expect(context.mock.calls.length).toBe(callsBeforeSend + 1);
      expect(send).not.toHaveBeenCalled();
      await React.act(async () => button("Close Ranger").click());
      await render();
      expect(container.querySelector(".assistant-panel")).toBeNull();
      await React.act(async () =>
        resolveContext({ workspaces: contextWorkspaces }),
      );
      expect(send).toHaveBeenCalledTimes(1);
      expect(send).toHaveBeenCalledWith(clientState.draft, [
        {
          connection_id: workspace.connection_id,
          workspace_id: workspace.workspace_id,
        },
      ]);
      panelOpen = true;
      await render();
      expect(send).toHaveBeenCalledTimes(1);
      expect(container.querySelector(".assistant-error")).toBeNull();
      clientState.snapshot = {
        ...clientState.snapshot,
        config: { ...clientState.snapshot.config, provider: "", model: "" },
      };
      panelKey = "unconfigured";
      await render();
      expect(container.querySelector(".assistant-settings")).toBeNull();
      expect(button("Chat").disabled).toBe(false);
      expect(
        container.querySelector('[aria-label="Ranger conversation"]'),
      ).not.toBeNull();
      // The question was sent: the box is empty again.
      expect(
        container.querySelector<HTMLTextAreaElement>(
          '[aria-label="Message Ranger"]',
        )?.value,
      ).toBe("");
      expect(button("Send").disabled).toBe(true);
      expect(
        container.querySelector(".assistant-setup-notice")?.textContent,
      ).toContain("Connect a provider");
      await React.act(async () => button("Model settings").click());
      expect(openSettings).toHaveBeenLastCalledWith(
        "Models & credentials",
        button("Model settings"),
      );
      expect(container.querySelector(".assistant-settings")).toBeNull();
      await showPreferences("Models & credentials");
      await React.act(async () => button("Add custom models").click());
      const customForm = () =>
        container.querySelector<HTMLFormElement>(
          '[aria-label="Custom model connection"]',
        )!;
      const customInput = (label: string) =>
        customForm().querySelector<HTMLInputElement | HTMLTextAreaElement>(
          `[aria-label="${label}"]`,
        )!;
      const setCustomInput = (label: string, value: string) => {
        const input = customInput(label);
        Object.getOwnPropertyDescriptor(
          input.tagName === "TEXTAREA"
            ? browser.HTMLTextAreaElement.prototype
            : browser.HTMLInputElement.prototype,
          "value",
        )!.set!.call(input, value);
        input.dispatchEvent(new Event("input", { bubbles: true }));
      };
      expect(customInput("Custom API key").type).toBe("password");
      expect(customInput("Custom API key").required).toBe(true);
      expect(button("Save custom models").disabled).toBe(true);
      await React.act(async () => {
        for (const [label, value] of [
          ["Custom provider ID", "my-provider"],
          ["Custom API base URL", "https://example.com/v1"],
          ["Custom model IDs", " , \n "],
          ["Custom API key", "synthetic-key"],
        ])
          setCustomInput(label!, value!);
      });
      const submitCustom = async () =>
        React.act(async () =>
          customForm().dispatchEvent(
            new Event("submit", { bubbles: true, cancelable: true }),
          ),
        );
      const callsBeforeInvalidModels = call.mock.calls.length;
      expect(button("Save custom models").disabled).toBe(true);
      await submitCustom();
      expect(call).toHaveBeenCalledTimes(callsBeforeInvalidModels);
      await React.act(async () =>
        setCustomInput(
          "Custom model IDs",
          Array.from(
            { length: ASSISTANT_MAX_CUSTOM_MODELS + 1 },
            (_, index) => `model-${index}`,
          ).join("\n"),
        ),
      );
      expect(button("Save custom models").disabled).toBe(true);
      await submitCustom();
      expect(call).toHaveBeenCalledTimes(callsBeforeInvalidModels);
      await React.act(async () =>
        setCustomInput(
          "Custom model IDs",
          " my-model,\r\n second-model \nmy-model, ,third-model ",
        ),
      );
      expect(button("Save custom models").disabled).toBe(false);
      call.mockRejectedValueOnce(new Error("Custom model could not be saved"));
      await submitCustom();
      expect(customInput("Custom API key").value).toBe("synthetic-key");
      expect(customInput("Custom model IDs").value).toContain("second-model");
      expect(
        container.querySelector(".assistant-error")?.textContent,
      ).toContain("Custom model could not be saved");
      clientState.snapshot.providers.push({
        id: "my-provider",
        label: "my-provider",
        configured: true,
        methods: ["api_key"],
        custom: {
          base_url: "https://example.com/v1",
          api: "openai-completions",
        },
      });
      clientState.snapshot.models.push(
        ...["my-model", "second-model", "third-model"].map((id) => ({
          provider: "my-provider",
          id,
          label: id,
        })),
      );
      call.mockImplementation(async () => clientState.snapshot);
      await submitCustom();
      expect(call).toHaveBeenLastCalledWith("configure_model", {
        provider: "my-provider",
        model: "my-model",
        models: ["my-model", "second-model", "third-model"],
        base_url: "https://example.com/v1",
        api: "openai-completions",
        api_key: "synthetic-key",
        credential_source: "assistant",
      });
      expect(customForm()).toBeNull();
      expect(button("Save settings").disabled).toBe(false);
      await React.act(async () => button("Edit custom models").click());
      expect(customInput("Custom API key").value).toBe("");
      expect(customInput("Custom API key").required).toBe(false);
      expect(customInput("Custom API base URL").value).toBe(
        "https://example.com/v1",
      );
      expect(customInput("Custom model IDs").value).toBe("my-model");
      expect(
        container.querySelector('[aria-label="Save settings"]'),
      ).toBeNull();
      clientState.snapshot.providers[
        clientState.snapshot.providers.length - 1
      ]!.custom = {
        base_url: "https://refreshed.example.com/v1",
        api: "openai-responses",
      };
      await render();
      expect(customInput("Custom API base URL").value).toBe(
        "https://refreshed.example.com/v1",
      );
      clientState.snapshot.models.find(
        (model) => model.id === "my-model",
      )!.custom = {
        base_url: "https://model-override.example.com/v1",
        api: "anthropic-messages",
      };
      await render();
      expect(customInput("Custom API base URL").value).toBe(
        "https://model-override.example.com/v1",
      );
      await submitCustom();
      expect(
        call.mock.calls[call.mock.calls.length - 1]?.[1],
      ).not.toHaveProperty("api_key");
      expect(
        call.mock.calls[call.mock.calls.length - 1]?.[1],
      ).not.toHaveProperty("models");
      expect(call.mock.calls[call.mock.calls.length - 1]?.[1]).toMatchObject({
        base_url: "https://model-override.example.com/v1",
        api: "anthropic-messages",
      });
      await React.act(async () => button("Save settings").click());
      expect(call).toHaveBeenLastCalledWith("configure", {
        config: {
          ...clientState.snapshot.config,
          provider: "my-provider",
          model: "my-model",
        },
      });
      await showPreferences(null);
      const approvalDialog = () =>
        container.querySelector<HTMLElement>(
          '[role="dialog"][aria-label="Enable high-permission mode?"]',
        );
      expect(
        container.querySelector('[aria-label="High-permission mode"]'),
      ).toBeNull();
      const trigger = button("Ranger permissions");
      expect(trigger.closest(".assistant-panel-footer")).not.toBeNull();
      expect(trigger.textContent).toContain("Ask for approval");
      // Send is the chat box's own, by the permission control's footer.
      expect(button("Send").closest(".assistant-panel-footer")).toBe(
        trigger.closest(".assistant-panel-footer"),
      );
      expect(button("Send").title).toContain("Shift+Enter");
      const permissionSwitch = () => button("High-permission mode", document);
      await React.act(async () => trigger.click());
      expect(openSettings).toHaveBeenLastCalledWith(
        "Workspace access",
        trigger,
      );
      await showPreferences("Workspace access");
      expect(
        container.querySelector('[aria-label="Model settings"]'),
      ).toBeNull();
      const workspaceDraft = () =>
        container.querySelector<HTMLInputElement>(
          ".assistant-workspaces input",
        )!;
      expect(workspaceDraft().checked).toBe(true);
      await React.act(async () => workspaceDraft().click());
      expect(workspaceDraft().checked).toBe(false);
      await showPreferences("Models & credentials");
      expect(container.querySelector(".assistant-settings-save")).toBeNull();
      await showPreferences("Workspace access");
      expect(workspaceDraft().checked).toBe(false);
      await React.act(async () => button("Save settings").click());
      expect(call).toHaveBeenLastCalledWith("configure", {
        config: { ...clientState.snapshot.config, allowed_workspaces: [] },
      });
      const callsBeforeApproval = call.mock.calls.length;
      await React.act(async () => permissionSwitch().click());
      expect(approvalDialog()).not.toBeNull();
      expect(approvalDialog()!.contains(document.activeElement)).toBe(true);
      expect(approvalDialog()!.textContent).toContain(
        "all current and future workspaces",
      );
      expect(approvalDialog()!.textContent).toContain(
        "sent to your selected model provider",
      );
      expect(approvalDialog()!.textContent).toContain("without approval");
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval);
      await React.act(async () => button("Cancel", approvalDialog()!).click());
      expect(approvalDialog()).toBeNull();
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval);
      await React.act(async () => permissionSwitch().click());
      await React.act(async () =>
        button("Enable high-permission mode", approvalDialog()!).click(),
      );
      expect(approvalDialog()).toBeNull();
      expect(call).toHaveBeenLastCalledWith("configure_approval", {
        approval_mode: "auto",
        workspace_scope: "all",
      });
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval + 1);
      clientState.snapshot = {
        ...clientState.snapshot,
        config: {
          ...clientState.snapshot.config,
          approval_mode: "auto",
          workspace_scope: "all",
        },
      };
      await render();
      expect(button("Ranger permissions").textContent).toContain("Full access");
      expect(workspaceDraft().checked).toBe(true);
      expect(workspaceDraft().disabled).toBe(true);
      expect(
        container.querySelector(
          '[aria-label="Select all available Ranger workspaces"]',
        ),
      ).toBeNull();
      expect(
        container.querySelector(
          '[aria-label="Clear allowed Ranger workspaces"]',
        ),
      ).toBeNull();
      expect(
        container.querySelector(
          ".assistant-panel-title .assistant-panel-experimental",
        )?.textContent,
      ).toBe("Experimental");
      expect(permissionSwitch().getAttribute("aria-checked")).toBe("true");
      clientState.snapshot.running = true;
      await render();
      expect(permissionSwitch().disabled).toBe(false);
      await React.act(async () => permissionSwitch().click());
      expect(call).toHaveBeenLastCalledWith("configure_approval", {
        approval_mode: "manual",
      });
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval + 2);
      clientState.snapshot = {
        ...clientState.snapshot,
        running: false,
        messages: clientState.snapshot.messages.map((message) => ({
          ...message,
          actions: [{ ...proposal, status: "executing" }],
        })),
      };
      await render();
      expect(permissionSwitch().disabled).toBe(false);
      await React.act(async () => permissionSwitch().click());
      expect(call).toHaveBeenLastCalledWith("configure_approval", {
        approval_mode: "manual",
      });
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval + 3);
      clientState.snapshot.config = {
        ...clientState.snapshot.config,
        approval_mode: "manual",
      };
      await render();
      expect(permissionSwitch().disabled).toBe(true);
      expect(workspaceDraft().checked).toBe(false);
      expect(container.querySelector(".assistant-panel-access")).toBeNull();

      // Legacy auto mode must not acquire broader workspace access silently.
      clientState.snapshot.config = {
        ...clientState.snapshot.config,
        approval_mode: "auto",
        workspace_scope: undefined,
      };
      clientState.snapshot.messages = [];
      await render();
      expect(
        container.querySelector(".assistant-panel-experimental")?.textContent,
      ).toBe("Experimental");
      expect(workspaceDraft().checked).toBe(false);
      expect(workspaceDraft().disabled).toBe(false);
      expect(button("Select all available Ranger workspaces")).toBeDefined();
      expect(button("Ranger permissions").textContent).toContain(
        "High permission",
      );
      expect(permissionSwitch().disabled).toBe(false);
      await React.act(async () =>
        button("Enable high permission for all workspaces", document).click(),
      );
      expect(approvalDialog()!.textContent).toContain(
        "all current and future workspaces",
      );
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval + 3);
      await React.act(async () =>
        button("Enable high-permission mode", approvalDialog()!).click(),
      );
      expect(call).toHaveBeenLastCalledWith("configure_approval", {
        approval_mode: "auto",
        workspace_scope: "all",
      });
      expect(call).toHaveBeenCalledTimes(callsBeforeApproval + 4);
      panelMobile = true;
      await render();
      await React.act(async () =>
        button("Enable high permission for all workspaces", document).click(),
      );
      expect(approvalDialog()).not.toBeNull();
      const closesBeforeEscape = close.mock.calls.length;
      await React.act(async () =>
        document.activeElement!.dispatchEvent(
          new window.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
          }),
        ),
      );
      expect(approvalDialog()).toBeNull();
      await showPreferences(null);
      expect(close).toHaveBeenCalledTimes(closesBeforeEscape);
      // Escape first clears selected panel text instead of closing Ranger.
      const rangerPanel = document.querySelector<HTMLElement>(
        "aside.assistant-panel",
      )!;
      const escape = () =>
        React.act(async () =>
          rangerPanel.dispatchEvent(
            new window.KeyboardEvent("keydown", {
              key: "Escape",
              bubbles: true,
              cancelable: true,
            }),
          ),
        );
      document
        .getSelection()!
        .selectAllChildren(
          rangerPanel.querySelector(".assistant-panel-title strong")!,
        );
      expect(document.getSelection()!.isCollapsed).toBe(false);
      await escape();
      expect(document.getSelection()!.isCollapsed).toBe(true);
      expect(close).toHaveBeenCalledTimes(closesBeforeEscape);
      await escape();
      expect(close).toHaveBeenCalledTimes(closesBeforeEscape + 1);
    } finally {
      await React.act(async () => root.unmount());
      for (const spy of [context, state, readState, send, call])
        spy.mockRestore();
      await browser.happyDOM.close();
      for (const [key, descriptor] of originals) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  }, 10_000);
}

test("assistant uses saved workspace permissions, sends from the shared chat, and hides without stopping work", async () => {
  const workspace = {
    connection_id: "local",
    workspace_id: "workspace",
    connection_label: "Local",
    label: "Project",
    runtime_generation: 1,
  };
  const secondWorkspace = {
    connection_id: "remote",
    workspace_id: "workspace",
  };
  const unapprovedWorkspace = { ...workspace, workspace_id: "unapproved" };
  const unavailableWorkspaces = [
    { connection_id: "offline", workspace_id: "workspace" },
    { connection_id: "local", workspace_id: "deleted" },
  ];
  let contextWorkspaces = [
    workspace,
    { ...workspace, ...secondWorkspace, connection_label: "Remote" },
    unapprovedWorkspace,
  ];
  const snapshot: AssistantSnapshot = {
    instance_id: "bridge",
    revision: 1,
    config: {
      provider: "provider",
      model: "model",
      credential_source: "assistant",
      allowed_workspaces: [workspace],
    },
    providers: [
      {
        id: "provider",
        label: "Provider",
        methods: ["api_key"],
        configured: true,
      },
    ],
    models: [{ id: "model", label: "Model", provider: "provider" }],
    messages: [],
    running: false,
    error: null,
    auth: null,
  };
  const clientState = {
    snapshot,
    loading: false,
    error: null,
    connectionStatus: "connected" as "connected" | "disconnected",
    supported: true,
    draft: "Explain the changes",
    draftMentions: [],
  };
  const panelStates: unknown[] = [];
  const preferenceStates: unknown[] = [];
  let states = panelStates;
  let section: AssistantSection | null = null;
  const panelRefs: React.RefObject<unknown>[] = [];
  let refs = panelRefs;
  let stateIndex = 0;
  let refIndex = 0;
  let open = true;
  let mobile = false;
  let elements: React.ReactElement<Record<string, unknown>>[] = [];
  const close = mock(() => {
    open = false;
  });
  const stop = mock(async () => snapshot);
  const refresh = mock(async () => {});
  let acknowledge: () => void = () => {};
  const send = mock(
    () =>
      new Promise<void>((resolve) => {
        acknowledge = resolve;
      }),
  );
  const context = spyOn(bridge, "call").mockImplementation(async (method) => {
    expect(method).toBe("bridge.assistant.context");
    return { workspaces: contextWorkspaces };
  });
  const spies = [
    spyOn(systemBack, "useSystemBack").mockImplementation(() => {}),
    spyOn(storeModule, "useStoreSelector").mockImplementation((selector) =>
      selector(storeModule.store.get()),
    ),
    spyOn(assistant, "useAssistantState").mockImplementation(() => clientState),
    spyOn(assistant, "readAssistantState").mockImplementation(
      () => clientState,
    ),
    context,
    spyOn(assistant, "sendAssistant").mockImplementation(send),
    spyOn(assistant, "callAssistant").mockImplementation(stop),
    spyOn(assistant, "refreshAssistant").mockImplementation(refresh),
    spyOn(React, "useState").mockImplementation(
      <S>(
        initial?: S | (() => S),
      ): [S, React.Dispatch<React.SetStateAction<S>>] => {
        const index = stateIndex++;
        if (!(index in states))
          states[index] =
            index === 0 && !section
              ? contextWorkspaces
              : typeof initial === "function"
                ? (initial as () => S)()
                : initial;
        return [
          states[index] as S,
          (value) => {
            states[index] =
              typeof value === "function"
                ? (value as (previous: S) => S)(states[index] as S)
                : value;
          },
        ];
      },
    ),
    spyOn(React, "useRef").mockImplementation(
      (current) => refs[refIndex++] ?? (refs[refIndex - 1] = { current }),
    ),
    spyOn(React, "useEffect").mockImplementation(() => {}),
    spyOn(React, "useLayoutEffect").mockImplementation(() => {}),
    spyOn(React, "useId").mockReturnValue("mention-picker"),
    spyOn(React, "useMemo").mockImplementation((create) => create()),
    spyOn(React, "useCallback").mockImplementation((callback) => callback),
  ];
  function visit(node: React.ReactNode) {
    React.Children.forEach(node, (child) => {
      if (!React.isValidElement<Record<string, unknown>>(child)) return;
      elements.push(child);
      if (
        child.type === AssistantModelSettings ||
        child.type === AssistantWorkspaceAccess
      ) {
        const Fields =
          child.type === AssistantModelSettings
            ? AssistantModelSettings
            : AssistantWorkspaceAccess;
        visit(
          Fields(child.props as Parameters<typeof AssistantModelSettings>[0]),
        );
        return;
      }
      visit(child.props.children as React.ReactNode);
    });
  }
  function render() {
    stateIndex = refIndex = 0;
    elements = [];
    if (section) {
      const settings = AssistantSettings({ section });
      visit(settings);
      return settings;
    }
    const panel = AssistantPanel({
      onOpenSettings() {},
      open,
      floating: !mobile,
      mobile,
      onClose: close,
      onToggleFloating() {},
      onOpenSource() {},
    });
    visit(panel);
    return panel;
  }
  function find(prop: string, value: unknown) {
    const element = elements.find((item) => item.props[prop] === value);
    if (!element) throw new Error(`Missing ${prop}=${String(value)}`);
    return element;
  }
  function invoke(
    prop: string,
    value: unknown,
    handler: string,
    event: unknown = {},
  ) {
    const callback = find(prop, value).props[handler] as (
      event: unknown,
    ) => void;
    callback(
      handler === "onCompositionEnd"
        ? {
            currentTarget: {
              value: clientState.draft,
              selectionStart: clientState.draft.length,
              selectionEnd: clientState.draft.length,
            },
          }
        : event,
    );
    render();
  }
  // The chat's message box hands what it sends to the panel; a refusal is
  // shown by the box through onError.
  const chat = () => elements.find((item) => item.type === RangerChat)!;
  const flush = async () => {
    for (let step = 0; step < 10; step += 1) await Promise.resolve();
  };
  const sendFromBox = () => {
    const props = chat().props as {
      onSend: (text: string, mentions: unknown[]) => Promise<void>;
      onError: (message: string) => void;
    };
    void props
      .onSend(clientState.draft, [])
      .catch((error: Error) => props.onError(error.message));
    render();
  };
  try {
    snapshot.config.allowed_workspaces = [];
    preferenceStates[0] = {
      ...snapshot.config,
      allowed_workspaces: [unapprovedWorkspace],
    };
    render();
    expect(chat().props.disabled).toBeTruthy();
    expect(
      find("children", "Allow at least one workspace to send messages."),
    ).toBeDefined();
    sendFromBox();
    expect(send).not.toHaveBeenCalled();
    snapshot.config.approval_mode = "auto";
    snapshot.config.workspace_scope = "all";
    render();
    expect(chat().props.disabled).toBeNull();
    const taskChoices = () =>
      elements.find((item) => item.type === taskControls.AssistantTasks)!.props
        .workspaces;
    expect(taskChoices()).toEqual(contextWorkspaces);
    sendFromBox();
    await flush();
    expect(send).toHaveBeenLastCalledWith(
      "Explain the changes",
      contextWorkspaces.map(({ connection_id, workspace_id }) => ({
        connection_id,
        workspace_id,
      })),
    );
    acknowledge();
    await Promise.resolve();
    const newWorkspace = { ...workspace, workspace_id: "new-project" };
    contextWorkspaces = [...contextWorkspaces, newWorkspace];
    sendFromBox();
    await flush();
    expect(send).toHaveBeenLastCalledWith(
      "Explain the changes",
      contextWorkspaces.map(({ connection_id, workspace_id }) => ({
        connection_id,
        workspace_id,
      })),
    );
    acknowledge();
    await Promise.resolve();
    render();
    expect(taskChoices()).toEqual(contextWorkspaces);
    expect(snapshot.config.allowed_workspaces).toEqual([]);
    context.mockResolvedValueOnce({
      workspaces: contextWorkspaces,
      truncated: true,
    });
    sendFromBox();
    await flush();
    render();
    expect(send).toHaveBeenCalledTimes(2);
    expect(chat().props.disabled).toBeTruthy();
    expect(states[4]).toContain("require the full list");
    snapshot.config.approval_mode = "manual";
    contextWorkspaces = contextWorkspaces.filter(
      (item) => item !== newWorkspace,
    );
    states[0] = contextWorkspaces;
    render();
    expect(chat().props.disabled).toBeTruthy();
    expect(taskChoices()).toEqual([]);
    send.mockClear();
    snapshot.config.allowed_workspaces = [
      workspace,
      secondWorkspace,
      ...unavailableWorkspaces,
    ];
    mobile = true;
    render();
    expect(chat().props.disabled).toBeNull();
    expect(
      elements.some(
        (item) => item.props.className === "assistant-scope-picker",
      ),
    ).toBe(false);
    // On a phone the box goes to the bottom bar.
    expect(chat().props.mobile).toBe(true);
    sendFromBox();
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith("Explain the changes", [
      { connection_id: "local", workspace_id: "workspace" },
      secondWorkspace,
    ]);
    acknowledge();
    await Promise.resolve();
    send.mockClear();
    contextWorkspaces = [workspace, unapprovedWorkspace];
    sendFromBox();
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenLastCalledWith("Explain the changes", [
      { connection_id: "local", workspace_id: "workspace" },
    ]);
    expect(snapshot.config.allowed_workspaces).toHaveLength(4);
    acknowledge();
    await Promise.resolve();
    contextWorkspaces = [unapprovedWorkspace];
    sendFromBox();
    await flush();
    render();
    expect(send).toHaveBeenCalledTimes(1);
    expect(chat().props.disabled).toBeTruthy();
    expect(
      find(
        "children",
        "No authorized workspaces are available. Reconnect or refresh Workspace access.",
      ),
    ).toBeDefined();
    states[0] = [workspace];
    render();
    context.mockRejectedValueOnce(new Error("Catalogue unavailable"));
    sendFromBox();
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(states[4]).toBe(
      "Unable to refresh authorized workspaces. Try again.",
    );
    context.mockImplementationOnce(async () => {
      clientState.snapshot = { ...snapshot, session_id: "another-chat" };
      return { workspaces: [workspace] };
    });
    sendFromBox();
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(states[4]).toBe(
      "The active Ranger chat changed. Select it again before sending.",
    );
    clientState.snapshot = snapshot;
    snapshot.chat_selection = true;
    render();
    context.mockImplementationOnce(async () => {
      clientState.snapshot = {
        ...snapshot,
        config: { ...snapshot.config, thinking_level: "high" },
      };
      return { workspaces: [workspace] };
    });
    sendFromBox();
    await flush();
    expect(send).toHaveBeenCalledTimes(1);
    expect(states[4]).toBe(
      "The Ranger model settings changed. Check the selection before sending.",
    );
    clientState.snapshot = snapshot;
    delete snapshot.chat_selection;
    render();
    snapshot.config.allowed_workspaces = [];
    render();
    expect(chat().props.disabled).toBeTruthy();
    sendFromBox();
    expect(send).toHaveBeenCalledTimes(1);
    snapshot.config.allowed_workspaces = [workspace];
    snapshot.running = true;
    render();
    expect(typeof chat().props.onStop).toBe("function");
    mobile = false;
    render();
    invoke("aria-label", "Close Ranger", "onClick");
    expect(render()).toBeNull();
    expect(stop).not.toHaveBeenCalled();
    open = true;
    render();
    expect(chat()).toBeDefined();
    expect(find("children", "Working")).toBeDefined();

    snapshot.running = false;
    snapshot.providers.unshift({
      id: "not-saved",
      label: "Not saved",
      methods: ["api_key", "oauth"],
      configured: false,
    });
    snapshot.providers[1].credential_method = "oauth";
    snapshot.providers.push({
      id: "other",
      label: "Other provider",
      methods: ["api_key"],
      configured: true,
      credential_method: "api_key",
    });
    section = "Models & credentials";
    states = preferenceStates;
    refs = [];
    states[0] = { ...snapshot.config, model: "unsaved-model" };
    render();
    const credentialSource = find("aria-label", "Credential source");
    expect(credentialSource.props.value).toBe("assistant");
    expect(credentialSource.props.options).toEqual([
      expect.objectContaining({
        value: "assistant",
        label: "Ranger connection",
      }),
      expect.objectContaining({
        value: "pi",
        label: "Shared Pi credentials",
        detail: "Switching clears the provider and model",
      }),
    ]);
    expect(find("aria-label", "Ranger model").props.disabled).toBe(false);
    expect(elements.some((item) => item.type === "details")).toBe(false);
    // One searchable picker lists saved credentials first with their status.
    const providerPicker = () => find("aria-label", "Model provider");
    expect(providerPicker().props.searchPlaceholder).toBe("Search providers");
    expect(providerPicker().props.emptyText).toBe("No providers found");
    expect(providerPicker().props.options).toEqual([
      {
        value: "provider",
        label: "Provider",
        detail: "Saved login (OAuth)",
        keywords: ["provider"],
      },
      {
        value: "other",
        label: "Other provider",
        detail: "API key saved",
        keywords: ["other"],
      },
      {
        value: "not-saved",
        label: "Not saved",
        detail: "No saved credentials",
        keywords: ["not-saved"],
      },
    ]);
    const chooseProvider = (value: string) => {
      (providerPicker().props.onChange as (value: string) => void)(value);
      render();
    };
    chooseProvider("provider");
    expect(states[0]).toMatchObject({
      provider: "provider",
      model: "unsaved-model",
    });
    chooseProvider("other");
    expect(states[0]).toMatchObject({ provider: "other", model: "" });
    expect(snapshot.config.provider).toBe("provider");
    expect(stop).not.toHaveBeenCalled();
    invoke("aria-label", "Refresh Ranger credentials", "onClick");
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(stop).not.toHaveBeenCalled();
    expect(find("aria-label", "Ranger model").props.disabled).toBe(true);
    expect(find("aria-label", "Ranger model").props.placeholder).toBe(
      "No models available",
    );
    const selectSource = find("aria-label", "Credential source").props
      .onChange as (source: string) => Promise<void>;
    await selectSource("assistant");
    expect(stop).not.toHaveBeenCalled();
    await selectSource("pi");
    expect(stop).toHaveBeenLastCalledWith("configure", {
      config: {
        ...snapshot.config,
        credential_source: "pi",
        provider: "",
        model: "",
      },
    });
    stop.mockClear();
    states[0] = { ...snapshot.config, provider: "", model: "" };
    render();
    expect(
      elements.some((item) => item.props["aria-label"] === "Ranger model"),
    ).toBe(false);
    for (const source of ["assistant", "pi"] as const) {
      states[0] = { ...snapshot.config, credential_source: source };
      render();
      chooseProvider("not-saved");
      expect(states[0]).toMatchObject({ provider: "not-saved", model: "" });
      invoke("aria-label", "Sign in to Not saved", "onClick");
      await Promise.resolve();
      await Promise.resolve();
      expect(stop).toHaveBeenLastCalledWith("auth.start", {
        provider: "not-saved",
        method: "oauth",
      });
      invoke("aria-label", "Enter API key for Not saved", "onClick");
      await Promise.resolve();
      await Promise.resolve();
      expect(stop).toHaveBeenLastCalledWith("auth.start", {
        provider: "not-saved",
        method: "api_key",
      });
    }
    stop.mockClear();
    snapshot.running = true;
    render();
    const containsRefresh = (node: React.ReactNode): boolean =>
      React.Children.toArray(node).some(
        (child) =>
          React.isValidElement<Record<string, unknown>>(child) &&
          (child.props["aria-label"] === "Refresh Ranger credentials" ||
            containsRefresh(child.props.children as React.ReactNode)),
      );
    expect(
      elements.find(
        (item) =>
          item.type === "fieldset" &&
          containsRefresh(item.props.children as React.ReactNode),
      )?.props.disabled,
    ).toBe(true);
    snapshot.running = false;
    section = "Workspace access";
    const offlineWorkspace = {
      connection_id: "offline",
      workspace_id: "workspace",
    };
    const offlinePeer = {
      ...offlineWorkspace,
      workspace_id: "other-workspace",
    };
    states[0] = {
      ...snapshot.config,
      allowed_workspaces: [offlineWorkspace, offlinePeer, workspace],
    };
    states[1] = [workspace];
    render();
    const removeLabel = "Remove unavailable workspace workspace on offline";
    expect(find("aria-label", removeLabel).props.disabled).toBe(false);
    invoke("aria-label", removeLabel, "onClick");
    expect(states[0]).toMatchObject({
      allowed_workspaces: [offlinePeer, workspace],
    });
    expect(snapshot.config.allowed_workspaces).toEqual([workspace]);
    render();
    expect(
      elements.some((item) => item.props["aria-label"] === removeLabel),
    ).toBe(false);
    expect(
      find(
        "aria-label",
        "Remove unavailable workspace other-workspace on offline",
      ).props.disabled,
    ).toBe(false);
    const otherConnectionWorkspace = { ...workspace, connection_id: "remote" };
    states[0] = { ...snapshot.config, allowed_workspaces: [offlineWorkspace] };
    states[1] = [workspace, otherConnectionWorkspace, workspace];
    render();
    invoke("aria-label", "Select all available Ranger workspaces", "onClick");
    expect(states[0]).toMatchObject({
      allowed_workspaces: [
        offlineWorkspace,
        { connection_id: "local", workspace_id: "workspace" },
        { connection_id: "remote", workspace_id: "workspace" },
      ],
    });
    expect(snapshot.config.allowed_workspaces).toEqual([workspace]);
    expect(stop).not.toHaveBeenCalled();
    expect(
      find("aria-label", "Select all available Ranger workspaces").props
        .disabled,
    ).toBe(true);
    states[3] = false;
    const largeCatalog = Array.from(
      { length: ASSISTANT_MAX_WORKSPACES },
      (_, index) => ({ ...workspace, workspace_id: `w${index}` }),
    );
    states[1] = largeCatalog;
    states[0] = {
      ...snapshot.config,
      allowed_workspaces: [
        ...largeCatalog.slice(0, ASSISTANT_MAX_WORKSPACES - 1),
        offlineWorkspace,
      ],
    };
    render();
    expect(
      find("aria-label", "Select all available Ranger workspaces").props
        .disabled,
    ).toBe(true);
    expect(
      find(
        "children",
        `Select up to ${ASSISTANT_MAX_WORKSPACES} workspaces individually; Select all exceeds this limit.`,
      ),
    ).toBeDefined();
    const choices = elements.filter((item) => item.props.type === "checkbox");
    expect(
      choices
        .slice(0, ASSISTANT_MAX_WORKSPACES - 1)
        .every((item) => !item.props.disabled),
    ).toBe(true);
    expect(choices[ASSISTANT_MAX_WORKSPACES - 1].props.disabled).toBe(true);
    expect(choices).toHaveLength(ASSISTANT_MAX_WORKSPACES);
    expect(
      elements.some((item) => item.props.children === "Unavailable (offline)"),
    ).toBe(false);
    (choices[0].props.onChange as () => void)();
    render();
    expect(
      elements
        .filter((item) => item.props.type === "checkbox")
        .every((item) => !item.props.disabled),
    ).toBe(true);
    expect(stop).not.toHaveBeenCalled();
    invoke("aria-label", "Clear allowed Ranger workspaces", "onClick");
    expect(states[0]).toMatchObject({ allowed_workspaces: [] });
    expect(
      find("aria-label", "Clear allowed Ranger workspaces").props.disabled,
    ).toBe(true);
    expect(stop).not.toHaveBeenCalled();
    states[1] = [workspace];
    states[3] = true;
    render();
    expect(
      find("aria-label", "Select all available Ranger workspaces").props
        .disabled,
    ).toBe(true);
    section = null;
    states = panelStates;
    refs = panelRefs;
    snapshot.session_id = "00000000-0000-4000-8000-000000000001";
    snapshot.sessions = [
      {
        id: "00000000-0000-4000-8000-000000000002",
        title: "Older investigation",
        created_at: "2026-10-03T10:00:00Z",
        updated_at: "2026-10-03T10:01:00Z",
        message_count: 2,
      },
      {
        id: snapshot.session_id,
        title: "Current investigation",
        created_at: "2026-10-04T00:00:00Z",
        updated_at: "2026-10-04T00:01:00Z",
        message_count: 1,
      },
    ];
    snapshot.messages = [
      {
        id: "current-message",
        role: "user",
        text: "Current conversation remains saved",
        sent_at: "2026-10-04T00:01:00Z",
        tools: [],
        sources: [],
        actions: [
          {
            id: "pending-tab",
            kind: "create_tab",
            status: "pending",
            connection_id: workspace.connection_id,
            connection_label: workspace.connection_label,
            workspace_id: workspace.workspace_id,
            workspace_label: workspace.label,
            runtime_generation: workspace.runtime_generation,
            created_at: "2026-10-04T00:01:00Z",
            params: {},
            summary: "Create a tab",
            detail: "",
          },
        ],
      },
    ];
    render();
    expect(find("children", "Current investigation")).toBeDefined();
    invoke("aria-label", "Ranger chat history", "onClick");
    expect(find("aria-label", "Saved Ranger chats")).toBeDefined();
    expect(
      elements
        .filter(
          (item) =>
            typeof item.props.title === "string" &&
            item.props.title.endsWith("investigation"),
        )
        .map((item) => item.props.title),
    ).toEqual(["Current investigation", "Older investigation"]);
    expect(find("title", "Current investigation").props.disabled).toBe(true);
    expect(find("title", "Older investigation").props.disabled).toBe(false);
    expect(
      find(
        "children",
        "Opening a chat cancels this chat's unconfirmed action previews.",
      ),
    ).toBeDefined();
    const messagesBeforeSwitch = snapshot.messages;
    for (const blocked of [
      "running",
      "executing",
      "disconnected",
      "auth",
      "busy",
    ]) {
      snapshot.running = blocked === "running";
      snapshot.messages[0].actions![0].status =
        blocked === "executing" ? "executing" : "pending";
      clientState.connectionStatus =
        blocked === "disconnected" ? "disconnected" : "connected";
      snapshot.auth =
        blocked === "auth"
          ? {
              id: "login",
              provider: "provider",
              status: "waiting",
              message: "Sign in",
            }
          : null;
      states[3] = blocked === "busy";
      render();
      expect(find("title", "Older investigation").props.disabled).toBe(true);
      invoke("title", "Older investigation", "onClick");
      expect(stop).not.toHaveBeenCalled();
    }
    states[3] = false;
    snapshot.running = false;
    snapshot.auth = null;
    clientState.connectionStatus = "connected";
    snapshot.messages[0].actions![0].status = "pending";
    render();
    invoke("title", "Older investigation", "onClick");
    expect(stop).toHaveBeenCalledTimes(1);
    expect(stop).toHaveBeenCalledWith("select_session", {
      session_id: "00000000-0000-4000-8000-000000000002",
    });
    expect(snapshot.messages).toBe(messagesBeforeSwitch);
    await flush();
    render();
    expect(
      elements.some(
        (item) => item.props["aria-label"] === "Saved Ranger chats",
      ),
    ).toBe(false);
    expect(find("aria-label", "Ranger chat history")).toBeDefined();
    const newChat = find("aria-label", "New chat");
    (newChat.props.onClick as () => void)();
    render();
    expect(find("title", "Start a new Ranger chat?").props.message).toContain(
      "current chat will be saved in History",
    );
    expect(find("title", "Start a new Ranger chat?").props.message).toContain(
      "Unconfirmed action previews will be cancelled",
    );
    expect(stop).toHaveBeenCalledTimes(1);

    // Quick changes share admission with other requests, and leave the draft.
    const controls = () =>
      elements.find((item) => item.type === AssistantChatControls)!;
    const change = () =>
      (controls().props.onChange as (params: Record<string, unknown>) => void)({
        model: "next",
        thinking_level: "high",
      });
    snapshot.running = true;
    render();
    expect(controls().props.disabled).toBe(false);
    change();
    change();
    expect(stop).toHaveBeenCalledTimes(2);
    expect(stop).toHaveBeenLastCalledWith("configure_chat", {
      model: "next",
      thinking_level: "high",
    });
    expect(clientState.draft).toBe("Explain the changes");
    await flush();
    render();
    expect(controls().props.disabled).toBe(false);
  } finally {
    for (const spy of spies.reverse()) spy.mockRestore();
  }
});
