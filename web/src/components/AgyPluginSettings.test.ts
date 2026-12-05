import { expect, test } from "bun:test";
import { describeAgyPlugin, parseAgyPluginState } from "./AgyPluginSettings";

const base = {
  available: true,
  installed: false,
  enabled: false,
  current: false,
  permission: false,
  agy_version: "1.5.25",
};

test("the AGY plugin's state is read and said", () => {
  expect(describeAgyPlugin(parseAgyPluginState(base))).toBe(
    "Not installed (AGY 1.5.25)",
  );
  const installed = {
    ...base,
    installed: true,
    enabled: true,
    current: true,
    permission: true,
  };
  expect(describeAgyPlugin(installed)).toBe("Installed");
  expect(describeAgyPlugin({ ...installed, current: false })).toBe(
    "Installed, an older version: update it",
  );
  expect(describeAgyPlugin({ ...installed, enabled: false })).toBe(
    "Installed, turned off in AGY",
  );
  expect(
    describeAgyPlugin({
      ...base,
      available: false,
      reason: "AGY (agy) was not found on this host",
    }),
  ).toBe("AGY (agy) was not found on this host");
  expect(() => parseAgyPluginState({ available: true })).toThrow();
});
