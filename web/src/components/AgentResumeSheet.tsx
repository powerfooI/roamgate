import { useEffect, useMemo, useRef, useState } from "react";
import { X } from "lucide-react";
import type {
  AgentChatResumeResult,
  AgentChatSession,
  AgentChatSessions,
} from "../../../shared/agentChat";
import { formatUiDateTime } from "../uiLocale";
import { formatBytes } from "./agentSession";
import "./AgentModelSheet.css";
import "./AgentResumeSheet.css";

const AGENT_NAMES: Record<string, string> = {
  claude: "Claude",
  agy: "AGY",
  maki: "Maki",
  codex: "Codex",
};

/** What a session row says first: its title, else its first prompt. */
export function resumeSessionLabel(session: AgentChatSession): string {
  return (
    session.title ||
    session.prompt ||
    (session.current ? "This conversation" : session.session_id)
  );
}

/**
 * The rows a filter keeps: every word of it in the title, the first
 * prompt or the session id (its start is enough), in the list's order.
 */
export function resumeSheetRows(
  sessions: readonly AgentChatSession[],
  query: string,
): AgentChatSession[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [...sessions];
  return sessions.filter((session) => {
    const text = [session.title ?? "", session.prompt ?? ""]
      .join(" ")
      .toLowerCase();
    const id = session.session_id.toLowerCase();
    return words.every((word) => text.includes(word) || id.startsWith(word));
  });
}

/**
 * The session `/resume <id or words>` names: the one whose id it is (or
 * starts), else the only one the words match; null when none or several.
 */
export function resumeTarget(
  sessions: readonly AgentChatSession[],
  query: string,
): AgentChatSession | null {
  const typed = query.trim().toLowerCase();
  if (!typed) return null;
  const exact = sessions.find(
    (session) => session.session_id.toLowerCase() === typed,
  );
  if (exact) return exact;
  const rows = resumeSheetRows(sessions, typed);
  return rows.length === 1 ? rows[0]! : null;
}

/**
 * /resume typed in a conversation-mode chat: the sessions the pane's agent
 * kept for its folder, newest first, the one it runs marked. Typing
 * filters them; Up/Down and Enter, or a tap, resume one; Esc closes.
 * `/resume <id or words>` (`initialQuery`) resumes at once the one it
 * names, else opens filtered. A refusal (a turn running) stays in the
 * sheet, which says it.
 */
export function AgentResumeSheet({
  load,
  onResume,
  onClose,
  initialQuery = "",
}: {
  load: () => Promise<AgentChatSessions>;
  onResume: (sessionId: string) => Promise<AgentChatResumeResult>;
  onClose: () => void;
  initialQuery?: string;
}) {
  const [listed, setListed] = useState<AgentChatSessions | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [query, setQuery] = useState(initialQuery);
  const [cursor, setCursor] = useState(0);
  const [resuming, setResuming] = useState<AgentChatSession | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const sheetRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const loadRef = useRef(load);
  loadRef.current = load;
  const latest = useRef({ onResume, onClose });
  latest.current = { onResume, onClose };

  const resume = (session: AgentChatSession | undefined) => {
    if (!session || resuming) return;
    if (session.current) {
      latest.current.onClose();
      return;
    }
    setResuming(session);
    setRefusal(null);
    latest.current.onResume(session.session_id).then(
      (result) => {
        setResuming(null);
        if (result.ok) latest.current.onClose();
        else setRefusal(result.reason);
      },
      (error: unknown) => {
        setResuming(null);
        setRefusal(error instanceof Error ? error.message : String(error));
      },
    );
  };
  const resumeRef = useRef(resume);
  resumeRef.current = resume;
  // The command's words are read once, as the sheet opens.
  const named = useRef(initialQuery);

  useEffect(() => {
    let live = true;
    loadRef
      .current()
      .then((sessions) => {
        if (!live) return;
        setListed(sessions);
        const target = resumeTarget(sessions.sessions, named.current);
        if (target) resumeRef.current(target);
      })
      .catch((error: unknown) => {
        if (live)
          setLoadError(error instanceof Error ? error.message : String(error));
      });
    return () => {
      live = false;
    };
  }, []);
  // A touch screen's keyboard would cover the list: the sheet takes the
  // focus there, the filter a tap away.
  useEffect(() => {
    let touch = false;
    try {
      touch = window.matchMedia("(pointer: coarse)").matches;
    } catch {
      // No media queries: a keyboard is assumed.
    }
    (touch ? sheetRef.current : inputRef.current)?.focus();
  }, []);

  const rows = useMemo(
    () => resumeSheetRows(listed?.sessions ?? [], query),
    [listed, query],
  );
  const at = Math.min(cursor, Math.max(0, rows.length - 1));
  useEffect(() => {
    sheetRef.current
      ?.querySelector(`[data-session-index="${at}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const onKeyDown = (event: React.KeyboardEvent) => {
    const key = event.key;
    if (key === "Escape") onClose();
    else if (key === "ArrowDown") setCursor(Math.min(rows.length - 1, at + 1));
    else if (key === "ArrowUp") setCursor(Math.max(0, at - 1));
    else if (key === "Enter") resume(rows[at]);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div
      className="agent-model-backdrop"
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={sheetRef}
        className="agent-model-sheet agent-resume-sheet"
        role="dialog"
        aria-label="Resume a session"
        tabIndex={-1}
        onKeyDown={onKeyDown}
      >
        <div className="agent-model-head">
          <strong>Resume a session</strong>
          <button
            type="button"
            className="agent-history-icon"
            aria-label="Close"
            onClick={onClose}
          >
            <X size={14} />
          </button>
        </div>
        <input
          ref={inputRef}
          className="agent-model-filter"
          type="text"
          data-dictation="off"
          value={query}
          placeholder="Search the sessions"
          aria-label="Search the sessions"
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          onChange={(event) => {
            setQuery(event.target.value);
            setCursor(0);
          }}
        />
        {refusal ? (
          <p className="agent-model-refusal" role="alert">
            {refusal}
          </p>
        ) : null}
        {resuming ? (
          <p className="agent-model-note" role="status">
            Resuming {resumeSessionLabel(resuming)}...
          </p>
        ) : null}
        {!listed && !loadError ? (
          <p className="agent-model-note" role="status">
            Reading the sessions...
          </p>
        ) : null}
        {loadError ? (
          <p className="agent-model-refusal" role="alert">
            {loadError}
          </p>
        ) : null}
        {rows.length ? (
          <ul className="agent-model-list">
            {rows.map((session, index) => (
              <li key={`${session.agent}:${session.session_id}`}>
                <button
                  type="button"
                  data-session-index={index}
                  className={index === at ? "is-cursor" : undefined}
                  disabled={!!resuming}
                  aria-current={session.current ? "true" : undefined}
                  onPointerEnter={() => setCursor(index)}
                  onClick={() => resume(session)}
                >
                  <span className="agent-model-name">
                    <span className="agent-resume-title">
                      {resumeSessionLabel(session)}
                    </span>
                    {session.current ? (
                      <span className="agent-model-current">current</span>
                    ) : null}
                  </span>
                  {session.title && session.prompt ? (
                    <span className="agent-model-description">
                      {session.prompt}
                    </span>
                  ) : null}
                  <span className="agent-resume-meta">
                    {listed && session.agent !== listed.agent ? (
                      <span>{AGENT_NAMES[session.agent] ?? session.agent}</span>
                    ) : null}
                    {session.updated_at ? (
                      <span>{formatUiDateTime(session.updated_at)}</span>
                    ) : null}
                    {session.size ? (
                      <span>{formatBytes(session.size)}</span>
                    ) : null}
                    <code>{session.session_id.slice(0, 8)}</code>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        ) : listed ? (
          <p className="agent-model-note">
            {listed.sessions.length
              ? "No session matches."
              : "This folder has no earlier session."}
          </p>
        ) : null}
      </div>
    </div>
  );
}
