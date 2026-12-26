import { bridge } from "../api";
import { roamgateSessionStorage } from "../browserStorage";
import { localChatDraftKey } from "../terminalComposer";
import { encodeAttachments } from "./LocalAttachments";
import { active, call, reason, type State, type Chat } from "./localChatFeed";

export type Draft = { id: string; text: string; files: File[] };
export type PendingMessage = Draft & {
  names: string[];
  phase: "queued" | "sending" | "sent" | "failed";
  error?: string;
  progress?: number;
};

const boxes = new Map<string, LocalOutbox>();
export const queueLimit = 8;

export function outboxFor(chat: string) {
  const key = localChatDraftKey(chat);
  let box = boxes.get(key);
  if (!box) {
    box = new LocalOutbox(chat, key);
    boxes.set(key, box);
  }
  return box;
}
export function clearOutbox(key: string) {
  boxes.get(key)?.clear();
  boxes.delete(key);
}

// A background chat has no stream. Use the catalog's idle transition to
// check its transcript before dispatching the next explicitly queued turn.
export function resumeBackgroundChats(chats: Chat[]) {
  for (const chat of chats) {
    const box = boxes.get(localChatDraftKey(chat.id));
    if (box && !active(chat.status)) void box.background();
  }
}

function restore(key: string): PendingMessage[] {
  try {
    const data = JSON.parse(roamgateSessionStorage.getItem(key) || "[]");
    if (!Array.isArray(data)) return [];
    return data.slice(0, queueLimit).flatMap((item) => {
      if (
        typeof item?.id !== "string" ||
        typeof item.text !== "string" ||
        !Array.isArray(item.names) ||
        !item.names.every((name: unknown) => typeof name === "string")
      )
        return [];
      // A reload may also be a duplicated browser tab. Never auto-submit a
      // recovered item or silently send its text without the original files.
      return [
        {
          id: item.id,
          text: item.text,
          names: item.names,
          files: [],
          phase: "failed" as const,
          error: item.names.length
            ? "Reattach files before sending."
            : "Delivery unconfirmed.",
        },
      ];
    });
  } catch {
    return [];
  }
}

export class LocalOutbox {
  private items: PendingMessage[];
  private key: string;
  private listeners = new Set<() => void>();
  private checking = false;
  constructor(
    private chat: string,
    private draftKey: string,
  ) {
    this.key = draftKey + ":outbox";
    this.items = restore(this.key);
  }
  snapshot = () => this.items;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };
  private replace(next: PendingMessage[], persist = true) {
    this.items = next;
    if (persist && this.draftKey === localChatDraftKey(this.chat)) {
      try {
        if (next.length)
          roamgateSessionStorage.setItem(
            this.key,
            JSON.stringify(
              next.map(({ id, text, names }) => ({ id, text, names })),
            ),
          );
        else roamgateSessionStorage.removeItem(this.key, true);
      } catch {
        /* Keep the queue in memory if tab storage is unavailable. */
      }
    }
    for (const notify of this.listeners) notify();
  }
  private update(id: string, change: Partial<PendingMessage>) {
    if (this.items[0]?.id !== id) return;
    this.replace(
      [{ ...this.items[0], ...change }, ...this.items.slice(1)],
      false,
    );
  }
  clear() {
    this.replace([]);
  }
  enqueue(draft: Draft) {
    if (
      this.items.length >= queueLimit ||
      this.items.some((m) => m.id === draft.id)
    )
      return false;
    this.replace([
      ...this.items,
      { ...draft, names: draft.files.map((f) => f.name), phase: "queued" },
    ]);
    return true;
  }
  remove(id: string) {
    this.replace(this.items.filter((m) => m.id !== id));
  }
  retry(item: PendingMessage) {
    if (item.phase === "failed" && item.files.length === item.names.length)
      this.update(item.id, {
        phase: "queued",
        error: undefined,
        progress: undefined,
      });
  }
  async background() {
    const head = this.items[0];
    if (
      this.listeners.size ||
      this.checking ||
      !head ||
      head.phase === "sending" ||
      head.phase === "failed"
    )
      return;
    this.checking = true;
    try {
      const state = await call<State>("state", { id: this.chat });
      if (!this.listeners.size && head === this.items[0])
        this.advance(state, () => {});
    } catch {
      // The next catalog refresh or opening the chat will retry the read.
    } finally {
      this.checking = false;
    }
  }
  advance(state: State, sync: () => void) {
    if (
      !this.items.length ||
      this.draftKey !== localChatDraftKey(this.chat) ||
      state.id !== this.chat
    )
      return;
    const unsent = this.items.filter(
      (item) =>
        !state.messages.some((m) => m.role === "user" && m.id === item.id),
    );
    if (unsent.length !== this.items.length) this.replace(unsent);
    const head = this.items[0];
    if (
      !head ||
      head.phase !== "queued" ||
      active(state.status) ||
      bridge.status !== "connected"
    )
      return;
    this.update(head.id, { phase: "sending" });
    void this.send(head, sync);
  }
  private async send(item: PendingMessage, sync: () => void) {
    const { files, text, id } = item;
    try {
      const attachment = files.length
        ? await encodeAttachments(files, this.chat, id, (progress) =>
            this.update(id, { progress }),
          )
        : undefined;
      if (
        this.items[0]?.id !== id ||
        this.draftKey !== localChatDraftKey(this.chat)
      )
        return;
      await call("send", {
        id: this.chat,
        message_id: id,
        text,
        ...attachment,
      });
      this.update(id, { phase: "sent" });
    } catch (err) {
      // An accepted turn may have lost just its receipt. The next snapshot
      // reconciles by the original id, including attachment-only prompts.
      this.update(id, {
        phase: "failed",
        error:
          bridge.status === "connected" ? reason(err) : "Delivery unconfirmed.",
      });
    } finally {
      sync();
    }
  }
}
