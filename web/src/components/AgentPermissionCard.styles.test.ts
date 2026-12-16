import { expect, test } from "bun:test";
import { Window } from "happy-dom";

const css = await Bun.file(
  new URL("./AgentPermissionCard.css", import.meta.url),
).text();

function render(mobile: boolean) {
  const window = new Window({ width: mobile ? 390 : 1280, height: 844 });
  const { document } = window;
  document.documentElement.dataset.layout = mobile ? "mobile" : "desktop";
  const style = document.createElement("style");
  style.textContent = css;
  document.head.append(style);
  document.body.innerHTML = `
    <div class="agent-permission" role="region">
      <div class="agent-permission-head">
        <strong>very long command that would otherwise fill a phone screen</strong>
      </div>
      <code class="agent-permission-summary">command body</code>
      <div class="agent-permission-actions">
        <button type="button">Allow</button>
        <button type="button">Deny</button>
        <span class="agent-permission-keys">y allow / a always / n deny</span>
      </div>
    </div>`;
  return {
    style: (selector: string) =>
      window.getComputedStyle(document.querySelector(selector)!),
    close: () => window.happyDOM.close(),
  };
}

test("on a phone a permission card stays bounded with sticky actions and no keyboard hints", async () => {
  const phone = render(true);
  try {
    const card = phone.style(".agent-permission");
    expect(Number.parseFloat(card.maxHeight)).toBeCloseTo(844 * 0.55, 1);
    expect(card.overflowY).toBe("auto");

    const title = phone.style(".agent-permission-head strong");
    expect(title.maxHeight).not.toBe("none");
    expect(title.overflow).toBe("hidden");

    const actions = phone.style(".agent-permission-actions");
    expect(actions.position).toBe("sticky");

    const keys = phone.style(".agent-permission-keys");
    expect(keys.display).toBe("none");
  } finally {
    await phone.close();
  }

  const desktop = render(false);
  try {
    expect(desktop.style(".agent-permission-keys").display).not.toBe("none");
    expect(desktop.style(".agent-permission-actions").position).not.toBe(
      "sticky",
    );
  } finally {
    await desktop.close();
  }
});
