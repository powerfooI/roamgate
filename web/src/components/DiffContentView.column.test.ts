import { expect, test } from "bun:test";

/**
 * The diff's reading column (tokens.css, DiffContentView.css) is centred
 * with room on both sides on a wide screen. On 2026-12-10 a split diff
 * filled a 2560px screen at 125% (a 2048px view) edge to edge: its column,
 * two sides of 120 code columns and their gutters, was 258ch, about 2010px,
 * so the centring left 18px a side. A layout engine is not run here: the
 * column is computed from the style sheets' numbers, at the code font's
 * size and a monospace advance of 0.6em (Chromium's for that font stack).
 */
const [tokens, view] = await Promise.all(
  ["../styles/tokens.css", "./DiffContentView.css"].map((path) =>
    Bun.file(new URL(path, import.meta.url)).text(),
  ),
);

function token(name: string): number {
  const match = new RegExp(`--${name}:\\s*([0-9.]+)`).exec(tokens);
  if (!match) throw new Error(`no --${name} in tokens.css`);
  return Number(match[1]);
}

const char = token("diff-code-font-size") * 0.6;
const gutter = token("diff-gutter-columns");
const column = {
  split: 2 * (token("diff-split-columns") + gutter) * char,
  unified: (token("diff-unified-columns") + gutter) * char,
};

/** The view a wide screen at a scale gives the diff, in CSS px. */
const wideViews = [
  { name: "2560px at 125%, full window", width: 2560 / 1.25 },
  { name: "2560px at 100%, expanded beside the sidebar", width: 1882 },
  { name: "2560px at 110%, full window", width: 2560 / 1.1 },
];

test("the files are drawn in the column, centred, unless diffs are wide", () => {
  const rule = /\.diff-content-view \.diff-file-section\s*\{([^}]*)\}/.exec(
    view,
  )?.[1];
  expect(rule).toBeDefined();
  expect(rule).toContain("max-width: var(--diff-column)");
  expect(rule).toContain("margin-inline: auto");
  expect(view).toMatch(
    /\.diff-content-view\[data-diff-style="split"\]\s*\{\s*--diff-column: calc\(\s*2 \*\s*\(var\(--diff-split-columns\) \+ var\(--diff-gutter-columns\)\) \*\s*var\(--diff-char\)\s*\);/,
  );
  expect(view).toMatch(
    /\.diff-content-view\[data-wide-diffs\]\s*\{\s*--diff-column: 100%;/,
  );
});

for (const style of ["split", "unified"] as const) {
  for (const wide of wideViews) {
    test(`a ${style} diff leaves room on both sides on ${wide.name}`, () => {
      const margin = (wide.width - column[style]) / 2;
      // At least 4% of the view on each side: visibly centred.
      expect(margin).toBeGreaterThanOrEqual(wide.width * 0.04);
    });
  }
}

test("a split side still holds a rustfmt line (100 columns)", () => {
  expect(token("diff-split-columns")).toBeGreaterThanOrEqual(100);
});
