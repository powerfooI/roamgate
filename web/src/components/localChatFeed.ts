import { useCallback, useEffect, useRef, useState } from "react";
import type { AgentQuestion } from "../../../shared/review";
import { bridge } from "../api";
import { messageUuid } from "../agentChat";
import type { ChatAttachment } from "./LocalAttachments";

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
export type ChatSettings = {
  model: string | null;
  effort: string | null;
  mode: string | null;
};
export type Message = {
  role: "user" | "assistant" | "notice" | "tool";
  text: string;
  id?: string;
  error?: boolean;
  status?: "running" | "done" | "failed" | "interrupted" | "incomplete";
  input?: unknown;
  output?: string;
  input_truncated?: boolean;
  output_truncated?: boolean;
  started_at?: number;
  duration_ms?: number;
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
export type State = Chat & {
  revision: string;
  from: number;
  messages: Message[];
  prompts: Prompt[];
  settings?: ChatSettings;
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
export function active(status: string) {
  return ["working", "starting", "blocked"].includes(status);
}
export function statusText(chat: Chat) {
  if (chat.status === "blocked") return "Needs you";
  if (chat.status === "stopped") return chat.title ? "Stopped" : "Ready";
  return chat.status[0].toUpperCase() + chat.status.slice(1);
}

type Patch = State & { base?: string; append?: string; watch?: string };
type Snapshot = Patch | { unchanged: true; watch?: string };

// WebSocket flow control can coalesce replacements. Never splice text onto
// a different block after a lost frame, reconnect, or subscription change.
export function applyChatPatch(
  prev: State | undefined,
  next: Patch,
): State | undefined {
  if (next.base !== undefined && next.base !== prev?.revision) return;
  const { from, append, messages } = next;
  if (
    !Number.isSafeInteger(from) ||
    from < 0 ||
    from > (prev?.messages.length ?? 0) ||
    !Array.isArray(messages) ||
    !Array.isArray(next.prompts) ||
    typeof next.revision !== "string" ||
    typeof next.status !== "string"
  )
    return;
  const prefix = prev?.messages.slice(0, from) ?? [];
  if (append !== undefined) {
    const last = prefix[prefix.length - 1];
    if (typeof append !== "string" || last?.role !== "assistant") return;
    prefix[from - 1] = { ...last, text: last.text + append };
  }
  return { ...next, messages: prefix.concat(messages) };
}

export function useChatFeed(id: string) {
  const [state, setState] = useState<State>();
  const [error, setError] = useState("");
  const [ready, setReady] = useState(false);
  const refresh = useRef<() => void>(() => {});
  const sync = useCallback(() => refresh.current(), []);
  useEffect(() => {
    let snapshot: State | undefined;
    let watch = "";
    let timer: number;
    let live = true;
    let reading = false;
    let missed = false;
    let streaming = false;
    function later(ms: number) {
      clearTimeout(timer);
      timer = window.setTimeout(read, ms);
    }
    function accept(next: Patch) {
      const value = applyChatPatch(snapshot, next);
      if (!value) return false;
      snapshot = value;
      setState(value);
      return true;
    }
    async function read() {
      if (!live || bridge.status !== "connected") return;
      if (reading) {
        missed = true;
        return;
      }
      reading = true;
      missed = false;
      const token = (watch = messageUuid());
      try {
        // Include the previous turn on recovery in case its final block
        // changed while another device was already starting a new one.
        let since = (snapshot?.messages.length ?? 0) - 1;
        while (since > 0 && snapshot?.messages[since]?.role !== "user") since--;
        const next = await call<Snapshot>("state", {
          id,
          watch: token,
          revision: snapshot?.revision,
          since: Math.max(0, since),
        });
        if (!live || watch !== token) return;
        streaming = next.watch === token;
        if (!("unchanged" in next) && !accept(next)) {
          snapshot = undefined;
          throw new Error("Unable to sync conversation");
        }
        setError("");
        setReady(true);
        later(
          missed
            ? 0
            : streaming
              ? 15000
              : document.hidden
                ? 8000
                : active(snapshot?.status ?? "")
                  ? 500
                  : 2200,
        );
      } catch (err) {
        if (live && watch === token) {
          setReady(false);
          setError(reason(err));
          later(2200);
        }
      } finally {
        if (watch === token) reading = false;
      }
    }
    const stopPush = bridge.onNativeChat((raw) => {
      const next = raw as Patch;
      if (!watch || !next || next.watch !== watch || next.id !== id) return;
      if (reading) {
        missed = true;
        return;
      }
      if (next.revision === snapshot?.revision) return;
      if (!next.base || !accept(next)) {
        setReady(false);
        later(0);
        return;
      }
      setReady(true);
      setError("");
      later(15000);
    });
    const stopStatus = bridge.onStatus((status) => {
      if (status === "connected") void read();
      else {
        watch = "";
        reading = false;
        clearTimeout(timer);
        setReady(false);
        setError("");
      }
    });
    function visible() {
      if (!document.hidden) void read();
    }
    document.addEventListener("visibilitychange", visible);
    refresh.current = () => {
      if (live) later(streaming ? 1000 : 0);
    };

    return () => {
      live = false;
      stopStatus();
      stopPush();
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", visible);
      if (watch && (streaming || reading) && bridge.status === "connected")
        void call("unwatch", { id, watch }).catch(() => {});
    };
  }, [id]);
  return { state, ready, error, sync };
}
