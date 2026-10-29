import { useRenderTrace } from "../renderTrace";
import {
  memo,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import {
  Check,
  ChevronRight,
  Copy,
  ExternalLink,
  RotateCw,
  Pencil,
  RotateCcw,
  Square,
  Volume2,
  Mic,
  Wrench,
  X,
} from "lucide-react";
import { useChatSpeech } from "../useChatSpeech";
import { copyTextWithFeedback } from "../copyText";
import { heardAs, parseVoiceMessage } from "../voiceChat";
import { REWIND_MODES, type RewindMode } from "../claudeRewind";
import { type AgentTask, taskStatusLabel } from "../agentTasks";
import { formatUiDateTime } from "../uiLocale";
import { HISTORY_PREVIEW_CHARS } from "./AgentHistoryCard";
import type { OutboxMessage } from "./chatOutbox";
import {
  historyEntryLabel,
  isToolContentPending,
  type HistoryEntry,
} from "./agentHistory";
import {
  pairToolSteps,
  previewToolArgumentFields,
  takeQueuedToolLoads,
  toolPayloadKey,
  summarizeToolSteps,
  toolArgumentFields,
  toolArgumentHeadline,
  type HistoryChatItem,
  type ToolStep,
} from "./agentHistoryView";
import { formatBytes } from "./agentSession";
import { MarkdownPreview } from "./markdown";
import { reviewDelivery, useChatParts } from "./ChatThreads";
import { NoteBody } from "./ReviewNoteBody";
import { looksLikeMarkdown } from "../userMarkdown";
import {
  attachedImagePieces,
  type MessagePiece,
  messageImagePieces,
} from "../chatImages";
import { ImageLightbox } from "./ImageLightbox";
import "./AgentHistoryChat.css";

// Treat the list as pinned while the reader is within this distance of the
// newest message, so polling refreshes keep following live output.
const FOLLOW_THRESHOLD_PX = 48;

const EMPTY_LOADING: ReadonlySet<string> = new Set();
const noop = () => {};
const NO_OUTBOX: readonly OutboxMessage[] = [];

// A history refresh hands over new entry objects even for messages that did
// not change: a bubble re-renders only when what it shows changed.
type BubbleProps = {
  entry: HistoryEntry;
  sequence: number;
  highlighted: boolean;
  speech: ReturnType<typeof useChatSpeech>;
  onOpen: (entry: HistoryEntry) => void;
  onRemoveQueued?: (entry: HistoryEntry) => void;
  onEditQueued?: (entry: HistoryEntry) => void;
  onRewind?: (entry: HistoryEntry, mode: RewindMode) => void;
  imageUrl?: (path: string) => string;
  /** The images the message carried, loaded. */
  images?: readonly string[];
};
function sameBubble(a: BubbleProps, b: BubbleProps): boolean {
  const x = a.entry;
  const y = b.entry;
  return (
    a.sequence === b.sequence &&
    a.highlighted === b.highlighted &&
    a.speech === b.speech &&
    a.onOpen === b.onOpen &&
    a.onRemoveQueued === b.onRemoveQueued &&
    a.onEditQueued === b.onEditQueued &&
    a.onRewind === b.onRewind &&
    a.imageUrl === b.imageUrl &&
    a.images === b.images &&
    (x === y ||
      (x.id === y.id &&
        x.text === y.text &&
        x.role === y.role &&
        x.kind === y.kind &&
        x.sent_at === y.sent_at &&
        x.queued === y.queued &&
        x.compact_summary === y.compact_summary &&
        x.text_bytes === y.text_bytes &&
        x.text_hash === y.text_hash &&
        x.artifact?.url === y.artifact?.url))
  );
}

const ChatBubble = memo(function ChatBubble({
  entry,
  sequence,
  highlighted,
  speech,
  onOpen,
  onRemoveQueued,
  onEditQueued,
  onRewind,
  imageUrl,
  images,
}: BubbleProps) {
  useRenderTrace("ChatBubble");
  // In a chat with threads, Claude's messages are in parts one comments on.
  const parts = useChatParts(entry);
  const [showHeard, setShowHeard] = useState(false);
  const [rewinding, setRewinding] = useState(false);
  // A compaction summary is long and written by Claude Code, not the user:
  // one line, with the summary a tap away.
  if (entry.compact_summary)
    return (
      <div className="agent-history-chat-compacted" data-sequence={sequence}>
        <span>Conversation compacted</span>
        <button type="button" onClick={() => onOpen(entry)}>
          Show the summary
        </button>
      </div>
    );
  // Review comments Roamgate handed to the agent: one line, the threads
  // being where they are read.
  const delivery =
    entry.role === "user" && entry.kind === "message"
      ? reviewDelivery(entry.text)
      : null;
  if (delivery)
    return (
      <div className="agent-history-chat-compacted" data-sequence={sequence}>
        <span>
          {delivery.count
            ? `${delivery.count} review comment${delivery.count === 1 ? "" : "s"} sent to the agent`
            : "Review sent to the agent"}
          {` (${delivery.title})`}
        </span>
        <button type="button" onClick={() => onOpen(entry)}>
          Show it
        </button>
      </div>
    );
  // A message said by voice shows that as a label, not as its text.
  const spoken = entry.role === "user" ? parseVoiceMessage(entry.text) : null;
  const shownText = spoken?.voice ? spoken.text : entry.text;
  // A cleaned voice message keeps, in this browser, the words as heard.
  const raw = spoken?.voice ? heardAs(spoken.text) : null;
  const preview = shownText.slice(0, HISTORY_PREVIEW_CHARS);
  const truncated = preview.length < shownText.length;
  const label = historyEntryLabel(entry);
  const tone = entry.kind === "error" ? "is-error" : `is-${entry.role}`;
  const playback = speech.state?.messageId === entry.id ? speech.state : null;
  const speaking = playback?.status === "speaking";
  const status =
    playback?.status === "failed"
      ? playback.error
      : playback?.status === "completed"
        ? "Speech completed"
        : playback?.status === "stopped"
          ? "Speech stopped"
          : speaking
            ? "Speaking"
            : "";
  return (
    <article
      className={`agent-history-chat-message ${tone} ${highlighted ? "is-minimap-target" : ""}${entry.queued ? " is-queued" : ""}`}
      data-sequence={sequence}
      data-entry-id={entry.id}
    >
      <div className="agent-history-chat-bubble">
        {spoken?.voice ? (
          <span
            className="agent-history-chat-voice"
            title={
              spoken.interruptedAt
                ? `Said by voice, interrupting the reading at: ${spoken.interruptedAt}`
                : "Said by voice"
            }
          >
            <Mic size={11} aria-hidden="true" />
            {spoken.interruptedAt
              ? `Interrupted at "${spoken.interruptedAt}"`
              : "Voice"}
            {raw ? (
              <button
                type="button"
                className="agent-history-chat-heard-toggle"
                aria-expanded={showHeard}
                onClick={() => setShowHeard((shown) => !shown)}
              >
                {showHeard
                  ? "Hide what was heard"
                  : "Cleaned: show what was heard"}
              </button>
            ) : null}
          </span>
        ) : null}
        {raw && showHeard ? (
          <p className="agent-history-chat-heard">{raw}</p>
        ) : null}
        {entry.role === "user" ? (
          imageUrl || images?.length ? (
            <UserText text={preview} imageUrl={imageUrl} images={images} />
          ) : (
            <UserMessageText text={preview} />
          )
        ) : parts && entry.kind === "message" ? (
          <div className="agent-history-chat-markdown chat-review">
            <NoteBody text={preview} parts={parts} />
          </div>
        ) : (
          <MarkdownPreview
            text={preview}
            className="agent-history-chat-markdown"
            breaks
          />
        )}
        {truncated ? (
          <button
            type="button"
            className="agent-history-chat-more"
            onClick={() => onOpen(entry)}
          >
            View full message
          </button>
        ) : null}
      </div>
      <div className="agent-history-chat-meta">
        {entry.queued ? (
          <span
            className="agent-history-chat-queued"
            title="Waiting in the agent's queue: it reads it when it can"
          >
            Queued
          </span>
        ) : null}
        {entry.queued && onEditQueued ? (
          <button
            type="button"
            className="agent-history-copy agent-history-chat-edit-queued"
            onClick={() => onEditQueued(entry)}
            aria-label="Edit this queued message"
            title="Take it back into the box to edit (Up in the empty box takes them all)"
          >
            <Pencil size={14} aria-hidden="true" />
          </button>
        ) : null}
        {entry.queued && onRemoveQueued ? (
          <button
            type="button"
            className="agent-history-copy agent-history-chat-unqueue"
            onClick={() => onRemoveQueued(entry)}
            aria-label="Take this message out of the queue"
            title="Take it out of the queue: the agent never gets it"
          >
            <X size={14} aria-hidden="true" />
          </button>
        ) : null}
        <time dateTime={entry.sent_at} title={entry.sent_at}>
          {formatUiDateTime(entry.sent_at)}
        </time>
        <button
          type="button"
          className="agent-history-copy"
          onClick={() => void copyTextWithFeedback(entry.text)}
          aria-label={`Copy ${label.toLowerCase()} message`}
          title="Copy"
        >
          <Copy size={12} />
        </button>
        {onRewind &&
        entry.role === "user" &&
        entry.kind === "message" &&
        !entry.queued ? (
          <button
            type="button"
            className="agent-history-copy agent-history-chat-rewind"
            aria-expanded={rewinding}
            onClick={() => setRewinding((open) => !open)}
            aria-label="Rewind to before this message"
            title="Rewind to before this message, as /rewind does"
          >
            <RotateCcw size={12} />
          </button>
        ) : null}
        {entry.role === "assistant" ? (
          <button
            type="button"
            className={`agent-history-copy agent-history-speak${speaking ? " is-speaking" : ""}`}
            disabled={!speech.supported || !entry.text.trim()}
            aria-label={
              speaking ? "Stop speaking message" : "Speak assistant message"
            }
            aria-pressed={speaking}
            title={
              !speech.supported
                ? "Speech is not supported by this browser"
                : speaking
                  ? "Stop"
                  : "Speak"
            }
            onClick={() => speech.toggle(entry.id, entry.text)}
          >
            {speaking ? <Square size={12} /> : <Volume2 size={12} />}
          </button>
        ) : null}
        {status ? (
          <span className="agent-history-speech-status" role="status">
            {status}
          </span>
        ) : null}
      </div>
      {rewinding && onRewind ? (
        <div
          className="agent-history-chat-rewind-menu"
          role="group"
          aria-label="Rewind to before this message"
          onKeyDown={(event) => {
            if (event.key === "Escape") setRewinding(false);
          }}
        >
          <span>Rewind to before this message:</span>
          {REWIND_MODES.map(({ mode, label }) => (
            <button
              key={mode}
              type="button"
              onClick={() => {
                setRewinding(false);
                onRewind(entry, mode);
              }}
            >
              {label}
            </button>
          ))}
          <button type="button" onClick={() => setRewinding(false)}>
            Cancel
          </button>
        </div>
      ) : null}
    </article>
  );
}, sameBubble);

type MessageImage = Extract<MessagePiece, { image: string }>;

/** A message of the user's, with the images it sent shown, not their paths. */
export function UserText({
  text,
  imageUrl,
  images,
}: {
  text: string;
  imageUrl?: (path: string) => string;
  images?: readonly string[];
}) {
  const [shown, setShown] = useState<MessageImage | null>(null);
  const pieces = (
    images?.length
      ? attachedImagePieces(text, images)
      : messageImagePieces(text)
  ).flatMap((piece): MessagePiece[] =>
    // A path with nowhere to load it from stays text.
    "image" in piece && !piece.url && !imageUrl
      ? [{ text: piece.image }]
      : [piece],
  );
  if (!pieces.some((piece) => "image" in piece))
    return <UserMessageText text={text} />;
  const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? path;
  const urlOf = (piece: MessageImage) => piece.url ?? imageUrl!(piece.image);
  return (
    <>
      {pieces.map((piece, index) =>
        "image" in piece ? (
          <a
            // biome-ignore lint/suspicious/noArrayIndexKey: pieces do not move
            key={index}
            className="agent-history-chat-image"
            href={urlOf(piece)}
            target="_blank"
            rel="noreferrer"
            title={piece.image}
            // A click leaves the focus where it was (the message box), for
            // the image to give it back there: in the list, it would stop
            // the chat following new messages.
            onMouseDown={(event) => {
              if (event.button === 0) event.preventDefault();
            }}
            onClick={(event) => {
              // Cmd / Ctrl / Shift / middle click still open a tab.
              if (
                event.button !== 0 ||
                event.metaKey ||
                event.ctrlKey ||
                event.shiftKey ||
                event.altKey
              )
                return;
              event.preventDefault();
              setShown(piece);
            }}
          >
            <img src={urlOf(piece)} alt={nameOf(piece.image)} loading="lazy" />
          </a>
        ) : (
          // biome-ignore lint/suspicious/noArrayIndexKey: pieces do not move
          <UserMessageText key={index} text={piece.text} />
        ),
      )}
      {shown ? (
        <ImageLightbox
          src={urlOf(shown)}
          name={nameOf(shown.image)}
          onClose={() => setShown(null)}
        />
      ) : null}
    </>
  );
}

// A message sent from the chat that the transcript does not show yet: on its
// way (dashed and dimmed, like a queued one) until its entry replaces it, or
// not delivered, with the ways out.
/**
 * What the user typed: as typed, unless written in Markdown (a code fence,
 * inline code, a list, a link), which renders as the agent's replies do,
 * sanitised the same way.
 */
export function UserMessageText({ text }: { text: string }) {
  const forge = useForgeSlotsContext();
  if (!looksLikeMarkdown(text)) return <p>{forge?.renderText(text) ?? text}</p>;
  return (
    <MarkdownPreview
      text={text}
      className="agent-history-chat-markdown is-user-markdown"
      breaks
    />
  );
}

function OutboxBubble({
  message,
  onRetry,
  onDiscard,
}: {
  message: OutboxMessage;
  onRetry?: (message: OutboxMessage) => void;
  onDiscard?: (message: OutboxMessage) => void;
}) {
  const failed = message.state === "failed";
  return (
    <article
      className={`agent-history-chat-message is-user is-outbox is-${message.state}`}
      data-outbox-id={message.id}
    >
      <div className="agent-history-chat-bubble">
        <UserMessageText text={message.text.slice(0, HISTORY_PREVIEW_CHARS)} />
      </div>
      <div className="agent-history-chat-meta">
        {failed ? (
          <>
            <span
              className="agent-history-chat-undelivered"
              title={message.reason}
            >
              Not delivered
            </span>
            {onRetry ? (
              <button
                type="button"
                className="agent-history-copy"
                onClick={() => onRetry(message)}
                aria-label="Send this message again"
                title="Send again"
              >
                <RotateCw size={12} />
              </button>
            ) : null}
            {onDiscard ? (
              <button
                type="button"
                className="agent-history-copy"
                onClick={() => onDiscard(message)}
                aria-label="Discard this message"
                title="Discard"
              >
                <X size={12} />
              </button>
            ) : null}
          </>
        ) : (
          <span
            className="agent-history-chat-sending"
            role="status"
            title={
              message.state === "sending"
                ? "Sending it to the agent"
                : "Sent: waiting for the agent's session to show it"
            }
          >
            <span
              className="agent-history-chat-sending-mark"
              aria-hidden="true"
            />
            {message.state === "sending" ? "Sending…" : "On its way"}
          </span>
        )}
        <button
          type="button"
          className="agent-history-copy"
          onClick={() => void copyTextWithFeedback(message.text)}
          aria-label="Copy the message"
          title="Copy"
        >
          <Copy size={12} />
        </button>
      </div>
    </article>
  );
}

// Opening a block fetches small arguments so each row can show a headline;
// larger payloads (e.g. whole-file writes) wait until their step is opened.
const AUTO_LOAD_ARGUMENT_BYTES = 16 * 1024;
// Background headline fetches run through a queue with this many requests in
// flight, so opening a long block does not fire one request per call at once.
const BACKGROUND_LOADS_IN_FLIGHT = 3;

type ToolContentLoader = {
  loading: ReadonlySet<string>;
  // Fetch now (the reader asked for this payload).
  load: (entry: HistoryEntry) => void;
  // Fetch when a background slot frees up.
  enqueue: (entry: HistoryEntry) => void;
};

function ToolContentLoad({
  entry,
  label,
  loader,
}: {
  entry: HistoryEntry;
  label: string;
  loader: ToolContentLoader;
}) {
  const loading = loader.loading.has(entry.id);
  return (
    <button
      type="button"
      className="agent-history-tool-load"
      disabled={loading}
      onClick={() => loader.load(entry)}
    >
      {loading
        ? "Loading…"
        : `Load ${label} (${formatBytes(entry.text_bytes)})`}
    </button>
  );
}

function ToolArguments({
  call,
  onOpen,
}: {
  call: HistoryEntry;
  onOpen: (entry: HistoryEntry) => void;
}) {
  const allFields = toolArgumentFields(call.text);
  if (allFields.length === 0) {
    return <p className="agent-history-chat-step-empty">No arguments</p>;
  }
  const { fields, truncated } = previewToolArgumentFields(
    allFields,
    HISTORY_PREVIEW_CHARS,
  );
  return (
    <>
      <dl className="agent-history-chat-args">
        {fields.map((field, index) => (
          <div
            key={field.key || index}
            className={field.code ? "is-code" : undefined}
          >
            {field.key ? <dt>{field.key}</dt> : null}
            <dd>{field.code ? <pre>{field.value}</pre> : field.value}</dd>
          </div>
        ))}
      </dl>
      {truncated ? (
        <button
          type="button"
          className="agent-history-chat-more"
          onClick={() => onOpen(call)}
        >
          View full arguments
        </button>
      ) : null}
    </>
  );
}

function ToolStepDetail({
  step,
  loader,
  onOpen,
}: {
  step: ToolStep;
  loader: ToolContentLoader;
  onOpen: (entry: HistoryEntry) => void;
}) {
  const { call, result } = step;
  const output = result?.text.slice(0, HISTORY_PREVIEW_CHARS) ?? "";
  return (
    <div className="agent-history-chat-step-detail">
      {call ? (
        <section>
          <h4>Arguments</h4>
          {isToolContentPending(call) ? (
            <ToolContentLoad entry={call} label="arguments" loader={loader} />
          ) : (
            <ToolArguments call={call} onOpen={onOpen} />
          )}
        </section>
      ) : null}
      <section>
        <h4>{result?.is_error ? "Error" : "Output"}</h4>
        {!result ? (
          <p className="agent-history-chat-step-empty">
            No output recorded yet
          </p>
        ) : isToolContentPending(result) ? (
          <ToolContentLoad entry={result} label="output" loader={loader} />
        ) : output ? (
          <>
            <pre className="agent-history-chat-step-output">{output}</pre>
            {output.length < result.text.length ? (
              <button
                type="button"
                className="agent-history-chat-more"
                onClick={() => onOpen(result)}
              >
                View full output
              </button>
            ) : null}
          </>
        ) : (
          <p className="agent-history-chat-step-empty">Empty output</p>
        )}
      </section>
    </div>
  );
}

function ToolStepRow({
  step,
  expanded,
  loader,
  onToggle,
  onOpen,
}: {
  step: ToolStep;
  expanded: boolean;
  loader: ToolContentLoader;
  onToggle: () => void;
  onOpen: (entry: HistoryEntry) => void;
}) {
  const { call, result } = step;
  const status = !result ? "pending" : result.is_error ? "error" : "done";
  const headline =
    call && !isToolContentPending(call)
      ? toolArgumentHeadline(call.text)
      : call && loader.loading.has(call.id)
        ? "Loading…"
        : "";
  const sentAt = (call ?? result)?.sent_at;
  return (
    <li
      className={`agent-history-chat-step is-${status} ${expanded ? "is-expanded" : ""}`}
    >
      <button
        type="button"
        className="agent-history-chat-step-row"
        aria-expanded={expanded}
        title={sentAt ? formatUiDateTime(sentAt) : undefined}
        onClick={onToggle}
      >
        {status === "done" ? (
          <Check size={12} aria-label="Succeeded" />
        ) : status === "error" ? (
          <X size={12} aria-label="Failed" />
        ) : (
          <Wrench size={12} aria-label="No output yet" />
        )}
        <span className="agent-history-chat-step-name">{step.name}</span>
        <span className="agent-history-chat-step-headline">{headline}</span>
      </button>
      {expanded ? (
        <ToolStepDetail step={step} loader={loader} onOpen={onOpen} />
      ) : null}
    </li>
  );
}

// Collapsed by default; the block keeps its open state across polling
// refreshes because its key follows the first entry's id.
function ToolBlock({
  entries,
  loader,
  onToggle,
  onOpen,
  tasks,
  onOpenTask,
}: {
  entries: HistoryEntry[];
  loader: ToolContentLoader;
  // Called before the reader opens or closes part of the block.
  onToggle: () => void;
  onOpen: (entry: HistoryEntry) => void;
  tasks?: ReadonlyMap<string, AgentTask>;
  onOpenTask?: (id: string) => void;
}) {
  // The pages these calls published, the latest version of each.
  const artifacts = [
    ...new Map(
      entries.flatMap((entry) =>
        entry.artifact ? [[entry.artifact.url, entry.artifact] as const] : [],
      ),
    ).values(),
  ];
  // The background commands and subagents these calls started.
  const started = tasks
    ? entries.flatMap((entry) => {
        const task =
          entry.kind === "tool_call" && entry.source_call_id
            ? tasks.get(entry.source_call_id)
            : undefined;
        return task ? [task] : [];
      })
    : [];
  const [open, setOpen] = useState(false);
  const [expandedStep, setExpandedStep] = useState<string | null>(null);
  const listId = useId();
  const steps = useMemo(() => pairToolSteps(entries), [entries]);
  // Each payload version is queued and fetched directly at most once per
  // block, so a failed fetch does not loop on every polling refresh; the Load
  // buttons still retry. A payload rewritten under the same id is a new
  // version and loads again. Opening a step fetches directly even if its
  // arguments are still waiting in the background queue.
  const queuedRef = useRef(new Set<string>());
  const fetchedRef = useRef(new Set<string>());
  const { load, enqueue } = loader;
  useEffect(() => {
    if (!open) return;
    for (const { call } of steps) {
      if (
        !call ||
        !isToolContentPending(call) ||
        (call.text_bytes ?? 0) > AUTO_LOAD_ARGUMENT_BYTES ||
        queuedRef.current.has(toolPayloadKey(call)) ||
        fetchedRef.current.has(toolPayloadKey(call))
      )
        continue;
      queuedRef.current.add(toolPayloadKey(call));
      enqueue(call);
    }
  }, [enqueue, open, steps]);
  useEffect(() => {
    const step = steps.find((item) => item.id === expandedStep);
    if (!step) return;
    for (const entry of [step.call, step.result]) {
      if (
        !entry ||
        !isToolContentPending(entry) ||
        fetchedRef.current.has(toolPayloadKey(entry))
      )
        continue;
      fetchedRef.current.add(toolPayloadKey(entry));
      load(entry);
    }
  }, [expandedStep, load, steps]);
  const summary = summarizeToolSteps(steps);
  const callsLabel = `${summary.calls} tool ${summary.calls === 1 ? "call" : "calls"}`;
  const toolsLabel = summary.tools
    .map(({ name, count }) => (count > 1 ? `${name} ×${count}` : name))
    .join(", ");
  return (
    <div className={`agent-history-chat-tools ${open ? "is-open" : ""}`}>
      <button
        type="button"
        className="agent-history-chat-tools-toggle"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        title={open ? "Collapse tool calls" : "Expand tool calls"}
        onClick={() => {
          onToggle();
          setOpen((current) => !current);
        }}
      >
        <ChevronRight
          size={12}
          className="agent-history-chat-tools-chevron"
          aria-hidden="true"
        />
        <Wrench size={12} aria-hidden="true" />
        <span className="agent-history-chat-tools-label">
          <strong>{callsLabel}</strong>
          <span className="agent-history-chat-tools-names">{toolsLabel}</span>
          {summary.errors > 0 ? (
            <span className="agent-history-chat-tools-errors">
              {summary.errors} {summary.errors === 1 ? "error" : "errors"}
            </span>
          ) : null}
        </span>
      </button>
      {artifacts.length ? (
        <div className="agent-history-chat-artifacts">
          {artifacts.map((artifact) => (
            <a
              key={artifact.url}
              className="agent-history-chat-artifact"
              href={artifact.url}
              target="_blank"
              rel="noopener noreferrer"
              title={artifact.url}
            >
              <ExternalLink size={12} aria-hidden="true" />
              <span>{artifact.title}</span>
              <span className="agent-history-chat-artifact-version">
                {artifact.version ? `v${artifact.version}` : "New"}
              </span>
            </a>
          ))}
        </div>
      ) : null}
      {started.length ? (
        <div className="agent-history-chat-tasks">
          {started.map((task) => (
            <button
              key={task.id}
              type="button"
              className="agent-history-chat-task"
              onClick={() => onOpenTask?.(task.id)}
            >
              <span>{task.title}</span>
              <span className={`agent-task-status is-${task.status}`}>
                {taskStatusLabel(task)}
              </span>
            </button>
          ))}
        </div>
      ) : null}
      {open ? (
        <ul id={listId} className="agent-history-chat-tools-list">
          {steps.map((step) => (
            <ToolStepRow
              key={step.id}
              step={step}
              expanded={expandedStep === step.id}
              loader={loader}
              onToggle={() => {
                onToggle();
                setExpandedStep((current) =>
                  current === step.id ? null : step.id,
                );
              }}
              onOpen={onOpen}
            />
          ))}
        </ul>
      ) : null}
    </div>
  );
}

// The drawer owns the scroll and content refs so its minimap can track and
// jump to bubbles through their data-sequence, as it does for timeline cards.
// Memoized: the pane around it re-renders on every pane update (status,
// activity), several times a second while the agent works, and a long
// conversation is too costly to render each time; its props only change
// with the history.
export const AgentHistoryChat = memo(function AgentHistoryChat({
  items,
  listRef,
  contentRef,
  highlightedSequence = null,
  followKey,
  toolLoading = EMPTY_LOADING,
  onLoadTool = noop,
  speechActive = true,
  speechScopeKey = "",
  onOpen,
  outbox = NO_OUTBOX,
  onRetrySend,
  onDiscardSend,
  attachedImages,
  tasks,
  onOpenTask,
  onRemoveQueued,
  onEditQueued,
  onRewind,
  imageUrl,
}: {
  items: HistoryChatItem[];
  listRef: RefObject<HTMLDivElement | null>;
  contentRef: RefObject<HTMLDivElement | null>;
  highlightedSequence?: number | null;
  // Changing this (e.g. a new search) jumps back to the newest message.
  followKey?: string;
  // Tool entries whose redacted payload is being fetched.
  toolLoading?: ReadonlySet<string>;
  onLoadTool?: (entry: HistoryEntry) => void;
  speechActive?: boolean;
  speechScopeKey?: string;
  onOpen: (entry: HistoryEntry) => void;
  /** Messages sent that the transcript does not show yet, oldest first. */
  outbox?: readonly OutboxMessage[];
  onRetrySend?: (message: OutboxMessage) => void;
  onDiscardSend?: (message: OutboxMessage) => void;
  /** The images messages carried, loaded, by entry id. */
  attachedImages?: ReadonlyMap<string, readonly string[]>;
  /** The session's background tasks, by the tool call that started each. */
  tasks?: ReadonlyMap<string, AgentTask>;
  onOpenTask?: (id: string) => void;
  /** Takes a queued message back before the agent reads it. */
  onRemoveQueued?: (entry: HistoryEntry) => void;
  /** Takes a queued message back into the box to edit. */
  onEditQueued?: (entry: HistoryEntry) => void;
  /** Rewinds the session to before a message of the user's. */
  onRewind?: (entry: HistoryEntry, mode: RewindMode) => void;
  /** Where an image the user uploaded loads from; none shows the path. */
  imageUrl?: (path: string) => string;
}) {
  const speech = useChatSpeech(speechActive, speechScopeKey);
  useRenderTrace("AgentHistoryChat");
  const followRef = useRef(true);
  const queueRef = useRef<HistoryEntry[]>([]);
  const [queueVersion, setQueueVersion] = useState(0);
  const enqueue = useCallback((entry: HistoryEntry) => {
    queueRef.current.push(entry);
    setQueueVersion((version) => version + 1);
  }, []);
  // Payload versions already fetched by any path; the queue skips them.
  const startedRef = useRef(new Set<string>());
  const load = useCallback(
    (entry: HistoryEntry) => {
      startedRef.current.add(toolPayloadKey(entry));
      onLoadTool(entry);
    },
    [onLoadTool],
  );
  // Start queued fetches whenever a slot frees up: the loading set shrinks as
  // the drawer's fetches settle, which re-runs this effect.
  useEffect(() => {
    const { start, rest } = takeQueuedToolLoads(queueRef.current, {
      inFlight: toolLoading.size,
      limit: BACKGROUND_LOADS_IN_FLIGHT,
      started: startedRef.current,
      loadingIds: toolLoading,
    });
    queueRef.current = rest;
    for (const entry of start) load(entry);
  }, [load, queueVersion, toolLoading]);
  const loader = useMemo(
    () => ({ loading: toolLoading, load, enqueue }),
    [toolLoading, load, enqueue],
  );
  // Opening a block or step grows the list under the reader; stop following
  // so that growth (and the payloads it loads) does not scroll it away.
  // Scrolling back to the bottom resumes following.
  const pauseFollow = useCallback(() => {
    followRef.current = false;
  }, []);

  useLayoutEffect(() => {
    followRef.current = true;
  }, [followKey]);

  // Keys in the conversation (j / k, a comment being written): what arrives
  // or grows does not move it under the reader.
  const reading = useCallback(() => {
    const list = listRef.current;
    const active = document.activeElement;
    return !!list && !!active && list.contains(active);
  }, [listRef]);

  useLayoutEffect(() => {
    const list = listRef.current;
    if (list && followRef.current && !reading())
      list.scrollTop = list.scrollHeight;
  }, [items, listRef, reading]);

  // A message just sent is shown where the conversation goes on.
  const lastOutboxId = outbox[outbox.length - 1]?.id;
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list || !lastOutboxId) return;
    followRef.current = true;
    list.scrollTop = list.scrollHeight;
  }, [lastOutboxId, listRef]);

  // Re-pin after layout changes the list did not cause itself: the inspector
  // revealing a hidden view, a resized pane, or lazy markdown (diagrams,
  // images) growing a bubble after its first paint.
  useEffect(() => {
    const list = listRef.current;
    const content = contentRef.current;
    if (!list || !content) return;
    const observer = new ResizeObserver(() => {
      // A list that does not overflow is at its newest message already.
      if (list.scrollHeight <= list.clientHeight) followRef.current = true;
      if (followRef.current && !reading()) list.scrollTop = list.scrollHeight;
    });
    observer.observe(list);
    observer.observe(content);
    return () => observer.disconnect();
  }, [listRef, contentRef, reading]);

  return (
    <div
      ref={listRef}
      className="agent-history-chat"
      onScroll={(event) => {
        const list = event.currentTarget;
        // A hidden list reports zero geometry; keep the last pin state.
        if (list.clientHeight === 0) return;
        followRef.current =
          list.scrollHeight - list.scrollTop - list.clientHeight <
          FOLLOW_THRESHOLD_PX;
      }}
    >
      <div ref={contentRef} className="agent-history-chat-content">
        {items.map((item) =>
          item.type === "message" ? (
            <ChatBubble
              key={item.entry.id}
              entry={item.entry}
              sequence={item.sequence}
              highlighted={highlightedSequence === item.sequence}
              speech={speech}
              onOpen={onOpen}
              onRemoveQueued={onRemoveQueued}
              onEditQueued={onEditQueued}
              onRewind={onRewind}
              imageUrl={imageUrl}
              images={attachedImages?.get(item.entry.id)}
            />
          ) : (
            <ToolBlock
              key={item.id}
              entries={item.entries}
              loader={loader}
              onToggle={pauseFollow}
              onOpen={onOpen}
              tasks={tasks}
              onOpenTask={onOpenTask}
            />
          ),
        )}
        {outbox.map((message) => (
          <OutboxBubble
            key={message.id}
            message={message}
            onRetry={onRetrySend}
            onDiscard={onDiscardSend}
          />
        ))}
      </div>
    </div>
  );
});
