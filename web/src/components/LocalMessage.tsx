import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, CodeXml, Copy, CircleAlert, WrapText } from "lucide-react";
import { copyTextFromUserGesture } from "../terminalClipboard";
import { AgentIcon } from "./AgentIcon";
import { MarkdownPreview } from "./markdown";
import { SentAttachments, type ChatAttachment } from "./LocalAttachments";
import { MarkdownIcon } from "./MarkdownIcon";
import "./LocalMessage.css";

export function CopyButton({
  text,
  code = false,
  title,
}: {
  text: string;
  code?: boolean;
  title?: string;
}) {
  const [result, setResult] = useState<"Copied" | "Copy failed">();
  const reset = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(reset.current), []);
  const label = title ?? (code ? "Copy code" : "Copy Markdown");
  const Icon = !result ? Copy : result === "Copied" ? Check : CircleAlert;
  async function copy() {
    try {
      await copyTextFromUserGesture(text);
      setResult("Copied");
    } catch {
      setResult("Copy failed");
    }
    window.clearTimeout(reset.current);
    reset.current = window.setTimeout(() => setResult(undefined), 2200);
  }
  return (
    <button
      type="button"
      className="local-action"
      title={result ?? label}
      aria-label={result ?? label}
      onClick={() => void copy()}
    >
      <Icon size={15} />
      <span aria-live="polite">{result ?? (code ? "Copy" : "")}</span>
    </button>
  );
}

// Keep a pasted image URL in the draft or prompt from making a request.
const noImage = () => null;

export const LocalMarkdown = memo(function LocalMarkdown({
  text,
  user = false,
}: {
  text: string;
  user?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [wrapped, setWrapped] = useState<Set<number>>(() => new Set());
  const [blocks, setBlocks] = useState<HTMLElement[]>([]);
  useLayoutEffect(() => {
    // The sanitized preview owns its HTML. Its code elements are replaced
    // as a reply streams, and syntax highlighting only changes their spans.
    const codes = Array.from(
      host.current!.querySelectorAll<HTMLElement>("pre > code:first-child"),
    ).filter((code) => !code.closest(".markdown-diagram-slot"));
    setBlocks((old) => (!codes.length && !old.length ? old : codes));
  }, [text, user]);

  return (
    <div className="local-markdown" ref={host}>
      <MarkdownPreview
        text={text}
        breaks
        imageUrlResolver={user ? noImage : undefined}
      />
      {blocks.map((code, index) => {
        const language = /(?:^|\s)language-(\S+)/.exec(code.className)?.[1];
        return createPortal(
          <span className="local-code-head">
            <span>{language || "Code"}</span>
            <button
              type="button"
              className="local-action"
              title="Wrap lines"
              aria-label="Wrap lines"
              aria-pressed={wrapped.has(index)}
              onClick={() => {
                setWrapped((old) => {
                  const next = new Set(old);
                  if (next.has(index)) next.delete(index);
                  else next.add(index);
                  return next;
                });
              }}
            >
              <WrapText size={15} />
            </button>
            <CopyButton
              code
              text={(code.textContent ?? "").replace(/\n$/, "")}
            />
          </span>,
          code.parentElement!,
          index,
        );
      })}
    </div>
  );
});

export const LocalMessage = memo(function LocalMessage({
  user,
  text,
  agent,
  label,
  chat,
  attachments,
}: {
  chat?: string;
  attachments?: ChatAttachment[];
  user: boolean;
  text: string;
  agent: string;
  label: string;
}) {
  const [raw, setRaw] = useState(false);
  const toggle = raw ? "Show rendered Markdown" : "Show raw Markdown";
  return (
    <div className={"local-line " + (user ? "is-user" : "is-assistant")}>
      {text && (
        <div className="local-message-head">
          {!user && (
            <strong>
              <AgentIcon agent={agent} compact />
              {agent === "claude" ? "Claude Code" : label}
            </strong>
          )}
          <button
            type="button"
            className="local-action"
            title={toggle}
            aria-label={toggle}
            onClick={() => setRaw((value) => !value)}
          >
            {raw ? <MarkdownIcon /> : <CodeXml size={16} />}
          </button>
          <CopyButton text={text} />
        </div>
      )}
      <div className="local-message-body">
        {chat && !!attachments?.length && (
          <SentAttachments chat={chat} files={attachments} />
        )}
        {text &&
          (raw ? (
            <pre className="local-raw">{text}</pre>
          ) : (
            <LocalMarkdown user={user} text={text} />
          ))}
      </div>
    </div>
  );
});
