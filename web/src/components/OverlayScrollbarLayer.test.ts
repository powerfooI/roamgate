import { describe, expect, test } from "bun:test";
import { overlayScrollbarWanted } from "./OverlayScrollbarLayer";

function viewMatching(queries: string[]): Window {
  return {
    matchMedia: (query: string) => ({ matches: queries.includes(query) }),
  } as unknown as Window;
}

describe("overlayScrollbarWanted", () => {
  test("is off on a touch-only device", () => {
    expect(
      overlayScrollbarWanted(
        viewMatching(["(hover: none) and (pointer: coarse)"]),
      ),
    ).toBe(false);
  });

  test("stays on with a mouse or a trackpad", () => {
    expect(overlayScrollbarWanted(viewMatching([]))).toBe(true);
    expect(
      overlayScrollbarWanted(
        viewMatching([
          "(hover: none) and (pointer: coarse)",
          "(any-pointer: fine)",
        ]),
      ),
    ).toBe(true);
  });

  test("stays on without matchMedia", () => {
    expect(overlayScrollbarWanted({} as Window)).toBe(true);
  });
});
