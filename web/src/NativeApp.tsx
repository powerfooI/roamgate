import { useCallback, useEffect, useRef, useState } from "react";
import {
  ChevronRight,
  GitBranchPlus,
  GitBranch,
  FolderOpen,
  FolderPlus,
  GitCompare,
  LogOut,
  MessageSquare,
  PanelLeft,
  Plus,
  Files,
  X,
} from "lucide-react";
import { bridge, logoutBrowserSession } from "./api";
import { roamgateLocalStorage, roamgateSessionStorage } from "./browserStorage";
import { localChatDraftKey } from "./terminalComposer";
import { AgentIcon } from "./components/AgentIcon";
import { WorkspaceModeSwitch } from "./components/WorkspaceModeSwitch";
import {
  call,
  forgetLocalFiles,
  Conversation,
  reason,
  statusText,
  type Agent,
  type Chat,
} from "./components/LocalChats";
import {
  clearOutbox,
  resumeBackgroundChats,
  outboxFor,
} from "./components/localOutbox";
import { ProjectFiles } from "./components/ProjectFiles";
import {
  NativeWorkspaceForm,
  WorkspaceFolderChoice,
  basename,
  treeName,
  type Checkout,
  type Creation,
  type Created,
} from "./components/NativeWorkspaceForm";
import "./NativeApp.css";

const selectedKey = "project.activeChat";
type Catalog = { worktrees: Checkout[]; chats: Chat[]; agents: Agent[] };
type Start = (Creation | { kind: "folders" }) & { fromFolders?: boolean };
type View = "Chat" | "Files" | "Changes";
const views = { Chat: MessageSquare, Files, Changes: GitCompare };

function working(c: Chat) {
  return ["working", "starting", "blocked"].includes(c.status);
}

function ChatTabs({
  tabs,
  chat,
  select,
  add,
  archive,
}: {
  tabs: Chat[];
  chat: Chat;
  select: (id: string) => void;
  add: () => void;
  archive: (tab: Chat) => void;
}) {
  const current = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    current.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [chat.id]);
  return (
    <nav className="native-tab-bar" aria-label="Chat tabs">
      <div className="native-tab-strip">
        {tabs.map((tab, i) => {
          const selected = chat.id === tab.id;
          const name =
            tab.title
              ?.split("\n", 1)[0]
              ?.replace(/^#{1,6}\s+/, "")
              .trim() ||
            (tab.agent === "claude" ? "Claude Code" : tab.label) +
              " " +
              (i + 1);
          return (
            <div
              key={tab.id}
              className={"native-tab" + (selected ? " selected" : "")}
            >
              <button
                type="button"
                ref={selected ? current : undefined}
                className="tab-pick"
                title={tab.label + " | " + name}
                aria-current={selected ? "page" : undefined}
                onClick={() => select(tab.id)}
              >
                <AgentIcon compact agent={tab.agent} />
                <span>{name}</span>
                {working(tab) && (
                  <i aria-label={statusText(tab)} className={tab.status} />
                )}
              </button>
              {selected && !working(tab) && (
                <button
                  type="button"
                  className="tab-close"
                  title="Archive tab"
                  onClick={() => archive(tab)}
                >
                  <X size={15} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      <button type="button" className="ghost" title="New tab" onClick={add}>
        <Plus size={18} />
      </button>
    </nav>
  );
}

function initialChat() {
  const query = new URLSearchParams(location.search);
  return query.get("chat") ?? roamgateLocalStorage.getItem(selectedKey) ?? "";
}

export default function NativeApp() {
  const [catalog, setCatalog] = useState<Catalog>();
  const [selected, setSelected] = useState(initialChat);
  const [creation, setCreation] = useState<Start & { attempt: number }>();
  const remembered = useRef(new Map<string, string>());
  const [view, setView] = useState<View>("Chat");
  const [sidebar, setSidebar] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const [status, setStatus] = useState(bridge.status);
  const [error, setError] = useState("");
  const [issue, setIssue] = useState("");
  const [refresh, reload] = useState(0);
  const chat =
    catalog?.chats.find((c) => c.id === selected) ??
    catalog?.chats.reduce<Chat | undefined>(
      (last, c) => (!last || c.updated > last.updated ? c : last),
      undefined,
    );
  const tree = catalog?.worktrees.find((t) => t.cwd === chat?.cwd);
  const tabs = catalog?.chats.filter((c) => c.cwd === tree?.cwd) ?? [];
  const showingChat = creation ? undefined : tree;
  useEffect(() => {
    if (chat && !creation) {
      remembered.current.set(chat.cwd, chat.id);
      // Pin the initial fallback so activity in another tab never steals focus.
      if (selected !== chat.id) setSelected(chat.id);
    }
  }, [chat, creation, selected]);
  const changed = useCallback(() => reload((n) => n + 1), []);
  useEffect(() => bridge.onStatus(setStatus), []);
  useEffect(() => {
    if (status !== "connected") return;
    let live = true;
    let timer: number;
    const load = async () => {
      try {
        const next = await call<Catalog>("list");
        if (live) {
          setCatalog(next);
          resumeBackgroundChats(next.chats);
          setIssue("");
        }
      } catch (err) {
        if (live) setIssue(reason(err));
      }
      if (live) timer = window.setTimeout(load, document.hidden ? 15000 : 3500);
    };
    void load();
    function visible() {
      if (!document.hidden) changed();
    }
    document.addEventListener("visibilitychange", visible);
    return () => {
      live = false;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [status, refresh, changed]);

  const select = useCallback((id: string) => {
    setSelected(id);
    setCreation(undefined);
    setView("Chat");
    setError("");
    setSidebar(false);
    try {
      roamgateLocalStorage.setItem(selectedKey, id);
    } catch {
      /* The URL still identifies the tab. */
    }
  }, []);
  function navigate(id: string, replace = false) {
    const url = new URL(location.href);
    if (id) url.searchParams.set("chat", id);
    else url.searchParams.delete("chat");
    if (replace) history.replaceState(null, "", url);
    else if (url.href !== location.href) history.pushState(null, "", url);
    select(id);
  }
  function begin(value: Start) {
    setError("");
    setSidebar(false);
    setCreation((previous) => ({
      ...value,
      attempt: (previous?.attempt ?? 0) + 1,
    }));
  }
  function chooseFolder(tree?: Checkout) {
    begin(
      tree
        ? { kind: "worktree", tree, fromFolders: true }
        : { kind: "workspace", fromFolders: true },
    );
  }
  const dismissCreation = useCallback(() => {
    setCreation((previous) =>
      previous?.fromFolders
        ? { kind: "folders", attempt: previous.attempt + 1 }
        : undefined,
    );
  }, []);
  function visit(item: Checkout, available: Chat[]) {
    const id = remembered.current.get(item.cwd);
    const tab = available.find((c) => c.id === id) ?? available[0];
    if (tab) navigate(tab.id);
    else begin({ kind: "tab", tree: item });
  }
  useEffect(() => {
    const pop = () =>
      select(new URLSearchParams(location.search).get("chat") ?? "");
    const dismiss = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (sidebar) setSidebar(false);
      else dismissCreation();
    };
    window.addEventListener("popstate", pop);
    window.addEventListener("keydown", dismiss);
    return () => {
      window.removeEventListener("popstate", pop);
      window.removeEventListener("keydown", dismiss);
    };
  }, [select, sidebar, dismissCreation]);
  function open(created: Created) {
    const { checkout, ...newChat } = created;
    setCatalog((prev) => {
      if (!prev) return prev;
      const worktrees = prev.worktrees.some((t) => t.cwd === checkout.cwd)
        ? prev.worktrees.map((t) => (t.cwd === checkout.cwd ? checkout : t))
        : [...prev.worktrees, checkout];
      return {
        ...prev,
        worktrees,
        chats: [...prev.chats.filter((c) => c.id !== created.id), newChat],
      };
    });
    navigate(created.id);
    changed();
  }
  async function archive(current: Chat) {
    if (
      !tree ||
      !window.confirm(
        outboxFor(current.id).snapshot().length
          ? "Archive this tab and discard its pending messages? The worktree and files will stay in place."
          : "Stop this agent and archive this tab? The worktree and files will stay in place.",
      )
    )
      return;
    const index = tabs.findIndex((c) => c.id === current.id);
    const adjacent = tabs[index + 1] ?? tabs[index - 1];
    try {
      await call("archive", { id: current.id });
      clearOutbox(localChatDraftKey(current.id));
      forgetLocalFiles(localChatDraftKey(current.id));
      try {
        roamgateSessionStorage.removeItem(localChatDraftKey(current.id), true);
      } catch {
        /* Storage unavailable. */
      }
      setCatalog(
        (prev) =>
          prev && {
            ...prev,
            chats: prev.chats.filter((c) => c.id !== current.id),
          },
      );
      navigate(adjacent?.id ?? "", true);
      if (!adjacent) begin({ kind: "tab", tree });
      changed();
    } catch (err) {
      setError(reason(err));
    }
  }
  const roots = catalog?.worktrees.filter((t) => t.workspace === t.cwd) ?? [];
  const groups = new Map<string, Chat[]>();
  for (const tab of catalog?.chats ?? []) {
    const group = groups.get(tab.cwd) ?? [];
    group.push(tab);
    groups.set(tab.cwd, group);
  }
  const form = creation ?? { kind: "folders" as const };
  return (
    <div
      className={
        "native-app local-chats" +
        (sidebar ? " show-nav" : "") +
        (collapsed ? " compact-nav" : "")
      }
    >
      {sidebar && (
        <button
          className="project-scrim"
          type="button"
          aria-label="Close navigation"
          onClick={() => setSidebar(false)}
        />
      )}
      <aside className="project-sidebar" aria-label="Workspaces">
        <header>
          <img width={28} height={28} src="/roamgate-icon-192.png" alt="" />{" "}
          <strong>Roamgate</strong>
          <button
            className="ghost project-close"
            type="button"
            title="Close sidebar"
            onClick={() => setSidebar(false)}
          >
            <X size={18} />
          </button>
        </header>
        <WorkspaceModeSwitch mode="native" />
        <button
          type="button"
          className="new-project"
          onClick={() => begin({ kind: "folders" })}
        >
          <FolderPlus size={17} /> New workspace
        </button>
        <nav className="project-list" aria-label="Workspace checkouts">
          <h2>Workspaces</h2>
          {catalog && !roots.length && (
            <p>Your workspaces and worktrees will appear here.</p>
          )}
          {roots.map((root) => (
            <section key={root.cwd}>
              <div className="project-group">
                <FolderOpen size={16} />
                <strong title={root.cwd}>{basename(root.cwd)}</strong>
                <button
                  type="button"
                  className="ghost"
                  title={"New worktree in " + basename(root.cwd)}
                  onClick={() => begin({ kind: "worktree", tree: root })}
                >
                  <GitBranchPlus size={17} />
                </button>
              </div>
              {catalog?.worktrees
                .filter((t) => t.workspace === root.cwd)
                .map((item) => {
                  const available = groups.get(item.cwd) ?? [];
                  const flagged = available.filter(
                    (t) => t.status === "blocked",
                  ).length;
                  const active =
                    creation && "tree" in creation
                      ? creation.tree.cwd
                      : showingChat?.cwd;
                  return (
                    <button
                      type="button"
                      className="native-tree"
                      key={item.cwd}
                      title={item.cwd}
                      aria-current={active === item.cwd ? "page" : undefined}
                      onClick={() => visit(item, available)}
                    >
                      <GitBranch size={15} />
                      <span>{treeName(item)}</span>
                      {flagged ? (
                        <small>Needs you</small>
                      ) : available.some(working) ? (
                        <i aria-label="Working" />
                      ) : null}
                      <span
                        className="tab-count"
                        aria-label={available.length + " tabs"}
                      >
                        {available.length}
                      </span>
                    </button>
                  );
                })}
            </section>
          ))}
        </nav>
        <footer>
          <i className={status} />
          <span>
            {status === "connected" ? "Connected" : "Reconnecting..."}
          </span>
          <button
            className="ghost"
            type="button"
            title="Sign out"
            onClick={() => {
              if (window.confirm("Sign out of Roamgate?")) {
                void logoutBrowserSession().catch((err) =>
                  setError(reason(err)),
                );
              }
            }}
          >
            <LogOut size={16} />
          </button>
        </footer>
      </aside>
      <main className="project-main">
        <header className="project-header">
          <button
            type="button"
            className="ghost"
            aria-label="Toggle workspaces"
            title="Toggle workspaces"
            onClick={() => {
              if (matchMedia("(max-width: 768px)").matches) setSidebar(true);
              else setCollapsed((v) => !v);
            }}
          >
            <PanelLeft size={18} />
          </button>
          {showingChat && tree && chat ? (
            <>
              <strong title={tree.cwd} className="native-path">
                <span>{basename(tree.workspace)}</span>
                <ChevronRight size={15} />
                <GitBranch size={15} />
                <span>{treeName(tree)}</span>
              </strong>
              <small role="status">{statusText(chat)}</small>
              <nav className="project-tabs" aria-label="Worktree views">
                {(Object.keys(views) as View[]).map((key) => {
                  const Icon = views[key];
                  return (
                    <button
                      type="button"
                      key={key}
                      aria-pressed={view === key}
                      onClick={() => setView(key)}
                    >
                      <Icon size={16} />
                      {key}
                    </button>
                  );
                })}
              </nav>
            </>
          ) : (
            <strong>
              {"tree" in form
                ? basename(form.tree.workspace) +
                  (form.kind === "tab" ? " / " + treeName(form.tree) : "")
                : "Workspaces"}
            </strong>
          )}
        </header>
        {(error || issue || status === "disconnected") && (
          <p role="alert">
            {error || issue || "Disconnected. Reconnecting to the server..."}
          </p>
        )}
        {!catalog ? (
          <p className="project-loading">Connecting to Roamgate...</p>
        ) : showingChat && tree && chat ? (
          <>
            <ChatTabs
              tabs={tabs}
              chat={chat}
              select={navigate}
              add={() => begin({ kind: "tab", tree })}
              archive={(tab) => void archive(tab)}
            />
            {view === "Chat" ? (
              <Conversation chat={chat} key={chat.id} onChange={changed} />
            ) : (
              <ProjectFiles
                key={chat.id + view}
                id={chat.id}
                changes={view === "Changes"}
              />
            )}
          </>
        ) : form.kind === "folders" && roots.length > 0 ? (
          <WorkspaceFolderChoice
            roots={roots}
            choose={chooseFolder}
            cancel={chat ? dismissCreation : undefined}
          />
        ) : (
          <NativeWorkspaceForm
            key={
              form.kind === "worktree"
                ? form.attempt
                : form.kind === "tab"
                  ? form.tree.cwd
                  : "workspace"
            }
            creation={form.kind === "folders" ? { kind: "workspace" } : form}
            agents={catalog.agents}
            worktrees={catalog.worktrees}
            open={open}
            back={creation?.fromFolders ? dismissCreation : undefined}
            cancel={chat ? dismissCreation : undefined}
            newBranch={chooseFolder}
          />
        )}
      </main>
    </div>
  );
}
