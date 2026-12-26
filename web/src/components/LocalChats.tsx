import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import {
  ArrowUp,
  Pencil,
  Square,
  MessagesSquare,
  FolderOpen,
  ChevronRight,
} from "lucide-react";
import type { WorkspacePathInfo } from "../../../shared/workspacePath";
import type { AgentQuestion } from "../../../shared/review";
import { bridge } from "../api";
import { localChatDraftKey } from "../terminalComposer";
import { messageUuid } from "../agentChat";
import { roamgateSessionStorage } from "../browserStorage";
import { AgentPermissionCard } from "./AgentPermissionCard";
import { LocalMarkdown, LocalMessage } from "./LocalMessage";
import { filesFromTerminalDrop, isNativeFileDrag } from "../terminalFileDrop";
import {
  type ChatAttachment,
  AttachButton,
  DraftAttachments,
  attachmentError,
  encodeAttachments,
} from "./LocalAttachments";
import { MarkdownIcon } from "./MarkdownIcon";
import "./LocalChats.css";

export type Agent = { id: string; label: string };
export type Chat = {
  id: string;
  agent: string;
  label: string;
  cwd: string;
  title: string | null;
  updated: number;
  status: string;
};
type Message = {
  role: "user" | "assistant" | "notice" | "tool";
  text: string;
  id?: string;
  error?: boolean;
  attachments?: ChatAttachment[];
};
type Prompt = {
  id: string;
  tool: string;
  input: unknown;
  questions?: AgentQuestion[];
  createdAt: string;
  expiresAt?: string;
};
type State = Chat & {
  revision: string;
  from: number;
  messages: Message[];
  prompts: Prompt[];
};
export function call<T>(
  op: string,
  params: Record<string, unknown> = {},
): Promise<T> {
  return bridge.call(
    "bridge.native",
    { op, ...params },
    op === "create_worktree"
      ? 315000
      : op === "send" && params.attachments
        ? 120000
        : undefined,
  );
}
export function reason(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
function active(status: string) {
  return ["working", "starting", "blocked"].includes(status);
}
export function statusText(chat: Chat) {
  if (chat.status === "blocked") return "Needs you";
  if (chat.status === "stopped") return chat.title ? "Stopped" : "Ready";
  return chat.status[0].toUpperCase() + chat.status.slice(1);
}

export function FolderPicker({
  initial,
  pick,
  close,
}: {
  initial: string;
  pick: (cwd: string) => void;
  close: () => void;
}) {
  const [path, go] = useState(initial || "~");
  const [info, setInfo] = useState<
    WorkspacePathInfo & { parent: string | null }
  >();
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setInfo(undefined);
    setError("");
    void call<WorkspacePathInfo & { parent: string | null }>("folders", {
      cwd: path,
    }).then(
      (result) => {
        if (live) setInfo(result);
      },
      (err) => {
        if (live) setError(reason(err));
      },
    );
    return () => {
      live = false;
    };
  }, [path]);
  return (
    <>
      <div className="local-chat-row">
        <h2>Choose folder</h2>
        <button className="secondary-btn" type="button" onClick={close}>
          Cancel
        </button>
      </div>
      <p className="local-folder-path">{info?.path ?? path}</p>
      {error || info?.error ? <p role="alert">{error || info?.error}</p> : null}
      <div className="local-folders">
        {info?.parent ? (
          <button type="button" onClick={() => go(info.parent!)}>
            <ArrowUp size={16} />
            Parent folder
          </button>
        ) : null}
        {info?.directories.map((directory) => (
          <button
            type="button"
            key={directory}
            title={directory}
            onClick={() => go(directory)}
          >
            <FolderOpen size={16} />
            {directory.split(/[\\/]/).pop()}
            <ChevronRight size={15} />
          </button>
        ))}
        {info && !info.directories.length && !info.error && (
          <p>No subfolders</p>
        )}
      </div>
      <button
        type="button"
        className="primary-btn local-use-folder"
        disabled={!info || !!info.error}
        onClick={() => info && pick(info.path)}
      >
        Use this folder
      </button>
    </>
  );
}

type Draft = { id: string; text: string; files: File[] };
// File objects survive navigation between chat tabs, but are never written
// to browser storage or sent to the server until the user presses Send.
const pendingFiles = new Map<string, Draft>();
export function forgetLocalFiles(key: string) {
  pendingFiles.delete(key);
}
function draftOf(key: string): Draft {
  const pending = pendingFiles.get(key);
  if (pending) return pending;
  try {
    const saved = JSON.parse(roamgateSessionStorage.getItem(key) || "null");
    if (typeof saved?.text === "string" && typeof saved.id === "string")
      return { text: saved.text, id: saved.id, files: [] };
  } catch {
    /* An unavailable session store leaves the editor usable. */
  }
  return { id: messageUuid(), text: "", files: [] };
}

export function Conversation({
  chat,
  onChange,
}: {
  chat: Chat;
  onChange: () => void;
}) {
  const key = localChatDraftKey(chat.id);
  const [draft, setDraft] = useState(() => draftOf(key));
  const [state, setState] = useState<State>();
  const [preview, setPreview] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const [dragging, setDragging] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState("");
  const [offline, setOffline] = useState("");
  const [refresh, update] = useState(0);
  const transcript = useRef<HTMLDivElement>(null);
  const messages = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const count = useRef(0);
  const pollingActive = useRef(false);
  const saved = useRef(draft);
  const revision = useRef<string | null>(null);
  const edit = useCallback(
    (text: string, files: File[] = []) => {
      const next = { id: messageUuid(), text, files };
      if (files.length) pendingFiles.set(key, next);
      else pendingFiles.delete(key);
      if (!text) setPreview(false);
      saved.current = next;
      setDraft(next);
      try {
        if (text)
          roamgateSessionStorage.setItem(
            key,
            JSON.stringify({
              text,
              id: files.length ? messageUuid() : next.id,
            }),
          );
        else roamgateSessionStorage.removeItem(key, true);
      } catch {
        /* Editing works even with storage disabled. */
      }
    },
    [key],
  );
  function add(files: File[]) {
    if (busy || !files.length) return;
    const all = [...draft.files, ...files];
    const issue = attachmentError(all);
    setError(issue);
    if (issue) return;
    edit(draft.text, all);
    editor.current?.focus();
  }
  useEffect(() => {
    let live = true;
    let timer: number;
    const poll = async () => {
      let delay = 2200;
      try {
        const next = await call<State | { unchanged: true }>("state", {
          revision: revision.current ?? undefined,
          id: chat.id,
          since: count.current,
        });
        if (!live) return;
        setOffline("");
        if (!("unchanged" in next)) {
          revision.current = next.revision;
          pollingActive.current = active(next.status);
          count.current = next.from + next.messages.length;
          setState((prev) => ({
            ...next,
            messages: [
              ...(prev?.messages.slice(0, next.from) ?? []),
              ...next.messages,
            ],
          }));
          if (
            next.messages.some(
              (m) => m.role === "user" && m.id === saved.current.id,
            )
          )
            edit("");
        }
        if (pollingActive.current) delay = 500;
      } catch (err) {
        if (live) setOffline(reason(err));
      }
      if (live) timer = window.setTimeout(poll, document.hidden ? 8000 : delay);
    };
    void poll();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [chat.id, refresh, edit]);
  useLayoutEffect(() => {
    const el = transcript.current!;
    const follow = () => {
      if (stick.current) el.scrollTop = el.scrollHeight;
    };
    // Toolbars, diagrams and images can change height after the poll renders.
    const observer = new ResizeObserver(follow);
    observer.observe(el);
    observer.observe(messages.current!);
    return () => observer.disconnect();
  }, []);
  const run = async (op: string, extra: Record<string, unknown> = {}) => {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      if (op === "send" && draft.files.length) {
        setProgress(0);
        Object.assign(
          extra,
          await encodeAttachments(draft.files, chat.id, draft.id, setProgress),
        );
      }
      await call(op, { id: chat.id, ...extra });
      onChange();
      if (op === "send") {
        if (mounted.current && saved.current.id === extra.message_id) edit("");
        stick.current = true;
      }
      update((n) => n + 1);
    } catch (err) {
      setError(reason(err));
    } finally {
      setBusy(false);
    }
  };
  const working = active(state?.status ?? "");
  const hasContent = !!draft.text.trim() || draft.files.length > 0;
  const send = () => {
    if (
      state &&
      hasContent &&
      !busy &&
      !working &&
      !offline &&
      bridge.status === "connected"
    )
      void run("send", { text: draft.text, message_id: draft.id });
  };
  const prompt = state?.prompts[0];
  return (
    <section
      className={"local-conversation" + (dragging ? " is-dragging" : "")}
      onDragOver={(event) => {
        if (!isNativeFileDrag(event.dataTransfer)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = busy ? "none" : "copy";
        setDragging(!busy);
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null))
          setDragging(false);
      }}
      onDrop={(event) => {
        setDragging(false);
        const files = filesFromTerminalDrop(event.dataTransfer);
        if (!files) return;
        event.preventDefault();
        if (files === "directory")
          setError("Choose files instead of a folder.");
        else add(files);
      }}
    >
      <div
        className="local-chat-log"
        ref={transcript}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.clientHeight - el.scrollTop < 50;
        }}
      >
        {!state && !offline && <p role="status">Loading conversation...</p>}
        {state && !state.messages.length ? (
          <div className="local-chat-empty">
            <MessagesSquare size={28} />
            <h2>What would you like to work on?</h2>
            <p>Your first message starts {chat.label} in this folder.</p>
          </div>
        ) : null}
        <div ref={messages}>
          {state?.messages.map((m, i) =>
            m.role === "assistant" || m.role === "user" ? (
              <LocalMessage
                key={m.id ?? i}
                chat={chat.id}
                attachments={m.attachments}
                user={m.role === "user"}
                agent={chat.agent}
                label={chat.label}
                text={m.text}
              />
            ) : (
              <div className={"local-line is-" + m.role} key={i}>
                {m.text}
                {m.error ? " (failed)" : null}
              </div>
            ),
          )}
        </div>
      </div>
      {offline || error ? <p role="alert">{offline || error}</p> : null}
      {prompt ? (
        <AgentPermissionCard
          key={prompt.id}
          prompt={{
            ...prompt,
            connectionId: "",
            paneId: "",
            agent: chat.label,
            canAlways: false,
            noTerminal: true,
            summary:
              typeof prompt.input === "string"
                ? prompt.input
                : JSON.stringify(prompt.input, null, 2),
          }}
          onAnswer={(answer) => run("answer", { prompt_id: prompt.id, answer })}
        />
      ) : null}
      <form
        className="local-composer"
        onPaste={(event) => {
          const data = event.clipboardData;
          const files = data.files.length
            ? Array.from(data.files)
            : Array.from(data.items).flatMap((item) => {
                const file = item.kind === "file" ? item.getAsFile() : null;
                return file ? [file] : [];
              });
          if (!files.length) return;
          event.preventDefault();
          add(files);
        }}
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        {!!draft.files.length && (
          <DraftAttachments
            files={draft.files}
            disabled={busy}
            remove={(index) => {
              setError("");
              edit(
                draft.text,
                draft.files.filter((_, i) => i !== index),
              );
            }}
          />
        )}
        {preview && (
          <div
            className="local-draft-preview"
            aria-label="Message preview"
            role="region"
          >
            <LocalMarkdown user text={draft.text} />
          </div>
        )}
        <textarea
          ref={editor}
          hidden={preview}
          rows={2}
          readOnly={busy && !!draft.files.length}
          aria-label="Message"
          placeholder="Write a message..."
          value={draft.text}
          onChange={(e) => edit(e.target.value, draft.files)}
          onKeyDown={(e) => {
            if (
              e.key === "Enter" &&
              !e.nativeEvent.isComposing &&
              (e.metaKey || e.ctrlKey)
            ) {
              e.preventDefault();
              send();
            }
          }}
        />
        <div className="local-compose-actions">
          <AttachButton add={add} disabled={busy} />
          {busy && draft.files.length > 0 && (
            <small role="status">
              {progress ? "Sending " + progress + "%" : "Sending..."}
            </small>
          )}
          {draft.text.trim() && (
            <button
              type="button"
              className="ghost"
              aria-label={preview ? "Edit message" : "Preview Markdown"}
              title={preview ? "Edit message" : "Preview Markdown"}
              onClick={() => {
                if (preview)
                  requestAnimationFrame(() => editor.current?.focus());
                setPreview(!preview);
              }}
            >
              {preview ? <Pencil size={16} /> : <MarkdownIcon />}
            </button>
          )}
          {working ? (
            <button
              type="button"
              key="stop"
              className="secondary-btn"
              title="Interrupt"
              disabled={busy}
              onClick={() => void run("interrupt")}
            >
              <Square size={15} />
            </button>
          ) : (
            <button
              type="submit"
              key="send"
              className="primary-btn"
              title="Send"
              disabled={busy || !state || !!offline || !hasContent}
            >
              <ArrowUp size={18} />
            </button>
          )}
        </div>
      </form>
    </section>
  );
}
