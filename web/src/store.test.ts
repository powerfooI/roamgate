import { describe, expect, test } from "bun:test";
import { bridge, type ConnectionClient } from "./api";
import {
  __storeTesting,
  activateConnectionState,
  automaticUpdateChecksEnabledFromStorage,
  bindTaskNotificationActivation,
  connectionEventIsActive,
  DEFAULT_NOTICE_AUTO_DISMISS_MS,
  emptyServerSessionState,
  healthMatchesUpdateVersion,
  herdrTaskNotificationsActive,
  isTaskNotificationTarget,
  mergeConnectionCatalog,
  nextRecentPaneIds,
  noticeAutoDismissDelay,
  numberedCreatedTabRename,
  parseHerdrTaskNotification,
  parseTaskNotificationPreferences,
  reconcileConnectionCatalogSessions,
  serializeTaskNotificationPreferences,
  stabilizeRefreshPatch,
  type ServerSessionState,
  type State,
  store,
  summarizeDirectHookResult,
  TaskCompletionTracker,
  taskNotificationTag,
  taskNotificationTarget,
  taskNotificationTargetFromNotice,
  taskNotificationTargetIsCurrent,
  worktreeRemovalCompletionNotice,
} from "./store";
import { setShowAllConnections } from "./showAllConnections";
import type { GitStatusSummary, Pane, Tab } from "./types";
import { __resetTabPinsForTests, setTabPinned } from "./tabPins";
import {
  __resetOverlayTabsForTests,
  overlayTabIdFor,
  overlayWasShown,
  rememberOverlayShown,
  setOverlayTab,
} from "./overlayTabs";
import {
  activateTerminalComposerDraftScope,
  readTerminalComposerDraft,
  terminalComposerDraftKey,
  writeTerminalComposerDraft,
} from "./terminalComposer";

describe("pinned close draft protection", () => {
  test.each(["tab", "pane"] as const)(
    "%s close preserves drafts until an allowed close succeeds",
    async (kind) => {
      const previousState = store.get();
      const previousConnection = bridge.connection;
      const previousStorage = globalThis.localStorage;
      const snapshot = partitionState();
      snapshot.connectionGeneration = kind === "tab" ? 2951 : 2952;
      const target = snapshot.panes[0];
      const key = terminalComposerDraftKey(
        snapshot.activeConnectionId,
        snapshot.connectionGeneration,
        target.pane_id,
      );
      const calls: string[] = [];
      let failClose = true;
      Object.defineProperty(globalThis, "localStorage", {
        configurable: true,
        value: { getItem: () => null, setItem: () => undefined },
      });
      bridge.connection = (connectionId = "alpha") => ({
        connectionId,
        generation: snapshot.connectionGeneration,
        serverRuntimeGeneration: 1,
        isCurrent: () => true,
        acceptsServerGeneration: () => true,
        call: async (method) => {
          calls.push(method);
          if (failClose) throw new Error("Close failed");
          return {};
        },
      });
      const close = () =>
        kind === "tab"
          ? store.closeTab(target.tab_id)
          : store.closePane(target.pane_id);
      try {
        __resetTabPinsForTests();
        __storeTesting.replaceState({
          ...snapshot,
          panes: [target, { ...target, pane_id: "sibling" }],
        });
        activateTerminalComposerDraftScope(
          "alpha",
          snapshot.connectionGeneration,
        );
        writeTerminalComposerDraft(key, "unsent draft");
        if (kind === "pane") setTabPinned("alpha", target.tab_id, true);
        expect(
          kind === "tab"
            ? store.guardTabClose(target.tab_id)
            : store.guardPaneClose(target.pane_id),
        ).toBe(true);

        // The tab becomes protected while its close confirmation is open.
        setTabPinned("alpha", target.tab_id, true);
        __storeTesting.replaceState(snapshot);
        await close();
        expect(calls).toEqual([]);
        expect(store.get().notice?.message).toBe("Tab is pinned");
        expect(readTerminalComposerDraft(key)).toBe("unsent draft");
        writeTerminalComposerDraft(key, "editable draft");
        expect(readTerminalComposerDraft(key)).toBe("editable draft");

        setTabPinned("alpha", target.tab_id, false);
        await close();
        expect(readTerminalComposerDraft(key)).toBe("editable draft");
        failClose = false;
        await close();
        expect(calls).toEqual([`${kind}.close`, `${kind}.close`]);
        expect(readTerminalComposerDraft(key)).toBe("");
      } finally {
        bridge.connection = previousConnection;
        __storeTesting.replaceState(previousState);
        activateTerminalComposerDraftScope(
          previousState.activeConnectionId,
          previousState.connectionGeneration,
        );
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousStorage,
        });
        __resetTabPinsForTests();
      }
    },
  );
});

test("workspace drafts stay editable through failed closes and clear only after success", async () => {
  const previousState = store.get();
  const previousConnection = bridge.connection;
  const snapshot = partitionState();
  snapshot.connectionGeneration = 2953;
  const target = snapshot.panes[0];
  const key = terminalComposerDraftKey("alpha", 2953, target.pane_id);
  const otherKey = terminalComposerDraftKey("alpha", 2953, "other-pane");
  let result = Promise.withResolvers<unknown>();
  bridge.connection = (connectionId = "alpha") => ({
    connectionId,
    generation: 2953,
    serverRuntimeGeneration: 1,
    isCurrent: () => true,
    acceptsServerGeneration: () => true,
    call: async () => result.promise,
  });
  try {
    __storeTesting.replaceState({
      ...snapshot,
      panes: [
        target,
        { ...target, pane_id: "other-pane", workspace_id: "other-workspace" },
      ],
    });
    activateTerminalComposerDraftScope("alpha", 2953);
    writeTerminalComposerDraft(key, "unsent draft");
    writeTerminalComposerDraft(otherKey, "other workspace draft");
    for (const error of [
      "Close failed",
      "workspace_group_close_required: linked worktrees",
    ]) {
      const closing = store.closeWorkspace(target.workspace_id);
      expect(readTerminalComposerDraft(key)).toBe("unsent draft");
      result.reject(new Error(error));
      await closing;
      expect(readTerminalComposerDraft(key)).toBe("unsent draft");
      writeTerminalComposerDraft(key, "still editable");
      expect(readTerminalComposerDraft(key)).toBe("still editable");
      writeTerminalComposerDraft(key, "unsent draft");
      result = Promise.withResolvers<unknown>();
    }
    const closing = store.closeWorkspace(target.workspace_id);
    expect(readTerminalComposerDraft(key)).toBe("unsent draft");
    result.resolve({});
    await closing;
    expect(readTerminalComposerDraft(key)).toBe("");
    expect(readTerminalComposerDraft(otherKey)).toBe("other workspace draft");
  } finally {
    bridge.connection = previousConnection;
    __storeTesting.replaceState(previousState);
    activateTerminalComposerDraftScope(
      previousState.activeConnectionId,
      previousState.connectionGeneration,
    );
  }
});

describe("automatic update check preference", () => {
  test("defaults to enabled and honors an explicit disabled value", () => {
    expect(automaticUpdateChecksEnabledFromStorage(undefined)).toBe(true);
    expect(
      automaticUpdateChecksEnabledFromStorage({
        getItem: () => "false",
      }),
    ).toBe(false);
    expect(
      automaticUpdateChecksEnabledFromStorage({
        getItem: () => "true",
      }),
    ).toBe(true);
  });

  test("falls back to enabled when browser storage is unavailable", () => {
    expect(
      automaticUpdateChecksEnabledFromStorage({
        getItem: () => {
          throw new Error("storage denied");
        },
      }),
    ).toBe(true);
  });

  test("external changes stop polling without rewriting the preference", async () => {
    const previousState = store.get();
    const previousFetch = globalThis.fetch;
    const previousStorage = globalThis.localStorage;
    let storedValue = "false";
    let writes = 0;
    let resolveFetch!: (response: Response) => void;
    globalThis.fetch = (() =>
      new Promise<Response>((resolve) => {
        resolveFetch = resolve;
      })) as unknown as typeof fetch;
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: (key: string) =>
          key === "roamgate:automaticUpdateChecksEnabled" ? storedValue : null,
        setItem: () => {
          writes += 1;
        },
      },
    });
    try {
      __storeTesting.replaceState(partitionState());
      const automaticCheck = __storeTesting.startUpdatePolling();
      __storeTesting.handlePreferenceStorageChange("unrelated");
      expect(__storeTesting.updatePollingActive()).toBe(true);

      __storeTesting.handlePreferenceStorageChange(
        "automaticUpdateChecksEnabled",
      );
      expect(store.get().automaticUpdateChecksEnabled).toBe(false);
      expect(__storeTesting.updatePollingActive()).toBe(false);
      resolveFetch(
        Response.json({ update_available: true, latest_version: "1.0.0" }),
      );
      await automaticCheck;
      expect(store.get().updateInfo).toBeNull();

      __storeTesting.replaceState({
        ...store.get(),
        connectionPaused: true,
      });
      storedValue = "true";
      __storeTesting.handlePreferenceStorageChange(
        "automaticUpdateChecksEnabled",
      );
      expect(store.get().automaticUpdateChecksEnabled).toBe(true);
      expect(__storeTesting.updatePollingActive()).toBe(false);
      expect(writes).toBe(0);
    } finally {
      __storeTesting.replaceState(previousState);
      globalThis.fetch = previousFetch;
      if (previousStorage === undefined) {
        delete (globalThis as { localStorage?: Storage }).localStorage;
      } else {
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousStorage,
        });
      }
    }
  });

  test("cancels polling and ignores an in-flight automatic result when disabled", async () => {
    const previousState = store.get();
    const previousFetch = globalThis.fetch;
    const previousLocalStorage = globalThis.localStorage;
    let resolveFetch!: (response: Response) => void;
    globalThis.fetch = (() =>
      new Promise<Response>((resolve) => {
        resolveFetch = resolve;
      })) as unknown as typeof fetch;
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: { setItem: () => undefined },
    });
    try {
      __storeTesting.replaceState(partitionState());
      const automaticCheck = __storeTesting.startUpdatePolling();
      expect(__storeTesting.updatePollingActive()).toBe(true);

      store.setAutomaticUpdateChecksEnabled(false);
      expect(__storeTesting.updatePollingActive()).toBe(false);
      expect(store.get().automaticUpdateChecksEnabled).toBe(false);

      resolveFetch(
        Response.json({
          current_version: "0.4.5",
          latest_version: "0.5.0",
          update_available: true,
          can_auto_update: true,
          platform: "darwin-arm64",
        }),
      );
      await automaticCheck;
      expect(store.get().updateInfo).toBeNull();
    } finally {
      __storeTesting.replaceState(previousState);
      globalThis.fetch = previousFetch;
      if (previousLocalStorage === undefined) {
        delete (globalThis as { localStorage?: Storage }).localStorage;
      } else {
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousLocalStorage,
        });
      }
    }
  });

  test("restarts polling when enabled while manual checks bypass the preference", async () => {
    const previousState = store.get();
    const previousFetch = globalThis.fetch;
    const previousLocalStorage = globalThis.localStorage;
    let fetchCalls = 0;
    globalThis.fetch = (async () => {
      fetchCalls += 1;
      return Response.json({
        current_version: "0.4.5",
        latest_version: "0.4.5",
        update_available: false,
        can_auto_update: true,
        platform: "darwin-arm64",
      });
    }) as unknown as typeof fetch;
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: { setItem: () => undefined },
    });
    try {
      __storeTesting.replaceState({
        ...partitionState(),
        automaticUpdateChecksEnabled: false,
      });

      store.setAutomaticUpdateChecksEnabled(true);
      expect(fetchCalls).toBe(1);
      expect(__storeTesting.updatePollingActive()).toBe(true);
      store.setAutomaticUpdateChecksEnabled(false);
      expect(__storeTesting.updatePollingActive()).toBe(false);

      await store.checkForUpdate();
      expect(fetchCalls).toBe(2);
      expect(store.get().notice?.message).toBe("Roamgate is up to date");
    } finally {
      __storeTesting.replaceState(previousState);
      globalThis.fetch = previousFetch;
      if (previousLocalStorage === undefined) {
        delete (globalThis as { localStorage?: Storage }).localStorage;
      } else {
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousLocalStorage,
        });
      }
    }
  });
});

describe("task notification preferences", () => {
  test("finished work is off by default and on a stored object from before the choice", () => {
    const needsYou = { completed: false, blocked: true };
    expect(parseTaskNotificationPreferences(null)).toEqual(needsYou);
    expect(parseTaskNotificationPreferences("not json")).toEqual(needsYou);
    // Saved whole by another toggle before completedChosen existed.
    expect(
      parseTaskNotificationPreferences(
        JSON.stringify({ completed: true, blocked: true }),
      ),
    ).toEqual(needsYou);
    expect(
      parseTaskNotificationPreferences(
        JSON.stringify({
          completed: true,
          blocked: false,
          quietWithAndroidApp: true,
        }),
      ),
    ).toEqual({ completed: false, blocked: false, quietWithAndroidApp: true });
  });

  test("finished work the user turned on stays on", () => {
    const saved = serializeTaskNotificationPreferences(
      { completed: true, blocked: true },
      true,
    );
    expect(JSON.parse(saved)).toEqual({
      completed: true,
      blocked: true,
      completedChosen: true,
    });
    expect(parseTaskNotificationPreferences(saved)).toEqual({
      completed: true,
      blocked: true,
    });
    expect(
      serializeTaskNotificationPreferences(
        { completed: false, blocked: true },
        false,
      ),
    ).toBe(JSON.stringify({ completed: false, blocked: true }));
  });
});

describe("task notification activation", () => {
  test("closes the system notification, focuses the window, and dispatches its pane target", () => {
    const calls: string[] = [];
    const targets: Array<{
      connectionId: string;
      runtimeGeneration: number;
      workspaceId: string;
      paneId: string;
    }> = [];
    const notification = {
      onclick: null as ((event: Event) => void) | null,
      close: () => calls.push("close"),
    };

    bindTaskNotificationActivation(
      notification,
      {
        connectionId: "alpha",
        runtimeGeneration: 1,
        workspaceId: "w1",
        paneId: "p2",
      },
      (target) => {
        calls.push("activate");
        targets.push(target);
      },
      () => calls.push("focus"),
    );
    notification.onclick?.(new Event("click"));

    expect(calls).toEqual(["close", "focus", "activate"]);
    expect(targets).toEqual([
      {
        connectionId: "alpha",
        runtimeGeneration: 1,
        workspaceId: "w1",
        paneId: "p2",
      },
    ]);
  });

  test("still dispatches navigation when browser window focus is denied", () => {
    let activated = false;
    const notification = {
      onclick: null as ((event: Event) => void) | null,
      close: () => undefined,
    };

    bindTaskNotificationActivation(
      notification,
      {
        connectionId: "alpha",
        runtimeGeneration: 1,
        workspaceId: "w1",
        paneId: "p2",
      },
      () => {
        activated = true;
      },
      () => {
        throw new Error("focus denied");
      },
    );

    expect(() => notification.onclick?.(new Event("click"))).not.toThrow();
    expect(activated).toBe(true);
  });

  test("rejects malformed notification targets", () => {
    expect(isTaskNotificationTarget(null)).toBe(false);
    expect(isTaskNotificationTarget({ workspaceId: "w1" })).toBe(false);
    expect(isTaskNotificationTarget({ workspaceId: "", paneId: "p2" })).toBe(
      false,
    );
    expect(
      isTaskNotificationTarget({
        connectionId: "alpha",
        runtimeGeneration: 1,
        workspaceId: "w1",
        paneId: "p2",
      }),
    ).toBe(true);
  });
});

function pane(connectionLabel: string, status: string): Pane {
  return {
    pane_id: "same-pane",
    terminal_id: "same-terminal",
    workspace_id: "same-workspace",
    tab_id: "same-tab",
    focused: false,
    agent: connectionLabel,
    agent_status: status,
    revision: 1,
  };
}

function session(
  label: string,
  runtimeGeneration = 1,
  overrides: Partial<ServerSessionState> = {},
): ServerSessionState {
  return {
    ...emptyServerSessionState(runtimeGeneration),
    workspaces: [
      {
        workspace_id: "same-workspace",
        number: 1,
        label,
        focused: true,
        pane_count: 1,
        tab_count: 1,
        active_tab_id: "same-tab",
        agent_status: "idle",
      },
    ],
    tabs: [
      {
        tab_id: "same-tab",
        workspace_id: "same-workspace",
        number: 1,
        label,
        focused: true,
        pane_count: 1,
        agent_status: "idle",
      },
    ],
    panes: [pane(label, "idle")],
    selectedPaneId: "same-pane",
    recentPaneIds: [`${label}-recent`, "same-pane"],
    pendingFocusWorkspaceId: `${label}-pending`,
    ...overrides,
  };
}

function partitionState(): State {
  const alpha = session("alpha");
  const beta = session("beta");
  return {
    ...alpha,
    overlayOpen: false,
    overlayMounted: false,
    forwards: [],
    listeners: null,
    listenersBusy: false,
    status: "connected",
    connectionPaused: false,
    bridgeStatus: null,
    connections: [
      {
        id: "alpha",
        label: "Alpha",
        source: "test",
        is_default: true,
        state: "ready",
        generation: 1,
      },
      {
        id: "beta",
        label: "Beta",
        source: "test",
        is_default: false,
        state: "ready",
        generation: 1,
      },
    ],
    defaultConnectionId: "alpha",
    activeConnectionId: "alpha",
    connectionGeneration: 10,
    sessionsByConnectionId: { alpha, beta },
    notice: null,
    taskNotificationsEnabled: false,
    taskNotificationPreferences: { completed: true, blocked: true },
    taskNotificationTransport: "local",
    taskNotificationBusy: false,
    taskNotificationPermission: "unsupported",
    automaticUpdateChecksEnabled: true,
    updateInfo: null,
    updateInstalling: false,
    pendingRestartVersion: null,
    dismissedUpdateVersion: null,
  };
}

describe("Git folder actions", () => {
  test.each([
    ["stage", -1],
    ["unstage", 0],
    ["discard_unstaged", 1],
    ["delete_untracked", 2],
  ] as const)(
    "%s reports progress and refreshes after failure at %d",
    async (gitAction, failAt) => {
      const previousState = store.get();
      const originalConnection = bridge.connection;
      const entries = ["one.ts", "two.ts", "three.ts"].map((path) => ({
        path,
        old_path: `old/${path}`,
        mtime_ms: 123,
        size: 456,
      }));
      const mutations: Record<string, unknown>[] = [];
      const refreshCalls: string[] = [];
      bridge.connection = () => ({
        connectionId: "alpha",
        generation: 10,
        serverRuntimeGeneration: 1,
        isCurrent: () => true,
        acceptsServerGeneration: (generation) => generation === 1,
        call: async (method, params) => {
          if (method === "git.file_action") {
            mutations.push(params!);
            if (mutations.length - 1 === failAt)
              throw new Error("File changed");
            return {};
          }
          refreshCalls.push(method);
          return {};
        },
      });
      try {
        __storeTesting.replaceState(partitionState());
        const result = await store.runGitFileActionBatch(
          "same-workspace",
          gitAction,
          entries,
        );
        const completed = failAt < 0 ? entries.length : failAt;
        expect(result).toBe(failAt < 0 ? completed : undefined);
        expect(mutations).toEqual(
          entries
            .slice(0, failAt < 0 ? entries.length : failAt + 1)
            .map((entry) => ({
              workspace_id: "same-workspace",
              action: gitAction,
              ...entry,
            })),
        );
        expect(refreshCalls).toEqual(
          completed
            ? ["workspace.list", "tab.list", "pane.list", "agent.list"]
            : [],
        );
        expect(store.get().notice?.kind).toBe(failAt < 0 ? "success" : "error");
        if (failAt >= 0) {
          expect(store.get().notice?.detail).toBe(
            `${completed} of 3 files completed. File changed`,
          );
        }
      } finally {
        bridge.connection = originalConnection;
        __storeTesting.replaceState(previousState);
      }
    },
  );
});

describe("connection-partitioned store state", () => {
  test("keeps the store generation aligned when pausing an already-disconnected bridge", () => {
    const previousLocalStorage = globalThis.localStorage;
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: { setItem: () => undefined },
    });
    try {
      const before = bridge.clientGeneration;
      expect(bridge.status).toBe("disconnected");
      store.pauseConnection();
      expect(bridge.clientGeneration).toBe(before + 1);
      expect(store.get().connectionGeneration).toBe(bridge.clientGeneration);
    } finally {
      if (previousLocalStorage === undefined) {
        delete (globalThis as { localStorage?: Storage }).localStorage;
      } else {
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousLocalStorage,
        });
      }
    }
  });

  test("uses distinct notices for reconnecting and resuming browser sync", () => {
    const previousState = store.get();
    const previousLocalStorage = globalThis.localStorage;
    const originalConnect = bridge.connect;
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: { setItem: () => undefined },
    });
    bridge.connect = () => undefined;
    try {
      __storeTesting.replaceState({
        ...partitionState(),
        status: "disconnected",
        automaticUpdateChecksEnabled: false,
      });
      store.resumeConnection();
      expect(store.get().notice?.message).toBe("Reconnecting browser");

      __storeTesting.replaceState({
        ...partitionState(),
        status: "disconnected",
        connectionPaused: true,
        automaticUpdateChecksEnabled: false,
      });
      store.resumeConnection();
      expect(store.get().notice?.message).toBe("Resuming browser sync");
    } finally {
      bridge.connect = originalConnect;
      __storeTesting.replaceState(previousState);
      if (previousLocalStorage === undefined) {
        delete (globalThis as { localStorage?: Storage }).localStorage;
      } else {
        Object.defineProperty(globalThis, "localStorage", {
          configurable: true,
          value: previousLocalStorage,
        });
      }
    }
  });

  test("rearms terminal attachment when status polling recovers a failed catalog", async () => {
    const previousState = store.get();
    const originalCall = bridge.call;
    const snapshot = {
      ...partitionState(),
      terminalAttachEpoch: 7,
    };
    bridge.call = (async (method: string) => {
      expect(method).toBe("bridge.status");
      return {
        clients: 2,
        terminals: [],
        connections: snapshot.connections,
        default_connection_id: snapshot.defaultConnectionId,
      };
    }) as typeof bridge.call;
    try {
      __storeTesting.replaceState(snapshot);
      __storeTesting.markTerminalReattachPending();

      await __storeTesting.refreshBridgeStatus();

      expect(store.get().terminalAttachEpoch).toBe(8);
      expect(store.get().bridgeStatus?.clients).toBe(2);
      expect(__storeTesting.rearmTerminalAttachmentsAfterCatalog(true)).toBe(
        false,
      );
    } finally {
      bridge.call = originalCall;
      __storeTesting.replaceState(previousState);
    }
  });

  test("reads the catalog once when the server moved a connection's runtime", async () => {
    const previousState = store.get();
    const originalCall = bridge.call;
    const snapshot = partitionState();
    const moved = snapshot.connections.map((connection) =>
      connection.id === "alpha" ? { ...connection, generation: 2 } : connection,
    );
    const calls: string[] = [];
    bridge.call = (async (method: string) => {
      calls.push(method);
      return { connections: moved, default_connection_id: "alpha" };
    }) as typeof bridge.call;
    try {
      __storeTesting.replaceState(snapshot);
      // Every stale push and refused call says it: one read follows.
      __storeTesting.followMovedRuntime();
      __storeTesting.followMovedRuntime();
      await __storeTesting.movedRuntimeCatalog();

      expect(calls).toEqual(["connections.list"]);
      expect(
        store.get().connections.find((each) => each.id === "alpha")?.generation,
      ).toBe(2);
      expect(__storeTesting.movedRuntimeCatalog()).toBeNull();
    } finally {
      bridge.call = originalCall;
      __storeTesting.replaceState(previousState);
    }
  });

  test("preserves profile DTO fields across transition bridge-status catalogs", () => {
    const previous = [
      {
        ...partitionState().connections[0],
        type: "local" as const,
        read_only: false,
        auto_connect: true,
        control_socket_path: "/tmp/alpha.sock",
        client_socket_path: "/tmp/alpha-client.sock",
      },
    ];
    const merged = mergeConnectionCatalog(previous, [
      {
        id: "alpha",
        label: "Alpha renamed",
        source: "local-profile",
        is_default: true,
        state: "connecting",
        generation: 2,
      },
    ]);
    expect(merged[0]).toMatchObject({
      label: "Alpha renamed",
      state: "connecting",
      generation: 2,
      type: "local",
      read_only: false,
      auto_connect: true,
      control_socket_path: "/tmp/alpha.sock",
      client_socket_path: "/tmp/alpha-client.sock",
    });
  });

  test("preserves SSH profile DTO fields across transition status catalogs", () => {
    const previous = [
      {
        ...partitionState().connections[0],
        source: "ssh-profile",
        type: "ssh" as const,
        read_only: false,
        auto_connect: true,
        ssh_destination: "operator@dev-box",
        remote_control_socket_path: "/remote/herdr.sock",
        remote_client_socket_path: "/remote/herdr-client.sock",
      },
    ];
    const merged = mergeConnectionCatalog(previous, [
      {
        id: "alpha",
        label: "Remote renamed",
        source: "ssh-profile",
        is_default: true,
        state: "connecting",
        generation: 2,
      },
    ]);
    expect(merged[0]).toMatchObject({
      label: "Remote renamed",
      type: "ssh",
      ssh_destination: "operator@dev-box",
      remote_control_socket_path: "/remote/herdr.sock",
      remote_client_socket_path: "/remote/herdr-client.sock",
    });
  });

  test("drops opposite transport fields when a profile changes type", () => {
    const previous = [
      {
        ...partitionState().connections[0],
        type: "local" as const,
        read_only: false,
        auto_connect: false,
        control_socket_path: "/tmp/old-control.sock",
        client_socket_path: "/tmp/old-render.sock",
      },
    ];
    const [changed] = mergeConnectionCatalog(previous, [
      {
        id: "alpha",
        label: "Remote Alpha",
        source: "ssh-profile",
        is_default: true,
        state: "disconnected",
        generation: 2,
        type: "ssh",
        read_only: false,
        auto_connect: false,
        ssh_destination: "operator@dev-box",
        remote_control_socket_path: "/remote/herdr.sock",
        remote_client_socket_path: "/remote/herdr-client.sock",
      },
    ]);
    expect(changed.type).toBe("ssh");
    expect(changed.control_socket_path).toBeUndefined();
    expect(changed.client_socket_path).toBeUndefined();
    expect(changed.ssh_destination).toBe("operator@dev-box");
  });

  test("restores sessions whose server resource IDs deliberately collide", () => {
    const alpha = partitionState();
    const beta = activateConnectionState(alpha, "beta", 11);

    expect(beta.activeConnectionId).toBe("beta");
    expect(beta.workspaces[0]?.label).toBe("beta");
    expect(beta.pendingFocusWorkspaceId).toBe("beta-pending");
    expect(beta.recentPaneIds).toEqual(["beta-recent", "same-pane"]);

    const restoredAlpha = activateConnectionState(beta, "alpha", 12);
    expect(restoredAlpha.workspaces[0]?.label).toBe("alpha");
    expect(restoredAlpha.pendingFocusWorkspaceId).toBe("alpha-pending");
    expect(restoredAlpha.recentPaneIds).toEqual(["alpha-recent", "same-pane"]);
  });

  test("empties active resources on a runtime replacement", () => {
    const snapshot = partitionState();
    const connections = snapshot.connections.map((connection) =>
      connection.id === "alpha" ? { ...connection, generation: 2 } : connection,
    );
    const reconciliation = reconcileConnectionCatalogSessions(
      snapshot,
      connections,
    );

    expect(reconciliation.activeRuntimeChanged).toBe(true);
    expect(reconciliation.activeSession).toMatchObject({
      serverRuntimeGeneration: 2,
      workspaces: [],
      tabs: [],
      panes: [],
      layout: null,
      selectedPaneId: null,
      pendingFocusWorkspaceId: null,
    });
    expect(reconciliation.activeSession?.panes).not.toContainEqual(
      expect.objectContaining({ terminal_id: "same-terminal" }),
    );
  });

  test("falls back to the default when the active profile is removed", () => {
    const originalSetActiveConnection = bridge.setActiveConnection;
    bridge.setActiveConnection = (() =>
      22) as typeof bridge.setActiveConnection;
    try {
      const snapshot = activateConnectionState(partitionState(), "beta", 11);
      __storeTesting.replaceState(snapshot);
      __storeTesting.applyCatalog(
        snapshot.connections.filter((connection) => connection.id === "alpha"),
        "alpha",
      );
      expect(store.get().activeConnectionId).toBe("alpha");
      expect(store.get().connectionGeneration).toBe(22);
      expect(store.get().workspaces[0]?.label).toBe("alpha");
    } finally {
      bridge.setActiveConnection = originalSetActiveConnection;
      __storeTesting.replaceState(partitionState());
    }
  });

  test("opens the connection this browser was last on, else the default", () => {
    const originalSetActiveConnection = bridge.setActiveConnection;
    bridge.setActiveConnection = (() =>
      22) as typeof bridge.setActiveConnection;
    const previousStorage = globalThis.localStorage;
    const stored = new Map<string, string>();
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: (key: string) => stored.get(key) ?? null,
        setItem: (key: string, value: string) => stored.set(key, value),
        removeItem: (key: string) => stored.delete(key),
      },
    });
    try {
      const pick = (last: string) => {
        stored.set("roamgate:lastConnection", last);
        const snapshot = { ...partitionState(), activeConnectionId: "gone" };
        __storeTesting.replaceState(snapshot);
        __storeTesting.applyCatalog(snapshot.connections, "alpha");
        return store.get().activeConnectionId;
      };
      expect(pick("beta")).toBe("beta");
      // One the catalog no longer has gives way to the default.
      expect(pick("removed")).toBe("alpha");
      expect(stored.get("roamgate:lastConnection")).toBe("alpha");
      store.selectConnection("beta");
      expect(stored.get("roamgate:lastConnection")).toBe("beta");

      __storeTesting.replaceState({
        ...partitionState(),
        activeConnectionId: "legacy-default",
        connections: [],
      });
      __storeTesting.handleBridgeHello({
        default_connection_id: "legacy-default",
      });
      expect(store.get().activeConnectionId).toBe("beta");
      // Reconnecting preserves this tab's choice even if another tab switched.
      store.selectConnection("legacy-default");
      stored.set("roamgate:lastConnection", "beta");
      __storeTesting.handleBridgeHello({
        default_connection_id: "legacy-default",
      });
      expect(store.get().activeConnectionId).toBe("legacy-default");
    } finally {
      bridge.setActiveConnection = originalSetActiveConnection;
      Object.defineProperty(globalThis, "localStorage", {
        configurable: true,
        value: previousStorage,
      });
      __storeTesting.replaceState(partitionState());
    }
  });

  test("publishes an empty active session before replacement refresh", () => {
    const originalAdvanceGeneration = bridge.advanceActiveConnectionGeneration;
    bridge.advanceActiveConnectionGeneration = (() =>
      99) as typeof bridge.advanceActiveConnectionGeneration;
    try {
      const snapshot = partitionState();
      __storeTesting.replaceState(snapshot);
      __storeTesting.applyCatalog(
        snapshot.connections.map((connection) =>
          connection.id === "alpha"
            ? { ...connection, generation: 2 }
            : connection,
        ),
        "alpha",
      );
      expect(store.get()).toMatchObject({
        activeConnectionId: "alpha",
        connectionGeneration: 99,
        serverRuntimeGeneration: 2,
        workspaces: [],
        tabs: [],
        panes: [],
        layout: null,
        selectedPaneId: null,
      });
    } finally {
      bridge.advanceActiveConnectionGeneration = originalAdvanceGeneration;
      __storeTesting.replaceState(partitionState());
    }
  });

  test("invalidates an inactive replacement before it can be restored", () => {
    const snapshot = partitionState();
    const connections = snapshot.connections.map((connection) =>
      connection.id === "beta" ? { ...connection, generation: 2 } : connection,
    );
    const reconciliation = reconcileConnectionCatalogSessions(
      snapshot,
      connections,
    );
    const reconciled: State = {
      ...snapshot,
      ...(reconciliation.activeSession ?? {}),
      connections,
      sessionsByConnectionId: reconciliation.sessionsByConnectionId,
    };
    const beta = activateConnectionState(reconciled, "beta", 11);

    expect(beta.serverRuntimeGeneration).toBe(2);
    expect(beta.workspaces).toEqual([]);
    expect(beta.tabs).toEqual([]);
    expect(beta.panes).toEqual([]);
    expect(beta.selectedPaneId).toBeNull();
    expect(beta.sessionsByConnectionId.beta?.panes).toEqual([]);
  });

  test("drives real refresh and action paths without stale publication after a switch", async () => {
    const originalConnection = bridge.connection;
    const originalSetActiveConnection = bridge.setActiveConnection;
    let activeConnectionId = "alpha";
    let browserGeneration = 10;
    let mode: "refresh" | "action" = "refresh";
    let startedRefreshCalls = 0;
    let signalRefreshStarted!: () => void;
    const refreshStarted = new Promise<void>((resolve) => {
      signalRefreshStarted = resolve;
    });
    let resolveWorkspaces!: (value: unknown) => void;
    let resolveTabs!: (value: unknown) => void;
    let resolvePanes!: (value: unknown) => void;
    let resolveAction!: (value: unknown) => void;
    const workspaceResult = new Promise((resolve) => {
      resolveWorkspaces = resolve;
    });
    const tabResult = new Promise((resolve) => {
      resolveTabs = resolve;
    });
    const paneResult = new Promise((resolve) => {
      resolvePanes = resolve;
    });
    const actionResult = new Promise((resolve) => {
      resolveAction = resolve;
    });
    const callsFor = ((method: string) => {
      if (mode === "action") return actionResult;
      startedRefreshCalls += 1;
      if (startedRefreshCalls === 3) signalRefreshStarted();
      if (method === "workspace.list") return workspaceResult;
      if (method === "tab.list") return tabResult;
      if (method === "pane.list") return paneResult;
      return Promise.reject(new Error(`unexpected method: ${method}`));
    }) as ConnectionClient["call"];

    bridge.connection = ((
      connectionId = activeConnectionId,
      serverRuntimeGeneration: number | null = 1,
    ) => {
      const generation = browserGeneration;
      return {
        connectionId,
        generation,
        serverRuntimeGeneration,
        call: callsFor,
        isCurrent: () =>
          activeConnectionId === connectionId &&
          browserGeneration === generation,
        acceptsServerGeneration: (value: unknown) =>
          value === serverRuntimeGeneration,
      };
    }) as typeof bridge.connection;
    bridge.setActiveConnection = ((connectionId: string) => {
      if (connectionId !== activeConnectionId) {
        activeConnectionId = connectionId;
        browserGeneration += 1;
      }
      return browserGeneration;
    }) as typeof bridge.setActiveConnection;

    try {
      __storeTesting.replaceState(partitionState());
      const refresh = store.refresh();
      await refreshStarted;
      expect(store.selectConnection("beta")).toBe(true);
      resolveWorkspaces({ workspaces: session("stale-refresh").workspaces });
      resolveTabs({ tabs: session("stale-refresh").tabs });
      resolvePanes({ panes: session("stale-refresh").panes });
      await refresh;
      expect(store.get().activeConnectionId).toBe("beta");
      expect(store.get().workspaces[0]?.label).toBe("beta");
      expect(store.get().error).toBeNull();
      expect(store.get().notice).toBeNull();

      activeConnectionId = "alpha";
      browserGeneration = 20;
      mode = "action";
      __storeTesting.replaceState({
        ...partitionState(),
        connectionGeneration: browserGeneration,
      });
      const action = store.createWorkspace("stale-action");
      expect(store.selectConnection("beta")).toBe(true);
      resolveAction({ workspace: { workspace_id: "same-workspace" } });
      await action;
      expect(store.get().activeConnectionId).toBe("beta");
      expect(store.get().workspaces[0]?.label).toBe("beta");
      expect(store.get().error).toBeNull();
      expect(store.get().notice).toBeNull();
    } finally {
      bridge.connection = originalConnection;
      bridge.setActiveConnection = originalSetActiveConnection;
      __storeTesting.replaceState(partitionState());
    }
  });

  test("filters inactive events and keeps task transitions partitioned", () => {
    const snapshot = activateConnectionState(partitionState(), "beta", 11);
    expect(connectionEventIsActive(snapshot, "alpha")).toBe(false);
    expect(connectionEventIsActive(snapshot, "beta")).toBe(true);
    expect(connectionEventIsActive(snapshot, "beta", 0, true)).toBe(false);
    expect(connectionEventIsActive(snapshot, "beta", 1, true)).toBe(true);

    const tracker = new TaskCompletionTracker();
    expect(tracker.update("alpha", [pane("alpha", "working")])).toEqual([]);
    expect(tracker.update("beta", [pane("beta", "done")])).toEqual([]);
    expect(tracker.update("alpha", [pane("alpha", "done")])).toEqual([
      pane("alpha", "done"),
    ]);
    expect(tracker.update("beta", [pane("beta", "working")])).toEqual([]);
    expect(tracker.update("beta", [pane("beta", "idle")])).toEqual([
      pane("beta", "idle"),
    ]);
    tracker.reset("alpha");
    expect(tracker.update("alpha", [pane("alpha", "done")])).toEqual([]);
  });

  test("tells how long a pane's turn ran, once it saw it start", () => {
    const tracker = new TaskCompletionTracker();
    // Working when first seen: its start is unknown.
    tracker.update("alpha", [pane("alpha", "working")], 1_000);
    expect(tracker.turnMs("alpha", "same-pane", 2_000)).toBeUndefined();
    tracker.update("alpha", [pane("alpha", "idle")], 3_000);
    tracker.update("alpha", [pane("alpha", "working")], 10_000);
    expect(tracker.turnMs("alpha", "same-pane", 25_000)).toBe(15_000);
    tracker.update("alpha", [pane("alpha", "done")], 50_000);
    expect(tracker.turnMs("alpha", "same-pane", 51_000)).toBe(40_000);
    // Long after it ended, that turn is not the one told.
    expect(tracker.turnMs("alpha", "same-pane", 50_000 + 3 * 60_000)).toBe(
      undefined,
    );
  });

  test("carries runtime identity in browser and toast activation targets", () => {
    const target = {
      connectionId: "alpha",
      runtimeGeneration: 1,
      workspaceId: "same-workspace",
      paneId: "same-pane",
    };
    expect(taskNotificationTarget("alpha", 1, pane("alpha", "done"))).toEqual(
      target,
    );
    expect(
      taskNotificationTargetFromNotice({
        actionConnectionId: "alpha",
        actionRuntimeGeneration: 1,
        actionWorkspaceId: "same-workspace",
        actionPaneId: "same-pane",
      }),
    ).toEqual(target);
    expect(
      taskNotificationTargetFromNotice({
        actionConnectionId: "alpha",
        actionWorkspaceId: "same-workspace",
        actionPaneId: "same-pane",
      }),
    ).toBeNull();
    expect(taskNotificationTargetIsCurrent(partitionState(), target)).toBe(
      true,
    );
    expect(
      taskNotificationTargetIsCurrent(
        {
          connections: partitionState().connections.map((connection) =>
            connection.id === "alpha"
              ? { ...connection, generation: 2 }
              : connection,
          ),
        },
        target,
      ),
    ).toBe(false);
    expect(taskNotificationTag(target)).not.toBe(
      taskNotificationTag({
        ...target,
        connectionId: "alpha-1",
        paneId: "same-pane",
      }),
    );
    expect(taskNotificationTag(target)).not.toBe(
      taskNotificationTag({ ...target, runtimeGeneration: 2 }),
    );
  });

  test("opens unchanged-generation notifications but rejects replaced targets", async () => {
    const originalConnection = bridge.connection;
    const originalSetActiveConnection = bridge.setActiveConnection;
    let activeConnectionId = "beta";
    let browserGeneration = 11;
    const calls: string[] = [];
    bridge.connection = ((connectionId = activeConnectionId) => {
      const generation = browserGeneration;
      return {
        connectionId,
        generation,
        isCurrent: () =>
          activeConnectionId === connectionId &&
          browserGeneration === generation,
        call: (async (method: string) => {
          calls.push(`${connectionId}:${method}`);
          if (method === "pane.get") return { pane: pane("alpha", "idle") };
          return {};
        }) as ConnectionClient["call"],
      };
    }) as typeof bridge.connection;
    bridge.setActiveConnection = ((connectionId: string) => {
      if (connectionId !== activeConnectionId) {
        activeConnectionId = connectionId;
        browserGeneration += 1;
      }
      return browserGeneration;
    }) as typeof bridge.setActiveConnection;

    const target = taskNotificationTarget("alpha", 1, pane("alpha", "done"));
    try {
      __storeTesting.replaceState({
        ...activateConnectionState(partitionState(), "beta", 11),
        status: "disconnected",
      });
      await store.focusTaskNotificationTarget(target);
      expect(store.get().activeConnectionId).toBe("alpha");
      expect(calls).toEqual([
        "alpha:pane.get",
        "alpha:workspace.focus",
        "alpha:tab.focus",
      ]);

      calls.length = 0;
      activeConnectionId = "beta";
      browserGeneration = 20;
      const beta = activateConnectionState(partitionState(), "beta", 20);
      __storeTesting.replaceState({
        ...beta,
        status: "disconnected",
        connections: beta.connections.map((connection) =>
          connection.id === "alpha"
            ? { ...connection, generation: 2 }
            : connection,
        ),
      });
      await store.focusTaskNotificationTarget(target);
      expect(store.get().activeConnectionId).toBe("beta");
      expect(calls).toEqual([]);
    } finally {
      bridge.connection = originalConnection;
      bridge.setActiveConnection = originalSetActiveConnection;
      __storeTesting.replaceState(partitionState());
    }
  });
});

describe("workspace source navigation", () => {
  function sourceFixture(
    mode: "shared" | "browser-local" = "shared",
    responses: Record<string, unknown> = {},
  ) {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const originalSetActiveConnection = bridge.setActiveConnection;
    let activeConnectionId = "alpha";
    let browserGeneration = 10;
    const calls: {
      connectionId: string;
      method: string;
      params: Record<string, unknown> | undefined;
    }[] = [];
    const workspace = {
      ...partitionState().workspaces[0]!,
      workspace_id: "beta-only",
      label: "Beta source",
      focused: true,
    };
    const target = {
      connectionId: "beta",
      runtimeGeneration: 1,
      workspaceId: workspace.workspace_id,
    };
    let list = async (): Promise<unknown> => ({
      workspaces: [workspace],
      navigation_mode: mode,
    });
    let tabs: Tab[] = [];
    bridge.connection = ((
      connectionId = activeConnectionId,
      runtimeGeneration = 1,
    ) => {
      const generation = browserGeneration;
      const isCurrent = () =>
        activeConnectionId === connectionId && browserGeneration === generation;
      return {
        connectionId,
        generation,
        serverRuntimeGeneration: runtimeGeneration,
        isCurrent,
        acceptsServerGeneration: (value: unknown) =>
          value === runtimeGeneration,
        call: async (method: string, params?: Record<string, unknown>) => {
          calls.push({ connectionId, method, params });
          if (method === "workspace.list") return list();
          if (method in responses) return responses[method];
          if (method === "tab.list") return { tabs };
          if (method === "pane.list") return { panes: [] };
          if (method === "agent.list") return { agents: [] };
          return {};
        },
      };
    }) as typeof bridge.connection;
    bridge.setActiveConnection = (connectionId: string) => {
      if (connectionId !== activeConnectionId) {
        activeConnectionId = connectionId;
        browserGeneration++;
      }
      return browserGeneration;
    };
    const snapshot = partitionState();
    delete snapshot.sessionsByConnectionId.beta;
    __storeTesting.replaceState(snapshot);
    return {
      workspace,
      target,
      calls,
      setList(value: typeof list) {
        list = value;
      },
      setTabs(value: Tab[]) {
        tabs = value;
      },
      restore() {
        bridge.connection = originalConnection;
        bridge.setActiveConnection = originalSetActiveConnection;
        __storeTesting.replaceState(previousState);
      },
    };
  }

  test.each(["shared", "browser-local"] as const)(
    "opens a first-visit %s source independently of cached workspace lists",
    async (mode) => {
      const f = sourceFixture(mode);
      try {
        expect(store.get().sessionsByConnectionId.beta).toBeUndefined();
        expect(await store.focusWorkspaceSource(f.target)).toBe(true);
        expect(store.get().activeConnectionId).toBe("beta");
        expect(f.calls[0]).toMatchObject({
          connectionId: "beta",
          method: "workspace.list",
        });
        if (mode === "shared") {
          expect(
            f.calls.filter((call) => call.method === "workspace.focus"),
          ).toEqual([
            {
              connectionId: "beta",
              method: "workspace.focus",
              params: { workspace_id: "beta-only" },
            },
          ]);
        } else {
          expect(store.get().browserNavigation.workspaceId).toBe("beta-only");
          expect(
            f.calls.some((call) => call.method === "workspace.focus"),
          ).toBe(false);
        }
      } finally {
        f.restore();
      }
    },
  );

  test.each(["shared", "browser-local"] as const)(
    "opens an exact tab without panes on a first-visit %s server",
    async (mode) => {
      const f = sourceFixture(mode);
      const tab = {
        ...partitionState().tabs[0]!,
        tab_id: "beta-tab",
        workspace_id: f.workspace.workspace_id,
        pane_count: 0,
      };
      f.setTabs([{ ...tab, tab_id: "first" }, tab]);
      try {
        expect(
          await store.focusWorkspaceSource({ ...f.target, tabId: tab.tab_id }),
        ).toBe(true);
        if (mode === "shared") {
          expect(
            f.calls.filter(({ method }) => method === "tab.focus"),
          ).toEqual([
            {
              connectionId: "beta",
              method: "tab.focus",
              params: { tab_id: tab.tab_id },
            },
          ]);
        } else {
          expect(
            store.get().browserNavigation.tabIds[f.workspace.workspace_id],
          ).toBe(tab.tab_id);
        }
        expect(f.calls.some(({ method }) => method === "pane.get")).toBe(false);
        expect(
          await store.focusWorkspaceSource({ ...f.target, tabId: "closed" }),
        ).toBe(false);
      } finally {
        f.restore();
      }
    },
  );

  test.each(["no", "a never listed"] as const)(
    "a first-visit browser-local source with %s session lands on its pane, not on the host's focus",
    async (cached) => {
      const other = {
        ...partitionState().workspaces[0]!,
        workspace_id: "beta-other",
        active_tab_id: "beta-other-tab",
        focused: true,
      };
      const tabs = [
        {
          ...session("beta").tabs[0]!,
          tab_id: "beta-other-tab",
          workspace_id: "beta-other",
        },
        {
          ...session("beta").tabs[0]!,
          tab_id: "beta-tab",
          workspace_id: "beta-only",
        },
      ];
      const panes = [
        {
          ...session("beta").panes[0]!,
          pane_id: "beta-other-pane",
          tab_id: "beta-other-tab",
          workspace_id: "beta-other",
          focused: true,
        },
        {
          ...session("beta").panes[0]!,
          pane_id: "beta-pane",
          tab_id: "beta-tab",
          workspace_id: "beta-only",
          focused: true,
        },
      ];
      const f = sourceFixture("browser-local", {
        "tab.list": { tabs },
        "pane.list": { panes },
        "pane.get": { pane: panes[1] },
        "pane.layout": {
          tab_id: "beta-tab",
          focused_pane_id: "beta-pane",
          panes: [{ pane_id: "beta-pane" }],
          splits: [],
        },
      });
      if (cached !== "no") {
        // The catalog can hold an empty session for a connection never shown.
        const current = store.get();
        __storeTesting.replaceState({
          ...current,
          sessionsByConnectionId: {
            ...current.sessionsByConnectionId,
            beta: emptyServerSessionState(1),
          },
        });
      }
      f.setList(async () => ({
        workspaces: [other, { ...f.workspace, focused: false }],
        navigation_mode: "browser-local",
      }));
      try {
        expect(
          await store.focusWorkspaceSource(
            { ...f.target, paneId: "beta-pane" },
            { fromKnownList: true },
          ),
        ).toBe(true);
        expect(store.get().activeConnectionId).toBe("beta");
        // The host's own focus stays where it is.
        expect(
          f.calls.filter((call) =>
            ["workspace.focus", "tab.focus", "pane.focus"].includes(
              call.method,
            ),
          ),
        ).toEqual([]);
        expect(store.get().browserNavigation.workspaceId).toBe("beta-only");
        expect(store.get().selectedPaneId).toBe("beta-pane");
      } finally {
        f.restore();
      }
    },
  );

  test("a pane known from the connection's last list is shown before the host answers", async () => {
    const f = sourceFixture("browser-local");
    const gate = Promise.withResolvers<unknown>();
    f.setList(() => gate.promise);
    try {
      const cached = session("beta", 1, {
        navigationMode: "browser-local",
        workspaces: [
          ...session("beta").workspaces,
          { ...f.workspace, focused: false, active_tab_id: "beta-tab" },
        ],
        tabs: [
          ...session("beta").tabs,
          {
            ...session("beta").tabs[0]!,
            tab_id: "beta-tab",
            workspace_id: f.workspace.workspace_id,
            focused: false,
          },
        ],
        panes: [
          ...session("beta").panes,
          {
            ...session("beta").panes[0]!,
            pane_id: "beta-pane",
            tab_id: "beta-tab",
            workspace_id: f.workspace.workspace_id,
            focused: false,
          },
        ],
      });
      const current = store.get();
      __storeTesting.replaceState({
        ...current,
        sessionsByConnectionId: {
          ...current.sessionsByConnectionId,
          beta: cached,
        },
      });
      // Every host call hangs: the switch must not wait for one.
      expect(
        await store.focusWorkspaceSource(
          { ...f.target, paneId: "beta-pane" },
          { fromKnownList: true },
        ),
      ).toBe(true);
      expect(store.get().activeConnectionId).toBe("beta");
      expect(store.get().browserNavigation.workspaceId).toBe(
        f.workspace.workspace_id,
      );
      expect(store.get().selectedPaneId).toBe("beta-pane");
      expect(f.calls.some((call) => call.method === "pane.get")).toBe(false);
    } finally {
      gate.resolve({ workspaces: [] });
      f.restore();
    }
  });

  test("source validation does not await a coalesced refresh that is already in flight", async () => {
    const f = sourceFixture();
    const gate = Promise.withResolvers<unknown>();
    let lists = 0;
    f.setList(async () =>
      ++lists === 1 ? gate.promise : { workspaces: [f.workspace] },
    );
    try {
      store.selectConnection("beta");
      const refresh = store.refresh();
      expect(await store.focusWorkspaceSource(f.target)).toBe(true);
      expect(f.calls.some((call) => call.method === "workspace.focus")).toBe(
        true,
      );
      gate.resolve({ workspaces: [f.workspace] });
      await refresh;
    } finally {
      gate.resolve({ workspaces: [] });
      f.restore();
    }
  });

  test("a task inbox link resolves the mode of a first-visit server while its refresh is pending", async () => {
    const f = sourceFixture("browser-local");
    const gate = Promise.withResolvers<unknown>();
    const originalTab = partitionState().tabs[0]!;
    const targetTab = {
      ...originalTab,
      tab_id: "beta-tab",
      workspace_id: f.workspace.workspace_id,
    };
    const targetPane = {
      ...pane("beta", "idle"),
      tab_id: targetTab.tab_id,
      workspace_id: f.workspace.workspace_id,
      terminal_id: "original",
    };
    const listResult = {
      workspaces: [
        partitionState().workspaces[0]!,
        { ...f.workspace, focused: false, active_tab_id: targetTab.tab_id },
      ],
      navigation_mode: "browser-local",
    };
    f.setList(() => gate.promise);
    const connection = bridge.connection;
    bridge.connection = (...args) => {
      const client = connection(...args);
      return {
        ...client,
        call: async (method, params) => {
          if (method === "pane.get") return { pane: targetPane };
          if (method === "tab.list") return { tabs: [originalTab, targetTab] };
          if (method === "pane.list") return { panes: [targetPane] };
          return client.call(method, params);
        },
      };
    };
    store.selectConnection("beta");
    const refresh = store.refresh();
    try {
      expect(store.get().navigationMode).toBe("shared");
      const opening = store.focusWorkspaceSource(
        { ...f.target, paneId: targetPane.pane_id },
        { terminalId: "original" },
      );
      await new Promise<void>((resolve) => setImmediate(resolve));
      gate.resolve(listResult);
      expect(await opening).toBe(true);
      expect(store.get().browserNavigation.workspaceId).toBe(
        f.target.workspaceId,
      );
      expect(store.get().navigationMode).toBe("browser-local");
      expect(store.get().selectedPaneId).toBe(targetPane.pane_id);
      expect(
        f.calls.some(
          ({ method }) =>
            method === "workspace.focus" || method === "tab.focus",
        ),
      ).toBe(false);
    } finally {
      gate.resolve(listResult);
      await refresh;
      f.restore();
    }
  });

  test.each(["switch", "replacement"] as const)(
    "a concurrent %s cannot redirect source focus to another connection or generation",
    async (change) => {
      const f = sourceFixture();
      const gate = Promise.withResolvers<unknown>();
      f.setList(() => gate.promise);
      try {
        const opening = store.focusWorkspaceSource(f.target);
        if (change === "switch") store.selectConnection("alpha");
        else {
          const current = store.get();
          __storeTesting.replaceState({
            ...current,
            serverRuntimeGeneration: 2,
            connections: current.connections.map((connection) =>
              connection.id === "beta"
                ? { ...connection, generation: 2 }
                : connection,
            ),
          });
        }
        gate.resolve({ workspaces: [f.workspace] });
        expect(await opening).toBe(false);
        expect(f.calls.some((call) => call.method === "workspace.focus")).toBe(
          false,
        );
      } finally {
        gate.resolve({ workspaces: [] });
        f.restore();
      }
    },
  );

  test("missing source workspaces fail without issuing a focus command", async () => {
    const f = sourceFixture();
    f.setList(async () => ({ workspaces: [] }));
    try {
      expect(await store.focusWorkspaceSource(f.target)).toBe(false);
      expect(store.get().error).toBe("Source workspace is no longer available");
      expect(f.calls.some((call) => call.method === "workspace.focus")).toBe(
        false,
      );
    } finally {
      f.restore();
    }
  });

  test("a task inbox entry cannot open a different terminal that reused the pane ID", async () => {
    const f = sourceFixture();
    const connection = bridge.connection;
    bridge.connection = (...args) => {
      const client = connection(...args);
      return {
        ...client,
        call: async (method, params) => {
          if (method === "pane.get") {
            return {
              pane: { ...pane("beta", "idle"), terminal_id: "replacement" },
            };
          }
          return client.call(method, params);
        },
      };
    };
    try {
      expect(
        await store.focusWorkspaceSource(
          { ...f.target, paneId: "same-pane" },
          { terminalId: "original" },
        ),
      ).toBe(false);
      expect(f.calls.some((call) => call.method === "pane.list")).toBe(true);
      expect(
        f.calls.some(
          (call) =>
            call.method === "workspace.focus" || call.method === "tab.focus",
        ),
      ).toBe(false);
    } finally {
      f.restore();
    }
  });
});

describe("plugin popup toggle", () => {
  test("focuses the target Space even when this browser already shows it", async () => {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const methods: string[] = [];
    bridge.connection = ((connectionId = "alpha", runtimeGeneration = 1) => ({
      connectionId,
      generation: 10,
      serverRuntimeGeneration: runtimeGeneration,
      isCurrent: () => true,
      acceptsServerGeneration: (value: unknown) => value === runtimeGeneration,
      call: async (method: string) => {
        methods.push(method);
        if (method === "popup.close") throw new Error("popup_not_open");
        return {};
      },
    })) as typeof bridge.connection;
    try {
      // The workspace is already marked focused, as browser-local navigation
      // projects it, but Herdr's own focus may sit on another Space.
      __storeTesting.replaceState(partitionState());
      expect(store.get().workspaces[0]?.focused).toBe(true);
      await store.togglePluginPopup("float", "toggle", {
        workspace_id: "same-workspace",
      });
      expect(methods.slice(0, 3)).toEqual([
        "popup.close",
        "workspace.focus",
        "plugin.action.invoke",
      ]);
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(previousState);
    }
  });
});

describe("all-connections topology", () => {
  function mockReads(label: () => string) {
    const original = bridge.readConnection;
    const reads: string[] = [];
    let fail = false;
    bridge.readConnection = (async (connectionId: string, method: string) => {
      reads.push(`${connectionId}:${method}`);
      if (fail) throw new Error("connection went away");
      const fresh = session(label());
      if (method === "workspace.list") return { workspaces: fresh.workspaces };
      if (method === "tab.list") return { tabs: fresh.tabs };
      if (method === "pane.list") return { panes: fresh.panes };
      return null;
    }) as typeof bridge.readConnection;
    return {
      reads,
      failNext() {
        fail = true;
      },
      restore() {
        bridge.readConnection = original;
        setShowAllConnections(false);
        __storeTesting.replaceState(partitionState());
      },
    };
  }

  test("reads another connection only while all connections are shown", async () => {
    const mock = mockReads(() => "beta-live");
    try {
      setShowAllConnections(false);
      __storeTesting.replaceState(partitionState());
      await __storeTesting.refreshConnectionTopology("beta");
      expect(mock.reads).toEqual([]);

      setShowAllConnections(true);
      await __storeTesting.refreshConnectionTopology("beta");
      expect(mock.reads).toHaveLength(4);
      const beta = store.get().sessionsByConnectionId.beta;
      expect(beta?.workspaces[0]?.label).toBe("beta-live");
      expect(beta?.lastRefresh).toBeGreaterThan(0);

      // The displayed connection's top-level state is authoritative.
      mock.reads.length = 0;
      await __storeTesting.refreshConnectionTopology("alpha");
      expect(mock.reads).toEqual([]);
      expect(store.get().workspaces[0]?.label).toBe("alpha");
    } finally {
      mock.restore();
    }
  });

  test("follows another connection's events, not a replaced runtime's", async () => {
    const mock = mockReads(() => "beta-event");
    try {
      setShowAllConnections(true);
      __storeTesting.replaceState(partitionState());
      __storeTesting.handleHerdrEvent({
        connection_id: "beta",
        connection_generation: 0,
        event: "pane.created",
        data: {},
      });
      await new Promise((resolve) => setTimeout(resolve, 200));
      expect(mock.reads).toEqual([]);

      __storeTesting.handleHerdrEvent({
        connection_id: "beta",
        connection_generation: 1,
        event: "pane.created",
        data: {},
      });
      await new Promise((resolve) => setTimeout(resolve, 200));
      expect(mock.reads).toContain("beta:pane.list");
      expect(
        store.get().sessionsByConnectionId.beta?.workspaces[0]?.label,
      ).toBe("beta-event");
    } finally {
      mock.restore();
    }
  });

  test("a failed read keeps what the connection last reported", async () => {
    const mock = mockReads(() => "beta-first");
    try {
      setShowAllConnections(true);
      __storeTesting.replaceState(partitionState());
      await __storeTesting.refreshConnectionTopology("beta");
      mock.failNext();
      await __storeTesting.refreshConnectionTopology("beta");
      const beta = store.get().sessionsByConnectionId.beta;
      expect(beta?.workspaces[0]?.label).toBe("beta-first");
      expect(beta?.error).toBe("connection went away");
    } finally {
      mock.restore();
    }
  });
});

describe("stabilizeRefreshPatch", () => {
  test("returns null when a refresh reproduces the current state", () => {
    const snapshot = partitionState();
    expect(
      stabilizeRefreshPatch(snapshot, {
        workspaces: structuredClone(snapshot.workspaces),
        tabs: structuredClone(snapshot.tabs),
        panes: structuredClone(snapshot.panes),
        layout: structuredClone(snapshot.layout),
        error: null,
        lastRefresh: Date.now(),
      }),
    ).toBeNull();
  });

  test("keeps unchanged slice references and adopts changed ones", () => {
    const snapshot = partitionState();
    const panes = [pane("alpha", "working")];
    const patch = stabilizeRefreshPatch(snapshot, {
      workspaces: structuredClone(snapshot.workspaces),
      tabs: structuredClone(snapshot.tabs),
      panes,
      layout: null,
      error: null,
      lastRefresh: 123,
    });

    expect(patch?.workspaces).toBe(snapshot.workspaces);
    expect(patch?.tabs).toBe(snapshot.tabs);
    expect(patch?.layout).toBe(snapshot.layout);
    expect(patch?.panes).toBe(panes);
    expect(patch?.lastRefresh).toBe(123);
    expect(patch).not.toHaveProperty("error");
  });

  test("publishes scalar-only transitions like selection or error moves", () => {
    const snapshot = partitionState();
    const cleared = stabilizeRefreshPatch(snapshot, {
      selectedPaneId: null,
      error: null,
      lastRefresh: 5,
    });
    expect(cleared).toMatchObject({ selectedPaneId: null, lastRefresh: 5 });

    const failed = stabilizeRefreshPatch(snapshot, {
      error: "boom",
      lastRefresh: 6,
    });
    expect(failed).toMatchObject({ error: "boom", lastRefresh: 6 });
    expect(failed).not.toHaveProperty("selectedPaneId");
  });

  test("returns null when scalar values already match", () => {
    const snapshot = partitionState();
    expect(
      stabilizeRefreshPatch(snapshot, {
        selectedPaneId: snapshot.selectedPaneId,
        error: snapshot.error,
        lastRefresh: Date.now(),
      }),
    ).toBeNull();
  });

  test("keeps the store silent when an idle refresh changes nothing", async () => {
    const originalConnection = bridge.connection;
    const snapshot = partitionState();
    bridge.connection = (() => ({
      connectionId: "alpha",
      generation: 10,
      isCurrent: () => true,
      call: (async (method: string) => {
        if (method === "workspace.list") {
          return { workspaces: structuredClone(snapshot.workspaces) };
        }
        if (method === "tab.list") {
          return { tabs: structuredClone(snapshot.tabs) };
        }
        if (method === "pane.list") {
          return { panes: structuredClone(snapshot.panes) };
        }
        if (method === "pane.layout") return { layout: null };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(snapshot);
      let emissions = 0;
      const unsubscribe = store.subscribe(() => {
        emissions += 1;
      });
      try {
        const before = store.get();
        await store.refresh();
        expect(store.get()).toBe(before);
        expect(emissions).toBe(0);
      } finally {
        unsubscribe();
      }
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(partitionState());
    }
  });
});

describe("worktree hook notices", () => {
  test("dismisses successful hook output after a short actionable window", () => {
    expect(
      summarizeDirectHookResult({
        event: "worktree.created",
        status: "succeeded",
        stdout: "configured checkout",
      }),
    ).toMatchObject({
      kind: "success",
      autoDismissMs: 15_000,
    });
  });

  test("leaves failed hooks on the shared default timeout", () => {
    const notice = summarizeDirectHookResult({
      event: "worktree.before_remove",
      status: "failed",
      exit_code: 1,
      stderr: "cleanup failed",
    });
    expect(notice).toMatchObject({ kind: "error" });
    expect(notice?.autoDismissMs).toBeUndefined();
  });
});

describe("notice dismissal policy", () => {
  test("uses 15 seconds for an ordinary toast", () => {
    expect(DEFAULT_NOTICE_AUTO_DISMISS_MS).toBe(15_000);
    expect(noticeAutoDismissDelay({ kind: "info", message: "Saved" })).toBe(
      15_000,
    );
  });

  test("honors explicit durations and keeps loading notices visible", () => {
    expect(
      noticeAutoDismissDelay({
        kind: "success",
        message: "Copied",
        autoDismissMs: 5_000,
      }),
    ).toBe(5_000);
    expect(
      noticeAutoDismissDelay({
        kind: "info",
        message: "Working",
        loading: true,
      }),
    ).toBeNull();
  });
});

describe("recent pane history", () => {
  const panes = Array.from({ length: 14 }, (_, index) => ({
    pane_id: `pane-${index + 1}`,
  }));

  test("moves the selected pane to the front without duplicates", () => {
    expect(
      nextRecentPaneIds("pane-2", ["pane-1", "pane-2", "pane-3"], panes),
    ).toEqual(["pane-2", "pane-1", "pane-3"]);
  });

  test("prunes missing panes and keeps the history bounded", () => {
    expect(
      nextRecentPaneIds(
        "pane-14",
        ["missing", ...panes.map((pane) => pane.pane_id)],
        panes,
      ),
    ).toEqual([
      "pane-14",
      "pane-1",
      "pane-2",
      "pane-3",
      "pane-4",
      "pane-5",
      "pane-6",
      "pane-7",
      "pane-8",
      "pane-9",
      "pane-10",
      "pane-11",
    ]);
  });

  test("does not add a pane that is no longer live", () => {
    expect(nextRecentPaneIds("missing", ["pane-1", "missing"], panes)).toEqual([
      "pane-1",
    ]);
  });
});

describe("update restart verification", () => {
  test("matches only the expected running server version", () => {
    expect(healthMatchesUpdateVersion({ version: "0.3.0" }, "0.3.0")).toBe(
      true,
    );
    expect(healthMatchesUpdateVersion({ version: "0.2.9" }, "0.3.0")).toBe(
      false,
    );
    expect(healthMatchesUpdateVersion({ ok: true }, "0.3.0")).toBe(false);
  });
});

describe("numbered tab creation", () => {
  test("uses the authoritative number returned by Herdr", () => {
    expect(
      numberedCreatedTabRename({
        type: "tab_created",
        tab: { tab_id: "w1:t7", number: 7, label: "7" },
      }),
    ).toEqual({ tabId: "w1:t7", label: "Tab 7" });
  });

  test("rejects malformed or unrelated responses", () => {
    expect(numberedCreatedTabRename(null)).toBeNull();
    expect(
      numberedCreatedTabRename({
        type: "tab_info",
        tab: { tab_id: "w1:t2", number: 2 },
      }),
    ).toBeNull();
    expect(
      numberedCreatedTabRename({
        type: "tab_created",
        tab: { tab_id: "w1:t2" },
      }),
    ).toBeNull();
    expect(
      numberedCreatedTabRename({
        type: "tab_created",
        tab: { tab_id: "w1:t2", number: 0 },
      }),
    ).toBeNull();
  });
});

describe("worktree removal notices", () => {
  test("keeps a removed-hook failure visible after stale checkout recovery", () => {
    expect(
      worktreeRemovalCompletionNotice(
        {
          recovered_stale_checkout: true,
          terminated_processes: 2,
          preserved_path: "/work/repo.recovered",
        },
        {
          kind: "error",
          message: "Worktree removed hook failed (exit 1)",
          detail: "cleanup failed",
          detailMode: "output",
          detailTitle: "Worktree removed hook output",
        },
      ),
    ).toEqual({
      kind: "error",
      message: "Worktree removed hook failed (exit 1)",
      detail:
        "cleanup failed\nStopped 2 processes still using the checkout.\nStale files were preserved at /work/repo.recovered.",
      detailMode: "output",
      detailTitle: "Worktree removal details",
    });
  });

  test("summarizes recovery when no removed hook ran", () => {
    expect(
      worktreeRemovalCompletionNotice(
        {
          recovered_stale_checkout: true,
          terminated_processes: 0,
        },
        null,
      ),
    ).toEqual({
      kind: "success",
      message: "Worktree removed",
      detail:
        "The checkout was already absent; stale Herdr state was reconciled.",
    });
  });

  test("reports a successful Herdr remove with incomplete local cleanup", () => {
    expect(
      worktreeRemovalCompletionNotice(
        {
          terminated_processes: 0,
          warning: "process 42 survived",
        },
        {
          kind: "success",
          message: "Worktree removed hook completed",
        },
      ),
    ).toEqual({
      kind: "error",
      message: "Worktree removed with cleanup warning",
      detail: "Worktree removed hook completed\nprocess 42 survived",
      detailTitle: "Worktree removal details",
    });
  });
});

describe("pending workspace focus settlement", () => {
  function mockFocusConnection(workspacesFocused: () => unknown[]) {
    const originalConnection = bridge.connection;
    const focusDeferreds: Array<{
      resolve: (value: unknown) => void;
      promise: Promise<unknown>;
    }> = [];
    bridge.connection = ((connectionId = "alpha", generation = 10) => ({
      connectionId,
      generation,
      isCurrent: () => true,
      call: (async (method: string) => {
        if (method === "workspace.focus") {
          const deferred = Promise.withResolvers<unknown>();
          focusDeferreds.push(deferred);
          return deferred.promise;
        }
        if (method === "workspace.list") {
          return { workspaces: workspacesFocused() };
        }
        if (method === "tab.list") return { tabs: [] };
        if (method === "pane.list") return { panes: [] };
        if (method === "pane.layout") return { layout: null };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    return {
      focusDeferreds,
      async resolveFocus(index: number, value: unknown = {}) {
        while (!focusDeferreds[index]) {
          await new Promise((resolve) => setTimeout(resolve, 0));
        }
        focusDeferreds[index].resolve(value);
      },
      restore() {
        bridge.connection = originalConnection;
      },
    };
  }

  function unfocusedWorkspaces(): unknown[] {
    return structuredClone(partitionState().workspaces);
  }

  test("releases a settled pending focus that a fresh observation still misses", async () => {
    const mock = mockFocusConnection(unfocusedWorkspaces);
    try {
      __storeTesting.replaceState(partitionState());
      const action = store.focusWorkspace("other-workspace");
      await mock.resolveFocus(0);
      await action;
      await store.refresh();
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
      expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
    } finally {
      mock.restore();
      __storeTesting.replaceState(partitionState());
    }
  });

  test("keeps an unsettled pending focus across mid-flight refreshes", async () => {
    const mock = mockFocusConnection(unfocusedWorkspaces);
    try {
      __storeTesting.replaceState(partitionState());
      const action = store.focusWorkspace("other-workspace");
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBe("other-workspace");
      expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
      await mock.resolveFocus(0);
      await action;
      await store.refresh();
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
    } finally {
      mock.restore();
      __storeTesting.replaceState(partitionState());
    }
  });

  test("never lets a first same-id attempt settle or clear the second", async () => {
    const mock = mockFocusConnection(unfocusedWorkspaces);
    try {
      __storeTesting.replaceState(partitionState());
      const first = store.focusWorkspace("other-workspace");
      const second = store.focusWorkspace("other-workspace");
      await mock.resolveFocus(0);
      await first;
      expect(store.get().pendingFocusWorkspaceId).toBe("other-workspace");
      expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBe("other-workspace");
      await mock.resolveFocus(1);
      await second;
      await store.refresh();
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
    } finally {
      mock.restore();
      __storeTesting.replaceState(partitionState());
    }
  });

  test("clears the pending focus as soon as the workspace is observed focused", async () => {
    const mock = mockFocusConnection(() => [
      { ...partitionState().workspaces[0], focused: false },
      {
        ...partitionState().workspaces[0],
        workspace_id: "other-workspace",
        focused: true,
      },
    ]);
    try {
      __storeTesting.replaceState(partitionState());
      const action = store.focusWorkspace("other-workspace");
      await mock.resolveFocus(0);
      await action;
      await store.refresh();
      await store.refresh();
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
    } finally {
      mock.restore();
      __storeTesting.replaceState(partitionState());
    }
  });

  for (const observedFocused of [false, true]) {
    for (const sameWorkspace of [false, true]) {
      test(`layout publication preserves a newer ${sameWorkspace ? "same-id" : "different-id"} focus after a ${observedFocused ? "positive" : "negative"} observation`, async () => {
        const originalConnection = bridge.connection;
        const layoutEntered = Promise.withResolvers<void>();
        const layoutResult = Promise.withResolvers<unknown>();
        const focusResult = Promise.withResolvers<unknown>();
        const snapshot = partitionState();
        const oldTarget = observedFocused ? "same-workspace" : "old-target";
        const newTarget = sameWorkspace ? oldTarget : "new-target";
        const workspaces = snapshot.workspaces.map((workspace) => ({
          ...workspace,
          label: "fresh observation",
        }));
        let focus: Promise<unknown> | undefined;
        let refresh: Promise<unknown> | undefined;
        bridge.connection = ((connectionId = "alpha", generation = 10) => ({
          connectionId,
          generation,
          isCurrent: () => true,
          call: (async (method: string) => {
            if (method === "workspace.list") return { workspaces };
            if (method === "tab.list") return { tabs: snapshot.tabs };
            if (method === "pane.list") return { panes: snapshot.panes };
            if (method === "pane.layout") {
              layoutEntered.resolve();
              return layoutResult.promise;
            }
            if (method === "workspace.focus") return focusResult.promise;
            return {};
          }) as ConnectionClient["call"],
        })) as typeof bridge.connection;
        try {
          __storeTesting.replaceState({
            ...snapshot,
            pendingFocusWorkspaceId: oldTarget,
            pendingFocusWorkspaceSeq: -1,
            pendingFocusWorkspaceSettledAt: 1,
          });
          refresh = store.refresh();
          await layoutEntered.promise;
          focus = store.focusWorkspace(newTarget);
          const newSeq = store.get().pendingFocusWorkspaceSeq;
          expect(newSeq).not.toBe(-1);
          layoutResult.resolve({ layout: null });
          await refresh;
          expect(store.get().pendingFocusWorkspaceId).toBe(newTarget);
          expect(store.get().pendingFocusWorkspaceSeq).toBe(newSeq);
          expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
          expect(store.get().workspaces).toEqual(workspaces);
        } finally {
          layoutResult.resolve({ layout: null });
          focusResult.resolve({});
          await refresh;
          await focus;
          await store.refresh();
          bridge.connection = originalConnection;
          __storeTesting.replaceState(partitionState());
        }
      });
    }
  }

  test("restores pending focus deterministically and preserves settled tokens", () => {
    for (const settledAt of [null, 0, 123]) {
      const withPending: State = {
        ...partitionState(),
        lastRefresh: 42,
        pendingFocusWorkspaceId: "alpha-pending",
        pendingFocusWorkspaceSeq: 7,
        pendingFocusWorkspaceSettledAt: settledAt,
      };
      const beta = activateConnectionState(withPending, "beta", 11);
      const restored = activateConnectionState(beta, "alpha", 12);
      expect(restored.pendingFocusWorkspaceId).toBe("alpha-pending");
      expect(restored.pendingFocusWorkspaceSettledAt).toBe(settledAt ?? 42);
      expect(activateConnectionState(beta, "alpha", 12)).toEqual(restored);
    }
  });

  test("clears a failed focus attempt even when the lease is already dead", async () => {
    const originalConnection = bridge.connection;
    bridge.connection = ((connectionId = "alpha", generation = 10) => ({
      connectionId,
      generation,
      isCurrent: () => false,
      call: (async (method: string) => {
        if (method === "workspace.focus") {
          throw new Error("socket gone");
        }
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(partitionState());
      await store.focusWorkspace("other-workspace");
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
      expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(partitionState());
    }
  });

  test("releases a stamped marker when the connection is paused", async () => {
    const originalConnection = bridge.connection;
    bridge.connection = ((connectionId = "alpha", generation = 10) => ({
      connectionId,
      generation,
      isCurrent: () => true,
      call: (async () => ({})) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState({
        ...partitionState(),
        connectionPaused: true,
      });
      await store.focusWorkspace("other-workspace");
      expect(store.get().pendingFocusWorkspaceId).toBeNull();
      expect(store.get().pendingFocusWorkspaceSettledAt).toBeNull();
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(partitionState());
    }
  });

  test("marks a completed focus attempt settled even when the lease is dead", async () => {
    const originalConnection = bridge.connection;
    bridge.connection = ((connectionId = "alpha", generation = 10) => ({
      connectionId,
      generation,
      isCurrent: () => false,
      call: (async () => ({})) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(partitionState());
      await store.focusWorkspace("other-workspace");
      expect(store.get().pendingFocusWorkspaceId).toBe("other-workspace");
      expect(store.get().pendingFocusWorkspaceSettledAt).not.toBeNull();
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(partitionState());
    }
  });
});

describe("basic Herdr 0.9 compatibility", () => {
  test("safe workspace close reports grouped-close refusal without closing the group", async () => {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const calls: unknown[] = [];
    bridge.connection = (() => ({
      connectionId: "alpha",
      generation: 10,
      isCurrent: () => true,
      call: (async (method, params) => {
        calls.push({ method, params });
        throw new Error(
          "workspace_group_close_required: workspace has linked worktrees",
        );
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(partitionState());
      await store.closeWorkspace("workspace_1");
      expect(calls).toEqual([
        { method: "workspace.close", params: { workspace_id: "workspace_1" } },
      ]);
      expect(store.get().notice).toMatchObject({
        kind: "error",
        message: "Workspace belongs to a group",
        detail: expect.stringContaining("Herdr CLI with --group"),
      });
      expect(store.get().workspaces).toEqual(partitionState().workspaces);
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(previousState);
    }
  });

  for (const event of ["layout_updated", "session.resync_required"]) {
    test(`${event} uses generic refresh and queues reconciliation during an in-flight snapshot`, async () => {
      const previousState = store.get();
      const originalConnection = bridge.connection;
      const snapshot = partitionState();
      const refreshedWorkspaces = snapshot.workspaces.map((workspace) => ({
        ...workspace,
        label: "after-layout-event",
      }));
      let lists = 0;
      let published!: () => void;
      let publicationTimer!: ReturnType<typeof setTimeout>;
      const publication = new Promise<void>((resolve, reject) => {
        published = resolve;
        publicationTimer = setTimeout(
          () => reject(new Error("follow-up snapshot was not published")),
          2_000,
        );
      });
      const unsubscribe = store.subscribe(() => {
        if (store.get().workspaces[0]?.label === "after-layout-event") {
          published();
        }
      });
      let release!: () => void;
      const gate = new Promise<void>((resolve) => {
        release = resolve;
      });
      bridge.connection = (() => ({
        connectionId: "alpha",
        generation: 10,
        isCurrent: () => true,
        call: (async (method) => {
          if (method === "workspace.list") {
            lists += 1;
            if (lists === 1) await gate;
            return {
              workspaces:
                lists === 1 ? snapshot.workspaces : refreshedWorkspaces,
            };
          }
          if (method === "tab.list") return { tabs: snapshot.tabs };
          if (method === "pane.list") return { panes: snapshot.panes };
          if (method === "pane.layout") return { layout: null };
          return {};
        }) as ConnectionClient["call"],
      })) as typeof bridge.connection;
      try {
        __storeTesting.replaceState(snapshot);
        const refreshing = store.refresh();
        __storeTesting.handleHerdrEvent({
          event,
          connection_id: "alpha",
          connection_generation: 1,
          data: {},
        });
        await Bun.sleep(100); // The production 80ms event debounce fires while busy.
        expect(lists).toBe(1);
        release();
        await refreshing;
        await publication;
        expect(lists).toBe(2); // No five-second metadata poll needed.
      } finally {
        clearTimeout(publicationTimer);
        unsubscribe();
        release();
        bridge.connection = originalConnection;
        __storeTesting.replaceState(previousState);
      }
    });
  }
});

describe("git status pushes", () => {
  function gitStatus(branch: string): GitStatusSummary {
    return {
      branch,
      ahead: 0,
      behind: 0,
      staged: 0,
      unstaged: 0,
      untracked: 0,
      conflicted: 0,
      dirty: false,
    };
  }

  function withCheckout(snapshot: State, branch: string): State {
    return {
      ...snapshot,
      workspaces: snapshot.workspaces.map((workspace) => ({
        ...workspace,
        worktree: worktreeAt(branch),
      })),
    };
  }

  function worktreeAt(branch: string) {
    return {
      repo_key: "repo",
      repo_name: "repo",
      repo_root: "/a",
      checkout_path: "/a",
      is_linked_worktree: false,
      git_status: gitStatus(branch),
    };
  }

  function pushEvent(branch: string, connection = "alpha") {
    return {
      connection_id: connection,
      connection_generation: 1,
      event: "workspace.git_status",
      data: {
        type: "workspace.git_status",
        statuses: [{ checkout_path: "/a", git_status: gitStatus(branch) }],
      },
    };
  }

  const branch = () => store.get().workspaces[0]?.worktree?.git_status?.branch;

  test("patches only the active, unpaused connection", () => {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    bridge.connection = (() => ({
      connectionId: "alpha",
      generation: 10,
      isCurrent: () => true,
      call: (async () => ({})) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(withCheckout(partitionState(), "old"));
      __storeTesting.handleHerdrEvent(pushEvent("other", "beta"));
      expect(branch()).toBe("old");

      __storeTesting.replaceState({
        ...withCheckout(partitionState(), "old"),
        connectionPaused: true,
      });
      __storeTesting.handleHerdrEvent(pushEvent("paused"));
      expect(branch()).toBe("old");

      __storeTesting.replaceState(withCheckout(partitionState(), "old"));
      __storeTesting.handleHerdrEvent(pushEvent("main"));
      expect(branch()).toBe("main");
      // Other workspace fields come from the last topology read, untouched.
      expect(store.get().workspaces[0]?.label).toBe("alpha");
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(previousState);
    }
  });

  test("a push during an in-flight workspace.list outlives its older reply", async () => {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const snapshot = withCheckout(partitionState(), "old");
    let listBranch = "old";
    const gate = Promise.withResolvers<void>();
    let gated = true;
    bridge.connection = (() => ({
      connectionId: "alpha",
      generation: 10,
      isCurrent: () => true,
      call: (async (method) => {
        if (method === "workspace.list") {
          // The server answered from its cache before the push was sent.
          const workspaces = snapshot.workspaces.map((workspace) => ({
            ...workspace,
            worktree: worktreeAt(listBranch),
          }));
          if (gated) await gate.promise;
          return { workspaces };
        }
        if (method === "tab.list") return { tabs: snapshot.tabs };
        if (method === "pane.list") return { panes: snapshot.panes };
        if (method === "pane.layout") return { layout: null };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(snapshot);
      const refreshing = store.refresh();
      __storeTesting.handleHerdrEvent(pushEvent("new"));
      expect(branch()).toBe("new");
      gate.resolve();
      await refreshing;
      expect(branch()).toBe("new");

      // The overlap ends with that refresh: a later list is authoritative.
      gated = false;
      listBranch = "newer";
      await store.refresh();
      expect(branch()).toBe("newer");
    } finally {
      gate.resolve();
      bridge.connection = originalConnection;
      __storeTesting.replaceState(previousState);
    }
  });
});

describe("agent activity refresh", () => {
  test("reloads server recency and tolerates unavailable agent metadata", async () => {
    const originalConnection = bridge.connection;
    const snapshot = partitionState();
    let sequence = 42;
    let activity = 1234;
    let unavailable = false;
    bridge.connection = (() => ({
      connectionId: "alpha",
      generation: 10,
      isCurrent: () => true,
      call: (async (method) => {
        if (method === "workspace.list")
          return { workspaces: structuredClone(snapshot.workspaces) };
        if (method === "tab.list")
          return { tabs: structuredClone(snapshot.tabs) };
        if (method === "pane.list")
          return { panes: structuredClone(snapshot.panes) };
        if (method === "agent.list") {
          if (unavailable) throw new Error("Unsupported method");
          return {
            agents: snapshot.panes.map((pane) => ({
              ...pane,
              state_change_seq: sequence,
              last_activity_at: activity,
            })),
          };
        }
        if (method === "pane.layout") return { layout: null };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(snapshot);
      await store.refresh();
      expect(store.get().panes[0]?.state_change_seq).toBe(42);
      expect(store.get().panes[0]?.last_activity_at).toBe(1234);
      __storeTesting.replaceState(snapshot); // Fresh browser snapshot has no activity history.
      await store.refresh();
      expect(store.get().panes[0]?.state_change_seq).toBe(42);
      expect(store.get().panes[0]?.last_activity_at).toBe(1234);
      sequence = 2; // Herdr restarted: accept its new sequence rather than a cached maximum.
      await store.refresh();
      expect(store.get().panes[0]?.state_change_seq).toBe(2);
      expect(store.get().panes[0]?.last_activity_at).toBe(1234);
      activity = 2345;
      await store.refresh();
      expect(store.get().panes[0]?.last_activity_at).toBe(2345);
      unavailable = true;
      await store.refresh();
      expect(store.get().error).toBeNull();
      expect(store.get().panes).toEqual(snapshot.panes);
    } finally {
      bridge.connection = originalConnection;
      __storeTesting.replaceState(partitionState());
    }
  });
});

describe("Herdr task notifications", () => {
  const herdrEvent = (data: Record<string, unknown>, connection = "alpha") => ({
    connection_id: connection,
    connection_generation: 1,
    event: "roamgate.task_notification",
    data: { type: "roamgate.task_notification", ...data },
  });

  function enabledState(overrides: Partial<State> = {}): State {
    return {
      ...partitionState(),
      taskNotificationsEnabled: true,
      // Push transport keeps the browser Notification API out of unit tests.
      taskNotificationTransport: "push",
      ...overrides,
    };
  }

  test("parses relayed events and rejects malformed ones", () => {
    expect(
      parseHerdrTaskNotification({
        kind: "blocked",
        agent: "claude",
        title: "claude needs attention",
        body: "",
        workspace_id: "w1",
        pane_id: "w1:p2",
      }),
    ).toEqual({
      kind: "blocked",
      agent: "claude",
      title: "claude needs attention",
      body: null,
      workspaceId: "w1",
      paneId: "w1:p2",
    });
    expect(parseHerdrTaskNotification({ kind: "update", title: "x" })).toBe(
      null,
    );
    expect(parseHerdrTaskNotification({ kind: "completed" })).toBeNull();
  });

  test("reads the bridge capability", () => {
    expect(herdrTaskNotificationsActive(null)).toBe(false);
    expect(
      herdrTaskNotificationsActive({
        hello: true,
        bridge_protocol_version: 2,
        default_connection_id: "alpha",
        capabilities: { herdr_task_notifications: true },
      }),
    ).toBe(true);
  });

  test("shows Herdr's text with a pane action, or none for pane-less alerts", () => {
    try {
      __storeTesting.replaceState(enabledState());
      __storeTesting.handleHerdrEvent(
        herdrEvent({
          kind: "completed",
          agent: "claude",
          title: "claude finished",
          body: "cvision",
          workspace_id: "w1",
          pane_id: "w1:p9",
        }),
      );
      expect(store.get().notice).toMatchObject({
        kind: "success",
        message: "claude finished",
        detail: "cvision",
        actionLabel: "Open agent",
        actionConnectionId: "alpha",
        actionRuntimeGeneration: 1,
        actionWorkspaceId: "w1",
        actionPaneId: "w1:p9",
      });

      __storeTesting.handleHerdrEvent(
        herdrEvent({ kind: "blocked", title: "codex needs input" }),
      );
      const notice = store.get().notice;
      expect(notice).toMatchObject({
        kind: "info",
        message: "codex needs input",
        detail: "Agent",
      });
      expect(notice?.actionPaneId).toBeUndefined();
    } finally {
      __storeTesting.replaceState(partitionState());
    }
  });

  test("respects the toggle, per-kind preferences and the active connection", () => {
    const event = herdrEvent({
      kind: "blocked",
      title: "claude needs attention",
      workspace_id: "w1",
      pane_id: "w1:p9",
    });
    try {
      for (const snapshot of [
        enabledState({ taskNotificationsEnabled: false }),
        enabledState({
          taskNotificationPreferences: { completed: true, blocked: false },
        }),
      ]) {
        __storeTesting.replaceState(snapshot);
        __storeTesting.handleHerdrEvent(event);
        expect(store.get().notice).toBeNull();
      }
      __storeTesting.replaceState(enabledState());
      __storeTesting.handleHerdrEvent({ ...event, connection_id: "beta" });
      expect(store.get().notice).toBeNull();
    } finally {
      __storeTesting.replaceState(partitionState());
    }
  });
});

describe("jumping to another connection's workspace", () => {
  test("lands on a pane only when it is in the named workspace", async () => {
    const originalConnection = bridge.connection;
    const calls: string[] = [];
    bridge.connection = ((connectionId = "alpha") => ({
      connectionId,
      generation: 10,
      isCurrent: () => true,
      call: (async (method: string) => {
        calls.push(`${connectionId}:${method}`);
        if (method === "pane.get") return { pane: pane("alpha", "idle") };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    try {
      __storeTesting.replaceState(partitionState());
      // The pane lives in same-workspace: a target naming another workspace
      // only focuses that workspace.
      await store.jumpToConnectionWorkspace(
        "alpha",
        "other-workspace",
        "same-pane",
      );
      await Promise.resolve();
      expect(calls).toEqual(["alpha:pane.get", "alpha:workspace.focus"]);

      calls.length = 0;
      await store.jumpToConnectionWorkspace(
        "alpha",
        "same-workspace",
        "same-pane",
      );
      await Promise.resolve();
      expect(calls[0]).toBe("alpha:pane.get");
      expect(calls.slice(-2)).toEqual([
        "alpha:workspace.focus",
        "alpha:tab.focus",
      ]);
    } finally {
      bridge.connection = originalConnection;
    }
  });
});

describe("jumping to a workspace while the connection changes", () => {
  function mockConnections(
    onCall?: (connectionId: string, method: string) => void,
  ) {
    const originalConnection = bridge.connection;
    const calls: string[] = [];
    bridge.connection = ((connectionId = "alpha") => ({
      connectionId,
      generation: 10,
      isCurrent: () => true,
      call: (async (method: string) => {
        calls.push(`${connectionId}:${method}`);
        onCall?.(connectionId, method);
        const listed = session(connectionId);
        if (method === "pane.get") return { pane: listed.panes[0] };
        if (method === "workspace.list")
          return { workspaces: listed.workspaces };
        if (method === "tab.list") return { tabs: listed.tabs };
        if (method === "pane.list") return { panes: listed.panes };
        return {};
      }) as ConnectionClient["call"],
    })) as typeof bridge.connection;
    return {
      calls,
      restore: () => {
        bridge.connection = originalConnection;
      },
    };
  }

  test("focuses nothing when another connection is chosen during the pane check", async () => {
    const { calls, restore } = mockConnections((_connection, method) => {
      if (method === "pane.get")
        __storeTesting.replaceState({
          ...partitionState(),
          activeConnectionId: "beta",
          connectionGeneration: 11,
        });
    });
    try {
      __storeTesting.replaceState(partitionState());
      await store.jumpToConnectionWorkspace(
        "alpha",
        "same-workspace",
        "same-pane",
      );
      await Promise.resolve();
      expect(calls).toEqual(["alpha:pane.get"]);
    } finally {
      restore();
    }
  });

  test("switches to the target's connection and focuses there", async () => {
    const { calls, restore } = mockConnections();
    try {
      __storeTesting.replaceState(partitionState());
      await store.jumpToConnectionWorkspace(
        "beta",
        "same-workspace",
        "same-pane",
      );
      await Promise.resolve();
      expect(calls).toContain("beta:pane.get");
      expect(calls.slice(-2)).toEqual([
        "beta:workspace.focus",
        "beta:tab.focus",
      ]);
      expect(calls.some((call) => call.startsWith("alpha:"))).toBe(false);
    } finally {
      restore();
    }
  });
});

test("a delayed Ranger pane lookup cannot override a newer show target", async () => {
  const originalConnection = bridge.connection;
  const originalPane = store.focusPane;
  const originalWorkspace = store.focusWorkspace;
  const originalPaneNow = store.focusPaneNow;
  const originalWorkspaceNow = store.focusWorkspaceNow;
  const pending = Promise.withResolvers<unknown>();
  const focused: string[] = [];
  bridge.connection = ((connectionId = "alpha") => ({
    connectionId,
    generation: 10,
    isCurrent: () => true,
    call: (async () => pending.promise) as ConnectionClient["call"],
  })) as typeof bridge.connection;
  store.focusPane = async (id) => {
    focused.push(`pane:${id}`);
  };
  store.focusWorkspace = async (id) => {
    focused.push(`workspace:${id}`);
  };
  // Past the focus guard, the jump focuses through the guard-free variants.
  store.focusPaneNow = store.focusPane as typeof store.focusPaneNow;
  store.focusWorkspaceNow =
    store.focusWorkspace as typeof store.focusWorkspaceNow;
  try {
    __storeTesting.replaceState(partitionState());
    const first = store.jumpToConnectionWorkspace(
      "alpha",
      "same-workspace",
      "same-pane",
    );
    await store.jumpToConnectionWorkspace("alpha", "newer-workspace");
    pending.resolve({ pane: pane("alpha", "idle") });
    await first;
    expect(focused).toEqual(["workspace:newer-workspace"]);
  } finally {
    bridge.connection = originalConnection;
    store.focusPane = originalPane;
    store.focusWorkspace = originalWorkspace;
    store.focusPaneNow = originalPaneNow;
    store.focusWorkspaceNow = originalWorkspaceNow;
  }
});

describe("listening port scans", () => {
  test("a rescan is not blocked, and a stale scan cannot overwrite a newer connection's", async () => {
    const previousState = store.get();
    const previousConnection = bridge.connection;
    const snapshot = partitionState();
    const pending: {
      connectionId: string;
      resolve: (value: unknown) => void;
    }[] = [];
    bridge.connection = (connectionId = "alpha") => ({
      connectionId,
      generation: snapshot.connectionGeneration,
      serverRuntimeGeneration: 1,
      isCurrent: () => true,
      acceptsServerGeneration: () => true,
      call: (method: string) => {
        expect(method).toBe("forward.candidates");
        return new Promise((resolve) =>
          pending.push({ connectionId, resolve }),
        );
      },
    });
    const answer = (connectionId: string, port: number) => {
      for (const call of pending.filter((c) => c.connectionId === connectionId))
        call.resolve({ candidates: [{ port }] });
    };
    try {
      __storeTesting.replaceState(snapshot);
      const first = store.refreshListeners();
      await Promise.resolve();
      expect(store.get().listenersBusy).toBe(true);

      __storeTesting.replaceState({
        ...store.get(),
        activeConnectionId: "beta",
      });
      const second = store.refreshListeners();
      await Promise.resolve();
      // Both scans reached the server: the second was not swallowed.
      expect(pending.map((c) => c.connectionId)).toEqual([
        "alpha",
        "alpha",
        "beta",
        "beta",
      ]);

      answer("beta", 4000);
      await second;
      answer("alpha", 3000);
      await first;
      expect(store.get().listeners).toEqual({
        connectionId: "beta",
        remote: [{ port: 4000 }],
        local: [{ port: 4000 }],
      });
      expect(store.get().listenersBusy).toBe(false);
    } finally {
      bridge.connection = previousConnection;
      __storeTesting.replaceState(previousState);
    }
  });
});

test("a failed forward.close keeps the still-live forward visible", async () => {
  const previous = store.get();
  const originalConnection = bridge.connection;
  const forward = {
    id: "alpha:local:3000",
    connection_id: "alpha",
    direction: "local" as const,
    local_port: 3000,
    remote_port: 3000,
    state: "open" as const,
  };
  const snapshot = { ...partitionState(), forwards: [forward] };
  bridge.connection = (connectionId = "alpha") => ({
    connectionId,
    generation: snapshot.connectionGeneration,
    serverRuntimeGeneration: 1,
    isCurrent: () => true,
    acceptsServerGeneration: () => true,
    call: async () => {
      throw new Error("close failed");
    },
  });
  try {
    __storeTesting.replaceState(snapshot);
    await store.closeForward(forward.id);
    expect(store.get().forwards).toEqual([forward]);
  } finally {
    bridge.connection = originalConnection;
    __storeTesting.replaceState(previous);
  }
});

test("a port confirmation cannot open on a replacement connection", async () => {
  const previous = store.get();
  const originalConnection = bridge.connection;
  let called = false;
  bridge.connection = (() => {
    called = true;
    throw new Error("must not dispatch");
  }) as typeof bridge.connection;
  try {
    const snapshot = partitionState();
    __storeTesting.replaceState(snapshot);
    expect(
      await store.openForward(3000, {
        direction: "remote",
        target: {
          connectionId: "alpha",
          generation: snapshot.connectionGeneration - 1,
        },
      }),
    ).toBeNull();
    expect(called).toBe(false);
  } finally {
    bridge.connection = originalConnection;
    __storeTesting.replaceState(previous);
  }
});

describe("jumping to another connection while it changes again", () => {
  test("focuses nothing when the connection's runtime changes while its workspaces load", async () => {
    const previousState = store.get();
    const previousConnection = bridge.connection;
    const calls: string[] = [];
    bridge.connection = (connectionId = "alpha") => ({
      connectionId,
      generation: store.get().connectionGeneration,
      serverRuntimeGeneration: 1,
      isCurrent: () => true,
      acceptsServerGeneration: () => true,
      call: (async (method: string) => {
        calls.push(`${connectionId}:${method}`);
        if (method === "workspace.list") {
          // The connection is reopened on a new runtime meanwhile.
          __storeTesting.replaceState({
            ...store.get(),
            activeConnectionId: "alpha",
            connectionGeneration: store.get().connectionGeneration + 1,
          });
          return { workspaces: session("alpha").workspaces };
        }
        if (method === "tab.list") return { tabs: session("alpha").tabs };
        if (method === "pane.list") return { panes: session("alpha").panes };
        return {};
      }) as ConnectionClient["call"],
    });
    try {
      __storeTesting.replaceState({
        ...partitionState(),
        activeConnectionId: "beta",
      });
      await store.jumpToConnectionWorkspaceNow("alpha", "same-workspace");
      await Promise.resolve();
      expect(calls.filter((call) => call.endsWith(".focus"))).toEqual([]);
      expect(calls).toContain("alpha:workspace.list");

      __storeTesting.replaceState({
        ...partitionState(),
        activeConnectionId: "beta",
      });
      calls.length = 0;
      await store.jumpToConnectionPaneNow("alpha", "same-pane");
      await Promise.resolve();
      expect(calls.filter((call) => call.endsWith(".focus"))).toEqual([]);
      expect(calls).toContain("alpha:workspace.list");
    } finally {
      bridge.connection = previousConnection;
      __storeTesting.replaceState(previousState);
    }
  });
});

describe("overlay tab", () => {
  const overlayTab = {
    tab_id: "float-tab",
    workspace_id: "same-workspace",
    number: 2,
    label: "Float terminal",
    focused: false,
    pane_count: 1,
    agent_status: "unknown",
  };
  const overlayPane: Pane = {
    pane_id: "float-pane",
    terminal_id: "float-terminal",
    workspace_id: "same-workspace",
    tab_id: "float-tab",
    focused: false,
    cwd: "/work/root",
    agent_status: "unknown",
    revision: 1,
  };
  const overlayLayout = {
    workspace_id: "same-workspace",
    tab_id: "float-tab",
    zoomed: false,
    area: { x: 0, y: 0, width: 100, height: 40 },
    focused_pane_id: "float-pane",
    panes: [
      {
        pane_id: "float-pane",
        focused: true,
        rect: { x: 0, y: 0, width: 100, height: 40 },
      },
    ],
    splits: [],
  };

  function fixture(options: { withOverlay: boolean; listed?: boolean }) {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const calls: { method: string; params: Record<string, unknown> }[] = [];
    let created = false;
    bridge.connection = ((connectionId = "alpha", runtimeGeneration = 1) => ({
      connectionId,
      generation: 10,
      serverRuntimeGeneration: runtimeGeneration,
      isCurrent: () => true,
      acceptsServerGeneration: (value: unknown) => value === runtimeGeneration,
      call: async (method: string, params: Record<string, unknown> = {}) => {
        calls.push({ method, params });
        const base = session("alpha");
        const listed = options.withOverlay || options.listed || created;
        if (method === "workspace.list")
          return {
            workspaces: base.workspaces.map((workspace) => ({
              ...workspace,
              tab_count: listed ? 2 : 1,
              pane_count: listed ? 2 : 1,
            })),
          };
        if (method === "tab.list")
          return { tabs: [...base.tabs, ...(listed ? [overlayTab] : [])] };
        if (method === "pane.list")
          return { panes: [...base.panes, ...(listed ? [overlayPane] : [])] };
        if (method === "pane.layout")
          return params.pane_id === "float-pane"
            ? { layout: overlayLayout }
            : { layout: null };
        if (method === "tab.create") {
          created = true;
          return {
            type: "tab_created",
            tab: overlayTab,
            root_pane: overlayPane,
          };
        }
        return {};
      },
    })) as typeof bridge.connection;
    __resetOverlayTabsForTests();
    if (options.withOverlay)
      setOverlayTab("alpha", "same-workspace", "float-tab");
    const state = partitionState();
    __storeTesting.replaceState({
      ...state,
      overlayTabs: options.withOverlay ? [overlayTab] : [],
      overlayPanes: options.withOverlay ? [overlayPane] : [],
    });
    return {
      calls,
      restore() {
        bridge.connection = originalConnection;
        __resetOverlayTabsForTests();
        __storeTesting.replaceState(previousState);
      },
    };
  }

  test("shows and hides an existing overlay tab without creating one", async () => {
    const f = fixture({ withOverlay: true });
    try {
      await store.toggleOverlay();
      expect(store.get().overlayOpen).toBe(true);
      expect(store.get().overlayMounted).toBe(true);
      expect(store.get().overlayLayout?.tab_id).toBe("float-tab");
      expect(store.get().overlaySelectedPaneId).toBe("float-pane");
      await store.toggleOverlay();
      expect(store.get().overlayOpen).toBe(false);
      // Hidden, it stays mounted so its terminal stays attached.
      expect(store.get().overlayMounted).toBe(true);
      expect(f.calls.some((call) => call.method === "tab.create")).toBe(false);
    } finally {
      f.restore();
    }
  });

  test("creates, marks and shows a shell tab in a Space without one", async () => {
    const f = fixture({ withOverlay: false });
    try {
      await store.showOverlay();
      const create = f.calls.find((call) => call.method === "tab.create");
      expect(create?.params).toMatchObject({
        workspace_id: "same-workspace",
        focus: false,
        label: "Float terminal",
      });
      expect(overlayTabIdFor("alpha", "same-workspace")).toBe("float-tab");
      for (let i = 0; i < 20 && !store.get().overlayTabs.length; i++)
        await Bun.sleep(5);
      expect(store.get().overlayOpen).toBe(true);
      expect(store.get().overlayTabs.map((tab) => tab.tab_id)).toEqual([
        "float-tab",
      ]);
      // Never listed with the strip's tabs.
      expect(store.get().tabs.map((tab) => tab.tab_id)).toEqual(["same-tab"]);
      expect(store.get().workspaces[0]?.tab_count).toBe(1);
    } finally {
      f.restore();
    }
  });

  test("an overlay pane takes focus inside the overlay, not as the tab", async () => {
    const f = fixture({ withOverlay: true });
    try {
      await store.showOverlay();
      const navigation = store.get().browserNavigation;
      await store.focusPane("float-pane");
      expect(store.get().overlaySelectedPaneId).toBe("float-pane");
      expect(store.get().selectedPaneId).toBe("same-pane");
      expect(store.get().browserNavigation).toBe(navigation);
      expect(f.calls.some((call) => call.method === "pane.focus")).toBe(false);
    } finally {
      f.restore();
    }
  });

  function withMemoryStorage<T>(run: () => Promise<T>) {
    const previous = globalThis.localStorage;
    const values = new Map<string, string>();
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        get length() {
          return values.size;
        },
        key: (index: number) => [...values.keys()][index] ?? null,
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
        removeItem: (key: string) => values.delete(key),
        clear: () => values.clear(),
      },
    });
    return run().finally(() =>
      Object.defineProperty(globalThis, "localStorage", {
        configurable: true,
        value: previous,
      }),
    );
  }

  /** A reload: the page starts with nothing listed, then reads the lists. */
  async function reload() {
    __storeTesting.replaceState({
      ...store.get(),
      workspaces: [],
      overlayOpen: false,
      overlayMounted: false,
      overlayLayout: null,
    });
    await store.refresh();
  }

  test("a reload shows the overlay again where this browser left it shown", () =>
    withMemoryStorage(async () => {
      const f = fixture({ withOverlay: true });
      try {
        await store.showOverlay();
        expect(overlayWasShown("alpha", "same-workspace")).toBe(true);
        // The page reloads: the overlay starts hidden and comes back.
        await reload();
        expect(store.get().overlayOpen).toBe(true);
        expect(store.get().overlayLayout?.tab_id).toBe("float-tab");
        // Hidden, a reload leaves it hidden.
        await store.hideOverlay();
        expect(overlayWasShown("alpha", "same-workspace")).toBe(false);
        await reload();
        expect(store.get().overlayOpen).toBe(false);
      } finally {
        f.restore();
      }
    }));

  test("a reload opens no overlay for another Space than the one left shown", () =>
    withMemoryStorage(async () => {
      const f = fixture({ withOverlay: true });
      try {
        rememberOverlayShown("alpha", "other-workspace", true);
        await reload();
        expect(store.get().overlayOpen).toBe(false);
      } finally {
        f.restore();
      }
    }));

  test("a reload waits for the server's mark of the overlay tab", () =>
    withMemoryStorage(async () => {
      // Herdr lists the tab; the mark is not known yet.
      const f = fixture({ withOverlay: false, listed: true });
      try {
        rememberOverlayShown("alpha", "same-workspace", true);
        await reload();
        expect(store.get().overlayOpen).toBe(false);
        // The mark arrives with the interface settings; the next list read
        // moves the tab to the overlay.
        setOverlayTab("alpha", "same-workspace", "float-tab");
        await store.refresh();
        expect(store.get().overlayOpen).toBe(true);
        expect(store.get().overlayLayout?.tab_id).toBe("float-tab");
      } finally {
        f.restore();
      }
    }));

  /** Two Spaces shown by this browser alone, each with its overlay tab. */
  function spacesFixture() {
    const previousState = store.get();
    const originalConnection = bridge.connection;
    const space = (id: string, number: number) => ({
      workspace: {
        workspace_id: id,
        number,
        label: id,
        focused: false,
        pane_count: 2,
        tab_count: 2,
        active_tab_id: `${id}-tab`,
        agent_status: "idle",
      },
      tabs: [
        {
          tab_id: `${id}-tab`,
          workspace_id: id,
          number: 1,
          label: "1",
          focused: true,
          pane_count: 1,
          agent_status: "idle",
        },
        { ...overlayTab, tab_id: `${id}-float`, workspace_id: id },
      ],
      panes: [
        {
          ...overlayPane,
          pane_id: `${id}-pane`,
          terminal_id: `${id}-terminal`,
          tab_id: `${id}-tab`,
          workspace_id: id,
        },
        {
          ...overlayPane,
          pane_id: `${id}-float-pane`,
          terminal_id: `${id}-float-terminal`,
          tab_id: `${id}-float`,
          workspace_id: id,
        },
      ],
    });
    const spaces = [space("space-a", 1), space("space-b", 2)];
    bridge.connection = ((connectionId = "alpha", runtimeGeneration = 1) => ({
      connectionId,
      generation: 10,
      serverRuntimeGeneration: runtimeGeneration,
      isCurrent: () => true,
      acceptsServerGeneration: (value: unknown) => value === runtimeGeneration,
      call: async (method: string, params: Record<string, unknown> = {}) => {
        // A host round trip: the switch shows before any answer.
        await new Promise((resolve) => setTimeout(resolve, 1));
        if (method === "workspace.list")
          return {
            navigation_mode: "browser-local",
            workspaces: spaces.map((each) => each.workspace),
          };
        if (method === "tab.list")
          return { tabs: spaces.flatMap((each) => each.tabs) };
        if (method === "pane.list")
          return { panes: spaces.flatMap((each) => each.panes) };
        if (method === "pane.layout") {
          const pane = spaces
            .flatMap((each) => each.panes)
            .find((each) => each.pane_id === params.pane_id);
          return pane
            ? {
                layout: {
                  ...overlayLayout,
                  workspace_id: pane.workspace_id,
                  tab_id: pane.tab_id,
                  focused_pane_id: pane.pane_id,
                  panes: [
                    { ...overlayLayout.panes[0]!, pane_id: pane.pane_id },
                  ],
                },
              }
            : { layout: null };
        }
        return {};
      },
    })) as typeof bridge.connection;
    __resetOverlayTabsForTests();
    setOverlayTab("alpha", "space-a", "space-a-float");
    setOverlayTab("alpha", "space-b", "space-b-float");
    __storeTesting.replaceState({
      ...partitionState(),
      navigationMode: "browser-local",
    });
    // What every emit put on screen: the displayed Space and its overlay.
    const shown: { space: string | undefined; open: boolean }[] = [];
    const unsubscribe = store.subscribe(() => {
      const state = store.get();
      shown.push({
        space: state.workspaces.find((each) => each.focused)?.workspace_id,
        open: state.overlayOpen,
      });
    });
    return {
      shown,
      async settle() {
        for (let i = 0; i < 5; i++) await store.refresh();
      },
      restore() {
        unsubscribe();
        bridge.connection = originalConnection;
        __resetOverlayTabsForTests();
        __storeTesting.replaceState(previousState);
      },
    };
  }

  test("a Space switch brings back that Space's own overlay and never hides it afterwards", () =>
    withMemoryStorage(async () => {
      const f = spacesFixture();
      try {
        await store.refresh();
        await store.focusWorkspace("space-a");
        await store.showOverlay();
        await store.focusWorkspace("space-b");
        await store.showOverlay();
        await f.settle();
        expect(store.get().overlayOpen).toBe(true);
        // Back to A, whose overlay was left shown: it shows at once and stays
        // shown through every later step of the switch.
        f.shown.length = 0;
        const switching = store.focusWorkspace("space-a");
        expect(f.shown[0]).toEqual({ space: "space-a", open: true });
        await switching;
        await f.settle();
        expect(
          f.shown.filter((each) => each.space === "space-a" && !each.open),
        ).toEqual([]);
        expect(store.get().overlayOpen).toBe(true);
        expect(store.get().overlayLayout?.tab_id).toBe("space-a-float");
        expect(overlayWasShown("alpha", "space-a")).toBe(true);
        expect(overlayWasShown("alpha", "space-b")).toBe(true);
      } finally {
        f.restore();
      }
    }));

  test("a Space switch shows only the displayed Space's overlay, as it was left", () =>
    withMemoryStorage(async () => {
      const f = spacesFixture();
      try {
        await store.refresh();
        await store.focusWorkspace("space-a");
        await store.showOverlay();
        // B's overlay was never shown: A's state does not carry over to it.
        f.shown.length = 0;
        const switching = store.focusWorkspace("space-b");
        expect(f.shown[0]).toEqual({ space: "space-b", open: false });
        await switching;
        await f.settle();
        expect(f.shown.some((each) => each.open)).toBe(false);
        // The switch did not hide A's: it is back with A.
        expect(overlayWasShown("alpha", "space-a")).toBe(true);
        await store.focusWorkspace("space-a");
        await f.settle();
        expect(store.get().overlayOpen).toBe(true);
        expect(store.get().overlayLayout?.tab_id).toBe("space-a-float");
        // Only an explicit hide hides it, and for its Space alone.
        await store.hideOverlay();
        await store.focusWorkspace("space-b");
        await store.focusWorkspace("space-a");
        await f.settle();
        expect(store.get().overlayOpen).toBe(false);
      } finally {
        f.restore();
      }
    }));

  test("back to tabs unmarks the tab and hides the overlay", async () => {
    const f = fixture({ withOverlay: true });
    try {
      await store.showOverlay();
      await store.unmarkOverlayTab("float-tab");
      expect(store.get().overlayOpen).toBe(false);
      expect(overlayTabIdFor("alpha", "same-workspace")).toBeNull();
      expect(store.get().tabs.some((tab) => tab.tab_id === "float-tab")).toBe(
        true,
      );
    } finally {
      f.restore();
    }
  });
});
