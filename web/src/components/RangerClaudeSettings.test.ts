import { describe, expect, test } from "bun:test";
import {
  parseRangerSettings,
  rangerAccountOptions,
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
});
