/*
 * A review comment's suggestion, in GitLab's format, as both the diff
 * (Changes) and the Files viewer write it: the lines as they read, to be
 * changed in the comment box. Its range counts back from the line the
 * comment is shown on, the last of its lines (`suggestion:-N+0`).
 */

/**
 * The suggestion block for `lines` (one line, or several separated by
 * newlines): they replace themselves until edited.
 */
export function suggestionBlock(lines: string): string {
  const above = lines.split("\n").length - 1;
  return `\`\`\`suggestion:-${above}+0\n${lines}\n\`\`\`\n`;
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
