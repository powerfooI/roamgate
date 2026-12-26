import { useCallback, useEffect, useState } from "react";
import {
  Archive,
  Check,
  ChevronRight,
  FolderOpen,
  FolderPlus,
  GitCompare,
  LogOut,
  MessageSquare,
  PanelLeft,
  Plus,
  Terminal,
  Files,
  X,
} from "lucide-react";
import { bridge, logoutBrowserSession } from "./api";
import { roamgateLocalStorage, roamgateSessionStorage } from "./browserStorage";
import { localChatDraftKey } from "./terminalComposer";
import { AgentIcon } from "./components/AgentIcon";
import {
  call,
  Conversation,
  FolderPicker,
  reason,
  statusText,
  type Agent,
  type Chat,
} from "./components/LocalChats";
import { ProjectFiles } from "./components/ProjectFiles";
import "./NativeApp.css";

const selectedKey = "project.activeChat";
type Catalog = { chats: Chat[]; agents: Agent[] };
type View = "Chat" | "Files" | "Changes";
const views = { Chat: MessageSquare, Files, Changes: GitCompare };

function basename(path: string) {
  return path.split(/[\\/]/).pop() || path;
}

function NewChat({
  agents,
  initial,
  open,
}: {
  agents: Agent[];
  initial: string;
  open: (chat: Chat) => void;
}) {
  const [cwd, setCwd] = useState(initial);
  const [agent, setAgent] = useState(() => {
    const last = roamgateLocalStorage.getItem("project.agent");
    return agents.find((a) => a.id === last)?.id ?? agents[0]?.id;
  });
  const [error, setError] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const [busy, setBusy] = useState(false);
  async function create() {
    if (!cwd.trim() || !agent || busy) return;
    setBusy(true);
    setError("");
    try {
      const chat = await call<Chat>("create", { agent, cwd: cwd.trim() });
      try {
        roamgateLocalStorage.setItem("project.agent", agent);
      } catch {
        /* Optional preference. */
      }
      open(chat);
    } catch (err) {
      setError(reason(err));
      setBusy(false);
    }
  }
  return (
    <div className="project-start">
      <section className="local-projects">
        {browsing ? (
          <FolderPicker
            initial={cwd.trim()}
            pick={(path) => {
              setCwd(path);
              setBrowsing(false);
            }}
            close={() => setBrowsing(false)}
          />
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void create();
            }}
          >
            <div className="project-mark">
              <FolderOpen size={26} />
            </div>
            <h1>{initial ? "New chat" : "Open a project"}</h1>
            <p>
              Choose a folder on this server and the agent you want to work
              with.
            </p>
            <div className="local-chat-row local-cwd">
              <label htmlFor="project-folder">Project folder</label>
              <button
                type="button"
                className="ghost"
                title="Browse folders"
                onClick={() => {
                  setError("");
                  setBrowsing(true);
                }}
              >
                <FolderOpen size={16} />
                Browse
              </button>
            </div>
            <input
              id="project-folder"
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              placeholder="Absolute path on the server"
              value={cwd}
              onChange={(e) => setCwd(e.target.value)}
              required
            />
            <fieldset className="project-agents">
              <legend>Agent</legend>
              {agents.map((a) => (
                <label key={a.id} className={agent === a.id ? "selected" : ""}>
                  <input
                    type="radio"
                    name="agent"
                    value={a.id}
                    checked={agent === a.id}
                    onChange={() => setAgent(a.id)}
                  />
                  <AgentIcon agent={a.id} />
                  <span>{a.id === "claude" ? "Claude Code" : a.label}</span>
                  {agent === a.id && <Check size={16} />}
                </label>
              ))}
            </fieldset>
            <p className="project-note">
              Use a trusted folder. The selected CLI runs under your server
              account when you send the first message.
            </p>
            {error && <p role="alert">{error}</p>}
            <button
              type="submit"
              disabled={busy || !cwd.trim() || !agent}
              className="primary-btn"
            >
              Open chat <ChevronRight size={16} />
            </button>
          </form>
        )}
      </section>
    </div>
  );
}

function initialChat() {
  const query = new URLSearchParams(location.search);
  return query.get("chat") ?? roamgateLocalStorage.getItem(selectedKey) ?? "";
}

export default function NativeApp() {
  const [catalog, setCatalog] = useState<Catalog>();
  const [selected, setSelected] = useState(initialChat);
  const [project, setProject] = useState("");
  const [view, setView] = useState<View>("Chat");
  const [sidebar, setSidebar] = useState(false);
  const [collapsed, setCollapsed] = useState(false);
  const [status, setStatus] = useState(bridge.status);
  const [error, setError] = useState("");
  const [issue, setIssue] = useState("");
  const [refresh, reload] = useState(0);
  const chat = catalog?.chats.find((c) => c.id === selected);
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

  const select = useCallback((id: string, folder = "") => {
    setSelected(id);
    setProject(folder);
    setView("Chat");
    setError("");
    setSidebar(false);
    try {
      roamgateLocalStorage.setItem(selectedKey, id);
    } catch {
      /* The URL still identifies the chat. */
    }
  }, []);
  function navigate(id: string, folder = "", replace = false) {
    const url = new URL(location.href);
    if (id) url.searchParams.set("chat", id);
    else url.searchParams.delete("chat");
    if (replace) history.replaceState(null, "", url);
    else history.pushState(null, "", url);
    select(id, folder);
  }
  useEffect(() => {
    const pop = () =>
      select(new URLSearchParams(location.search).get("chat") ?? "");
    const dismiss = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSidebar(false);
    };
    window.addEventListener("popstate", pop);
    window.addEventListener("keydown", dismiss);
    return () => {
      window.removeEventListener("popstate", pop);
      window.removeEventListener("keydown", dismiss);
    };
  }, [select]);
  function open(created: Chat) {
    setCatalog(
      (prev) =>
        prev && {
          ...prev,
          chats: [created, ...prev.chats.filter((c) => c.id !== created.id)],
        },
    );
    navigate(created.id);
    changed();
  }
  async function archive(current: Chat) {
    if (!window.confirm("Stop this agent and archive this chat?")) return;
    try {
      await call("archive", { id: current.id });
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
      navigate("", current.cwd, true);
      changed();
    } catch (err) {
      setError(reason(err));
    }
  }
  const groups = new Map<string, Chat[]>();
  for (const entry of catalog?.chats ?? []) {
    const group = groups.get(entry.cwd) ?? [];
    group.push(entry);
    groups.set(entry.cwd, group);
  }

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
      <aside className="project-sidebar" aria-label="Projects">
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
        <nav className="project-mode" aria-label="Workspace mode">
          <span aria-current="page">
            <MessageSquare size={15} /> Native Chat
          </span>
          <a href="/?herdr=1" title="Open Herdr workspaces">
            <Terminal size={16} /> Herdr
          </a>
        </nav>
        <button
          type="button"
          className="new-project"
          onClick={() => navigate("")}
        >
          <FolderPlus size={17} /> Open project
        </button>
        <nav className="project-list" aria-label="Project chats">
          <h2>Projects</h2>
          {!groups.size && catalog && (
            <p>Your projects and chats will appear here.</p>
          )}
          {[...groups].map(([path, chats]) => (
            <section key={path}>
              <div className="project-group">
                <FolderOpen size={16} />
                <strong title={path}>{basename(path)}</strong>
                <button
                  type="button"
                  className="ghost"
                  title={"New chat in " + path}
                  onClick={() => navigate("", path)}
                >
                  <Plus size={17} />
                </button>
              </div>
              {chats.map((c) => (
                <button
                  type="button"
                  className="project-chat"
                  key={c.id}
                  aria-current={selected === c.id ? "page" : undefined}
                  title={c.label + " | " + path}
                  onClick={() => navigate(c.id)}
                >
                  <AgentIcon agent={c.agent} compact />
                  <span>{c.title || "New chat"}</span>
                  {c.status === "blocked" ? (
                    <small>Needs you</small>
                  ) : c.status === "working" || c.status === "starting" ? (
                    <i aria-label="Working" />
                  ) : null}
                </button>
              ))}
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
            title="Toggle projects"
            onClick={() => {
              if (matchMedia("(max-width: 760px)").matches) setSidebar(true);
              else setCollapsed((v) => !v);
            }}
          >
            <PanelLeft size={18} />
          </button>
          <strong title={chat?.cwd ?? project}>
            {chat
              ? basename(chat.cwd)
              : project
                ? basename(project)
                : "Projects"}
          </strong>
          {chat && (
            <>
              <span className="project-agent">
                <AgentIcon agent={chat.agent} compact />
                {chat.label}
              </span>
              <small role="status">{statusText(chat)}</small>
              <button
                type="button"
                className="ghost"
                title="Archive chat"
                disabled={["working", "blocked", "starting"].includes(
                  chat.status,
                )}
                onClick={() => void archive(chat)}
              >
                <Archive size={17} />
              </button>
            </>
          )}
        </header>
        {error || issue || status === "disconnected" ? (
          <p role="alert">
            {error || issue || "Disconnected. Reconnecting to the server..."}
          </p>
        ) : null}
        {!catalog ? (
          <p className="project-loading">Connecting to Roamgate...</p>
        ) : chat ? (
          <>
            <nav className="project-tabs" aria-label="Project views">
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
        ) : (
          <NewChat
            key={project}
            agents={catalog.agents}
            initial={project}
            open={open}
          />
        )}
      </main>
    </div>
  );
}
