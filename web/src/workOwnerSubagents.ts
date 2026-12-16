import { useEffect, useMemo, useState } from "react";
import type { WorkItem } from "../../shared/work";
import { type AgentTask, taskElapsed, taskStatusLabel } from "./agentTasks";
import { bridge } from "./api";
import { findSubagentTask, subagentName } from "./components/SubagentTree";
import { workCall } from "./work";

const POLL_MS = 10_000;

/** Where a Work item's owner runs, as the server says (`owner_target`). */
type OwnerTarget = {
  connectionId: string;
  runtimeGeneration: number;
  workspaceId: string;
  paneId: string;
};

/**
 * The subagent a Work item's owner names, as its session reports it:
 * found (its task, as the session's subagent tree has it), gone (the
 * session's tasks no longer have it), or unknown (the session is not
 * running, or not read yet).
 */
export type OwnerSubagent =
  | { state: "found"; task: AgentTask }
  | { state: "gone" | "unknown" };

const UNKNOWN: OwnerSubagent = { state: "unknown" };

/** The tasks of the sessions owning these items' subagents, read again while shown. */
export function useOwnerSubagents(
  items: readonly WorkItem[],
  enabled: boolean,
): ReadonlyMap<string, OwnerSubagent> {
  // One read per session: an item of it says where it runs.
  const bySession = new Map<string, string>();
  for (const item of items)
    if (item.owner?.task && !bySession.has(item.owner.session))
      bySession.set(item.owner.session, item.id);
  const sessionsKey = [...bySession]
    .map(([session, item]) => `${session}\u0000${item}`)
    .sort()
    .join("\u0001");
  const [tasksBySession, setTasksBySession] = useState<
    ReadonlyMap<string, AgentTask[] | null>
  >(new Map());

  useEffect(() => {
    if (!enabled || !sessionsKey) return;
    const sessions = sessionsKey
      .split("\u0001")
      .map((entry) => entry.split("\u0000") as [string, string]);
    let live = true;
    let timer: number | undefined;
    const targets = new Map<string, OwnerTarget | null>();
    const load = async () => {
      if (document.hidden) {
        timer = window.setTimeout(load, POLL_MS);
        return;
      }
      const next = new Map<string, AgentTask[] | null>();
      await Promise.all(
        [...sessions].map(async ([session, item]) => {
          try {
            if (!targets.has(session)) {
              const { target } = await workCall<{
                target: OwnerTarget | null;
              }>("owner_target", { item });
              targets.set(session, target ?? null);
            }
            const target = targets.get(session);
            if (!target) {
              next.set(session, null);
              return;
            }
            const result = (await bridge
              .connection(target.connectionId, target.runtimeGeneration)
              .call(
                "agent_tasks.get",
                { pane_id: target.paneId, workspace_id: target.workspaceId },
                undefined,
                { lane: "background" },
              )) as { tasks?: AgentTask[] };
            next.set(session, result.tasks ?? []);
          } catch {
            // Not readable now: unknown, read again on the next round.
            targets.delete(session);
            next.set(session, null);
          }
        }),
      );
      if (!live) return;
      setTasksBySession(next);
      timer = window.setTimeout(load, POLL_MS);
    };
    void load();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [enabled, sessionsKey]);

  return useMemo(() => {
    const byItem = new Map<string, OwnerSubagent>();
    for (const item of items) {
      const owner = item.owner;
      if (!owner?.task) continue;
      const tasks = tasksBySession.get(owner.session);
      if (!tasks) {
        byItem.set(item.id, UNKNOWN);
        continue;
      }
      const task = findSubagentTask(tasks, owner.task);
      byItem.set(item.id, task ? { state: "found", task } : { state: "gone" });
    }
    return byItem;
  }, [items, tasksBySession]);
}

/** How the owner's chip names it, in its tooltip. */
export function ownerSubagentTitle(
  owner: NonNullable<WorkItem["owner"]>,
  subagent: OwnerSubagent | undefined,
  now = Date.now(),
): string {
  if (!owner.task) return owner.session;
  if (subagent?.state === "found") {
    const { task } = subagent;
    const elapsed = taskElapsed(task, now);
    return `Subagent "${subagentName(task)}" of ${owner.session}: ${taskStatusLabel(task)}${elapsed ? ` ${elapsed}` : ""}. Open its chat`;
  }
  if (subagent?.state === "gone")
    return `Subagent ${owner.task} of ${owner.session}: no longer in the session's tasks`;
  return `Subagent ${owner.task} of ${owner.session}. Open its chat`;
}
