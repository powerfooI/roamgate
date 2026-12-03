import { describe, expect, test } from "bun:test";
import {
  desktopPageUrl,
  NODE_REDIRECT_SETTING_KEY,
  nodeRedirectEnabled,
} from "./nodeRedirect";

describe("nodeRedirectEnabled", () => {
  test("is on unless the setting turns it off", () => {
    expect(nodeRedirectEnabled(undefined)).toBe(true);
    expect(nodeRedirectEnabled({})).toBe(true);
    expect(nodeRedirectEnabled({ [NODE_REDIRECT_SETTING_KEY]: true })).toBe(
      true,
    );
    expect(nodeRedirectEnabled({ [NODE_REDIRECT_SETTING_KEY]: false })).toBe(
      false,
    );
    expect(nodeRedirectEnabled("nonsense")).toBe(true);
  });
});

describe("desktopPageUrl", () => {
  test("keeps the path, query and fragment, and stays on the home", () => {
    expect(
      desktopPageUrl("https://roamgate.example.ts.net", {
        pathname: "/work",
        search: "?item=abc",
        hash: "#roamgate-work=1302cd52",
      }),
    ).toBe(
      "https://roamgate.example.ts.net/work?item=abc&stay=home#roamgate-work=1302cd52",
    );
  });

  test("adds stay=home once, to an empty query too", () => {
    expect(
      desktopPageUrl("https://home.example/", {
        pathname: "/",
        search: "",
        hash: "",
      }),
    ).toBe("https://home.example/?stay=home");
    expect(
      desktopPageUrl("https://home.example", {
        pathname: "/",
        search: "?stay=home",
        hash: "",
      }),
    ).toBe("https://home.example/?stay=home");
  });
});
