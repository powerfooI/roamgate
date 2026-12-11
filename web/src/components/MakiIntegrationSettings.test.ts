import { expect, test } from "bun:test";
import {
  describeMakiIntegration,
  parseMakiIntegrationState,
} from "./MakiIntegrationSettings";

const base = {
  available: true,
  installed: false,
  current: false,
  permission: false,
  maki_version: "0.4.5",
};

test("the maki integration's state is read and said", () => {
  expect(describeMakiIntegration(parseMakiIntegrationState(base))).toBe(
    "Not installed (maki 0.4.5)",
  );
  const installed = {
    ...base,
    installed: true,
    current: true,
    permission: true,
  };
  expect(describeMakiIntegration(installed)).toBe("Installed");
  expect(describeMakiIntegration({ ...installed, current: false })).toBe(
    "Installed, an older version: update it",
  );
  expect(describeMakiIntegration({ ...installed, permission: false })).toBe(
    "Installed, its tools ask before they run",
  );
  expect(
    describeMakiIntegration({
      ...base,
      available: false,
      reason: "maki was not found on this host",
    }),
  ).toBe("maki was not found on this host");
  expect(() => parseMakiIntegrationState({ available: true })).toThrow();
});
