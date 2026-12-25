/*
 * The file viewer's language servers (the server's `lsp.*` RPCs): go to
 * definition, references, hover and workspace symbols for a file of a
 * workspace's checkout (or of another repository of the workspace a
 * review shows), and the server's indexing state. Pure helpers and the
 * calls; useFileLsp wires them to the viewer and to the review's diff.
 */

/** A place a server answered, as the viewer opens it. */
export type LspLocation = {
  /** Relative to the checkout when inside it, else absolute. */
  path: string;
  /** Zero-based, as LSP counts (UTF-16 columns). */
  line: number;
  character: number;
  end_line: number;
  end_character: number;
  /** Inside the workspace's checkout. */
  inside: boolean;
  /** The line's text, when the host could read it. */
  text?: string;
};

export type LspSymbol = LspLocation & {
  name: string;
  kind: string;
  container?: string;
};

export type LspHover = {
  kind: "markdown" | "plaintext";
  value: string;
  range?: Omit<LspLocation, "path" | "inside" | "text">;
};

export type LspProgress = {
  title: string;
  message?: string;
  percentage?: number;
};

export type LspStatus = {
  state:
    | "unavailable"
    | "stopped"
    | "starting"
    | "indexing"
    | "ready"
    | "failed";
  server?: string;
  /** The project root, relative to the checkout ("" for the checkout). */
  root?: string;
  via?: "lspmux" | "direct";
  progress?: LspProgress[];
  reason?: string;
  /** The checkout's HEAD commit, when asked for (`head`). */
  head?: string;
};

/**
 * A position in a file, zero-based, UTF-16 columns. `text`: the line as
 * the caller shows it (a review's diff); the server answers only where its
 * file has that text at that line.
 */
export type LspPosition = { line: number; character: number; text?: string };

/**
 * The file a call is about: a workspace's, its path relative to the
 * checkout, or to `root` when it is another repository of the workspace.
 */
export type LspFile = { workspaceId: string; path: string; root?: string };

/** The server's answer for a place of a review it has another text at. */
export const NOT_KNOWN_MESSAGE = "not known to the language server";

/** Whether an error is the server saying the place is not its file's. */
export function isNotKnown(error: unknown): boolean {
  return error instanceof Error && error.message.includes(NOT_KNOWN_MESSAGE);
}

function fileParams(file: LspFile) {
  return {
    workspace_id: file.workspaceId,
    path: file.path,
    ...(file.root ? { root: file.root } : {}),
  };
}

type Caller = {
  call: (method: string, params?: Record<string, unknown>) => Promise<unknown>;
};

/**
 * The extensions the server has a language server for (lsp/pick.rs):
 * others never ask.
 */
const LSP_EXTENSIONS = new Set([
  "rs",
  "c",
  "h",
  "cc",
  "cpp",
  "cxx",
  "c++",
  "hh",
  "hpp",
  "hxx",
  "h++",
  "ipp",
  "tcc",
  "m",
  "mm",
  "ts",
  "mts",
  "cts",
  "tsx",
  "js",
  "mjs",
  "cjs",
  "jsx",
  "py",
  "pyi",
  "go",
]);

export function hasLanguageServer(path: string): boolean {
  if (/^[a-z]+:\/\//i.test(path)) return false;
  const name = path.split("/").pop() ?? path;
  const dot = name.lastIndexOf(".");
  return dot > 0 && LSP_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

export function lspStatus(
  client: Caller,
  file: LspFile,
  start: boolean,
  head = false,
): Promise<LspStatus> {
  return client.call("lsp.status", {
    ...fileParams(file),
    ...(start ? { start } : {}),
    ...(head ? { head } : {}),
  }) as Promise<LspStatus>;
}

export type DefinitionKind =
  "definition" | "declaration" | "type_definition" | "implementation";

export async function lspDefinition(
  client: Caller,
  file: LspFile,
  at: LspPosition,
  kind: DefinitionKind = "definition",
): Promise<LspLocation[]> {
  const answer = (await client.call("lsp.definition", {
    ...fileParams(file),
    ...at,
    ...(kind !== "definition" ? { kind } : {}),
  })) as { locations?: LspLocation[] };
  return answer.locations ?? [];
}

export async function lspReferences(
  client: Caller,
  file: LspFile,
  at: LspPosition,
): Promise<LspLocation[]> {
  const answer = (await client.call("lsp.references", {
    ...fileParams(file),
    ...at,
  })) as { locations?: LspLocation[] };
  return answer.locations ?? [];
}

export async function lspHover(
  client: Caller,
  file: LspFile,
  at: LspPosition,
): Promise<LspHover | null> {
  const answer = (await client.call("lsp.hover", {
    ...fileParams(file),
    ...at,
  })) as { hover?: LspHover | null };
  return answer.hover ?? null;
}

export async function lspSymbols(
  client: Caller,
  file: LspFile,
  query: string,
): Promise<LspSymbol[]> {
  const answer = (await client.call("lsp.symbols", {
    ...fileParams(file),
    query,
  })) as { symbols?: LspSymbol[] };
  return answer.symbols ?? [];
}

/** The fragment a location opens at: `L12` or `L12C5`, one-based. */
export function locationFragment(at: LspPosition): string {
  return at.character > 0
    ? `L${at.line + 1}C${at.character + 1}`
    : `L${at.line + 1}`;
}

/** The one-based line and column of a `L12` / `L12C5` fragment. */
export function fragmentPosition(
  fragment: string | undefined,
): { line: number; column?: number } | undefined {
  const match = /^#?L(\d+)(?:C(\d+))?$/.exec(fragment ?? "");
  if (!match) return undefined;
  const line = Number(match[1]);
  if (!line) return undefined;
  return match[2] ? { line, column: Number(match[2]) } : { line };
}

/** The state in a few words, for the viewer's header. */
export function statusLabel(status: LspStatus): string {
  const server = status.server ?? "language server";
  switch (status.state) {
    case "starting":
      return `${server}: starting`;
    case "indexing": {
      const progress = status.progress?.[0];
      const percentage =
        progress?.percentage !== undefined ? ` ${progress.percentage}%` : "";
      const title = progress?.title.trim().toLowerCase() || "indexing";
      return `${server}: ${title}${percentage}`;
    }
    case "ready":
      return server;
    case "failed":
      return `${server}: failed`;
    case "stopped":
      return `${server}: stopped`;
    default:
      return "no language server";
  }
}

/** The state's details, for its tooltip. */
export function statusDetails(status: LspStatus): string {
  const lines: string[] = [];
  if (status.state === "unavailable" || status.state === "failed")
    lines.push(status.reason ?? "");
  for (const progress of status.progress ?? [])
    lines.push(
      [
        progress.title,
        progress.message,
        progress.percentage !== undefined
          ? `${progress.percentage}%`
          : undefined,
      ]
        .filter(Boolean)
        .join(" "),
    );
  if (status.root !== undefined)
    lines.push(`project: ${status.root === "" ? "the checkout" : status.root}`);
  if (status.via === "lspmux") lines.push("shared through lspmux");
  return lines.filter(Boolean).join("\n");
}

/** Whether the state may still change by itself (polled). */
export function statusSettling(status: LspStatus): boolean {
  return status.state === "starting" || status.state === "indexing";
}

/** A location as one line of a list: `path:line`. */
export function locationLabel(location: LspLocation): string {
  return `${location.path}:${location.line + 1}`;
}

/** A code block or a paragraph of a hover. */
export type HoverBlock =
  | { kind: "code"; language: string; text: string }
  | { kind: "heading"; text: string }
  | { kind: "text"; text: string };

/**
 * A hover's Markdown as blocks: its fenced code and its paragraphs; rules
 * (`---`) drop. Plain text is one paragraph.
 */
export function hoverBlocks(hover: LspHover): HoverBlock[] {
  if (hover.kind === "plaintext")
    return [{ kind: "text", text: hover.value.trim() }];
  const blocks: HoverBlock[] = [];
  const lines = hover.value.split("\n");
  let paragraph: string[] = [];
  const flush = () => {
    const text = paragraph.join("\n").trim();
    if (text) blocks.push({ kind: "text", text });
    paragraph = [];
  };
  for (let at = 0; at < lines.length; at += 1) {
    const line = lines[at]!;
    const fence = /^\s*(```+|~~~+)\s*([\w+#.-]*)\s*$/.exec(line);
    if (fence) {
      flush();
      const close = fence[1]!;
      const code: string[] = [];
      at += 1;
      while (at < lines.length && !lines[at]!.trim().startsWith(close)) {
        code.push(lines[at]!);
        at += 1;
      }
      blocks.push({
        kind: "code",
        language: fence[2] ?? "",
        text: code.join("\n"),
      });
      continue;
    }
    if (/^\s*(---+|\*\*\*+|___+)\s*$/.test(line)) {
      flush();
      continue;
    }
    if (!line.trim()) {
      flush();
      continue;
    }
    const heading = /^\s*#{1,6}\s+(.*)$/.exec(line);
    if (heading) {
      flush();
      blocks.push({ kind: "heading", text: heading[1]!.trim() });
      continue;
    }
    // Markdown's hard break (two spaces at the end) is the line's own end.
    paragraph.push(line.replace(/ {2,}$/, ""));
  }
  flush();
  return blocks;
}

/** A text's inline code spans: [text, isCode] runs. */
export function inlineCode(text: string): [string, boolean][] {
  const runs: [string, boolean][] = [];
  const pattern = /`([^`]+)`/g;
  let last = 0;
  for (let match = pattern.exec(text); match; match = pattern.exec(text)) {
    if (match.index > last) runs.push([text.slice(last, match.index), false]);
    runs.push([match[1]!, true]);
    last = match.index + match[0].length;
  }
  if (last < text.length) runs.push([text.slice(last), false]);
  return runs;
}
