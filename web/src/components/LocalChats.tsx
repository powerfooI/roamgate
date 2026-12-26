import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import {
  ArrowDown,
  ArrowUp,
  ListPlus,
  Pencil,
  Square,
  MessagesSquare,
  FolderOpen,
  ChevronRight,
} from "lucide-react";
import type { WorkspacePathInfo } from "../../../shared/workspacePath";

import { groupTools, LocalTools } from "./LocalTools";
import { LocalSettings } from "./LocalSettings";
import { LocalPending } from "./LocalPending";
import { outboxFor, queueLimit, type Draft } from "./localOutbox";
import { localChatDraftKey } from "../terminalComposer";
import { messageUuid } from "../agentChat";
import { roamgateSessionStorage } from "../browserStorage";
import { AgentPermissionCard } from "./AgentPermissionCard";
import { LocalMarkdown, LocalMessage } from "./LocalMessage";
import { filesFromTerminalDrop, isNativeFileDrag } from "../terminalFileDrop";
import {
  AttachButton,
  DraftAttachments,
  attachmentError,
} from "./LocalAttachments";
import { MarkdownIcon } from "./MarkdownIcon";
import "./LocalChats.css";

import { active, call, reason, useChatFeed, type Chat } from "./localChatFeed";
export {
  call,
  reason,
  statusText,
  type Agent,
  type Chat,
} from "./localChatFeed";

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

const positions = new Map<string, number>();
// File objects survive navigation between chat tabs, but are never written
// to browser storage or sent to the server until the user presses Send.
const pendingFiles = new Map<string, Draft>();
export function forgetLocalFiles(key: string) {
  pendingFiles.delete(key);
  positions.delete(key);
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

function permissionSummary(input: unknown) {
  if (typeof input === "string") return input;
  if (
    input &&
    typeof input === "object" &&
    "command" in input &&
    typeof input.command === "string" &&
    Object.keys(input).length === 1
  ) {
    return input.command;
  }
  return JSON.stringify(input, null, 2);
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
  const { state, ready, error: offline, sync } = useChatFeed(chat.id);
  const box = outboxFor(chat.id);
  const pending = useSyncExternalStore(box.subscribe, box.snapshot);
  const visible = pending.filter(
    (item) =>
      !state?.messages.some((m) => m.role === "user" && m.id === item.id),
  );
  const [preview, setPreview] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const transcript = useRef<HTMLDivElement>(null);
  const messages = useRef<HTMLDivElement>(null);
  const stick = useRef(!positions.has(key));
  const [jump, setJump] = useState(!stick.current);
  const restored = useRef(false);
  const rememberScroll = (el: HTMLDivElement) => {
    if (!restored.current) return;
    stick.current = el.scrollHeight - el.clientHeight - el.scrollTop < 50;
    setJump(!stick.current);
    if (stick.current) positions.delete(key);
    else positions.set(key, el.scrollTop);
  };
  const follow = () => {
    stick.current = true;
    setJump(false);
    positions.delete(key);
    const log = transcript.current!;
    log.scrollTop = log.scrollHeight;
  };
  const edit = useCallback(
    (text: string, files: File[] = []) => {
      const next = { id: messageUuid(), text, files };
      if (files.length) pendingFiles.set(key, next);
      else pendingFiles.delete(key);
      if (!text) setPreview(false);

      setDraft(next);
      try {
        if (text)
          roamgateSessionStorage.setItem(
            key,
            JSON.stringify({
              text,
              id: next.id,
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
    if (!files.length) return;
    const all = [...draft.files, ...files];
    const issue = attachmentError(all);
    setError(issue);
    if (issue) return;
    edit(draft.text, all);
    editor.current?.focus();
  }
  useEffect(() => {
    if (!state || !ready) return;

    box.advance(state, () => {
      sync();
      onChange();
    });
  }, [box, state, ready, pending, sync, onChange]);

  useLayoutEffect(() => {
    if (!state || restored.current) return;
    restored.current = true;
    // Reconcile drafts left behind by pre-outbox clients on the first read.
    if (state.messages.some((m) => m.role === "user" && m.id === draft.id))
      edit("");
    const el = transcript.current!;
    el.scrollTop = positions.get(key) ?? el.scrollHeight;
  }, [state, key, draft.id, edit]);
  useLayoutEffect(() => {
    const el = editor.current;
    if (!el || preview) return;
    const resize = () => {
      el.style.height = "auto";
      el.style.height = el.scrollHeight + "px";
    };
    resize();
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, [draft.text, preview]);
  useLayoutEffect(() => {
    const el = transcript.current!;
    const follow = () => {
      if (stick.current) el.scrollTop = el.scrollHeight;
    };
    // Toolbars, diagrams and images can change height after rendering.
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
      await call(op, { id: chat.id, ...extra });
      onChange();
      sync();
    } catch (err) {
      setError(reason(err));
    } finally {
      setBusy(false);
    }
  };
  const working = active(state?.status ?? "");
  const hasContent = !!draft.text.trim() || draft.files.length > 0;
  const queueing = working || pending.length > 0 || !ready;
  const send = () => {
    if (!hasContent || !state || !box.enqueue(draft)) return;
    setError("");
    edit("");
    follow();
    editor.current?.focus();
  };
  const prompt = state?.prompts[0];
  return (
    <section
      className={"local-conversation" + (dragging ? " is-dragging" : "")}
      onDragOver={(event) => {
        if (!isNativeFileDrag(event.dataTransfer)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "copy";
        setDragging(true);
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
      <div className="local-history">
        <div
          className="local-chat-log"
          ref={transcript}
          onScroll={(e) => rememberScroll(e.currentTarget)}
          onClickCapture={(e) => {
            // Expanding history should keep the clicked row in view. Measure
            // the new distance to the bottom before the resize observer runs.
            if (
              e.target instanceof Element &&
              e.target.closest(".local-tools :is(button,summary)")
            ) {
              const log = e.currentTarget;
              requestAnimationFrame(() => {
                if (log === transcript.current) rememberScroll(log);
              });
            }
          }}
        >
          {!state && !offline && <p role="status">Loading conversation...</p>}
          {state && !state.messages.length && !visible.length ? (
            <div className="local-chat-empty">
              <MessagesSquare size={28} />
              <h2>What would you like to work on?</h2>
              <p>Send a message to {chat.label} in this folder.</p>
            </div>
          ) : null}
          <div ref={messages}>
            {groupTools(state?.messages ?? []).map((m, i) =>
              Array.isArray(m) ? (
                <LocalTools key={"tools-" + i} tools={m} />
              ) : m.role === "assistant" || m.role === "user" ? (
                <LocalMessage
                  key={m.role + (m.id ?? i)}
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
                </div>
              ),
            )}
            {state &&
              visible.map((item, i) => (
                <LocalPending
                  key={item.id}
                  item={item}
                  first={i === 0}
                  ready={ready}
                  canEdit={!draft.text && !draft.files.length}
                  edit={() => {
                    box.remove(item.id);
                    edit(item.text, item.files);
                    if (item.files.length < item.names.length)
                      setError("Reattach files: " + item.names.join(", "));
                    editor.current?.focus();
                  }}
                  remove={() => box.remove(item.id)}
                  retry={() => box.retry(item)}
                />
              ))}
          </div>
        </div>
        {jump && (
          <button
            type="button"
            className="local-jump"
            title="Jump to latest"
            aria-label="Jump to latest"
            onClick={follow}
          >
            <ArrowDown size={18} />
          </button>
        )}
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
            summary: permissionSummary(prompt.input),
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
            disabled={false}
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
          rows={1}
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
          <AttachButton add={add} disabled={false} />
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
          {state?.settings && (
            <LocalSettings
              key={chat.id}
              chat={chat}
              settings={state.settings}
              disabled={
                !ready ||
                working ||
                busy ||
                pending.some((item) => item.phase === "sending")
              }
              sync={sync}
            />
          )}
          <div className="local-submit">
            {pending.length >= queueLimit && (
              <small role="status">Queue full</small>
            )}
            {working && (
              <button
                type="button"
                className="secondary-btn"
                title="Interrupt"
                aria-label="Interrupt"
                disabled={busy || !ready}
                onClick={() => void run("interrupt")}
              >
                <Square size={15} />
              </button>
            )}
            {(!working || hasContent) && (
              <button
                type="submit"
                className="primary-btn"
                title={queueing ? "Queue message" : "Send"}
                aria-label={queueing ? "Queue message" : "Send"}
                disabled={!state || !hasContent || pending.length >= queueLimit}
              >
                {queueing ? <ListPlus size={19} /> : <ArrowUp size={18} />}
              </button>
            )}
          </div>
        </div>
      </form>
    </section>
  );
}
