import { describe, expect, test } from "bun:test";
import {
  parseRangerSettings,
  rangerAccountOptions,
  remoteControlStatus,
} from "./RangerClaudeSettings";

describe("Ranger's Claude Code settings", () => {
  test("a reply is read as the settings family answers it", () => {
    expect(
      parseRangerSettings({
        account: "perso",
        remote_control: true,
        accounts: ["work", "perso"],
      }),
    ).toEqual({
      account: "perso",
      remote_control: true,
      accounts: ["work", "perso"],
    });
    expect(() =>
      parseRangerSettings({ account: 3, remote_control: true, accounts: [] }),
    ).toThrow("Invalid Ranger settings");
    expect(() => parseRangerSettings(null)).toThrow();
  });

  test("your own sign-in comes first, then each account, the chosen one kept", () => {
    expect(
      rangerAccountOptions({
        account: "gone",
        remote_control: false,
        accounts: ["perso"],
      }).map((option) => option.value),
    ).toEqual(["", "perso", "gone"]);
  });

  test("the Claude app switch says where Ranger's session stands", () => {
    expect(remoteControlStatus(false, undefined)).toBe(
      "Off: Ranger answers in Roamgate only",
    );
    expect(
      remoteControlStatus(true, {
        state: "connected",
        name: "Ranger",
        account: "perso",
      }),
    ).toBe("Connected as Ranger on perso");
    expect(
      remoteControlStatus(true, {
        state: "failed",
        name: "Ranger",
        detail:
          "Remote Control is only available when using Claude via api.anthropic.com.",
      }),
    ).toBe(
      "Not connected: Remote Control is only available when using Claude via api.anthropic.com.",
    );
    expect(
      remoteControlStatus(true, { state: "connecting", name: "Ranger" }),
    ).toBe("Connecting as Ranger...");
  });
});
