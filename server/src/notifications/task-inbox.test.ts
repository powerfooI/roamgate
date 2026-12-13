import { expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createTaskInbox } from "./task-inbox";

test("task history survives reopening, expires, and routes against the current connection", async () => {
  const directory = mkdtempSync(join(tmpdir(), "roamgate-inbox-"));
  const path = join(directory, "inbox.sqlite");
  let now = 30 * 60 * 60 * 1_000;
  const first = createTaskInbox(
    () => path,
    () => now,
  );
  const second = createTaskInbox(
    () => path,
    () => now,
  );
  const alpha = {
    connectionId: "alpha",
    fingerprint: "host-a",
    connectionLabel: "Alpha",
  };
  const beta = {
    connectionId: "beta",
    fingerprint: "host-b",
    connectionLabel: "Beta",
  };
  const event = { agent: "Codex", workspaceId: "w1", paneId: "w1:p1" };
  try {
    await first.add(
      { ...event, terminalId: "term-a", kind: "completed" },
      alpha,
      now,
    );
    await second.add(
      { ...event, terminalId: "term-b", kind: "blocked" },
      beta,
      now + 1,
    );
    await second.add(
      { agent: "Agent", kind: "completed", title: "Custom notification" },
      alpha,
      now + 2,
    );
    first.close();
    if (process.platform !== "win32")
      expect(statSync(path).mode & 0o777).toBe(0o600);

    const entries = first.list((_connectionId, fingerprint) =>
      fingerprint === "host-a" ? 7 : undefined,
    );
    expect(
      entries.map(({ connectionLabel, kind }) => [connectionLabel, kind]),
    ).toEqual([
      ["Alpha", "completed"],
      ["Beta", "blocked"],
      ["Alpha", "completed"],
    ]);
    expect(entries.map(({ target }) => target)).toEqual([
      null,
      null,
      {
        connectionId: "alpha",
        runtimeGeneration: 7,
        workspaceId: "w1",
        paneId: "w1:p1",
        terminalId: "term-a",
      },
    ]);
    expect(entries[2]).not.toHaveProperty("fingerprint");
    now += 24 * 60 * 60 * 1_000 + 1;
    expect(second.list(() => 10).map(({ title }) => title)).toEqual([
      "Custom notification",
    ]);
  } finally {
    first.close();
    second.close();
    rmSync(directory, { force: true, recursive: true });
  }
});

test("task receipts persist while optional metadata reads are pending", async () => {
  const directory = mkdtempSync(join(tmpdir(), "roamgate-inbox-"));
  const inbox = createTaskInbox(() => join(directory, "inbox.sqlite"));
  const event = {
    kind: "blocked",
    agent: "Codex",
    workspaceId: "w1",
    paneId: "w1:p1",
  } as const;
  const source = {
    connectionId: "alpha",
    fingerprint: "host-a",
    connectionLabel: "Alpha",
  };
  const metadata = { workspaceLabel: "Alpha workspace", terminalId: "term-a" };
  try {
    const receivedAt = Date.now();
    const pending = Promise.withResolvers<typeof metadata>();
    const enriched = inbox.add(
      event,
      source,
      receivedAt,
      () => pending.promise,
    );
    const [before] = inbox.list(() => 1);
    expect(before).toMatchObject({
      receivedAt,
      workspaceLabel: null,
      target: null,
    });
    pending.resolve(metadata);
    await enriched;
    expect(inbox.list(() => 1)).toMatchObject([
      {
        id: before!.id,
        receivedAt,
        workspaceLabel: metadata.workspaceLabel,
        target: { terminalId: metadata.terminalId },
      },
    ]);

    const interrupted = Promise.withResolvers<typeof metadata>();
    const finishing = inbox.add(
      event,
      source,
      receivedAt + 1,
      () => interrupted.promise,
    );
    inbox.close();
    const afterRestart = inbox.list(() => 1);
    expect(
      afterRestart.map(({ receivedAt, workspaceLabel }) => [
        receivedAt,
        workspaceLabel,
      ]),
    ).toEqual([
      [receivedAt + 1, null],
      [receivedAt, metadata.workspaceLabel],
    ]);
    interrupted.resolve(metadata);
    await finishing;
    expect(inbox.list(() => 1)).toEqual(afterRestart);
  } finally {
    inbox.close();
    rmSync(directory, { force: true, recursive: true });
  }
});

test("read state migrates existing receipts and is shared across inbox clients", async () => {
  const directory = mkdtempSync(join(tmpdir(), "roamgate-inbox-"));
  const path = join(directory, "inbox.sqlite");
  let now = 30 * 60 * 60 * 1_000;
  const first = createTaskInbox(
    () => path,
    () => now,
  );
  const second = createTaskInbox(
    () => path,
    () => now,
  );
  const source = {
    connectionId: "alpha",
    fingerprint: "host-a",
    connectionLabel: "Alpha",
  };
  try {
    await first.add({ agent: "Codex", kind: "completed" }, source, now);
    first.close();
    using legacy = new Database(path);
    legacy.exec("ALTER TABLE events DROP COLUMN isRead");

    expect(second.unreadCount()).toBe(1);
    const [entry] = first.list(() => undefined);
    expect(entry).toMatchObject({ read: false, target: null });
    first.markRead(entry!.id);
    second.markRead(entry!.id);
    expect(second.unreadCount()).toBe(0);
    expect(second.list(() => undefined)).toEqual([{ ...entry!, read: true }]);

    await second.add({ agent: "Codex", kind: "blocked" }, source, now);
    first.close();
    expect(first.unreadCount()).toBe(1);
    expect(first.list(() => undefined).map(({ read }) => read)).toEqual([
      false,
      true,
    ]);
    now += 24 * 60 * 60 * 1_000;
    expect(second.unreadCount()).toBe(0);
    expect(second.list(() => undefined)).toEqual([]);
  } finally {
    first.close();
    second.close();
    rmSync(directory, { force: true, recursive: true });
  }
});
