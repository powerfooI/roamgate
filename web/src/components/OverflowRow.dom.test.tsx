import { expect, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

/**
 * A row of controls that never overflows (OverflowRow), as the inspector's
 * header holds a review's: what has no room goes behind the row's one
 * menu by priority, the scope stays readable (its floor), the controls'
 * own entries and the inspector's More join that one menu, and the row
 * says its room left on its host so the header can fold its tabs.
 * Widths are given (data-w), the room too: no layout here.
 */
if (
  inIsolatedChild(
    import.meta.path,
    "the overflow row and the inspector's one menu, in an isolated DOM runtime",
    "ROAMGATE_OVERFLOW_ROW_DOM_TEST",
    30_000,
  )
) {
  const { installTestDom } = await import("../testDom");
  installTestDom({ url: "http://localhost/", width: 1280 });
  const React = await import("react");
  const { act } = React;
  const { createRoot } = await import("react-dom/client");
  const { OverflowRow, useOverflowMenuGroup } = await import("./OverflowRow");
  const {
    InspectorHeaderControls,
    InspectorHeaderSlotContext,
    InspectorOverflowRow,
  } = await import("./inspectorHeaderSlot");
  const { InspectorViewContext } = await import("../useInspectorCommands");

  /** The row's room, in pixels. */
  let room = 400;
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get(this: HTMLElement) {
      return this.classList.contains("overflow-row") ? room : 0;
    },
  });
  // A control's width: data-w; as wide as its content (the row measuring
  // a floor), data-natural.
  Object.defineProperty(HTMLElement.prototype, "getBoundingClientRect", {
    configurable: true,
    value(this: HTMLElement) {
      const natural =
        this.style.width === "max-content" && this.dataset.natural;
      const width = this.classList.contains("overflow-row-more")
        ? 28
        : Number(natural || this.dataset.w || 0);
      return {
        x: 0,
        y: 0,
        top: 0,
        left: 0,
        right: width,
        bottom: 20,
        width,
        height: 20,
        toJSON() {},
      };
    },
  });

  const container = document.createElement("div");
  container.setAttribute("data-overflow-host", "");
  document.body.append(container);
  const root = createRoot(container);
  const settle = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 5));
    });
  const out = () =>
    [...container.querySelectorAll<HTMLElement>("[data-overflowed]")].map(
      (element) => element.id,
    );
  const more = () =>
    container.querySelector<HTMLButtonElement>(".overflow-row-more")!;

  test("the least wanted controls go first; kept ones and the floor stay", async () => {
    room = 300;
    await act(async () =>
      root.render(
        <OverflowRow>
          <div
            id="scope"
            data-overflow-keep=""
            data-overflow-floor="10"
            data-w="250"
            data-natural="250"
          />
          <button
            id="commit"
            type="button"
            data-overflow-priority="8"
            data-w="100"
          />
          <button
            id="overall"
            type="button"
            data-overflow-priority="1"
            data-w="60"
          />
          <button
            id="threads"
            type="button"
            data-overflow-priority="6"
            data-w="90"
          />
        </OverflowRow>,
      ),
    );
    await settle();
    // The scope counts at its floor (10em of 16px: 160), never squeezed
    // to a letter: 300 - 28 (the button) leaves room for it and Commit.
    expect(out()).toEqual(["overall", "threads"]);
    const scope = container.querySelector<HTMLElement>("#scope")!;
    expect(scope.style.getPropertyValue("--overflow-min")).toBe("160px");
    expect(more().hidden).toBe(false);
    // Its room left with only the kept: 300 - 160 - 28.
    expect(container.getAttribute("data-overflow-slack")).toBe("112");

    // A short scope: its own width is its floor.
    scope.dataset.natural = "80";
    room = 2000;
    await act(async () => {
      container
        .querySelector(".overflow-row")!
        .append(document.createElement("i"));
    });
    await settle();
    expect(out()).toEqual([]);
    expect(scope.style.getPropertyValue("--overflow-min")).toBe("80px");
    expect(more().hidden).toBe(true);

    // No room even for the kept: the floor gives way, the slack says so.
    scope.dataset.natural = "250";
    room = 100;
    await act(async () => {
      container
        .querySelector(".overflow-row")!
        .append(document.createElement("i"));
    });
    await settle();
    expect(container.getAttribute("data-overflow-slack")).toBe("-88");
    expect(scope.style.getPropertyValue("--overflow-min")).toBe("72px");
    expect(out()).toEqual(["commit", "overall", "threads"]);
  });

  test("one menu: the controls with no room, the controls' entries, then the menu's", async () => {
    room = 300;
    const picked: string[] = [];
    const Forge = () => {
      const merged = useOverflowMenuGroup([
        {
          label: "Hide resolved threads",
          hint: "gH",
          onSelect: () => picked.push("hide"),
        },
        false,
        {
          label: "Copy the review as Markdown",
          onSelect: () => picked.push("copy"),
        },
      ]);
      // Its own menu only where the row has none.
      return merged ? null : (
        <button id="forge-more" type="button" data-w="28" />
      );
    };
    await act(async () =>
      root.render(
        <OverflowRow
          menu={{
            label: "More",
            title: "More: dock, keys and commands",
            className: "workspace-inspector-more",
            groups: [
              [
                {
                  label: "Dock at bottom",
                  hint: ":dock",
                  onSelect: () => picked.push("dock"),
                },
              ],
            ],
          }}
        >
          <div id="scope" data-overflow-keep="" data-w="200" />
          <button
            id="overall"
            type="button"
            aria-label="Overall comment"
            data-w="120"
          />
          <Forge />
        </OverflowRow>,
      ),
    );
    await settle();
    expect(container.querySelector("#forge-more")).toBeNull();
    expect(out()).toEqual(["overall"]);
    // Always there with a menu, its entries listed in order.
    expect(more().hidden).toBe(false);
    expect(more().classList.contains("workspace-inspector-more")).toBe(true);
    expect(more().getAttribute("aria-haspopup")).toBe("menu");
    expect(more().dataset.menuItems?.split("\n")).toEqual([
      "Hide resolved threads",
      "Copy the review as Markdown",
      "Dock at bottom",
    ]);
    await act(async () => more().click());
    const panel = container.querySelector(".overflow-row-panel")!;
    // Each group under a line: the controls above them, then the review's.
    expect(panel.querySelectorAll(".overflow-row-menu-separator").length).toBe(
      2,
    );
    const rows = [
      ...panel.querySelectorAll<HTMLButtonElement>("[role='menuitem']"),
    ];
    expect(
      rows.map((row) => row.querySelector(".rv-menu-label")?.textContent),
    ).toEqual([
      "Hide resolved threads",
      "Copy the review as Markdown",
      "Dock at bottom",
    ]);
    // Arrows move between the rows; Esc closes, back on the button.
    rows[0]!.focus();
    await act(async () =>
      rows[0]!.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
      ),
    );
    expect(document.activeElement).toBe(rows[1]);
    await act(async () =>
      rows[1]!.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      ),
    );
    expect(container.querySelector(".overflow-row-panel")).toBeNull();
    expect(document.activeElement).toBe(more());
    // A pointer leaves focus on More. Escape still dismisses the list.
    await act(async () =>
      more().dispatchEvent(
        new MouseEvent("click", { bubbles: true, detail: 1 }),
      ),
    );
    expect(document.activeElement).toBe(more());
    await act(async () =>
      more().dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      ),
    );
    expect(container.querySelector(".overflow-row-panel")).toBeNull();
    // An overflowed action and the menu entries share arrow navigation.
    await act(async () => more().click());
    const overall = container.querySelector<HTMLButtonElement>("#overall")!;
    expect(document.activeElement).toBe(overall);
    await act(async () =>
      overall.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
      ),
    );
    expect(document.activeElement?.textContent).toContain(
      "Hide resolved threads",
    );
    await act(async () =>
      [...container.querySelectorAll<HTMLButtonElement>("[role='menuitem']")]
        .find((row) => row.textContent?.includes("Dock at bottom"))!
        .click(),
    );
    expect(picked).toEqual(["dock"]);
    expect(container.querySelector(".overflow-row-panel")).toBeNull();
    expect(document.activeElement).toBe(more());

    // Closing a layout toggle must not strand focus on a hidden button.
    await act(async () => more().click());
    expect(document.activeElement).toBe(overall);
    await act(async () => overall.click());
    expect(document.activeElement).toBe(more());
    expect(container.querySelector(".overflow-row-panel")).toBeNull();

    // An action that moves focus itself keeps it.
    const input = document.createElement("input");
    document.body.append(input);
    overall.addEventListener("click", () => input.focus(), { once: true });
    await act(async () => more().click());
    await act(async () => overall.click());
    expect(document.activeElement).toBe(input);
    input.remove();
  });

  test("in the inspector's header the row takes the inspector's More in", async () => {
    room = 600;
    const target = document.createElement("div");
    document.body.append(target);
    const claims: [string, boolean][] = [];
    const slot = {
      target,
      view: "changes" as const,
      more: {
        title: "More: dock, keys and commands",
        items: [{ label: "Commands", hint: ":", onSelect: () => {} }],
      },
      claimMore: (view: string, claimed: boolean) =>
        claims.push([view, claimed]),
    };
    const row = (
      <InspectorOverflowRow className="diff-content-head">
        <div id="scope" data-overflow-keep="" data-w="200" />
      </InspectorOverflowRow>
    );
    await act(async () =>
      root.render(
        <InspectorHeaderSlotContext.Provider value={slot}>
          <InspectorViewContext.Provider value="changes">
            <InspectorHeaderControls
              className="diff-head-slot"
              label="Changes controls"
              fallback={(children) => <div id="own">{children}</div>}
            >
              {row}
            </InspectorHeaderControls>
          </InspectorViewContext.Provider>
        </InspectorHeaderSlotContext.Provider>,
      ),
    );
    await settle();
    expect(claims).toEqual([["changes", true]]);
    const button =
      target.querySelector<HTMLButtonElement>(".overflow-row-more")!;
    expect(button.hidden).toBe(false);
    expect(button.dataset.menuItems).toBe("Commands");

    // Its own row (not in the header): its own ⋮, More left alone.
    await act(async () =>
      root.render(
        <InspectorHeaderSlotContext.Provider value={slot}>
          <InspectorViewContext.Provider value="changes">
            <InspectorHeaderControls
              className="diff-head-slot"
              label="Changes controls"
              inline
              fallback={(children) => <div id="own">{children}</div>}
            >
              {row}
            </InspectorHeaderControls>
          </InspectorViewContext.Provider>
        </InspectorHeaderSlotContext.Provider>,
      ),
    );
    await settle();
    expect(claims).toEqual([
      ["changes", true],
      ["changes", false],
    ]);
    const own = container.querySelector<HTMLButtonElement>(
      "#own .overflow-row-more",
    )!;
    expect(own.hidden).toBe(true);
    expect(own.dataset.menuItems).toBeUndefined();
    await act(async () => root.unmount());
  });
}
