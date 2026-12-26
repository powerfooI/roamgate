import { memo, useState } from "react";
import {
  Check,
  ChevronRight,
  CircleAlert,
  CircleDashed,
  LoaderCircle,
  Wrench,
} from "lucide-react";
import {
  fileEditFromArguments,
  fileEditFromResult,
  type FileEdit,
} from "../../../shared/fileEdits";
import { toolCallSummary, toolDisplayName } from "../../../shared/toolSummary";
import { ChatFileEdit } from "./ChatFileEdit";
import { CopyButton } from "./LocalMessage";
import type { Message } from "./localChatFeed";
import "./LocalTools.css";

// Only adjacent calls share a group. Explanations and turn boundaries
// always remain where they occurred, even when a call completes later.
export function groupTools(messages: Message[]) {
  const rows: (Message | Message[])[] = [];
  for (const message of messages) {
    const last = rows[rows.length - 1];
    if (message.role !== "tool") rows.push(message);
    else if (Array.isArray(last)) last.push(message);
    else rows.push([message]);
  }
  return rows;
}

function patchEdits(patch: string): FileEdit[] {
  const files: FileEdit[] = [];
  for (const part of patch
    .split(/^\*\*\* (?=(?:Add|Delete|Update) File: )/m)
    .slice(1, 21)) {
    const [header, ...body] = part.split(/\r?\n/);
    const path = header.slice(header.indexOf(": ") + 2);
    const hunks: { lines: string[]; oldStart?: number; newStart?: number }[] =
      [];
    for (const line of body) {
      if (line.startsWith("@@")) {
        const range = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
        hunks.push(
          range
            ? {
                oldStart: Number(range[1]),
                newStart: Number(range[2]),
                lines: [],
              }
            : { lines: [] },
        );
      } else if (line.startsWith("*** End Patch")) break;
      else if (line && !line.startsWith("*** ") && !line.startsWith("\\")) {
        if (!hunks.length && /^(--- |\+\+\+ )/.test(line)) continue;
        if (!hunks.length) hunks.push({ lines: [] });
        hunks[hunks.length - 1].lines.push(
          header.startsWith("Add ") && !line.startsWith("+")
            ? "+" + line
            : line,
        );
      }
    }
    const edit = fileEditFromResult({ filePath: path, structuredPatch: hunks });
    if (edit) files.push({ ...edit, created: header.startsWith("Add ") });
  }
  return files;
}

function ToolText({ label, text }: { label: string; text: string }) {
  return (
    <div className="local-tool-text">
      <div>
        {label}
        <CopyButton title={"Copy " + label.toLowerCase()} text={text} code />
      </div>
      <pre>{text}</pre>
    </div>
  );
}

function ToolDetails({ tool }: { tool: Message }) {
  const input = tool.input;
  const args =
    input && typeof input === "object"
      ? (input as Record<string, unknown>)
      : {};
  const patch =
    tool.text === "apply_patch" && typeof args.input === "string"
      ? args.input
      : "";
  const command = args.command ?? args.cmd;
  const shell = typeof command === "string" && Object.keys(args).length === 1;
  const raw =
    patch ||
    (shell
      ? command
      : typeof input === "string"
        ? input
        : JSON.stringify(input, null, 2));
  const edit = fileEditFromArguments(tool.text, input);
  const edits = patch ? patchEdits(patch) : edit ? [edit] : [];
  const applied = tool.status === "done";
  const compact = applied && edits.length > 0 && tool.output === "Applied";
  const params = raw && (
    <ToolText label={shell ? "Command" : "Input"} text={raw} />
  );
  return (
    <div className="local-tool-details">
      {edits.map((file, index) => (
        <ChatFileEdit
          key={file.path + index}
          edit={file}
          state={
            applied ? "done" : tool.status === "running" ? "running" : "asked"
          }
        />
      ))}
      {edits.length && params ? (
        <details>
          <summary>{compact ? "Raw input and output" : "Raw input"}</summary>
          {params}
          {compact && <ToolText label="Output" text="Applied" />}
        </details>
      ) : (
        params
      )}
      {tool.input_truncated && <small>Input exceeded the history limit.</small>}
      {tool.output && !compact && (
        <ToolText label={tool.error ? "Error" : "Output"} text={tool.output} />
      )}
      {tool.output_truncated && (
        <small>Output truncated by the history limit.</small>
      )}
      {!tool.output && !tool.output_truncated && (
        <small>
          {tool.status === "running"
            ? "Waiting for output..."
            : "No output recorded."}
        </small>
      )}
    </div>
  );
}

function duration(ms: number) {
  if (ms < 1000) return ms + " ms";
  if (ms < 60000) return (ms / 1000).toFixed(1) + " s";
  return Math.floor(ms / 60000) + "m " + Math.floor((ms % 60000) / 1000) + "s";
}

const ToolRow = memo(function ToolRow({ tool }: { tool: Message }) {
  const [open, setOpen] = useState(false);
  const status =
    tool.status ??
    (tool.error ? "failed" : tool.error === false ? "done" : "recorded");
  const Icon =
    status === "done"
      ? Check
      : status === "running"
        ? LoaderCircle
        : status === "failed"
          ? CircleAlert
          : CircleDashed;
  const name =
    tool.text === "apply_patch"
      ? "Patch"
      : toolDisplayName(tool.text || "Tool");
  const summary = tool.input
    ? toolCallSummary(tool.text, JSON.stringify(tool.input))
    : "";
  return (
    <div className={"local-tool is-" + status}>
      <button
        type="button"
        className="local-tool-row"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon aria-hidden size={15} className="local-tool-icon" />
        <span title={name} className="local-tool-name">
          {name}
        </span>
        {summary && summary !== name && (
          <span className="local-tool-summary" title={summary}>
            {summary}
          </span>
        )}
        <span className="local-tool-status">{status}</span>
        {tool.duration_ms != null && (
          <span className="local-tool-time">{duration(tool.duration_ms)}</span>
        )}
        <ChevronRight size={14} className="local-tool-toggle" aria-hidden />
      </button>
      {open && <ToolDetails tool={tool} />}
    </div>
  );
});

export function LocalTools({ tools }: { tools: Message[] }) {
  const failed = tools.filter((t) => t.error || t.status === "failed").length;
  const running = tools.filter((t) => t.status === "running").length;
  const [expanded, setExpanded] = useState<boolean>();
  const open = expanded ?? (tools.length <= 4 || Boolean(failed || running));
  return (
    <div className="local-tools">
      {tools.length > 1 && (
        <button
          type="button"
          className="local-tool-group"
          aria-expanded={open}
          onClick={() => setExpanded(!open)}
        >
          <Wrench size={14} aria-hidden />
          {tools.length} tool calls
          {running > 0 && <span>{running} running</span>}
          {failed > 0 && (
            <span className="local-tool-failed">{failed} failed</span>
          )}
          <ChevronRight className="local-tool-toggle" size={14} aria-hidden />
        </button>
      )}
      {open && tools.map((tool, i) => <ToolRow key={i} tool={tool} />)}
    </div>
  );
}
