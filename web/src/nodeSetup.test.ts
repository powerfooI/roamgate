import { describe, expect, test } from "bun:test";
import {
  type NodeSetupLine,
  type NodeStatus,
  nodeLinkLabel,
  parseNodeSetupLine,
  runNodeSetup,
  splitLines,
} from "./nodeSetup";

describe("node setup lines", () => {
  test("steps and the summary are read, anything else is not", () => {
    expect(
      parseNodeSetupLine(
        '{"step":"detect","state":"ok","detail":"darwin-arm64"}',
      ),
    ).toEqual({
      kind: "step",
      step: { step: "detect", state: "ok", detail: "darwin-arm64" },
    });
    expect(
      parseNodeSetupLine(
        '{"summary":{"ok":true,"connection_id":"mac","origin":"https://mac.example.ts.net","version":null,"changed":["home: x"],"message":"up"}}',
      ),
    ).toEqual({
      kind: "summary",
      summary: {
        ok: true,
        connection_id: "mac",
        origin: "https://mac.example.ts.net",
        version: null,
        changed: ["home: x"],
        message: "up",
      },
    });
    expect(parseNodeSetupLine("")).toBeNull();
    expect(parseNodeSetupLine("not json")).toBeNull();
    expect(
      parseNodeSetupLine('{"step":"detect","state":"weird","detail":""}'),
    ).toBeNull();
  });

  test("a stream's chunks are split into whole lines", () => {
    expect(splitLines("", 'a\nb\n{"c"')).toEqual([["a", "b"], '{"c"']);
    expect(splitLines('{"c"', ":1}\n")).toEqual([['{"c":1}'], ""]);
  });

  test("the server's lines reach the form as they come", async () => {
    const body = [
      '{"step":"profile","state":"ok","detail":"mac"}\n{"step":"det',
      'ect","state":"run","detail":"asking"}\n',
      '{"summary":{"ok":false,"connection_id":"mac","origin":null,"version":null,"changed":[],"message":"no"}}',
    ];
    const fetcher = (async (_url: string, init: RequestInit) => {
      expect(
        (init.headers as Record<string, string>)["x-roamgate-node-setup"],
      ).toBe("1");
      const stream = new ReadableStream({
        start(controller) {
          for (const part of body)
            controller.enqueue(new TextEncoder().encode(part));
          controller.close();
        },
      });
      return new Response(stream, { status: 200 });
    }) as unknown as typeof fetch;
    const lines: NodeSetupLine[] = [];
    const summary = await runNodeSetup(
      { target: "mac", check: true },
      (line) => lines.push(line),
      fetcher,
    );
    expect(summary.ok).toBe(false);
    expect(lines.map((line) => line.kind)).toEqual(["step", "step", "summary"]);
  });

  test("a refused setup says why", async () => {
    const fetcher = (async () =>
      new Response(JSON.stringify({ error: "a setup of mac runs already" }), {
        status: 409,
      })) as unknown as typeof fetch;
    await expect(
      runNodeSetup({ target: "mac" }, () => undefined, fetcher),
    ).rejects.toThrow("a setup of mac runs already");
  });
});

describe("node link label", () => {
  const status = (patch: Partial<NodeStatus>): NodeStatus => ({
    id: "mac",
    node_capable: true,
    node: true,
    link: null,
    page: null,
    page_up: null,
    ...patch,
  });

  test("says the link's state", () => {
    expect(nodeLinkLabel(status({ node: false }))).toContain("Off");
    expect(
      nodeLinkLabel(
        status({
          link: { state: "up", version: "0.9.0", reason: null, since: 1 },
        }),
      ),
    ).toBe("Up: node 0.9.0");
    expect(
      nodeLinkLabel(
        status({
          link: {
            state: "fallback",
            version: null,
            reason: "no welcome within 8 s",
            since: 1,
          },
        }),
      ),
    ).toBe("Using the SSH tunnel: no welcome within 8 s");
  });
});
