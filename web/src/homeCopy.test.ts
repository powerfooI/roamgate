import { expect, test } from "bun:test";
import { roamgateStorage } from "./browserStorage";
import {
  applyHomeExport,
  applyHomeValues,
  copyChangedSomething,
  HOME_COPY_KEY,
  isHomeExport,
  lastHomeCopy,
} from "./homeCopy";
import { homeFrame, memoryStorage } from "./nodePreferencesFrame.testkit";

const NODE = "https://mac.example.ts.net";

test("a first copy takes what the page lacks and keeps what it set", () => {
  const storage = roamgateStorage(
    memoryStorage({
      "roamgate:paneViewDefault": "280",
      "roamgate:reviewDrafts": '{"a":{"k":"mine"}}',
      "roamgate:lastConnection": "mac",
    }),
  );
  const report = applyHomeValues(
    storage,
    {
      paneViews: '{"p1":"chat"}',
      paneViewDefault: "320",
      reviewDrafts: '{"a":{"k":"theirs"},"b":{"k":"desk"}}',
      lastConnection: "desktop",
      theme: "dark",
      taskNotificationTransport: "push",
      "vimKeys.pending": "1",
    },
    false,
  );
  expect(storage.getItem("paneViews")).toBe('{"p1":"chat"}');
  expect(storage.getItem("paneViewDefault")).toBe("280");
  expect(JSON.parse(storage.getItem("reviewDrafts")!)).toEqual({
    a: { k: "mine" },
    b: { k: "desk" },
  });
  expect(storage.getItem("lastConnection")).toBe("mac");
  // Shared live, or the origin's own: left alone.
  expect(storage.getItem("theme")).toBeNull();
  expect(storage.getItem("taskNotificationTransport")).toBeNull();
  expect(storage.getItem("vimKeys.pending")).toBeNull();
  expect(report.copied).toEqual(["paneViews"]);
  expect(report.merged).toEqual(["reviewDrafts"]);
  expect(report.kept).toEqual(["paneViewDefault", "lastConnection"]);
  expect(report.skipped.map(([key]) => key)).toEqual([
    "theme",
    "taskNotificationTransport",
    "vimKeys.pending",
  ]);
});

test("a copy asked for again replaces the page's values with the home's", () => {
  const storage = roamgateStorage(
    memoryStorage({ "roamgate:paneViewDefault": "280", "roamgate:own": "x" }),
  );
  const report = applyHomeValues(
    storage,
    { paneViewDefault: "320", debugLatency: "1" },
    true,
  );
  expect(storage.getItem("paneViewDefault")).toBe("320");
  expect(storage.getItem("own")).toBe("x");
  expect(storage.getItem("debugLatency")).toBeNull();
  expect(report.replaced).toEqual(["paneViewDefault"]);
});

test("the copy is recorded once, and says whether it took anything", async () => {
  const storage = roamgateStorage(memoryStorage());
  expect(lastHomeCopy(storage)).toBeNull();
  const report = await applyHomeExport(
    { values: { paneViews: "{}" }, databases: {} },
    false,
    storage,
  );
  expect(copyChangedSomething(report)).toBe(true);
  expect(lastHomeCopy(storage)?.copied).toEqual(["paneViews"]);
  // Its record is never taken from the home.
  const again = applyHomeValues(storage, { [HOME_COPY_KEY]: '{"at":1}' }, true);
  expect(again.skipped.map(([key]) => key)).toEqual([HOME_COPY_KEY]);
  expect(
    copyChangedSomething(
      await applyHomeExport({ values: {}, databases: {} }, false, storage),
    ),
  ).toBe(false);
});

test("only a well-formed export is taken", () => {
  expect(
    isHomeExport({ values: { a: "1" }, databases: { d: [["k", 1]] } }),
  ).toBe(true);
  for (const bad of [
    null,
    { values: { a: 1 }, databases: {} },
    { values: {}, databases: { d: [["k"]] } },
    { values: [], databases: {} },
  ])
    expect(isHomeExport(bad)).toBe(false);
});

test("the home's frame exports its storage to its node origins only", async () => {
  const home = memoryStorage({
    "roamgate:paneViews": '{"p":"chat"}',
    "roamgate:deleted:zenMode": "1",
    zenMode: "legacy",
    workspacePins: "[]",
  });
  const answers: Array<[unknown, string]> = [];
  const frame = homeFrame(home, [NODE], (message, origin) =>
    answers.push([message, origin]),
  );
  frame.deliver(
    { roamgate: "node-preferences", type: "export" },
    "https://evil.example",
  );
  frame.deliver({ roamgate: "node-preferences", type: "export" }, NODE, {});
  frame.deliver({ roamgate: "node-preferences", type: "export" }, NODE);
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(answers).toHaveLength(1);
  const [message, origin] = answers[0]!;
  expect(origin).toBe(NODE);
  expect(message).toEqual({
    roamgate: "node-preferences",
    type: "export",
    values: { paneViews: '{"p":"chat"}', workspacePins: "[]" },
    databases: {
      "roamgate-draft-images": [],
      "roamgate-agent-history": [],
      "roamgate-review-list": [],
    },
  });
  expect(isHomeExport(message)).toBe(true);
});

test("the home's frame still shares the preferences it is asked for", () => {
  const home = memoryStorage({ "roamgate:theme": "dark" });
  const answers: unknown[] = [];
  const frame = homeFrame(home, [NODE], (message) => answers.push(message));
  frame.deliver(
    { roamgate: "node-preferences", type: "read", keys: ["theme"] },
    NODE,
  );
  frame.deliver(
    {
      roamgate: "node-preferences",
      type: "write",
      values: { theme: "light", other: "x" },
    },
    NODE,
  );
  expect(home.getItem("roamgate:theme")).toBe("light");
  expect(home.getItem("roamgate:other")).toBeNull();
  frame.otherTab("roamgate:theme", "solarized");
  expect(answers).toEqual([
    { roamgate: "node-preferences", type: "values", values: { theme: "dark" } },
    {
      roamgate: "node-preferences",
      type: "values",
      values: { theme: "solarized" },
    },
  ]);
});
