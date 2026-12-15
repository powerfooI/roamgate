/*
 * A review comment's suggestion, in GitLab's format, as both the diff
 * (Changes) and the Files viewer write it: the lines as they read, to be
 * changed in the comment box. Its range counts from the line the comment
 * is shown on, the last of its own lines: `suggestion:-A+B`, A lines above
 * it and B below (a part of a rendered file suggests its whole block's
 * lines when the comment is on words in it).
 */

/**
 * The suggestion block for `lines` (one line, or several separated by
 * newlines), `below` of them past the comment's line: they replace
 * themselves until edited.
 */
export function suggestionBlock(lines: string, below = 0): string {
  const above = lines.split("\n").length - 1 - below;
  return `\`\`\`suggestion:-${above}+${below}\n${lines}\n\`\`\`\n`;
}

/**
 * What a comment on `anchor` (its lines) suggests when it is in `block`
 * (the lines of the part it is on, the anchor's own when absent): the
 * lines of both, and how many of them are past the anchor's last line.
 * Undefined when the file has not those lines.
 */
export function suggestionFor(
  fileLines: ReadonlyMap<number, string>,
  anchor: { line: number; endLine?: number },
  block?: { line: number; endLine?: number },
): string | undefined {
  const anchorEnd = anchor.endLine ?? anchor.line;
  const first = Math.min(anchor.line, block?.line ?? anchor.line);
  const last = Math.max(anchorEnd, block?.endLine ?? block?.line ?? anchorEnd);
  const lines = suggestedLines(fileLines, first, last);
  return lines === undefined
    ? undefined
    : suggestionBlock(lines, last - anchorEnd);
}

/**
 * The lines `line` to `endLine` (inclusive, from 1) of a file's lines, as
 * a suggestion's text; undefined when one of them is past the end.
 */
export function suggestedLines(
  fileLines: ReadonlyMap<number, string>,
  line: number,
  endLine: number = line,
): string | undefined {
  const lines: string[] = [];
  for (let at = line; at <= endLine; at++) {
    const text = fileLines.get(at);
    if (text === undefined) return undefined;
    lines.push(text);
  }
  return lines.join("\n");
}

/** A file's text as lines by number (from 1), CRLF read as LF. */
export function fileLinesOf(text: string): ReadonlyMap<number, string> {
  const lines = new Map<number, string>();
  text
    .replace(/\r\n|\r/g, "\n")
    .split("\n")
    .forEach((value, index) => lines.set(index + 1, value));
  return lines;
}
