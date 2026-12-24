import { expect, jest, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

/**
 * The board view's Work mode: the inbox's panel, head and columns with
 * the work items as content. The mode switch in the head and by [ ]; the
 * columns are the view's lanes (side by side on a wide pane), the cards
 * its card frame; j/k/h/l, Enter opens the item's detail (its
 * description, state, tags, thread) in the view, Esc goes back; a adds
 * an item from free text and images; the scope and the search (#tag): the
 * project of the workspace the page shows, remembered choices, the tags.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the board view's Work mode, in an isolated DOM runtime",
    "ROAMGATE_WORK_BOARD_DOM_TEST",
    40_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  installTestDom({ url: "http://localhost/", width: 1280 });
  // A wide pane: the columns stand side by side.
  (HTMLElement.prototype as any).getBoundingClientRect = function () {
    return {
      width: this.classList?.contains("mr-reviews-panel") ? 1280 : 100,
      height: 800,
      top: 0,
      left: 0,
      right: 1280,
      bottom: 800,
      x: 0,
      y: 0,
      toJSON() {},
    };
  };
  const React = await import("react");
  const { act } = React;

  const item = (
    id: string,
    project: string,
    state: string,
    tags: string[],
    extra: Record<string, unknown> = {},
  ) => ({
    id,
    project,
    title: `Item ${id}`,
    state,
    tags,
    links: [],
    createdAt: "2026-11-20T10:00:00.000Z",
    updatedAt: `2026-11-20T10:00:${id.slice(0, 2)}.000Z`,
    by: "agent" as const,
    ...extra,
  });
  const board: {
    projects: Record<string, unknown>[];
    items: ReturnType<typeof item>[];
  } = {
    projects: [
      {
        id: "gst2",
        name: "gst2",
        roots: [{ connectionId: "desktop", path: "/home/me/gstreamer/2.0" }],
        done: {
          kind: "branch",
          root: "/home/me/gstreamer/2.0",
          branch: "main",
        },
        tags: ["rfcs"],
        coordinator: { session: "desktop/w32:p1" },
      },
      {
        id: "roamgate",
        name: "roamgate",
        roots: [{ connectionId: "desktop", path: "/home/me/misc/roamgate" }],
        done: { kind: "deployed" },
      },
    ],
    items: [
      item("1100000000000000", "gst2", "you", ["caps", "pads"]),
      item("1200000000000000", "gst2", "doing", ["caps", "docs"], {
        owner: { session: "desktop/w32:p1", task: "abc12345" },
        links: [{ kind: "commit", sha: "abcdef1234", subject: "Fix caps" }],
      }),
      item("1300000000000000", "gst2", "open", ["caps", "t1"], {
        needsTriage: true,
      }),
      item("1400000000000000", "gst2", "open", ["t2", "t3"], {
        questions: 3,
      }),
      item("1500000000000000", "gst2", "open", ["t4", "t5"]),
      item("1600000000000000", "gst2", "open", ["t6", "t7"]),
      item("1700000000000000", "gst2", "done", ["t8", "t9"]),
      item("2100000000000000", "roamgate", "you", ["reviews"]),
      item("2200000000000000", "roamgate", "open", ["voice"]),
    ],
  };
  let workspace: {
    connectionId: string;
    workspaceId: string;
    label: string;
    checkoutPath: string | null;
    repoRoot: string | null;
    /** Its panes: the coordinator's makes it the coordinator's workspace. */
    panes?: { pane_id: string; cwd?: string }[];
  } | null = {
    connectionId: "desktop",
    workspaceId: "w1",
    label: "gst2-caps",
    checkoutPath: "/home/me/gstreamer/2.0/gst2-caps",
    repoRoot: null,
    // The gst2 coordinator's workspace: its board is the whole project.
    panes: [{ pane_id: "w32:p1" }],
  };
  /** The workspace the board is shown from unless a test says otherwise. */
  const gst2Workspace = workspace;
  const calls: [string, Record<string, unknown>][] = [];
  /** What the server says of the workspace's board (`place`). */
  let placeAnswer: Record<string, unknown> = {};
  /** The board read again (r, its button). */
  let reloads = 0;
  /** The board's readers: a push (an agent's change) draws them again. */
  const boardReaders = new Set<() => void>();
  const pushBoard = async () => {
    await act(async () => {
      for (const reader of boardReaders) reader();
    });
  };
  /** The next add's item is not on the board's read yet (a push brings it). */
  let addUnread = false;
  /** While set, the next add fails with these words. */
  let addFails: string | null = null;
  /** Where the sessions run, as `session_target` answers, by address. */
  let sessionTargets: Record<string, unknown> = {};
  /** Answers given first, one per call, by address (then the targets'). */
  let sessionAnswers: Record<string, unknown[]> = {};
  /** The page's connections, when a test says (the real store's else). */
  let pageConnections:
    | { id: string; label: string; state: string; generation: number }[]
    | null = null;
  const workModule = await import("../work");
  mock.module("../work", () => ({
    ...workModule,
    useWorkBoard: () => {
      const [, setRead] = React.useState(0);
      React.useEffect(() => {
        const reader = () => setRead((count) => count + 1);
        boardReaders.add(reader);
        return () => {
          boardReaders.delete(reader);
        };
      }, []);
      return {
        board,
        error: null,
        reload: async () => {
          reloads++;
        },
      };
    },
    workCall: async (method: string, params: Record<string, unknown>) => {
      calls.push([method, params]);
      if (method === "link_target") {
        // The server finds the checkout: the link's root, else the
        // project's; a commit in none says so plainly.
        const link = params.link as {
          kind: string;
          root?: string;
          sha?: string;
          path?: string;
        };
        if (link.kind === "file")
          return {
            target: {
              connectionId: link.path === "far.md" ? "mac" : "desktop",
              root: link.root ?? "/src/gst2",
              path: link.path,
            },
          };
        if (link.sha === "62d3530630000000")
          throw new Error(
            "This commit is not in any of the project's repositories",
          );
        return {
          target: {
            connectionId: "desktop",
            root: link.root ?? "/src/gst2",
          },
        };
      }
      if (method === "branch") {
        const listed = params.commits === true;
        return {
          stack: {
            branch: "agent-work",
            headSha: "a".repeat(40),
            base: "main",
            baseFrom: "default",
            count: 2,
            ...(listed
              ? {
                  commits: [
                    { sha: "a".repeat(40), subject: "Land the twist" },
                    { sha: "b".repeat(40), subject: "Measure the rise" },
                  ],
                }
              : {}),
          },
        };
      }
      if (method === "owner_target") {
        const owned = board.items.find((each) => each.id === params.item) as
          | { owner?: { task?: string } }
          | undefined;
        const task = owned?.owner?.task;
        return {
          target: {
            connectionId: "desktop",
            runtimeGeneration: 1,
            workspaceId: "w9",
            paneId: "w9:p1",
            ...(task ? { task } : {}),
          },
        };
      }
      if (method === "session_target") {
        const session = String(params.session);
        const queued = sessionAnswers[session]?.shift();
        if (queued) return queued;
        const target = sessionTargets[session];
        return target ? { target } : { target: null, reason: "gone" };
      }
      if (method === "place") return placeAnswer;
      if (method === "mirror.get") throw new Error("Mirror unavailable");
      if (method !== "add") return {};
      if (addFails) {
        const why = addFails;
        addFails = null;
        throw new Error(why);
      }
      // Free text: the coordinator owns it, to sort.
      const made = item("3300000000000000", "gst2", "open", [], {
        title: String(params.text ?? "").split("\n")[0],
        owner: { session: "desktop/w32:p1" },
        needsTriage: true,
      });
      if (!addUnread) board.items = [...board.items, made];
      return { item: made };
    },
  }));
  const storeModule = await import("../store");
  /** The page's workspaces: the focused one, and more a test adds. */
  let moreWorkspaces: {
    workspace_id: string;
    label: string;
    worktree: { checkout_path: string; repo_root: string };
  }[] = [];
  const pageWorkspaces = () => [
    ...(workspace
      ? [
          {
            workspace_id: workspace.workspaceId,
            label: workspace.label,
            focused: true,
            worktree: workspace.checkoutPath
              ? {
                  checkout_path: workspace.checkoutPath,
                  repo_root: workspace.repoRoot ?? workspace.checkoutPath,
                }
              : undefined,
          },
        ]
      : []),
    ...moreWorkspaces,
  ];
  const realStore = storeModule.store;
  mock.module("../store", () => ({
    ...storeModule,
    store: new Proxy(realStore, {
      get: (target, key) =>
        key === "get"
          ? () => ({
              ...target.get(),
              activeConnectionId: workspace?.connectionId ?? "desktop",
              workspaces: pageWorkspaces(),
              ...(pageConnections ? { connections: pageConnections } : {}),
            })
          : Reflect.get(target, key),
    }),
    useStoreSelector: (selector: (state: unknown) => unknown) =>
      selector({
        activeConnectionId: workspace?.connectionId ?? "desktop",
        workspaces: pageWorkspaces(),
        panes: (workspace?.panes ?? []).map((pane) => ({
          ...pane,
          workspace_id: workspace?.workspaceId,
        })),
      }),
  }));
  const threadsModule = await import("./WorkItemThreads");
  /** The answers tapped on a card: the item and the comment's words. */
  const posted: [string, string][] = [];
  /** While set, a post waits for it: an answer being sent. */
  let postGate: Promise<void> | null = null;
  mock.module("./WorkItemThreads", () => ({
    ...threadsModule,
    postWorkItemComment: async (item: string, text: string) => {
      posted.push([item, text]);
      if (postGate) await postGate;
    },
    useWorkItemThreads: () => ({
      snapshot: undefined,
      threads: [
        {
          id: "d000000000000001",
          sessionId: "r000000000000001",
          kind: "discussion",
          anchor: { work: { item: "1200000000000000", description: true } },
          comments: [
            {
              id: "c000000000000001",
              author: "you",
              body: "The long description, with a picture.",
              createdAt: "2026-11-20T10:00:01.000Z",
              updatedAt: "2026-11-20T10:00:01.000Z",
            },
          ],
          resolved: false,
          createdAt: "2026-11-20T10:00:01.000Z",
          updatedAt: "2026-11-20T10:00:01.000Z",
        },
      ],
      open: 1,
      waiting: null,
      write: async () => true,
      addImage: async () => "",
      send: async () => true,
      pendingById: new Map(),
      undelivered: new Set(),
      error: "",
      cursor: null,
      setCursor: () => {},
      partDraft: null,
      setPartDraft: () => {},
      flipped: new Set(),
      toggleFold: () => {},
      replying: null,
      setReplying: () => {},
    }),
    WorkItemThreads: (props: {
      description?: { id: string } | null;
      compose?: string | null;
    }) => (
      <div data-work-threads={props.description?.id ?? ""}>
        {/* The comment box c opens (the real one: a CodeMirror editor). */}
        {props.compose ? <textarea aria-label="Comment" /> : null}
      </div>
    ),
    WorkDescription: (props: { thread: { comments: { body: string }[] } }) => (
      <div className="work-description">{props.thread.comments[0]?.body}</div>
    ),
  }));
  mock.module("./ReviewCommentEditorLazy", () => ({
    ReviewCommentEditorLazy: (props: {
      label?: string;
      value?: string;
      onChange: (text: string) => void;
    }) => (
      <textarea
        aria-label={props.label}
        defaultValue={props.value}
        onChange={(event) => props.onChange(event.target.value)}
      />
    ),
  }));
  /** More of the inbox: its efforts, its requests. */
  let inboxMore: Record<string, unknown> = {};
  const reviewedCommits: [string, unknown][] = [];
  const reviewedBranches: [string, unknown][] = [];
  const reviewOpenModule = await import("../reviewOpen");
  mock.module("../reviewOpen", () => ({
    ...reviewOpenModule,
    openCommitReview: async (sha: string, options: unknown) => {
      reviewedCommits.push([sha, options]);
      return null;
    },
    openBranchReview: async (branch: string, options: unknown) => {
      reviewedBranches.push([branch, options]);
      return null;
    },
  }));
  const { bridge } = await import("../api");
  const original = bridge.call.bind(bridge);
  bridge.call = (async (method: string, ...rest: unknown[]) => {
    // An effort's view reads nothing here: it says so.
    if (method.startsWith("bridge.mr_reviews.effort."))
      throw new Error("no effort here");
    return method.startsWith("bridge.mr_reviews.")
      ? { entries: [], order: [], hosts: [], views: [], ...inboxMore }
      : original(method, ...(rest as []));
  }) as typeof bridge.call;
  bridge.onMrReviews = (() => () => {}) as typeof bridge.onMrReviews;
  /** The tasks the owners' sessions report, by pane; the calls made. */
  let ownerTasks: Record<string, unknown[]> = {};
  const taskReads: [string, string, Record<string, unknown>][] = [];
  const connection = bridge.connection.bind(bridge);
  bridge.connection = ((id?: string, generation?: number | null) => {
    const real = connection(id, generation ?? null);
    return Object.assign(Object.create(real), {
      call: async (method: string, params: Record<string, unknown> = {}) => {
        if (method !== "agent_tasks.get") return real.call(method, params);
        taskReads.push([String(id), method, params]);
        return { tasks: ownerTasks[String(params.pane_id)] ?? [] };
      },
    });
  }) as typeof bridge.connection;
  const { MrReviewsPanel } = await import("./MrReviewsPanel");
  const { InspectorHeaderSlotContext } = await import("./inspectorHeaderSlot");
  const { InspectorViewContext, InspectorCommandsContext } = await import(
    "../useInspectorCommands"
  );
  type CommandSet = import("../useInspectorCommands").InspectorCommandSet;
  const { createRoot } = await import("react-dom/client");

  /** The head's project picker: opened by its button, its rows. */
  const settle = async (ms = 10) => {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, ms));
    });
  };
  /**
   * Past the panel's first moments: it takes the focus back then (from a
   * box too), which would close a picker opened at once.
   */
  const pastOpening = () => settle(300);
  const openProjects = async (panel: HTMLElement) => {
    const trigger = panel.querySelector<HTMLElement>(".work-scope-trigger");
    if (!trigger) throw new Error("no project picker");
    await pastOpening();
    await act(async () => {
      trigger.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, button: 0 }),
      );
      trigger.click();
    });
    await settle();
  };
  const projectRows = () =>
    [...document.querySelectorAll(".work-project-picker [cmdk-item]")].map(
      (row) =>
        `${row.querySelector(".lucide-check") ? "* " : ""}${row.querySelector(".command-item-title")?.textContent}: ${row.querySelector(".command-item-detail")?.textContent ?? ""}`,
    );
  const projectInput = () =>
    document.querySelector<HTMLInputElement>(".work-project-picker input");
  /** Typed in the picker, Enter: the first project found is shown. */
  const pickProject = async (panel: HTMLElement, words: string) => {
    if (!projectInput()) await openProjects(panel);
    const input = projectInput()!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )!.set!.call(input, words);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await settle();
    await act(async () => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          cancelable: true,
        }),
      );
    });
    await settle();
  };

  async function mount(
    props: {
      initialWorkItem?: string;
      mode?: "work" | "mr";
      initialWork?: import("../workOpen").WorkOpen;
      expanded?: boolean;
      /** In the inspector: its header row's slot takes the controls. */
      inHeader?: boolean;
      /** The inspector's prompt: the commands the board gives it. */
      commands?: Map<string, CommandSet>;
    } = {},
  ) {
    const header = document.createElement("header");
    if (props.inHeader) document.body.append(header);
    /** The entries the board gives the inspector's More menu. */
    let moreItems: readonly { label: string; onSelect: () => void }[] | null =
      null;
    const setMoreItems = (
      _view: string,
      items: readonly { label: string; onSelect: () => void }[] | null,
    ) => {
      moreItems = items;
    };
    const container = document.createElement("div");
    document.body.append(container);
    const root = createRoot(container);
    let closed = 0;
    const closes: unknown[] = [];
    const commands = props.commands;
    const withCommands = (panel: React.ReactNode) =>
      commands ? (
        <InspectorViewContext.Provider value="work">
          <InspectorCommandsContext.Provider
            value={{
              set: (id, _view, set) => {
                if (set) commands.set(id, set);
                else commands.delete(id);
              },
              run: () => {},
              has: () => false,
              prompt: () => {},
              help: () => {},
            }}
          >
            {panel}
          </InspectorCommandsContext.Provider>
        </InspectorViewContext.Provider>
      ) : (
        panel
      );
    const inSlot = (panel: React.ReactNode) =>
      props.inHeader ? (
        <InspectorViewContext.Provider value="work">
          <InspectorHeaderSlotContext.Provider
            value={{ target: header, view: "work", setMoreItems }}
          >
            {panel}
          </InspectorHeaderSlotContext.Provider>
        </InspectorViewContext.Provider>
      ) : (
        panel
      );
    await act(async () =>
      root.render(
        withCommands(
          inSlot(
            <MrReviewsPanel
              mode={props.mode ?? "work"}
              expanded={props.expanded ?? false}
              onClose={(options) => {
                closed++;
                closes.push(options);
              }}
              {...(props.initialWorkItem
                ? { initialWorkItem: props.initialWorkItem }
                : {})}
              {...(props.initialWork ? { initialWork: props.initialWork } : {})}
            />,
          ),
        ),
      ),
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 30));
    });
    const panel = container.querySelector<HTMLElement>(".mr-reviews-panel")!;
    const text = (selector: string) =>
      panel.querySelector(selector)?.textContent ?? null;
    const click = async (element: Element | null) => {
      if (!element) throw new Error("nothing to click");
      await act(async () => (element as HTMLElement).click());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
    };
    const key = async (key: string, extra: KeyboardEventInit = {}) => {
      await act(async () => {
        (document.activeElement ?? panel).dispatchEvent(
          new KeyboardEvent("keydown", {
            key,
            bubbles: true,
            cancelable: true,
            ...extra,
          }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
    };
    const type = async (
      input: HTMLInputElement | HTMLTextAreaElement,
      value: string,
    ) => {
      await act(async () => {
        const setter = Object.getOwnPropertyDescriptor(
          input instanceof HTMLTextAreaElement
            ? HTMLTextAreaElement.prototype
            : HTMLInputElement.prototype,
          "value",
        )?.set;
        setter?.call(input, value);
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    const cards = () =>
      [...panel.querySelectorAll<HTMLElement>("[data-work-item]")].map(
        (card) => card.dataset.workItem,
      );
    const selected = () =>
      panel.querySelector<HTMLElement>("[data-work-item][aria-current='true']")
        ?.dataset.workItem ?? null;
    return {
      panel,
      header,
      text,
      click,
      key,
      type,
      cards,
      selected,
      closed: () => closed,
      closes,
      pushBoard,
      moreItems: () => moreItems,
      async unmount() {
        await act(async () => root.unmount());
        container.remove();
        header.remove();
      },
    };
  }

  test("the inbox's panel and columns hold the work items; [ ] and the head switch modes; keys walk, open the detail, add", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const view = await mount();
    try {
      // The board in Work mode (the inspector's tabs name the modes, and
      // close and expand it).
      expect(view.panel.getAttribute("aria-label")).toBe("Work");
      expect(view.panel.classList.contains("is-maximized")).toBe(false);
      expect(view.panel.classList.contains("is-work")).toBe(true);
      expect(view.panel.classList.contains("is-board")).toBe(true);
      expect(view.panel.querySelector(".mr-reviews-modes")).toBeNull();
      expect(view.text(".assistant-panel-meta .work-scope-name")).toBe(
        "gst2-caps",
      );
      expect(view.text(".assistant-panel-meta .work-status")).toBe(
        "1 for you | 6 open | 2 for you in all",
      );
      expect(
        view.panel.querySelector('button[aria-label="Close Work (Esc)"]'),
      ).toBeNull();
      // The search and the filter row, then the columns: the inbox's
      // board, its lanes, its cards.
      const body = view.panel.querySelector(".mr-reviews-body.is-work")!;
      expect(body.querySelector(".mr-reviews-search")).not.toBeNull();
      // No row of its own for the project: its name in the head picks it.
      expect(body.querySelector(".work-filter-row")).toBeNull();
      expect(body.querySelector("select")).toBeNull();
      expect(
        body.querySelector(".board-tools")?.nextElementSibling?.className,
      ).toBe("mr-reviews-board");
      const lanes = () =>
        [
          ...body.querySelectorAll<HTMLElement>(
            ".mr-reviews-board > .mr-reviews-lane",
          ),
        ].map(
          (lane) =>
            `${lane.dataset.workColumn}${lane.classList.contains("is-folded") ? "-" : ""}:${lane.querySelectorAll("[data-work-item]").length}`,
        );
      expect(lanes()).toEqual([
        "you:1",
        "doing:1",
        "verify:0",
        "open:4",
        "done-:0",
      ]);
      expect(
        body.querySelector(".mr-reviews-lane .mr-reviews-lane-title")
          ?.textContent,
      ).toBe("For you1");
      expect(
        body.querySelector(
          ".mr-reviews-lane > .assistant-task-list > .mr-reviews-item > .mr-reviews-row[data-work-item]",
        ),
      ).not.toBeNull();
      // A card: its title, tags, owner and links as the inbox's chips.
      const doing = body.querySelector("[data-work-item='1200000000000000']")!;
      expect(
        doing.querySelector(".mr-reviews-dense-head strong")?.textContent,
      ).toBe("Item 1200000000000000");
      expect(
        [...doing.querySelectorAll(".mr-reviews-chip")].map(
          (chip) => chip.textContent,
        ),
      ).toEqual([
        "caps",
        "docs",
        "subagent abc12345 of desktop/w32:p1",
        "commit",
      ]);

      // j selects the first card; l the column beside; k stays in it.
      await view.key("j");
      expect(view.selected()).toBe("1100000000000000");
      await view.key("l");
      expect(view.selected()).toBe("1200000000000000");
      await view.key("l");
      expect(view.selected()).toBe("1600000000000000");
      await view.key("j");
      expect(view.selected()).toBe("1500000000000000");
      await view.key("k");
      expect(view.selected()).toBe("1600000000000000");
      await view.key("h");
      expect(view.selected()).toBe("1200000000000000");
      // za folds its column; the keys skip it; za again unfolds it.
      await view.key("z");
      await view.key("a");
      expect(lanes()[1]).toBe("doing-:0");
      await view.key("z");
      await view.key("a");
      expect(lanes()[1]).toBe("doing:1");
      // Enter opens the item's detail in the view, as a request's.
      await view.key("Enter");
      const detail = () =>
        view.panel.querySelector<HTMLElement>(".work-detail[data-work-detail]");
      expect(detail()).not.toBeNull();
      expect(detail()!.dataset.workDetail).toBe("1200000000000000");
      expect(view.panel.querySelector(".mr-reviews-board")).toBeNull();
      expect(view.text(".assistant-section-heading button")).toBe(" Back");
      expect(view.text(".work-detail .assistant-task-heading h3")).toBe(
        "Item 1200000000000000",
      );
      expect(view.text(".work-detail .assistant-task-state")).toBe("Doing");
      // Its description is the first comment of its description thread;
      // the thread list leaves it out.
      expect(view.text(".work-detail .work-description")).toContain(
        "The long description",
      );
      expect(
        view.panel.querySelector<HTMLElement>("[data-work-threads]")?.dataset
          .workThreads,
      ).toBe("d000000000000001");
      expect(
        view.panel.querySelector<HTMLSelectElement>(
          ".work-detail select[aria-label='State (s)']",
        )?.value,
      ).toBe("doing");
      expect(view.text(".work-detail .work-owner")).toBe(
        "subagent abc12345 of desktop/w32:p1",
      );
      // dd in the detail: done.
      await view.key("d");
      await view.key("d");
      expect(calls[calls.length - 1]).toEqual([
        "done",
        { item: "1200000000000000" },
      ]);
      // Esc goes back to the board, the card still selected.
      await view.key("Escape");
      expect(detail()).toBeNull();
      expect(view.selected()).toBe("1200000000000000");
      // Esc clears the selection, then closes the view.
      await view.key("Escape");
      expect(view.selected()).toBeNull();
      expect(view.closed()).toBe(0);
      await view.key("Escape");
      expect(view.closed()).toBe(1);

      // ] switches to the inbox, [ back (the inspector's tabs, in the page).
      await view.key("]");
      expect(view.panel.classList.contains("is-mr")).toBe(true);
      expect(view.panel.getAttribute("aria-label")).toBe("Reviews");
      expect(view.panel.querySelector(".mr-reviews-body.is-work")).toBeNull();
      expect(
        view.panel.querySelector(
          ".assistant-panel-meta .assistant-primary-nav",
        ),
      ).not.toBeNull();
      await view.key("[");
      expect(view.panel.classList.contains("is-work")).toBe(true);

      // An item added as free text and not sorted yet says so on its card.
      const sorting = (id: string) =>
        view.panel
          .querySelector(`[data-work-item="${id}"]`)
          ?.querySelector(".work-triage")?.textContent ?? null;
      expect(sorting("1300000000000000")).toBe("being sorted");
      expect(sorting("1400000000000000")).toBeNull();
      // One with questions open on its description says how many.
      const decisions = (id: string) =>
        view.panel
          .querySelector(`[data-work-item="${id}"]`)
          ?.querySelector(".work-decisions")?.textContent ?? null;
      expect(decisions("1400000000000000")).toBe("3 questions open");
      expect(decisions("1300000000000000")).toBeNull();

      // a opens the form in the view: one text box, the user's own
      // words, nothing else to fill; Add sends the text alone (the
      // coordinator sorts it into a title, tags and a state).
      await view.key("a");
      const form = () =>
        view.panel.querySelector<HTMLFormElement>("form.work-add");
      expect(form()).not.toBeNull();
      expect(form()!.getAttribute("aria-label")).toBe("Add an item to gst2");
      expect(form()!.querySelectorAll("textarea").length).toBe(1);
      // No title, state or tags fields (the image picker's file input aside).
      expect(
        form()!.querySelectorAll("input:not([type=file]), select").length,
      ).toBe(0);
      const box = form()!.querySelector<HTMLTextAreaElement>(
        "textarea[aria-label='What needs doing']",
      )!;
      expect(box).not.toBeNull();
      // Nothing said: not sent.
      await act(async () => {
        form()!.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      expect(calls.some(([method]) => method === "add")).toBe(false);
      expect(form()!.textContent).toContain("Say what needs doing");
      await view.type(box, "Copy a picture\nPaste one here.");
      // An add that fails says why in the form, and it stays there
      // (the form, its words, the reason) until dismissed.
      addFails = "the bridge is gone";
      await act(async () => {
        form()!.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 60));
      });
      const failedAlert = () =>
        form()?.querySelector<HTMLElement>(".assistant-error[role=alert]");
      expect(form()).not.toBeNull();
      expect(failedAlert()?.textContent).toContain(
        "Not added: the bridge is gone",
      );
      await view.click(failedAlert()!.querySelector("button"));
      expect(failedAlert()).toBeFalsy();
      await act(async () => {
        form()!.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 30));
      });
      expect(calls[calls.length - 1]).toEqual([
        "add",
        {
          text: "Copy a picture\nPaste one here.",
          project: "gst2",
          // Where it was added (the server tags it, unless a coordinator's).
          workspace: { connectionId: "desktop", workspaceId: "w1" },
        },
      ]);
      expect(form()).toBeNull();
      // The new item's detail opens, and says who sorts it.
      const sort = () => view.panel.querySelector<HTMLElement>(".work-sort");
      expect(
        view.panel
          .querySelector("[data-work-detail]")
          ?.getAttribute("data-work-detail"),
      ).toBe("3300000000000000");
      expect(sort()?.dataset.workSort).toBe("sorting");
      expect(view.text(".work-sort-text")).toBe(
        "Sorting: desktop/w32:p1 is giving it a title, tags and a state",
      );
      expect(view.text(".work-detail h3")).toBe("Copy a picture");
      // The coordinator sorts it: the detail follows the push.
      board.items = board.items.map((each) =>
        each.id === "3300000000000000"
          ? {
              ...each,
              title: "Paste images into the add form",
              tags: ["images"],
              state: "doing",
              needsTriage: undefined,
            }
          : each,
      );
      await pushBoard();
      expect(sort()?.dataset.workSort).toBe("sorted");
      expect(view.text(".work-sort-text")).toBe(
        "Sorted by desktop/w32:p1: its title, tags and state are set",
      );
      expect(view.text(".work-detail h3")).toBe(
        "Paste images into the add form",
      );
      expect(
        view.panel.querySelector<HTMLSelectElement>(
          ".work-detail select[aria-label='State (s)']",
        )?.value,
      ).toBe("doing");
      // Add another: the form again.
      await view.click(
        [...view.panel.querySelectorAll(".work-sort button")].find(
          (each) => each.textContent === " Add another",
        ) ?? null,
      );
      expect(form()).not.toBeNull();
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      await view.click(
        [...form()!.querySelectorAll("button")].find(
          (each) => each.textContent === "Cancel",
        ) ?? null,
      );
      expect(form()).toBeNull();
      // The new item is the selected one, its detail left.
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(view.selected()).toBe("3300000000000000");
    } finally {
      board.items = board.items.filter(
        (each) => each.id !== "3300000000000000",
      );
      await view.unmount();
    }
  });

  test("no footer under the columns: how items get done is the Done column's note and a More entry (the deployed build's, copied from there); the keys are in ? alone", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const view = await mount({ inHeader: true });
    try {
      expect(view.panel.querySelector(".work-deployed")).toBeNull();
      expect(view.panel.textContent).not.toContain("j/k move");
      // gst2's items are done on its branch.
      const note =
        "Items whose commit reaches main in /home/me/gstreamer/2.0 are done.";
      const done = view.panel.querySelector<HTMLElement>(
        '[data-work-column="done"] > .mr-reviews-lane-title',
      )!;
      expect(done.getAttribute("aria-description")).toBe(note);
      expect(done.title).toContain(note);
      expect(done.querySelector(".mr-reviews-lane-note")).not.toBeNull();
      const open = view.panel.querySelector(
        '[data-work-column="open"] > .mr-reviews-lane-title',
      )!;
      expect(open.hasAttribute("aria-description")).toBe(false);
      expect(open.querySelector(".mr-reviews-lane-note")).toBeNull();
      expect(view.moreItems()?.map((each) => each.label)).toEqual([
        "Done: a commit on main",
      ]);
      // The wide pane keeps its Keys button beside More.
      expect(
        view.header.querySelector('button[aria-label="Keys (?)"]'),
      ).not.toBeNull();
    } finally {
      await view.unmount();
    }
    const { workDoneRule } = await import("./WorkBoard");
    expect(
      workDoneRule({ done: { kind: "deployed" } }, "d598b23db5e0c13536"),
    ).toEqual({
      label: "Deployed build d598b23db5",
      note: "Deployed build d598b23db5: items whose commit it holds are done.",
      sha: "d598b23db5e0c13536",
    });
    // Every project's board: the deployed build's rule.
    expect(workDoneRule(undefined, "d598b23db5e0c13536")?.sha).toBe(
      "d598b23db5e0c13536",
    );
    expect(workDoneRule({ done: { kind: "deployed" } }, undefined)).toBeNull();
  });

  test("? shows the Work keys in the shortcut help: searched by keys and words, Enter or a click runs one on the board, Esc closes only the help", async () => {
    localStorage.clear();
    calls.length = 0;
    const view = await mount();
    try {
      const help = () => view.panel.querySelector(".shortcut-help");
      const titles = () =>
        [...help()!.querySelectorAll(".command-item-title")].map(
          (row) => row.textContent,
        );
      const search = async (text: string) => {
        await view.type(help()!.querySelector("input")!, text);
        await view.key("Shift", {});
      };
      view.panel.focus();
      await view.key("?");
      expect(help()?.querySelector("h2")?.textContent).toBe("Work keys");
      expect(document.activeElement).toBe(help()!.querySelector("input"));
      // One key lists the rows holding it; words must all match.
      await search("j");
      expect(titles()).toEqual([
        "next item (a count repeats: 3j); in an item's detail, the next part of its description or comments",
      ]);
      await search("column right");
      expect(titles()).toEqual([
        "on a wide pane (columns): the column on the right",
      ]);
      // "?" itself is listed, not run.
      await search("?");
      expect(
        help()!.querySelector(".command-item")?.getAttribute("aria-disabled"),
      ).toBe("true");
      // Enter runs the row picked: j selects the first card.
      await search("next item");
      await view.key("Enter");
      expect(help()).toBeNull();
      expect(view.selected()).toBe("1100000000000000");
      // A click (a tap) runs it too: the column on the right.
      await view.key("?");
      await search("column right");
      await view.click(help()!.querySelector(".command-item"));
      await view.key("Shift", {});
      expect(help()).toBeNull();
      expect(view.selected()).toBe("1200000000000000");
      // Down then j / k move in the list; Esc closes the help, not the view.
      await view.key("?");
      await search("item");
      const chosen = () =>
        help()!
          .querySelector(".command-item[aria-selected='true']")
          ?.querySelector(".command-item-title")?.textContent;
      expect(chosen()).toBe(
        "next item (a count repeats: 3j); in an item's detail, the next part of its description or comments",
      );
      await view.key("ArrowDown");
      expect(chosen()).toBe(
        "previous item; in an item's detail, the previous part",
      );
      await view.key("k");
      expect(chosen()).toBe(
        "next item (a count repeats: 3j); in an item's detail, the next part of its description or comments",
      );
      await view.key("Escape");
      expect(help()).toBeNull();
      expect(view.closed()).toBe(0);
      expect(view.selected()).toBe("1200000000000000");
    } finally {
      await view.unmount();
    }
  });

  test("a card dragged to another column changes its state: a mouse at once, a finger after a hold (a swipe scrolls), Esc lets go", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const { WORK_DRAG_HOLD_MS, WORK_DRAG_MOVE_PX } = await import(
      "./WorkBoard"
    );
    const view = await mount();
    try {
      const lane = (state: string) =>
        view.panel.querySelector<HTMLElement>(`[data-work-column="${state}"]`)!;
      const card = (id: string) =>
        view.panel
          .querySelector<HTMLElement>(`[data-work-item="${id}"]`)!
          .closest<HTMLElement>("li")!;
      // What stands under the pointer: a lane, chosen by the test.
      let under: Element | null = null;
      (document as any).elementFromPoint = () => under;
      const pointer = async (
        type: string,
        init: Record<string, unknown>,
        target: EventTarget = window,
      ) => {
        await act(async () => {
          target.dispatchEvent(
            new PointerEvent(type, {
              bubbles: true,
              cancelable: true,
              pointerId: 1,
              isPrimary: true,
              button: 0,
              pointerType: "mouse",
              clientX: 10,
              clientY: 10,
              ...init,
            }),
          );
        });
      };
      const ghost = () =>
        view.panel.querySelector<HTMLElement>(".work-drag-ghost");

      // A mouse: a few pixels are a click, farther is a drag.
      await pointer("pointerdown", {}, card("1300000000000000"));
      await pointer("pointermove", { clientX: 10 + WORK_DRAG_MOVE_PX - 2 });
      expect(ghost()).toBeNull();
      under = lane("doing");
      await pointer("pointermove", { clientX: 140 });
      expect(ghost()?.textContent).toContain("Item 1300000000000000");
      expect(ghost()?.textContent).toContain("Doing");
      expect(card("1300000000000000").classList.contains("is-dragging")).toBe(
        true,
      );
      expect(lane("doing").classList.contains("is-drop-target")).toBe(true);
      expect(lane("open").classList.contains("is-drop-target")).toBe(false);
      await pointer("pointerup", { clientX: 140 });
      expect(calls[calls.length - 1]).toEqual([
        "update",
        { item: "1300000000000000", state: "doing" },
      ]);
      expect(ghost()).toBeNull();
      expect(lane("doing").classList.contains("is-drop-target")).toBe(false);
      // The drop is no click: the detail stays closed.
      expect(view.panel.querySelector("[data-work-detail]")).toBeNull();

      // Let go over its own column, or outside any: nothing changes.
      calls.length = 0;
      under = lane("open");
      await pointer("pointerdown", {}, card("1400000000000000"));
      await pointer("pointermove", { clientX: 200 });
      expect(ghost()).not.toBeNull();
      await pointer("pointerup", { clientX: 200 });
      expect(calls).toEqual([]);
      under = null;
      await pointer("pointerdown", {}, card("1400000000000000"));
      await pointer("pointermove", { clientX: 200 });
      await pointer("pointerup", { clientX: 200 });
      expect(calls).toEqual([]);

      // Esc lets go of a card being dragged.
      under = lane("verify");
      await pointer("pointerdown", {}, card("1400000000000000"));
      await pointer("pointermove", { clientX: 300 });
      expect(ghost()).not.toBeNull();
      await view.key("Escape");
      expect(ghost()).toBeNull();
      await pointer("pointerup", { clientX: 300 });
      expect(calls).toEqual([]);

      // A finger: a swipe before the hold is a scroll, not a drag.
      await pointer(
        "pointerdown",
        { pointerType: "touch", pointerId: 2 },
        card("1500000000000000"),
      );
      await pointer("pointermove", {
        pointerType: "touch",
        pointerId: 2,
        clientY: 60,
      });
      await act(async () => {
        await new Promise((resolve) =>
          setTimeout(resolve, WORK_DRAG_HOLD_MS + 60),
        );
      });
      expect(ghost()).toBeNull();
      await pointer("pointerup", { pointerType: "touch", pointerId: 2 });
      expect(calls).toEqual([]);
      // Held still: the card lifts, and goes where the finger lets it go.
      under = lane("you");
      await pointer(
        "pointerdown",
        { pointerType: "touch", pointerId: 3 },
        card("1500000000000000"),
      );
      await act(async () => {
        await new Promise((resolve) =>
          setTimeout(resolve, WORK_DRAG_HOLD_MS + 60),
        );
      });
      expect(ghost()?.textContent).toContain("Item 1500000000000000");
      await pointer("pointermove", {
        pointerType: "touch",
        pointerId: 3,
        clientX: 40,
      });
      await pointer("pointerup", {
        pointerType: "touch",
        pointerId: 3,
        clientX: 40,
      });
      expect(calls[calls.length - 1]).toEqual([
        "update",
        { item: "1500000000000000", state: "you" },
      ]);
      expect(ghost()).toBeNull();

      // The keys still move the selection and open the detail.
      await view.click(view.panel.querySelector("[data-work-item]"));
      expect(view.panel.querySelector("[data-work-detail]")).not.toBeNull();
      // The detail's Done when row says how the item becomes done by itself.
      await view.key("Escape");
      await view.click(
        view.panel.querySelector('[data-work-item="1200000000000000"]'),
      );
      expect(view.text(".work-done-when")).toContain(
        "its commit reaches main in /home/me/gstreamer/2.0",
      );
    } finally {
      await view.unmount();
    }
  });

  test("the live columns keep your order: ranked cards first; dragged up or down, K J T G and Move to top move one; Done keeps its own", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const saved = board.items;
    // 14 was put first; the others never moved: the last changed first.
    board.items = saved.map((each) =>
      each.id === "1400000000000000" ? { ...each, rank: "V" } : each,
    );
    const { WORK_DRAG_MOVE_PX } = await import("./WorkBoard");
    const view = await mount();
    try {
      const open = () =>
        [
          ...view.panel.querySelectorAll<HTMLElement>(
            '[data-work-column="open"] [data-work-item]',
          ),
        ].map((each) => each.dataset.workItem);
      expect(open()).toEqual([
        "1400000000000000",
        "1600000000000000",
        "1500000000000000",
        "1300000000000000",
      ]);
      const card = (id: string) =>
        view.panel
          .querySelector<HTMLElement>(`[data-work-item="${id}"]`)!
          .closest<HTMLElement>("li")!;
      const lastUpdate = () =>
        calls.filter(([method]) => method === "update").pop()?.[1];
      const pick = async (id: string) => {
        await view.click(view.panel.querySelector(`[data-work-item="${id}"]`));
        await view.key("Escape");
      };
      // Selected: K up, J down, T top, G bottom (2J: two places).
      await pick("1500000000000000");
      await view.key("K");
      expect(lastUpdate()).toEqual({
        item: "1500000000000000",
        position: { before: "1600000000000000" },
      });
      await view.key("J");
      expect(lastUpdate()).toEqual({
        item: "1500000000000000",
        position: { after: "1300000000000000" },
      });
      await view.key("T");
      expect(lastUpdate()).toEqual({
        item: "1500000000000000",
        position: "top",
      });
      await view.key("G");
      expect(lastUpdate()).toEqual({
        item: "1500000000000000",
        position: "bottom",
      });
      await view.key("2");
      await view.key("K");
      expect(lastUpdate()).toEqual({
        item: "1500000000000000",
        position: { before: "1400000000000000" },
      });
      // The first card goes no higher.
      calls.length = 0;
      await pick("1400000000000000");
      await view.key("K");
      await view.key("T");
      expect(calls.filter(([method]) => method === "update")).toEqual([]);
      // Move to top, over a card's corner.
      await view.click(
        card("1300000000000000").querySelector<HTMLElement>(
          '[aria-label="Move to top (T)"]',
        ),
      );
      expect(lastUpdate()).toEqual({
        item: "1300000000000000",
        position: "top",
      });
      // Done keeps the order its items were done in.
      calls.length = 0;
      await view.click(
        view.panel.querySelector('[data-work-column="done"] button'),
      );
      await pick("1700000000000000");
      await view.key("T");
      expect(calls.filter(([method]) => method === "update")).toEqual([]);
      expect(view.text(".work-notice")).toContain("Done keeps the order");

      // Dragged up its column: before the card whose middle is below.
      const tops: Record<string, number> = {
        "1400000000000000": 0,
        "1600000000000000": 40,
        "1500000000000000": 80,
        "1300000000000000": 120,
      };
      const row = (id: string) =>
        view.panel.querySelector<HTMLElement>(`[data-work-item="${id}"]`)!;
      for (const [id, top] of Object.entries(tops))
        row(id).getBoundingClientRect = () =>
          ({
            top,
            height: 40,
            bottom: top + 40,
            left: 0,
            right: 200,
            width: 200,
            x: 0,
            y: top,
          }) as DOMRect;
      let under: Element | null = null;
      (document as any).elementFromPoint = () => under;
      const pointer = async (
        type: string,
        init: Record<string, unknown>,
        target: EventTarget = window,
      ) => {
        await act(async () => {
          target.dispatchEvent(
            new PointerEvent(type, {
              bubbles: true,
              cancelable: true,
              pointerId: 1,
              isPrimary: true,
              button: 0,
              pointerType: "mouse",
              clientX: 10,
              clientY: 130,
              ...init,
            }),
          );
        });
      };
      calls.length = 0;
      under = card("1600000000000000");
      await pointer("pointerdown", {}, card("1300000000000000"));
      await pointer("pointermove", { clientY: 130 - WORK_DRAG_MOVE_PX - 30 });
      await pointer("pointermove", { clientY: 50 });
      // The line shows where it goes.
      expect(
        card("1600000000000000").classList.contains("is-drop-before"),
      ).toBe(true);
      await pointer("pointerup", { clientY: 50 });
      expect(lastUpdate()).toEqual({
        item: "1300000000000000",
        position: { before: "1600000000000000" },
      });
      // Let go where it is: nothing.
      calls.length = 0;
      under = card("1300000000000000");
      await pointer("pointerdown", {}, card("1300000000000000"));
      await pointer("pointermove", { clientY: 150 });
      await pointer("pointerup", { clientY: 150 });
      expect(calls).toEqual([]);
      // Dropped on a card of another column: that state, at that place.
      under = card("1200000000000000");
      row("1200000000000000").getBoundingClientRect = () =>
        ({
          top: 0,
          height: 40,
          bottom: 40,
          left: 0,
          right: 200,
          width: 200,
          x: 0,
          y: 0,
        }) as DOMRect;
      await pointer("pointerdown", {}, card("1300000000000000"));
      await pointer("pointermove", { clientY: 10 });
      await pointer("pointerup", { clientY: 10 });
      expect(lastUpdate()).toEqual({
        item: "1300000000000000",
        state: "doing",
        position: { before: "1200000000000000" },
      });
    } finally {
      board.items = saved;
      await view.unmount();
    }
  });

  test("the scope and the search: the workspace's project, #tag from a card's chip or completed as typed; a choice is remembered; an item opens its project and its detail", async () => {
    localStorage.clear();
    sessionStorage.clear();
    // The board as given, without the item the first test added.
    board.items = board.items.filter((each) => each.id !== "3300000000000000");
    const first = await mount();
    try {
      await openProjects(first.panel);
      expect(projectRows()).toEqual([
        "All projects: 8 open | 2 for you",
        "* gst2: 6 open | 1 for you",
        "roamgate: 2 open | 1 for you",
      ]);
      await first.key("Escape");
      expect(projectInput()).toBeNull();
      // No tag row, no Filters: tags are chips on the cards, searched for.
      expect(first.panel.querySelector(".work-tags-strip")).toBeNull();
      expect(first.panel.querySelector(".work-filters-button")).toBeNull();
      const search =
        first.panel.querySelector<HTMLInputElement>(".mr-reviews-search")!;
      // A card's tag chip puts #tag in the search, which keeps its items.
      await first.click(
        first.panel.querySelector<HTMLElement>(
          '[data-work-item="1100000000000000"] .work-tag',
        ),
      );
      expect(search.value).toBe("#caps ");
      expect(first.cards()).toEqual([
        "1100000000000000",
        "1200000000000000",
        "1300000000000000",
      ]);
      // Typing # offers the scope's tags as typed; Tab takes the first.
      await act(async () => {
        search.focus();
      });
      await first.type(search, "#caps #pa");
      const offered = () =>
        [
          ...first.panel.querySelectorAll<HTMLElement>(
            "#work-completions [role='option']",
          ),
        ].map((each) => each.textContent);
      expect(offered()).toEqual(["#pads"]);
      await first.key("Tab");
      expect(search.value).toBe("#caps #pads ");
      expect(first.cards()).toEqual(["1100000000000000"]);
      expect(offered()).toEqual([]);
      // tag: names a tag too; the other words are searched for.
      await first.type(search, "tag:caps 13");
      expect(first.cards()).toEqual(["1300000000000000"]);
      search.focus();
      await first.key("Enter");
      expect(first.selected()).toBe("1300000000000000");
      await first.type(search, "");
      // All projects: each card says its project.
      await pickProject(first.panel, "all");
      expect(first.text(".work-scope-name")).toBe("All projects");
      expect(first.text(".work-status")).toBe("2 for you | 8 open");
      expect(
        [
          ...first.panel.querySelectorAll<HTMLElement>(
            "[data-work-item] .mr-reviews-chip.is-tree",
          ),
        ].map((chip) => chip.textContent),
      ).toContain("roamgate");
      expect(first.cards()).toHaveLength(8);
    } finally {
      await first.unmount();
    }
    // Again in the same workspace: still All.
    const again = await mount();
    try {
      expect(again.text(".work-scope-name")).toBe("All projects");
    } finally {
      await again.unmount();
    }
    // A roamgate workspace: its own project.
    workspace = {
      connectionId: "desktop",
      workspaceId: "w2",
      label: "work-view",
      checkoutPath: "/home/me/misc/roamgate.worktrees/work-view",
      repoRoot: "/home/me/misc/roamgate",
    };
    const other = await mount();
    try {
      expect(other.text(".work-scope-name")).toBe("work-view");
      // Not its coordinator's: the items added from it, a chip to widen.
      expect(other.cards()).toEqual([]);
      await other.click(
        other.panel.querySelector(
          ".assistant-panel-meta .work-workspace-filter",
        ),
      );
      expect(other.cards()).toEqual(["2100000000000000", "2200000000000000"]);
    } finally {
      await other.unmount();
    }
    // Opened on an item (a notification): its project, its detail shown.
    workspace = null;
    const onItem = await mount({ initialWorkItem: "1700000000000000" });
    try {
      expect(onItem.text(".work-scope-name")).toBe("gst2");
      expect(
        onItem.panel.querySelector<HTMLElement>(".work-detail")?.dataset
          .workDetail,
      ).toBe("1700000000000000");
      expect(onItem.text(".work-detail .assistant-task-state")).toBe("Done");
      // Back: its column (Done, folded by default) was unfolded for it.
      await onItem.key("Escape");
      expect(onItem.selected()).toBe("1700000000000000");
      expect(
        onItem.panel
          .querySelector("[data-work-column='done']")
          ?.classList.contains("is-folded"),
      ).toBe(false);
    } finally {
      await onItem.unmount();
    }
    expect(JSON.parse(localStorage.getItem("roamgate.work.scope")!)).toEqual({
      last: "all",
      byWorkspace: {
        "desktop:/home/me/gstreamer/2.0/gst2-caps": "all",
      },
      wide: ["desktop:/home/me/misc/roamgate.worktrees/work-view"],
    });
  });

  test("the head's project name opens the picker, searched as typed, Enter shows one; p and f no longer pick a project (Option-K switches boards); Esc closes only the picker", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const before = workspace;
    workspace = null;
    const view = await mount();
    try {
      await pastOpening();
      view.panel.focus();
      await view.key("p");
      expect(projectInput()).toBeNull();
      await openProjects(view.panel);
      expect(document.activeElement).toBe(projectInput());
      // Letters in order find a project, its matched ones marked.
      await pickProject(view.panel, "rmg");
      expect(projectInput()).toBeNull();
      expect(view.text(".work-scope-name")).toBe("roamgate");
      expect(view.cards()).toHaveLength(2);
      // The keys are the board's again; f and F leave the project.
      expect(view.panel.contains(document.activeElement)).toBe(true);
      await view.key("f");
      await view.key("F");
      expect(view.text(".work-scope-name")).toBe("roamgate");
      // Esc in the picker closes it, not the view.
      await openProjects(view.panel);
      expect(projectInput()).not.toBeNull();
      await view.key("Escape");
      expect(projectInput()).toBeNull();
      expect(view.closed()).toBe(0);
      expect(view.text(".work-scope-name")).toBe("roamgate");
    } finally {
      await view.unmount();
      workspace = before;
    }
  });

  test("a project picked shows its coordinator's pane behind the board, which stays on the project; none, gone or offline: the board alone", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const { TASK_NOTIFICATION_ACTIVATE_EVENT } = await import(
      "../taskNotifications"
    );
    const { WORK_FOLLOW_EVENT } = await import("../workOpen");
    const activated: unknown[] = [];
    const followed: unknown[] = [];
    const onActivate = (event: Event) =>
      activated.push((event as CustomEvent).detail);
    const onFollow = (event: Event) =>
      followed.push((event as CustomEvent).detail);
    window.addEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
    window.addEventListener(WORK_FOLLOW_EVENT, onFollow);
    const coordinator = {
      connectionId: "desktop",
      runtimeGeneration: 1,
      workspaceId: "w1",
      paneId: "w32:p1",
    };
    const before = workspace;
    // A roamgate workspace: gst2's coordinator is elsewhere.
    workspace = {
      connectionId: "desktop",
      workspaceId: "w5",
      label: "roamgate",
      checkoutPath: "/home/me/misc/roamgate",
      repoRoot: null,
      panes: [{ pane_id: "w5:p1" }],
    };
    pageConnections = [
      { id: "desktop", label: "desktop", state: "ready", generation: 1 },
      { id: "local", label: "mac", state: "ready", generation: 1 },
    ];
    sessionTargets = { "desktop/w32:p1": coordinator };
    const targetCalls = () =>
      calls.filter(([method]) => method === "session_target").length;
    const view = await mount();
    try {
      await pastOpening();
      expect(view.text(".work-scope-name")).toBe("roamgate");
      // Enter on gst2: its coordinator's workspace and pane are shown,
      // the board staying open on gst2 there.
      await pickProject(view.panel, "gst2");
      await settle();
      expect(view.text(".work-scope-name")).toBe("gst2");
      expect(followed).toEqual([
        { connectionId: "desktop", workspaceId: "w1", project: "gst2" },
      ]);
      expect(activated).toEqual([coordinator]);
      expect(view.closed()).toBe(0);
      // This workspace keeps its own project; gst2 is the last chosen.
      const memory = JSON.parse(
        localStorage.getItem("roamgate.work.scope") ?? "{}",
      );
      expect(memory.last).toBe("gst2");
      expect(Object.values(memory.byWorkspace ?? {})).not.toContain("gst2");
      // Every project, or one with no coordinator: the board alone.
      const asked = targetCalls();
      await pickProject(view.panel, "All projects");
      expect(view.text(".work-scope-name")).toBe("All projects");
      await openProjects(view.panel);
      const row = [
        ...document.querySelectorAll<HTMLElement>(
          ".work-project-picker [cmdk-item]",
        ),
      ].find(
        (each) =>
          each.querySelector(".command-item-title")?.textContent === "roamgate",
      );
      await view.click(row ?? null);
      expect(projectInput()).toBeNull();
      expect(view.text(".work-scope-name")).toBe("roamgate");
      expect(targetCalls()).toBe(asked);
      expect(activated).toHaveLength(1);
      // Its pane gone: the board, and a note saying so.
      sessionTargets = {};
      await pickProject(view.panel, "gst2");
      await settle();
      expect(view.text(".work-scope-name")).toBe("gst2");
      expect(view.text(".work-notice span")).toBe(
        "No pane is open for the gst2 coordinator (desktop/w32:p1) on desktop anymore: only its board shows.",
      );
      expect(activated).toHaveLength(1);
      // The server's runtime generation not the page's: the pane is the
      // place, shown on the runtime the page knows.
      sessionTargets = {
        "desktop/w32:p1": { ...coordinator, runtimeGeneration: 7 },
      };
      await pickProject(view.panel, "roamgate");
      expect(view.text(".work-notice")).toBeNull();
      await pickProject(view.panel, "gst2");
      await settle();
      expect(view.text(".work-notice")).toBeNull();
      expect(activated).toEqual([coordinator, coordinator]);
      // The server just connecting to its machine while the page has it
      // ready: asked again a moment later, then shown.
      sessionAnswers = {
        "desktop/w32:p1": [{ target: null, reason: "offline" }],
      };
      sessionTargets = { "desktop/w32:p1": coordinator };
      await pickProject(view.panel, "roamgate");
      await pickProject(view.panel, "gst2");
      await settle(1700);
      expect(view.text(".work-notice")).toBeNull();
      expect(activated).toHaveLength(3);
      // Its machine not connected on the page either: said so.
      pageConnections = [
        {
          id: "desktop",
          label: "desktop",
          state: "reconnecting",
          generation: 1,
        },
      ];
      sessionAnswers = {
        "desktop/w32:p1": [
          { target: null, reason: "offline" },
          { target: null, reason: "offline" },
        ],
      };
      await pickProject(view.panel, "roamgate");
      await pickProject(view.panel, "gst2");
      await settle();
      expect(view.text(".work-notice span")).toBe(
        "desktop is not connected, so the gst2 coordinator (desktop/w32:p1) can't be shown: only its board shows.",
      );
      expect(activated).toHaveLength(3);
      // A connection this page does not have: said so.
      pageConnections = [
        { id: "desktop", label: "desktop", state: "ready", generation: 1 },
      ];
      sessionAnswers = {};
      sessionTargets = {
        "desktop/w32:p1": { ...coordinator, connectionId: "mac" },
      };
      await pickProject(view.panel, "roamgate");
      await pickProject(view.panel, "gst2");
      await settle();
      expect(view.text(".work-notice")).toContain(
        "This page has no connection to mac",
      );
      expect(activated).toHaveLength(3);
      expect(followed).toHaveLength(3);
    } finally {
      await view.unmount();
    }
    // In the coordinator's own workspace: its pane shown, no workspace to
    // follow to.
    workspace = gst2Workspace;
    sessionTargets = { "desktop/w32:p1": coordinator };
    const own = await mount();
    try {
      await pastOpening();
      await pickProject(own.panel, "roamgate");
      await pickProject(own.panel, "gst2");
      await settle();
      expect(activated).toHaveLength(4);
      expect(activated[3]).toEqual(coordinator);
      expect(followed).toHaveLength(3);
    } finally {
      await own.unmount();
    }
    // Arrived in the coordinator's workspace: the project picked shows,
    // whatever that workspace's own.
    const arrived = await mount({ initialWork: { project: "roamgate" } });
    try {
      expect(arrived.text(".work-scope-name")).toBe("roamgate");
    } finally {
      await arrived.unmount();
      window.removeEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
      window.removeEventListener(WORK_FOLLOW_EVENT, onFollow);
      workspace = before;
      pageConnections = null;
      sessionTargets = {};
      sessionAnswers = {};
    }
  }, 20_000);

  test("a workspace no project holds shows its board as the server places it, named after it, and its first item goes there", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const before = workspace;
    workspace = {
      connectionId: "mac",
      workspaceId: "w7",
      label: "Gim",
      checkoutPath: null,
      repoRoot: null,
      // Its main pane's directory is its folder; another pane elsewhere.
      panes: [
        { pane_id: "w7:p1", cwd: "/Users/me/tasks/subtasks/gim" },
        { pane_id: "w7:p2", cwd: "/home/me/gstreamer/2.0/gst2-caps" },
      ],
    };
    const savedItems = board.items;
    placeAnswer = {
      project: {
        id: "gim",
        name: "gim",
        roots: [
          {
            connectionId: "mac",
            path: "/Users/me/tasks/subtasks/gim",
            auto: true,
          },
        ],
        done: { kind: "deployed" },
      },
      new: true,
    };
    const view = await mount();
    try {
      await settle();
      expect(calls.filter(([method]) => method === "place").pop()?.[1]).toEqual(
        { connectionId: "mac", workspaceId: "w7" },
      );
      expect(view.text(".work-scope-name")).toBe("Gim");
      expect(
        view.panel.querySelector(
          'button[aria-label="Mirror to GitHub issues"]',
        ),
      ).toBeNull();
      expect(view.cards()).toEqual([]);
      await view.key("a");
      const form = view.panel.querySelector<HTMLFormElement>("form.work-add")!;
      await view.type(
        form.querySelector<HTMLTextAreaElement>("textarea")!,
        "Its first item",
      );
      await act(async () => {
        form.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await settle(30);
      expect(
        calls.filter(([method]) => method === "add").pop()?.[1],
      ).toMatchObject({
        project: "gim",
        workspace: { connectionId: "mac", workspaceId: "w7" },
      });
    } finally {
      await view.unmount();
      workspace = before;
      placeAnswer = {};
      board.items = savedItems;
    }
  });

  test("a worktree's board keeps its workspace's items (a chip widens it, remembered there); a parent shows its subprojects'; an item added there says where", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const saved = { ...board, items: board.items };
    board.projects = [
      ...board.projects.map((each) =>
        each.id === "gst2" ? { ...each, parent: "gstreamer" } : each,
      ),
      {
        id: "gstreamer",
        name: "gstreamer",
        roots: [{ connectionId: "desktop", path: "/home/me/gstreamer" }],
        done: { kind: "deployed" },
      },
      // By name, as the server keeps them.
    ].sort((a, b) =>
      String(a.name).localeCompare(String(b.name)),
    ) as typeof board.projects;
    board.items = [
      ...board.items.filter((each) => each.id !== "3300000000000000"),
      item("1800000000000000", "gst2", "open", ["caps", "ws:gst2-video"]),
      item("4100000000000000", "gstreamer", "open", ["ocio"]),
    ];
    const before = workspace;
    // No checkout: its panes' directories say where it is.
    workspace = {
      connectionId: "desktop",
      workspaceId: "w36",
      label: "gst2-video",
      checkoutPath: null,
      repoRoot: null,
      panes: [{ pane_id: "w36:p1", cwd: "/home/me/gstreamer/2.0/gst2-video" }],
    };
    const view = await mount({ inHeader: true });
    try {
      expect(view.text(".board-tools .work-scope-name")).toBe("gst2");
      expect(view.text(".board-tools .work-workspace-filter")).toBe(
        "gst2-video",
      );
      expect(view.header.querySelector(".work-workspace-filter")).toBeNull();
      // The tree: a subproject under its parent, counted in it.
      await openProjects(view.panel);
      expect(projectRows()).toEqual([
        "All projects: 10 open | 2 for you",
        "gstreamer: 8 open | 1 for you",
        "* gst2: in gstreamer | 7 open | 1 for you",
        "roamgate: 2 open | 1 for you",
      ]);
      await view.key("Escape");
      const chip = () =>
        view.panel.querySelector<HTMLElement>(".work-workspace-filter");
      expect(chip()?.textContent).toBe("gst2-video");
      expect(view.cards()).toEqual(["1800000000000000"]);
      // Its tag reads as the workspace's name.
      expect(
        view.text('[data-work-item="1800000000000000"] .work-tag.is-workspace'),
      ).toBe("gst2-video");
      // One tap: the whole project.
      await view.click(chip());
      expect(view.cards()).toHaveLength(7);
      expect(chip()?.classList.contains("is-off")).toBe(true);
      // The parent: its own items and its subproject's, each card naming
      // its subproject; still this workspace's until widened.
      await pickProject(view.panel, "gstreamer");
      expect(view.cards()).toHaveLength(8);
      expect(
        view.text(
          '[data-work-item="1800000000000000"] .mr-reviews-chip.is-tree',
        ),
      ).toBe("gst2");
      expect(
        view.panel.querySelector(
          '[data-work-item="4100000000000000"] .mr-reviews-chip.is-tree',
        ),
      ).toBeNull();
      await view.click(chip());
      expect(view.cards()).toEqual(["1800000000000000"]);
      // Added from here: the form says which workspace.
      await view.key("a");
      const form = view.panel.querySelector<HTMLFormElement>("form.work-add")!;
      await view.type(
        form.querySelector<HTMLTextAreaElement>("textarea")!,
        "From the video worktree",
      );
      await act(async () => {
        form.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 30));
      });
      const adds = calls.filter(([method]) => method === "add");
      const added = adds[adds.length - 1];
      expect(added?.[1]).toMatchObject({
        project: "gstreamer",
        workspace: { connectionId: "desktop", workspaceId: "w36" },
      });
    } finally {
      await view.unmount();
      workspace = before;
      board.projects = saved.projects;
      board.items = saved.items;
    }
  });

  test("a For you or Verify card says what the user has to do; an answer's tap is the user's comment; the detail says it first", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const saved = board.items;
    board.items = [
      item("1900000000000000", "gst2", "you", ["car"], {
        ask: "Choose: media to the car with the phone mic, or no music on car links",
        answers: [
          "Media, phone mic",
          "No music",
          "Something else (I will write it)",
        ],
      }),
      item("1910000000000000", "gst2", "verify", ["dictation"], {
        ask: "Dictate once after 10 idle minutes; text should appear",
      }),
      item("1920000000000000", "gst2", "doing", [], { ask: "Stale" }),
    ];
    const view = await mount();
    try {
      const card = (id: string) =>
        view.panel.querySelector(`[data-work-item='${id}']`)!;
      const you = card("1900000000000000");
      // Under the title, before the tags.
      const head = you.querySelector(".mr-reviews-dense-head")!;
      expect(head.children[1]?.classList.contains("ask-card")).toBe(true);
      expect(you.querySelector(".ask-card-text")?.textContent).toBe(
        "For you: Choose: media to the car with the phone mic, or no music on car links",
      );
      // The answers, and Something else: the user's own words (an
      // agent's "I will write it" answer is that box, not a tap).
      const answers = [...you.querySelectorAll(".ask-card-answer")];
      expect(answers.map((each) => each.textContent)).toEqual([
        "Media, phone mic",
        "No music",
        "Something else",
      ]);
      expect(
        card("1910000000000000").querySelector(
          ".ask-card.is-verify .ask-card-text",
        )?.textContent,
      ).toBe(
        "To verify: Dictate once after 10 idle minutes; text should appear",
      );
      // An ask with no answers: Reply.
      expect(
        [...card("1910000000000000").querySelectorAll(".ask-card-answer")].map(
          (each) => each.textContent,
        ),
      ).toEqual(["Reply"]);
      expect(card("1920000000000000").querySelector(".ask-card")).toBeNull();

      // A tap posts the answer, and does not open the card; a second tap
      // while it is sent, or after, sends nothing (it arrived twice once).
      let release = () => {};
      postGate = new Promise<void>((resolve) => {
        release = resolve;
      });
      await act(async () => {
        (answers[1] as HTMLElement).click();
        (answers[1] as HTMLElement).click();
        (answers[0] as HTMLElement).click();
      });
      expect(posted).toEqual([["1900000000000000", "No music"]]);
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(you.querySelector(".ask-card-status")?.textContent).toBe(
        "Sending: No music",
      );
      expect(
        answers
          .slice(0, 2)
          .every((each) => (each as HTMLButtonElement).disabled),
      ).toBe(true);
      postGate = null;
      await act(async () => {
        release();
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
      expect(you.querySelector(".ask-card-status")?.textContent).toBe(
        "Sent: No music",
      );
      expect(
        answers
          .slice(0, 2)
          .every((each) => (each as HTMLButtonElement).disabled),
      ).toBe(true);
      await view.click(answers[1]!);
      expect(posted.length).toBe(1);

      // Something else: a box right on the card, which stays closed;
      // Send posts the user's words as their comment.
      await view.click(answers[2]!);
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      const reply = you.querySelector(".ask-card-reply")!;
      expect(reply).not.toBeNull();
      await view.type(
        reply.querySelector("textarea")!,
        "Media, but the car's own mic",
      );
      await view.click(
        [...reply.querySelectorAll("button")].find(
          (each) => each.textContent === "Send",
        ) ?? null,
      );
      expect(posted).toEqual([
        ["1900000000000000", "No music"],
        ["1900000000000000", "Media, but the car's own mic"],
      ]);
      expect(you.querySelector(".ask-card-reply")).toBeNull();
      expect(you.querySelector(".ask-card-status")?.textContent).toBe(
        "Sent: Media, but the car's own mic",
      );

      await view.click(you);
      const detail = view.panel.querySelector(".work-detail")!;
      expect(detail.querySelector(".ask-card.is-detail")).toBeTruthy();
      expect(
        detail
          .querySelector(".assistant-task-heading")
          ?.nextElementSibling?.classList.contains("ask-card"),
      ).toBe(true);
      // The detail knows it was answered: no second answer from there.
      const again = detail.querySelectorAll<HTMLButtonElement>(
        ".ask-card-answer:not(.is-reply)",
      );
      expect([...again].every((each) => each.disabled)).toBe(true);
      await view.click(again[0]!);
      expect(posted.length).toBe(2);
    } finally {
      board.items = saved;
      posted.length = 0;
      postGate = null;
      await view.unmount();
    }
  });

  test("an item added waits in its detail until sorted: drawn before the board has it, says so plainly after two minutes, Esc leaves, a split says where it went", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const saved = board.items;
    const { WORK_SORT_PATIENCE_MS } = await import("./WorkBoard");
    const view = await mount();
    const form = () =>
      view.panel.querySelector<HTMLFormElement>("form.work-add");
    const sort = () =>
      view.panel.querySelector<HTMLElement>(".work-sort")?.dataset.workSort ??
      null;
    try {
      await view.key("a");
      await view.type(
        form()!.querySelector<HTMLTextAreaElement>("textarea")!,
        "Fix the toolbar on the phone",
      );
      // The add is answered before the board's read has the item.
      addUnread = true;
      jest.useFakeTimers();
      try {
        await act(async () => {
          form()!.dispatchEvent(
            new Event("submit", { bubbles: true, cancelable: true }),
          );
        });
        await act(async () => {});
        expect(form()).toBeNull();
        expect(
          view.panel
            .querySelector("[data-work-detail]")
            ?.getAttribute("data-work-detail"),
        ).toBe("3300000000000000");
        expect(view.text(".work-detail h3")).toBe(
          "Fix the toolbar on the phone",
        );
        expect(sort()).toBe("sorting");
        await act(async () => {
          jest.advanceTimersByTime(WORK_SORT_PATIENCE_MS - 1000);
        });
        expect(sort()).toBe("sorting");
        await act(async () => {
          jest.advanceTimersByTime(1000);
        });
        expect(sort()).toBe("unsorted");
        expect(view.text(".work-sort-text")).toBe(
          "No one has sorted it yet; it stays marked on the board",
        );
      } finally {
        jest.useRealTimers();
        addUnread = false;
      }
      // The board's read brings it; Esc leaves, the card selected.
      board.items = [
        ...board.items,
        item("3300000000000000", "gst2", "open", [], {
          title: "Fix the toolbar on the phone",
          owner: { session: "desktop/w32:p1" },
          needsTriage: true,
        }),
      ];
      await view.pushBoard();
      expect(sort()).toBe("unsorted");
      await view.key("Escape");
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(view.selected()).toBe("3300000000000000");
      expect(
        view.panel
          .querySelector('[data-work-item="3300000000000000"]')
          ?.querySelector(".work-triage")?.textContent,
      ).toBe("being sorted");
      // Opened again from its card: an ordinary detail.
      await view.click(
        view.panel.querySelector('[data-work-item="3300000000000000"]'),
      );
      expect(view.panel.querySelector(".work-detail")).not.toBeNull();
      expect(sort()).toBeNull();
      await view.key("Escape");

      // Another, split by the coordinator: it leaves the board, the
      // detail says so.
      await view.key("a");
      await view.type(
        form()!.querySelector<HTMLTextAreaElement>("textarea")!,
        "Two things",
      );
      board.items = board.items.filter(
        (each) => each.id !== "3300000000000000",
      );
      await act(async () => {
        form()!.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
      expect(sort()).toBe("sorting");
      board.items = board.items.filter(
        (each) => each.id !== "3300000000000000",
      );
      await view.pushBoard();
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(view.text(".work-notice span")).toBe(
        '"Two things" left the board while being sorted: split into other items, or removed',
      );
    } finally {
      board.items = saved;
      await view.unmount();
    }
  });

  test("a card's links are one line of small chips, a kind and a count each; the detail lists them with labels one reads, each its action", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const mr =
      "https://gitlab.freedesktop.org/gstreamer/gst-plugins-rs/-/merge_requests/2345";
    inboxMore = {
      efforts: [
        {
          id: "emwqgkha97zmf",
          name: "gst-plugins-rs webrtc fixes",
          group: "g",
          source: "s",
          target: "t",
          total: 0,
          counts: {},
        },
      ],
    };
    // The item of the user's screenshot (2026-11-21), and a request.
    const links = [
      { kind: "review", id: "d22a2f86aaaaaaaa", thread: "cf35a5acbbbbbbbb" },
      { kind: "effort", id: "emwqgkha97zmf" },
      { kind: "branch", name: "webrtc-signaller-tls-verify" },
      { kind: "branch", name: "webrtcsrc-no-decodebin3-panic" },
      {
        kind: "commit",
        sha: "f9b1e86950000000",
        subject: "webrtc: Verify the signalling server's certificate",
        root: "/src/gst-plugins-rs",
      },
      { kind: "commit", sha: "62d3530630000000", subject: "webrtcsrc: Post" },
      { kind: "pr", url: mr },
    ];
    board.items = [
      ...board.items,
      item("1800000000000000", "gst2", "you", ["upstreaming"], { links }),
    ];
    const opened: string[] = [];
    const open = window.open;
    window.open = ((url: string) => {
      opened.push(url);
      return null;
    }) as typeof window.open;
    const view = await mount();
    try {
      const card = view.panel.querySelector(
        "[data-work-item='1800000000000000']",
      )!;
      const chips = [...card.querySelectorAll(".work-link-chip")];
      expect(chips.map((chip) => chip.textContent)).toEqual([
        "effort",
        "PR !2345",
        "thread",
        "2 branches",
        "2 commits",
      ]);
      // Each with its kind's icon; none a button of its own: a tap opens
      // the card.
      expect(chips.every((chip) => chip.querySelector("svg"))).toBe(true);
      expect(card.querySelector(".work-link-chips button")).toBeNull();
      // No raw ids on the card.
      for (const id of ["d22a2f86", "cf35a5ac", "emwqgkha97zmf", "f9b1e869"])
        expect(card.textContent).not.toContain(id);

      // The detail: a row per link, its label read first.
      await view.click(card);
      const rows = () => [
        ...view.panel.querySelectorAll<HTMLElement>(
          ".work-detail .work-link-row",
        ),
      ];
      expect(
        rows().map((row) => row.querySelector(".work-link-label")?.textContent),
      ).toEqual([
        "The review thread",
        "gst-plugins-rs webrtc fixes",
        "webrtc-signaller-tls-verify",
        "webrtcsrc-no-decodebin3-panic",
        "webrtc: Verify the signalling server's certificate",
        "webrtcsrc: Post",
        "Request !2345",
      ]);
      expect(rows()[4]!.querySelector("small")?.textContent).toBe(
        "Commit f9b1e86950 in gst-plugins-rs",
      );
      // The request opens online; the commit's review is asked for in
      // its repository; the effort shows the inbox mode's effort view.
      await view.click(rows()[6]!.querySelector("button.work-link-open"));
      expect(opened).toEqual([mr]);
      await view.click(rows()[4]!.querySelector("button.work-link-open"));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      expect(reviewedCommits).toEqual([
        ["f9b1e86950000000", { path: "/src/gst-plugins-rs" }],
      ]);
      const targets = calls.filter(([method]) => method === "link_target");
      expect(targets[targets.length - 1]?.[1]).toEqual({
        item: "1800000000000000",
        link: links[4],
      });
      // A branch is reviewed too, in the checkout the server found it in
      // (it has no root of its own).
      await view.click(rows()[2]!.querySelector("button.work-link-open"));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      expect(reviewedBranches).toEqual([
        ["webrtc-signaller-tls-verify", { path: "/src/gst2" }],
      ]);
      // A commit in none of the project's repositories: said plainly,
      // never git's own error.
      await view.click(rows()[5]!.querySelector("button.work-link-open"));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      expect(reviewedCommits.length).toBe(1);
      expect(view.text(".assistant-error span")).toBe(
        "This commit is not in any of the project's repositories",
      );
      await view.click(rows()[1]!.querySelector("button.work-link-open"));
      expect(view.panel.classList.contains("is-mr")).toBe(true);
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(view.panel.querySelector(".mr-effort-view")).not.toBeNull();
    } finally {
      window.open = open;
      inboxMore = {};
      board.items = board.items.filter(
        (each) => each.id !== "1800000000000000",
      );
      await view.unmount();
    }
  });

  test("a branch link's commits are counted, listed only once the count is tapped, for that item", async () => {
    board.items = [
      ...board.items,
      item("1810000000000000", "gst2", "doing", [], {
        links: [{ kind: "branch", name: "agent-work" }],
      }),
    ];
    const view = await mount();
    try {
      await view.click(
        view.panel.querySelector("[data-work-item='1810000000000000']"),
      );
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      const section = () =>
        view.panel.querySelector<HTMLElement>(
          ".work-detail [data-work-branch='agent-work']",
        )!;
      const toggle = () =>
        section().querySelector<HTMLButtonElement>(".work-branch-toggle")!;
      expect(toggle().textContent).toBe("2 commits on main");
      expect(toggle().getAttribute("aria-expanded")).toBe("false");
      expect(section().querySelector(".work-branch-commits")).toBeNull();
      const reads = () =>
        calls.filter(
          ([method, params]) =>
            method === "branch" && params.item === "1810000000000000",
        );
      expect(reads().map(([, params]) => params.commits)).toEqual([false]);
      await view.click(toggle());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      expect(reads()[reads().length - 1]?.[1].commits).toBe(true);
      expect(toggle().getAttribute("aria-expanded")).toBe("true");
      expect(
        [...section().querySelectorAll(".work-branch-commits li span")].map(
          (each) => each.textContent,
        ),
      ).toEqual(["Land the twist", "Measure the rise"]);
      await view.click(toggle());
      expect(section().querySelector(".work-branch-commits")).toBeNull();
    } finally {
      board.items = board.items.filter(
        (each) => each.id !== "1810000000000000",
      );
      await view.unmount();
    }
  });

  test("a file link: a chip with the file's name; its row opens the file in Files, in the workspace that holds it, rendered or at its line", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const { onFileLinkOpen } = await import("../fileLinkOpen");
    const asked: unknown[] = [];
    const stop = onFileLinkOpen((request) => {
      asked.push(request);
    });
    // Shown from the gst2 coordinator's workspace (focused).
    const savedWorkspace = workspace;
    workspace = {
      connectionId: "desktop",
      workspaceId: "w1",
      label: "gst2-caps",
      checkoutPath: "/home/me/gstreamer/2.0/gst2-caps",
      repoRoot: null,
      panes: [{ pane_id: "w32:p1" }],
    };
    moreWorkspaces = [
      {
        workspace_id: "w7",
        label: "meta",
        worktree: {
          checkout_path: "/home/me/meta",
          repo_root: "/home/me/meta",
        },
      },
    ];
    const links = [
      {
        kind: "file",
        path: "plans/agent-prompts.md",
        root: "/home/me/meta",
      },
      { kind: "file", path: "docs/a.md", line: 12 },
      { kind: "file", path: "far.md", root: "/elsewhere" },
    ];
    board.items = [
      ...board.items,
      item("1900000000000000", "gst2", "doing", [], { links: [links[0]!] }),
      item("1910000000000000", "gst2", "doing", [], { links }),
    ];
    // Expanded: a session shown would step the board aside.
    const view = await mount({ expanded: true });
    try {
      const card = view.panel.querySelector(
        "[data-work-item='1900000000000000']",
      )!;
      const chip = card.querySelector(".work-link-chip.is-file")!;
      expect(chip.textContent).toBe("agent-prompts.md");
      expect(chip.querySelector("svg")).not.toBeNull();
      expect(chip.getAttribute("title")).toBe(
        "/home/me/meta/plans/agent-prompts.md",
      );
      const several = view.panel.querySelector(
        "[data-work-item='1910000000000000']",
      )!;
      expect(
        several.querySelector(".work-link-chip.is-file")?.textContent,
      ).toBe("3 files");

      await view.click(several);
      const rows = () => [
        ...view.panel.querySelectorAll<HTMLElement>(
          ".work-detail .work-link-row",
        ),
      ];
      expect(
        rows().map((row) => row.querySelector(".work-link-label")?.textContent),
      ).toEqual(["agent-prompts.md", "a.md", "far.md"]);
      expect(rows()[0]!.querySelector("small")?.textContent).toBe(
        "File /home/me/meta/plans/agent-prompts.md",
      );
      expect(rows()[1]!.querySelector("small")?.textContent).toBe(
        "File docs/a.md, line 12",
      );
      const settle = () =>
        act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 20));
        });
      // In the workspace whose checkout holds it, rendered (no line).
      await view.click(rows()[0]!.querySelector("button.work-link-open"));
      await settle();
      expect(asked).toEqual([
        {
          connectionId: "desktop",
          workspaceId: "w7",
          link: { root: "/home/me/meta", path: "plans/agent-prompts.md" },
          newTab: false,
        },
      ]);
      // At its line, in the root the server found; no workspace holds it:
      // the focused one (Files read any path).
      await view.click(rows()[1]!.querySelector("button.work-link-open"));
      await settle();
      expect(asked[1]).toEqual({
        connectionId: "desktop",
        workspaceId: "w1",
        link: { root: "/src/gst2", path: "docs/a.md", line: 12 },
        newTab: false,
      });
      // Files opens in the inspector the board is in: the board stays,
      // never stepping aside to the session behind it.
      expect(view.closes).toEqual([]);
      // On a connection this page does not know: said, nothing opened.
      await view.click(rows()[2]!.querySelector("button.work-link-open"));
      await settle();
      expect(asked.length).toBe(2);
      expect(view.text(".assistant-error span")).toBe(
        "The file is on mac, which this page is not connected to",
      );
    } finally {
      stop();
      workspace = savedWorkspace;
      moreWorkspaces = [];
      board.items = board.items.filter(
        (each) =>
          each.id !== "1900000000000000" && each.id !== "1910000000000000",
      );
      await view.unmount();
    }
  });

  test("from a session's chat: the add form starts quoted, for that session, in its workspace's project; its count opens the board on its items", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const chat = {
      kind: "chat" as const,
      session: "desktop/w36:p2",
      chat: "c0ffee",
      entry: "msg-7",
    };
    // The page shows a gst2 workspace; the session runs in Roamgate's.
    const view = await mount({
      initialWork: {
        add: {
          text: "> the header scrolls away\n\n",
          owner: "desktop/w36:p2",
          ownerName: "Fix the header",
          workspace: {
            connectionId: "desktop",
            workspaceId: "w36",
            label: "roamgate-header",
            checkoutPath: "/home/me/misc/roamgate/../roamgate/header",
            repoRoot: "/home/me/misc/roamgate",
          },
          links: [chat],
        },
      },
    });
    try {
      const form = view.panel.querySelector<HTMLFormElement>("form.work-add");
      expect(form).not.toBeNull();
      expect(form!.getAttribute("aria-label")).toBe("Add an item to roamgate");
      expect(form!.querySelector("h3")?.textContent).toBe(
        "New item for Fix the header",
      );
      // The quote is what it says already: Add sends it, the session as
      // its owner (which sorts it) and the message linked.
      await act(async () => {
        form!.dispatchEvent(
          new Event("submit", { bubbles: true, cancelable: true }),
        );
      });
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 30));
      });
      expect(calls[calls.length - 1]).toEqual([
        "add",
        {
          text: "> the header scrolls away",
          project: "roamgate",
          owner: { session: "desktop/w36:p2" },
          links: [chat],
          workspace: { connectionId: "desktop", paneId: "w36:p2" },
        },
      ]);
      expect(view.panel.querySelector("form.work-add")).toBeNull();
    } finally {
      await view.unmount();
    }

    // The header's count: the session's items, in every project.
    board.items = [
      ...board.items,
      item("2300000000000000", "roamgate", "open", ["chat"], {
        owner: { session: "desktop/w36:p2" },
        links: [chat],
      }),
      item("1900000000000000", "gst2", "doing", ["caps"], {
        owner: { session: "desktop/w36:p2", task: "a1b2c3d4" },
      }),
    ];
    calls.length = 0;
    const items = await mount({ initialWork: { owner: "desktop/w36:p2" } });
    try {
      expect(
        items.panel.querySelector<HTMLInputElement>("input[type=search]")
          ?.value ??
          items.panel.querySelector<HTMLInputElement>(
            ".mr-reviews-search input",
          )?.value,
      ).toBe("owner:desktop/w36:p2 ");
      expect(items.cards().sort()).toEqual([
        "1900000000000000",
        "2300000000000000",
      ]);
      // Its chat link: the message it came from, opening its chat.
      await items.click(
        items.panel.querySelector("[data-work-item='2300000000000000']"),
      );
      const row = items.panel.querySelector<HTMLElement>(
        ".work-detail .work-link-row",
      )!;
      expect(row.querySelector(".work-link-label")?.textContent).toBe(
        "The message it came from",
      );
      await items.click(row.querySelector("button.work-link-open"));
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
      // The detail's GitHub issue, read beside: not the add form's.
      expect(
        calls.filter(
          ([method]) => method !== "owner_target" && method !== "mirror.get",
        ),
      ).toEqual([["session_target", { session: "desktop/w36:p2" }]]);
      expect(items.panel.textContent).toContain(
        "desktop/w36:p2 is not running in any pane right now",
      );
    } finally {
      board.items = board.items.filter(
        (each) =>
          each.id !== "2300000000000000" && each.id !== "1900000000000000",
      );
      await items.unmount();
    }
  });
  test("opening the owner's session from a board filling the window steps aside; beside the page it stays", async () => {
    const { TASK_NOTIFICATION_ACTIVATE_EVENT } = await import(
      "../taskNotifications"
    );
    const activated: unknown[] = [];
    const onActivate = (event: Event) =>
      activated.push((event as CustomEvent).detail);
    window.addEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
    const ownerItem = item("2400000000000000", "roamgate", "doing", [], {
      owner: { session: "desktop/w9:p1" },
    });
    board.items = [...board.items, ownerItem];
    const openSession = (view: Awaited<ReturnType<typeof mount>>) =>
      [
        ...view.panel.querySelectorAll<HTMLButtonElement>(
          ".work-detail button",
        ),
      ].find((button) => button.textContent === "Open the session") ?? null;
    try {
      // The inspector filling the window: the pane would stay under it.
      const full = await mount({
        initialWorkItem: "2400000000000000",
        expanded: true,
      });
      try {
        await full.click(openSession(full));
        expect(activated).toEqual([
          {
            connectionId: "desktop",
            runtimeGeneration: 1,
            workspaceId: "w9",
            paneId: "w9:p1",
          },
        ]);
        expect(full.closes).toEqual([{ keepFocus: true }]);
      } finally {
        await full.unmount();
      }
      // The inspector docked beside the page: the pane shows, the board stays.
      const floating = await mount({ initialWorkItem: "2400000000000000" });
      try {
        await floating.click(openSession(floating));
        expect(activated).toHaveLength(2);
        expect(floating.closed()).toBe(0);
      } finally {
        await floating.unmount();
      }
    } finally {
      window.removeEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
      board.items = board.items.filter((each) => each.id !== ownerItem.id);
    }
  });
  test("an item a subagent works on says so: its name, status and session on the card and in the detail; a click opens its chat in its session", async () => {
    const { TASK_NOTIFICATION_ACTIVATE_EVENT } = await import(
      "../taskNotifications"
    );
    const { onAgentTasksRequest } = await import("../agentTasksOpen");
    const activated: unknown[] = [];
    const onActivate = (event: Event) =>
      activated.push((event as CustomEvent).detail);
    window.addEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
    const requested: string[] = [];
    const stopRequests = onAgentTasksRequest("w9:p1", (request) => {
      if (request) requested.push(request.taskId);
    });
    // The session reports it: the spawn's agent id, its first characters
    // on the item.
    ownerTasks = {
      "w9:p1": [
        {
          id: "toolu_01",
          kind: "agent",
          name: "caps",
          title: "Fix caps negotiation",
          status: "running",
          agentId: "abc12345ffff0000",
          startedAt: new Date(Date.now() - 94_000).toISOString(),
        },
        { id: "cmd-1", kind: "command", title: "abc12345", status: "running" },
      ],
    };
    const settle = () =>
      act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
    const view = await mount();
    try {
      await settle();
      expect(
        taskReads.some(
          ([id, , params]) => id === "desktop" && params.pane_id === "w9:p1",
        ),
      ).toBe(true);
      const chip = () =>
        view.panel.querySelector<HTMLButtonElement>(
          "[data-work-item='1200000000000000'] button.work-owner.is-subagent",
        )!;
      expect(chip()).not.toBeNull();
      expect(chip().querySelector(".subagent-tree-fork")).not.toBeNull();
      expect(chip().querySelector(".work-owner-name")?.textContent).toBe(
        "caps",
      );
      expect(chip().querySelector(".subagent-tree-spinner")).not.toBeNull();
      expect(chip().textContent).toContain("1m 34s");
      expect(chip().textContent).toContain("of desktop/w32:p1");
      expect(chip().title).toContain(
        'Subagent "caps" of desktop/w32:p1: running',
      );
      // A click on it opens its chat in its session, not the item.
      await view.click(chip());
      await settle();
      expect(activated).toEqual([
        {
          connectionId: "desktop",
          runtimeGeneration: 1,
          workspaceId: "w9",
          paneId: "w9:p1",
        },
      ]);
      expect(requested).toEqual(["abc12345"]);
      expect(
        view.panel.querySelector(".work-detail[data-work-detail]"),
      ).toBeNull();
    } finally {
      await view.unmount();
    }
    // The detail: the chip, what it was started for, and its button.
    const detail = await mount({ initialWorkItem: "1200000000000000" });
    try {
      await settle();
      expect(detail.text(".work-detail .work-owner .work-owner-name")).toBe(
        "caps",
      );
      expect(detail.text(".work-detail .work-owner-detail")).toBe(
        "Fix caps negotiation",
      );
      const open = [
        ...detail.panel.querySelectorAll<HTMLButtonElement>(
          ".work-detail button",
        ),
      ].find((button) => button.textContent === "Open the subagent's chat")!;
      expect(open).not.toBeNull();
      await detail.click(open);
      await settle();
      expect(requested).toEqual(["abc12345", "abc12345"]);
      // Gone from the session's tasks: said, and the chip names its id.
      ownerTasks = { "w9:p1": [] };
    } finally {
      await detail.unmount();
    }
    const gone = await mount({ initialWorkItem: "1200000000000000" });
    try {
      await settle();
      expect(gone.text(".work-detail .work-owner")).toBe(
        "subagent abc12345 of desktop/w32:p1",
      );
      expect(
        gone.panel.querySelector(".work-detail .work-owner.is-gone"),
      ).not.toBeNull();
      expect(gone.text(".work-detail .work-owner-detail")).toContain(
        "No longer in desktop/w32:p1's tasks",
      );
    } finally {
      await gone.unmount();
      ownerTasks = {};
      stopRequests();
      window.removeEventListener(TASK_NOTIFICATION_ACTIVATE_EVENT, onActivate);
    }
  });
  test("a column is resized by its handle, kept for the scope, reset by a double-click; zf or its button shows it alone, h l the next one, Esc every column", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const view = await mount();
    const lanes = () =>
      [
        ...view.panel.querySelectorAll<HTMLElement>(
          ".mr-reviews-board > [data-work-column]",
        ),
      ].map(
        (lane) =>
          `${lane.dataset.workColumn}${lane.classList.contains("is-focused-column") ? "*" : ""}`,
      );
    const lane = (state: string) =>
      view.panel.querySelector<HTMLElement>(`[data-work-column="${state}"]`)!;
    /** The widths kept, of the one scope shown. */
    const stored = () =>
      Object.values(
        JSON.parse(
          localStorage.getItem("roamgate:mrReviewsWorkColumnWidths") ?? "{}",
        ),
      );
    const selectedIn = (state: string) =>
      !!lane(state).querySelector("[data-work-item][aria-current='true']");
    const all = ["you", "doing", "verify", "open", "done"];
    try {
      expect(lanes()).toEqual(all);
      // The handle on Open's right: dragged, Open keeps the width; kept
      // on release.
      const handle = lane("open").querySelector<HTMLElement>(
        ".work-column-resizer",
      )!;
      expect(handle.getAttribute("role")).toBe("separator");
      await act(async () => {
        handle.dispatchEvent(
          new PointerEvent("pointerdown", {
            bubbles: true,
            pointerId: 1,
            clientX: 300,
          }),
        );
      });
      expect(lane("open").classList.contains("has-width")).toBe(true);
      expect(lane("open").style.getPropertyValue("--work-column-width")).toBe(
        "300px",
      );
      await act(async () => {
        handle.dispatchEvent(
          new PointerEvent("pointerup", { bubbles: true, pointerId: 1 }),
        );
      });
      expect(stored()).toEqual([{ open: 300 }]);
      // The keys step it, within its bounds.
      await act(async () => {
        handle.dispatchEvent(
          new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
        );
      });
      expect(stored()).toEqual([{ open: 316 }]);
      await act(async () => {
        handle.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Home", bubbles: true }),
        );
      });
      expect(stored()).toEqual([{ open: 220 }]);
      // A double-click gives it back its share.
      await act(async () => {
        handle.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      });
      expect(lane("open").classList.contains("has-width")).toBe(false);
      expect(stored()).toEqual([]);

      // Its head's button: Open alone, full width, no handle, the
      // selection in it.
      await view.click(
        lane("open").querySelector('button[aria-label="Focus on Open"]'),
      );
      expect(lanes()).toEqual(["open*"]);
      expect(view.panel.querySelector(".work-column-resizer")).toBeNull();
      expect(selectedIn("open")).toBe(true);
      // h l focus the next column in its turn; a folded one shows unfolded.
      await view.key("l");
      expect(lanes()).toEqual(["done*"]);
      expect(lane("done").classList.contains("is-folded")).toBe(false);
      expect(selectedIn("done")).toBe(true);
      await view.key("h");
      await view.key("h");
      expect(lanes()).toEqual(["verify*"]);
      await view.key("h");
      expect(lanes()).toEqual(["doing*"]);
      expect(selectedIn("doing")).toBe(true);
      // Esc: every column again.
      await view.key("Escape");
      expect(lanes()).toEqual(all);
      // zf focuses the selected item's column; its button, back.
      await view.key("z");
      await view.key("f");
      expect(lanes()).toEqual(["doing*"]);
      await view.click(
        lane("doing").querySelector('button[aria-label="Show every column"]'),
      );
      expect(lanes()).toEqual(all);
    } finally {
      await view.unmount();
    }
  });
  test("an empty search result replaces the lanes and can be cleared in place", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const view = await mount();
    try {
      const input =
        view.panel.querySelector<HTMLInputElement>(".mr-reviews-search")!;
      await view.type(input, "nothing-matches-this-title");
      expect(view.panel.querySelector(".mr-reviews-board")).toBeNull();
      const clear = view.panel.querySelector(".panel-empty-state button");
      expect(clear?.textContent).toBe("Clear search");
      await view.click(clear);
      expect(input.value).toBe("");
      expect(document.activeElement).toBe(input);
      expect(view.panel.querySelector(".mr-reviews-board")).not.toBeNull();
    } finally {
      await view.unmount();
    }
  });

  test("hidden and shown again, the board is where it was left: the search, the selection, the focused column, an item's detail, the form, the offsets; each workspace its own", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const lanes = (view: Awaited<ReturnType<typeof mount>>) =>
      [
        ...view.panel.querySelectorAll<HTMLElement>(
          ".mr-reviews-board > [data-work-column]",
        ),
      ].map((lane) => lane.dataset.workColumn);
    const search = (view: Awaited<ReturnType<typeof mount>>) =>
      view.panel.querySelector<HTMLInputElement>("input.mr-reviews-search");
    const savedWorkspace = workspace;
    try {
      // The search, the selection and a focused column.
      const first = await mount();
      await first.type(search(first)!, "#caps");
      await act(async () => first.panel.focus());
      await first.key("j");
      const chosen = first.selected();
      expect(chosen).not.toBeNull();
      await first.key("z");
      await first.key("f");
      const focusedLanes = lanes(first);
      expect(focusedLanes).toHaveLength(1);
      // A column's list scrolled down.
      const list = first.panel.querySelector<HTMLElement>(
        "[data-work-column] > .assistant-task-list",
      )!;
      await act(async () => {
        list.scrollTop = 120;
        list.dispatchEvent(new Event("scroll"));
      });
      await first.unmount();
      const second = await mount();
      expect(search(second)?.value).toBe("#caps");
      expect(second.selected()).toBe(chosen);
      expect(lanes(second)).toEqual(focusedLanes);
      expect(
        second.panel.querySelector<HTMLElement>(
          "[data-work-column] > .assistant-task-list",
        )!.scrollTop,
      ).toBe(120);
      // An item's detail.
      await second.key("Escape");
      await second.key("Enter");
      const opened = second.panel.querySelector<HTMLElement>(
        ".work-detail[data-work-detail]",
      )?.dataset.workDetail;
      expect(opened).toBe(chosen!);
      await second.unmount();
      const third = await mount();
      expect(
        third.panel.querySelector<HTMLElement>(".work-detail[data-work-detail]")
          ?.dataset.workDetail,
      ).toBe(chosen!);
      await third.key("Escape");
      // The new item form.
      await third.key("a");
      expect(third.panel.querySelector(".work-add")).not.toBeNull();
      await third.unmount();
      const fourth = await mount();
      expect(fourth.panel.querySelector(".work-add")).not.toBeNull();
      await fourth.unmount();
      // Another workspace: its own place, none yet.
      workspace = {
        connectionId: "desktop",
        workspaceId: "w2",
        label: "elsewhere",
        checkoutPath: "/home/me/elsewhere",
        repoRoot: null,
      };
      const other = await mount();
      expect(other.panel.querySelector(".work-add")).toBeNull();
      expect(search(other)?.value).toBe("");
      await other.unmount();
      // Opened on an item, it shows that item, not the place.
      workspace = savedWorkspace;
      const asked = await mount({ initialWorkItem: "1100000000000000" });
      expect(
        asked.panel.querySelector<HTMLElement>(".work-detail[data-work-detail]")
          ?.dataset.workDetail,
      ).toBe("1100000000000000");
      await asked.unmount();
    } finally {
      workspace = savedWorkspace;
      sessionStorage.clear();
    }
  });

  test("a mirror read error keeps focus and Escape in the dialog", async () => {
    localStorage.clear();
    sessionStorage.clear();
    const view = await mount({
      inHeader: true,
      initialWorkItem: "1200000000000000",
    });
    try {
      await pastOpening();
      await view.click(
        view.header.querySelector(
          'button[aria-label="Mirror to GitHub issues"]',
        ),
      );
      const dialog = document.querySelector(".work-mirror-dialog");
      expect(dialog?.textContent).toContain("Mirror unavailable");
      expect(dialog?.contains(document.activeElement)).toBe(true);
      await view.key("Escape");
      expect(document.querySelector(".work-mirror-dialog")).toBeNull();
      await settle(30);
      expect(view.panel.contains(document.activeElement)).toBe(true);
    } finally {
      await view.unmount();
    }
  });

  test("in the inspector, its controls are in the inspector's header row: no row of its own; + and Read again work there, and the board's keys from them", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const view = await mount({ inHeader: true });
    try {
      expect(view.panel.querySelector(".assistant-panel-head")).toBeNull();
      const head = view.header.querySelector<HTMLElement>(
        ".inspector-view-head",
      )!;
      expect(head.dataset.viewHead).toBe("work");
      expect(head.getAttribute("aria-label")).toBe("Work controls");
      expect(head.querySelector(".work-scope-name, .work-status")).toBeNull();
      const context = view.panel.querySelector(".board-tools .work-context")!;
      expect(
        context.querySelector(".work-scope-name")?.textContent,
      ).toBeTruthy();
      expect(context.querySelector(".work-status")?.textContent).toMatch(
        /open/,
      );
      expect(head.querySelector(".overflow-row")).not.toBeNull();
      expect(
        head.querySelector('button[aria-label="Keys (?)"]'),
      ).not.toBeNull();
      // Read again, from the header.
      const reread = head.querySelector<HTMLElement>(
        'button[aria-label="Read again (r)"]',
      )!;
      const before = reloads;
      reread.focus();
      await view.click(reread);
      expect(reloads).toBe(before + 1);
      // The focus on that button, out of the panel: its keys still go to
      // the board (a adds).
      expect(document.activeElement).toBe(reread);
      await view.key("a");
      expect(view.panel.querySelector(".work-add")).not.toBeNull();
      expect(
        head
          .querySelector('button[aria-label="Add an item (a)"]')
          ?.getAttribute("aria-pressed"),
      ).toBe("true");
      // Out of the inspector, the same panel has its own head row.
      await view.unmount();
      const alone = await mount();
      expect(
        alone.panel.querySelector(".assistant-panel-head .work-status")
          ?.textContent,
      ).toMatch(/open/);
      await alone.unmount();
    } finally {
      sessionStorage.clear();
    }
  });

  test("a, the + button and :add open the form from an item's detail too, and Cancel goes back to it; a typed in a comment box stays there", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const commands = new Map<string, CommandSet>();
    const view = await mount({
      initialWorkItem: "1200000000000000",
      inHeader: true,
      commands,
    });
    const form = () =>
      view.panel.querySelector<HTMLFormElement>("form.work-add");
    const detail = () =>
      view.panel
        .querySelector("[data-work-detail]")
        ?.getAttribute("data-work-detail") ?? null;
    const cancel = async () =>
      view.click(
        [...form()!.querySelectorAll("button")].find(
          (each) => each.textContent === "Cancel",
        ) ?? null,
      );
    try {
      expect(detail()).toBe("1200000000000000");
      // The detail's keys have the focus as it opens: a is the form.
      const list = view.panel.querySelector<HTMLElement>("[data-work-keys]")!;
      expect(document.activeElement).toBe(list);
      await view.key("a");
      expect(form()).not.toBeNull();
      expect(detail()).toBeNull();
      // Cancel: back to that item, its keys with the focus again.
      await cancel();
      expect(form()).toBeNull();
      expect(detail()).toBe("1200000000000000");
      expect(document.activeElement).toBe(
        view.panel.querySelector("[data-work-keys]"),
      );
      // Esc in the form goes back to the item too (the first leaves its
      // text box).
      await view.key("a");
      expect(form()).not.toBeNull();
      form()!.querySelector("textarea")!.focus();
      await view.key("Escape");
      expect(form()).not.toBeNull();
      await view.key("Escape");
      expect(form()).toBeNull();
      expect(detail()).toBe("1200000000000000");
      expect(document.activeElement).toBe(
        view.panel.querySelector("[data-work-keys]"),
      );
      // With the focus on the panel, out of the detail's list: a too.
      view.panel.focus();
      await view.key("a");
      expect(form()).not.toBeNull();
      await cancel();
      expect(detail()).toBe("1200000000000000");
      // The header's + is there in the detail and works.
      const plus = view.header.querySelector<HTMLElement>(
        'button[aria-label="Add an item (a)"]',
      )!;
      expect(plus).not.toBeNull();
      await view.click(plus);
      expect(form()).not.toBeNull();
      await cancel();
      expect(detail()).toBe("1200000000000000");
      // :add and :new-item, in the inspector's prompt (Tab completes
      // both), open it; :add WORDS starts it with them.
      const given = [...commands.values()].flatMap((set) => set.commands);
      const add = given.find((command) => command.name === "add")!;
      const newItem = given.find((command) => command.name === "new-item")!;
      expect(add.aliases).toEqual(["new-item"]);
      expect(newItem.listed).not.toBe(false);
      const { inspectorCompletions } = await import("../inspectorCommands");
      expect(inspectorCompletions(given, "ne").map(([name]) => name)).toContain(
        "new-item",
      );
      expect(inspectorCompletions(given, "ad").map(([name]) => name)).toEqual([
        "add",
      ]);
      // In the shared shortcut help: one row for both.
      const { inspectorShortcutList } = await import("../useInspectorCommands");
      const rows = inspectorShortcutList({ commands: given }).groups.flatMap(
        (group) => group.rows,
      );
      expect(rows.filter((row) => /:new-item/.test(String(row[0])))).toEqual([
        [":add :new-item", add.description, ":add"],
      ]);
      await act(async () => newItem.run("", {} as never));
      expect(form()).not.toBeNull();
      await cancel();
      await act(async () => add.run("Write the release notes", {} as never));
      expect(
        form()?.querySelector<HTMLTextAreaElement>("textarea")?.value,
      ).toBe("Write the release notes");
      await cancel();
      expect(detail()).toBe("1200000000000000");
      // a typed in the detail's comment box is a letter of the comment.
      await view.key("c");
      const box = view.panel.querySelector<HTMLTextAreaElement>(
        "textarea[aria-label='Comment']",
      )!;
      expect(box).not.toBeNull();
      box.focus();
      await view.key("a");
      expect(form()).toBeNull();
      expect(detail()).toBe("1200000000000000");
    } finally {
      await view.unmount();
      sessionStorage.clear();
    }
  });

  test("on a phone the counts stay by search and the header keeps workspaces and add, Back and an item's comments control; previous / next card, Read again and Keys go to the inspector's More", async () => {
    const { updateLayoutPreferences } = await import("../layoutPreferences");
    await act(async () => updateLayoutPreferences({ mode: "mobile" }));
    // The workspace's own project.
    localStorage.clear();
    sessionStorage.clear();
    const before = workspace;
    workspace = gst2Workspace;
    const { WORKSPACES_OPEN_EVENT } = await import("../workOpen");
    let listed = 0;
    const onList = () => listed++;
    window.addEventListener(WORKSPACES_OPEN_EVENT, onList);
    const view = await mount({ inHeader: true });
    try {
      const button = (label: string) =>
        view.header.querySelector<HTMLButtonElement>(
          `button[aria-label="${label}"]`,
        );
      expect(button("Add an item (a)")).not.toBeNull();
      expect(view.header.querySelector(".work-status")).toBeNull();
      expect(view.text(".board-tools .work-status")).toMatch(
        /^\d+ for you \| \d+ open/,
      );
      expect(
        view.panel.querySelector(".board-tools .work-scope-name"),
      ).not.toBeNull();
      // No previous / next card in the row: in More, before Read again
      // and Keys.
      expect(button("Previous card")).toBeNull();
      expect(button("Next card")).toBeNull();
      expect(view.header.querySelector(".work-nav")).toBeNull();
      expect(button("Read again (r)")).toBeNull();
      expect(button("Keys (?)")).toBeNull();
      expect(view.header.querySelector(".work-head-more")).toBeNull();
      const more = () => view.moreItems() ?? [];
      // The row keeps Switch workspace; the By feature view and the Needs
      // arrows are switched there.
      expect(more().map((item) => item.label)).toEqual([
        "Previous card",
        "Next card",
        "By feature",
        "Show links",
        "Done: a commit on main",
        "Read again",
        "Keys",
      ]);
      const step = async (label: string) =>
        act(async () =>
          more()
            .find((item) => item.label === label)!
            .onSelect(),
        );
      const total = view.cards().length;
      expect(total).toBeGreaterThan(1);
      // Next walks the cards.
      await step("Next card");
      const first = view.selected();
      expect(first).not.toBeNull();
      await step("Next card");
      expect(view.selected()).not.toBe(first);
      await step("Previous card");
      expect(view.selected()).toBe(first);
      // The workspaces: the page's list, asked for.
      await view.click(button("Switch workspace"));
      expect(listed).toBe(1);
      // An item: Back and its comments' control in the head (as a chat's:
      // the count, the list, unresolved only), no Back row in the detail;
      // no card steps in More, but Move to top.
      await view.key("Enter");
      expect(view.panel.querySelector(".work-detail")).not.toBeNull();
      expect(button("Back to the list")).not.toBeNull();
      // Switch workspace stays, from an item too.
      expect(button("Switch workspace")).not.toBeNull();
      expect(more().map((item) => item.label)).toEqual([
        "Move to top",
        "Read again",
        "Keys",
      ]);
      expect(
        view.header.querySelector(".work-threads-status .threads-chip"),
      ).not.toBeNull();
      expect(
        view.panel.querySelector(
          ".work-detail-keys > .assistant-section-heading",
        ),
      ).toBeNull();
      await view.click(button("Back to the list"));
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      expect(button("Switch workspace")).not.toBeNull();
    } finally {
      workspace = before;
      window.removeEventListener(WORKSPACES_OPEN_EVENT, onList);
      await view.unmount();
      await act(async () => updateLayoutPreferences({ mode: "auto" }));
    }
  });

  test("Switch workspace is one tap from an item, on a phone and a desktop; the workspace picked shows its board, not the item", async () => {
    const { updateLayoutPreferences } = await import("../layoutPreferences");
    const { WORKSPACES_OPEN_EVENT } = await import("../workOpen");
    let listed = 0;
    const onList = () => listed++;
    window.addEventListener(WORKSPACES_OPEN_EVENT, onList);
    const before = workspace;
    const saved = gst2Workspace;
    const elsewhere = {
      connectionId: "desktop",
      workspaceId: "w2",
      label: "elsewhere",
      checkoutPath: "/home/me/elsewhere",
      repoRoot: null,
    };
    for (const layout of ["mobile", "desktop"] as const) {
      localStorage.clear();
      sessionStorage.clear();
      listed = 0;
      workspace = saved;
      await act(async () => updateLayoutPreferences({ mode: layout }));
      const view = await mount({ inHeader: true });
      try {
        const button = (label: string) =>
          view.header.querySelector<HTMLButtonElement>(
            `button[aria-label="${label}"]`,
          );
        const detail = () =>
          view.panel.querySelector<HTMLElement>(
            ".work-detail[data-work-detail]",
          )?.dataset.workDetail ?? null;
        await act(async () => view.panel.focus());
        await view.key("j");
        const opened = view.selected();
        await view.key("Enter");
        expect(detail()).toBe(opened);
        // From the item: the page's list (or sidebar), asked for.
        await view.click(button("Switch workspace"));
        expect(listed).toBe(1);
        // Another workspace picked: its board.
        workspace = elsewhere;
        await view.pushBoard();
        expect(detail()).toBeNull();
        expect(button("Switch workspace")).not.toBeNull();
        // Back to the first through the switch: its board too, not the
        // item it was left on.
        await view.click(button("Switch workspace"));
        expect(listed).toBe(2);
        workspace = saved;
        await view.pushBoard();
        expect(detail()).toBeNull();
        expect(view.cards().length).toBeGreaterThan(0);
        // The new item form has no switch.
        await act(async () => view.panel.focus());
        await view.key("a");
        expect(view.panel.querySelector(".work-add")).not.toBeNull();
        expect(button("Switch workspace")).toBeNull();
      } finally {
        await view.unmount();
      }
    }
    window.removeEventListener(WORKSPACES_OPEN_EVENT, onList);
    workspace = before;
    sessionStorage.clear();
    await act(async () => updateLayoutPreferences({ mode: "auto" }));
  });

  test("on a phone every live card has Done, Verify's too; Undo reopens it as it was, its ask kept", async () => {
    const { updateLayoutPreferences } = await import("../layoutPreferences");
    await act(async () => updateLayoutPreferences({ mode: "mobile" }));
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const verify = item("1800000000000000", "gst2", "verify", ["v1"], {
      ask: "Try it on the phone",
      answers: ["Works", "Broken"],
    });
    board.items.push(verify);
    const view = await mount({ inHeader: true });
    try {
      const done = (id: string) =>
        view.panel.querySelector<HTMLButtonElement>(
          `[data-work-item="${id}"] .work-card-done`,
        );
      // Live cards, selected or not: Done; a done one: none.
      expect(done("1800000000000000")).not.toBeNull();
      expect(done("1500000000000000")).not.toBeNull();
      expect(
        view.panel.querySelector(
          '[data-work-item="1700000000000000"] .work-card-done',
        ),
      ).toBeNull();
      // One tap: done, the card not opened, Undo offered.
      await view.click(done("1800000000000000"));
      expect(calls[calls.length - 1]).toEqual([
        "done",
        { item: "1800000000000000" },
      ]);
      expect(view.panel.querySelector(".work-detail")).toBeNull();
      const toast = view.panel.querySelector<HTMLElement>(".mr-reviews-undo")!;
      expect(toast.textContent).toContain('Done: "Item 1800000000000000"');
      // Undo: reopened in Verify, with its ask and answers.
      await view.click(toast.querySelector("button"));
      expect(calls[calls.length - 1]).toEqual([
        "reopen",
        {
          item: "1800000000000000",
          state: "verify",
          ask: "Try it on the phone",
          answers: ["Works", "Broken"],
        },
      ]);
      expect(view.panel.querySelector(".mr-reviews-undo")).toBeNull();
    } finally {
      board.items.splice(board.items.indexOf(verify), 1);
      await view.unmount();
      await act(async () => updateLayoutPreferences({ mode: "auto" }));
    }
  });

  test("on a desktop every live card has Done over its corner; u undoes it", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const view = await mount();
    try {
      const done = (id: string) =>
        view.panel
          .querySelector<HTMLButtonElement>(`[data-work-item="${id}"]`)
          ?.parentElement?.querySelector<HTMLButtonElement>(
            '.mr-reviews-actions button[aria-label="Done (dd)"]',
          ) ?? null;
      expect(view.selected()).toBeNull();
      expect(done("1500000000000000")).not.toBeNull();
      expect(done("1700000000000000")).toBeNull();
      expect(view.panel.querySelector(".work-card-done")).toBeNull();
      await view.click(done("1500000000000000"));
      expect(calls[calls.length - 1]).toEqual([
        "done",
        { item: "1500000000000000" },
      ]);
      view.panel.focus();
      await view.key("u");
      expect(calls[calls.length - 1]).toEqual([
        "reopen",
        { item: "1500000000000000", state: "open" },
      ]);
    } finally {
      await view.unmount();
    }
  });

  test("on a phone an item swiped left or right shows the list's next or previous one, its position a moment", async () => {
    const { updateLayoutPreferences } = await import("../layoutPreferences");
    await act(async () => updateLayoutPreferences({ mode: "mobile" }));
    localStorage.clear();
    sessionStorage.clear();
    const view = await mount({ inHeader: true });
    try {
      const order = view.cards();
      expect(order.length).toBeGreaterThan(2);
      const shown = () =>
        view.panel.querySelector<HTMLElement>("[data-work-detail]")?.dataset
          .workDetail ?? null;
      const swipe = async (fromX: number, toX: number, dy = 0) => {
        const target = view.panel.querySelector<HTMLElement>(
          "[data-work-detail] h3",
        )!;
        await act(async () => {
          for (const [type, x, y] of [
            ["pointerdown", fromX, 300],
            ["pointerup", toX, 300 + dy],
          ] as const)
            target.dispatchEvent(
              new PointerEvent(type, {
                bubbles: true,
                clientX: x,
                clientY: y,
                pointerType: "touch",
                isPrimary: true,
                button: 0,
              }),
            );
        });
      };
      await view.click(
        view.panel.querySelector(`[data-work-item="${order[1]}"]`),
      );
      expect(shown()).toBe(order[1]!);
      expect(view.panel.querySelector(".work-swipe-at")).toBeNull();
      // Left: the next card's item, where it is said.
      await swipe(300, 120);
      expect(shown()).toBe(order[2]!);
      expect(view.text(".work-swipe-at")).toBe(`3 / ${order.length}`);
      // Right: back; twice: the first.
      await swipe(120, 300);
      await swipe(120, 300);
      expect(shown()).toBe(order[0]!);
      // Before the first: it stays, its position said.
      await swipe(120, 300);
      expect(shown()).toBe(order[0]!);
      expect(view.text(".work-swipe-at")).toBe(`1 / ${order.length}`);
      // Too short, or mostly down: no swipe.
      await swipe(300, 260);
      await swipe(300, 200, 160);
      expect(shown()).toBe(order[0]!);
      // From a box: its own.
      await view.key("c");
      const box = view.panel.querySelector<HTMLTextAreaElement>(
        "textarea[aria-label='Comment']",
      )!;
      expect(box).not.toBeNull();
      {
        await act(async () => {
          for (const [type, x] of [
            ["pointerdown", 300],
            ["pointerup", 100],
          ] as const)
            box.dispatchEvent(
              new PointerEvent(type, {
                bubbles: true,
                clientX: x,
                clientY: 300,
                pointerType: "touch",
                isPrimary: true,
                button: 0,
              }),
            );
        });
        expect(shown()).toBe(order[0]!);
      }
      // The position goes after a moment.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 1300));
      });
      expect(view.panel.querySelector(".work-swipe-at")).toBeNull();
    } finally {
      await view.unmount();
      await act(async () => updateLayoutPreferences({ mode: "auto" }));
    }
  });

  test("a card says the writes on it queued for the desktop, and one held for the user", async () => {
    localStorage.clear();
    sessionStorage.clear();
    let entries: unknown[] = [
      {
        id: "q-1",
        seq: 1,
        method: "bridge.work.update",
        params: { item: "1500000000000000", state: "doing" },
        base: null,
        target: "work:1500000000000000",
        label: "x",
        state: "queued",
        attempts: 0,
        created_at: 0,
        updated_at: 0,
      },
      {
        id: "q-2",
        seq: 2,
        method: "review.reply",
        params: { session_id: "s", comment_id: "t", text: "hi" },
        base: { thread: "t", resolved: false, item: "1600000000000000" },
        target: "thread:t",
        label: "y",
        state: "conflict",
        error: "resolved",
        attempts: 1,
        created_at: 0,
        updated_at: 0,
      },
    ];
    const told = new Set<() => void>();
    Object.defineProperty(bridge, "nodeOutbox", {
      configurable: true,
      get: () => entries,
    });
    const onNodeOutbox = bridge.onNodeOutbox;
    bridge.onNodeOutbox = ((cb: () => void) => {
      told.add(cb);
      return () => told.delete(cb);
    }) as typeof bridge.onNodeOutbox;
    const view = await mount();
    try {
      const chip = (id: string) =>
        view.panel.querySelector(`[data-work-item="${id}"] .work-queued`)
          ?.textContent ?? null;
      expect(chip("1500000000000000")).toBe("Queued");
      expect(chip("1600000000000000")).toBe("Not sent");
      expect(chip("1400000000000000")).toBeNull();
      // Sent: the marker goes.
      entries = [];
      await act(async () => {
        for (const cb of told) cb();
      });
      expect(chip("1500000000000000")).toBeNull();
    } finally {
      await view.unmount();
      delete (bridge as unknown as Record<string, unknown>).nodeOutbox;
      bridge.onNodeOutbox = onNodeOutbox;
    }
  });

  test("steps nest in their feature's card (progress, for you, opened in place), dimmed elsewhere; needs show on cards, in the detail's sections, By feature and as arrows", async () => {
    localStorage.clear();
    sessionStorage.clear();
    calls.length = 0;
    const kept = board.items;
    // "Demux" (doing) has three steps: one doing (folded in its card), one
    // for you (full strength there) and one open (a dimmed copy); "Audio"
    // needs Demux, "Docs" needed "Text" (done).
    const F = "8100000000000000";
    const part = (id: string) => ({ kind: "part", id });
    const needs = (id: string) => ({ kind: "item", id });
    board.items = [
      item(F, "gst2", "doing", [], { title: "Demux" }),
      item("8200000000000000", "gst2", "doing", [], {
        title: "Rebase demux",
        links: [part(F)],
      }),
      item("8300000000000000", "gst2", "you", [], {
        title: "Choose the buffer model",
        links: [part(F)],
      }),
      item("8400000000000000", "gst2", "open", [], {
        title: "Land the trait",
        links: [part(F)],
      }),
      item("8500000000000000", "gst2", "open", [], {
        title: "Audio",
        links: [needs(F)],
      }),
      item("8600000000000000", "gst2", "done", [], { title: "Text" }),
      item("8700000000000000", "gst2", "open", [], {
        title: "Docs",
        links: [needs("8600000000000000")],
      }),
    ] as typeof board.items;
    const view = await mount();
    const at = (id: string) =>
      view.panel.querySelector<HTMLElement>(`[data-work-item="${id}"]`);
    try {
      // The feature's card: its bar, 0/3 done, 1 for you, 1 needs this.
      const feature = at(F)!;
      expect(feature.querySelector(".work-progress-count")?.textContent).toBe(
        "0/3 done",
      );
      expect(feature.querySelector(".work-steps-you")?.textContent).toBe(
        "1 for you",
      );
      expect(feature.querySelector(".work-needed-by")?.textContent).toBe(
        "\u2192 1 needs this",
      );
      // The step in its feature's column folds in its card; the one for
      // you keeps full strength; the open one is a dimmed copy.
      expect(at("8200000000000000")).toBeNull();
      const copy = (id: string) =>
        at(id)?.closest(".work-card")?.classList.contains("is-copy");
      expect(copy("8300000000000000")).toBe(false);
      expect(copy("8400000000000000")).toBe(true);
      expect(
        at("8400000000000000")?.querySelector(".work-part-of")?.textContent,
      ).toContain("Demux");
      // Opened in place: its steps, live first.
      await view.click(feature.querySelector(".work-steps-toggle"));
      expect(
        [...at(F)!.querySelectorAll<HTMLElement>("[data-work-step]")].map(
          (row) => row.querySelector(".work-step-title")?.textContent,
        ),
      ).toEqual(["Rebase demux", "Choose the buffer model", "Land the trait"]);
      // A card that needs another: the line and the blocked mark; once
      // what it needed is done, a quiet line and no mark. Its links are
      // not chips.
      const audio = at("8500000000000000")!;
      expect(audio.querySelector(".work-needs")?.textContent).toBe(
        "\u2190 needs Demux (doing)",
      );
      expect(audio.querySelector(".work-blocked")).not.toBeNull();
      expect(audio.querySelector(".work-link-chips")).toBeNull();
      const docs = at("8700000000000000")!;
      expect(docs.querySelector(".work-needs.is-met")?.textContent).toBe(
        "\u2713 needed Text (done)",
      );
      expect(docs.querySelector(".work-blocked")).toBeNull();
      // A step's feature name opens the feature.
      await view.click(
        at("8400000000000000")!.querySelector(".work-relation-name"),
      );
      const detail = () =>
        view.panel.querySelector<HTMLElement>("[data-work-detail]");
      expect(detail()?.dataset.workDetail).toBe(F);
      const section = (name: string) =>
        view.panel.querySelector<HTMLElement>(`section[aria-label="${name}"]`);
      const rows = (name: string) =>
        [
          ...(section(name)?.querySelectorAll<HTMLElement>(
            "[data-work-item]",
          ) ?? []),
        ].map((row) => row.dataset.workItem);
      expect(rows("Steps")).toEqual([
        "8200000000000000",
        "8300000000000000",
        "8400000000000000",
      ]);
      expect(rows("Needed by")).toEqual(["8500000000000000"]);
      expect(section("Needs")?.querySelector("[data-work-item]")).toBeNull();
      // A row's state is on it; its Remove drops the step's part link.
      expect(
        section("Steps")
          ?.querySelector(".assistant-task-state")
          ?.textContent?.toLowerCase(),
      ).toBe("doing");
      await view.click(
        [...section("Steps")!.querySelectorAll("button")].find(
          (button) =>
            button.getAttribute("aria-label") ===
            '"Rebase demux" is no longer a step of this',
        )!,
      );
      expect(calls[calls.length - 1]).toEqual([
        "update",
        {
          item: "8200000000000000",
          remove_links: [{ kind: "part", id: F }],
        },
      ]);
      // Needs...: another item of the board, found by its words.
      await view.click(
        [...section("Needs")!.querySelectorAll("button")].find((button) =>
          button.textContent?.includes("Needs"),
        )!,
      );
      await view.type(
        section("Needs")!.querySelector<HTMLInputElement>("input")!,
        "text",
      );
      await view.click(
        section("Needs")!.querySelector(".work-need-choices button"),
      );
      expect(calls[calls.length - 1]).toEqual([
        "update",
        { item: F, add_links: [{ kind: "item", id: "8600000000000000" }] },
      ]);
      // + Add a step: the add form, the item made part of this one.
      await view.click(
        [...section("Steps")!.querySelectorAll("button")].find((button) =>
          button.textContent?.includes("Add a step"),
        )!,
      );
      expect(view.text(".work-add h3")).toBe('New step of "Demux"');
      const box = view.panel.querySelector<HTMLTextAreaElement>(
        'textarea[aria-label="What needs doing"]',
      )!;
      await view.type(box, "Port the probe");
      await view.click(
        view.panel.querySelector('.work-add button[type="submit"]'),
      );
      const added = calls.find(([method]) => method === "add")!;
      expect(added[1].project).toBe("gst2");
      expect(added[1].links).toEqual([{ kind: "part", id: F }]);
      // Back on the board: By feature, then Show links.
      await view.key("Escape");
      await view.key("Escape");
      board.items = board.items.filter(
        (each) => each.id !== "3300000000000000",
      );
      await view.click(
        view.panel.querySelector('button[aria-label="By feature"]'),
      );
      const lanes = [
        ...view.panel.querySelectorAll<HTMLElement>(".work-lane:not(.is-head)"),
      ];
      expect(
        lanes.map(
          (lane) =>
            lane.querySelector(".work-lane-feature strong")?.textContent,
        ),
      ).toEqual(["Demux", "Other"]);
      expect(
        [...lanes[0]!.querySelectorAll<HTMLElement>("[data-work-item]")].map(
          (card) => card.dataset.workItem,
        ),
      ).toEqual(["8300000000000000", "8200000000000000", "8400000000000000"]);
      expect(localStorage.getItem("roamgate:workBoardLayout")).toBe("lanes");
      expect(view.panel.querySelector(".work-need-arrows")).toBeNull();
      await view.click(
        view.panel.querySelector('button[aria-label="Show links"]'),
      );
      expect(
        [
          ...view.panel.querySelectorAll<SVGPathElement>("[data-work-arrow]"),
        ].map((path) => path.dataset.workArrow),
      ).toEqual([`${F}>8500000000000000`, "8600000000000000>8700000000000000"]);
    } finally {
      board.items = kept;
      await view.unmount();
    }
  });
}
