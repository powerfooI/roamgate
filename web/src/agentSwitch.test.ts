import { describe, expect, test } from "bun:test";
import type { ConnectionClient } from "./api";
import {
  agentSwitchItems,
  loadAgentChoices,
  runAgentSwitch,
} from "./agentSwitch";
import type { Notice } from "./store";

function client(answer: (method: string) => unknown): {
  client: ConnectionClient;
  calls: string[];
} {
  const calls: string[] = [];
  return {
    calls,
    client: {
      connectionId: "mac",
      generation: 1,
      serverRuntimeGeneration: null,
      async call(method: string) {
        calls.push(method);
        const value = answer(method);
        if (value instanceof Error) throw value;
        return value;
      },
      isCurrent: () => true,
      acceptsServerGeneration: () => true,
    },
  };
}

describe("the agent switcher", () => {
  test("disables an agent the pane's host does not have and says where", () => {
    expect(
      agentSwitchItems("claude", {
        host: "Mac",
        agents: [
          { agent: "claude", name: "Claude", installed: true, current: true },
          { agent: "agy", name: "AGY", installed: false, current: false },
          { agent: "maki", name: "Maki", installed: true, current: false },
          { agent: "codex", name: "Codex", installed: true, current: false },
        ],
      }),
    ).toEqual([
      { agent: "claude", label: "Claude", detail: "Current", disabled: true },
      {
        agent: "agy",
        label: "AGY",
        detail: "Not installed on Mac",
        disabled: true,
      },
      { agent: "maki", label: "Maki", disabled: false },
      { agent: "codex", label: "Codex", disabled: false },
    ]);
  });

  test("offers an agent while the host was not asked or cannot tell", () => {
    expect(agentSwitchItems("claude", null)[1]).toEqual({
      agent: "agy",
      label: "AGY",
      disabled: false,
    });
    expect(
      agentSwitchItems("claude", {
        host: "Mac",
        agents: [
          { agent: "agy", name: "AGY", installed: null, current: false },
        ],
      })[1]?.disabled,
    ).toBe(false);
  });

  test("a host that cannot be asked leaves every agent offered", async () => {
    const { client: failing } = client(() => new Error("socket closed"));
    expect(await loadAgentChoices(failing, "p1")).toBeNull();
  });

  test("a refused switch is said once as the switch's notice, not as a failed message", async () => {
    const { client: refusing, calls } = client(() => ({
      ok: false,
      reason: "AGY isn't installed on Mac; staying on Claude",
      not_installed: true,
    }));
    const notices: Notice[] = [];
    expect(
      await runAgentSwitch(refusing, "p1", "agy", (notice) =>
        notices.push(notice),
      ),
    ).toBe(false);
    expect(notices).toEqual([
      {
        kind: "error",
        message: "AGY isn't installed on Mac; staying on Claude",
      },
    ]);
    expect(calls).toEqual(["agent_chat.switch_agent"]);
  });

  test("a call that throws is said as the switch failing, once", async () => {
    const { client: broken, calls } = client(() => new Error("timed out"));
    const notices: Notice[] = [];
    await runAgentSwitch(broken, "p1", "agy", (notice) => notices.push(notice));
    expect(notices).toEqual([
      {
        kind: "error",
        message: "Could not switch to AGY",
        detail: "timed out",
      },
    ]);
    expect(calls).toEqual(["agent_chat.switch_agent"]);
  });
});
