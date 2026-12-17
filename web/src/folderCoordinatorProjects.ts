import { useEffect } from "react";
import {
  type CoordinatorSession,
  staleCoordinatorProjects,
} from "./folderCoordinator";
import { loadWorkBoard, workCall } from "./work";

/**
 * Keeps each group's project naming its coordinator's session when Herdr
 * gives that session a new pane (a Herdr restart): read again when the
 * coordinators' sessions change.
 */
export function useCoordinatorProjects(
  sessions: readonly CoordinatorSession[],
  livePanes: readonly string[],
) {
  const signature = JSON.stringify(sessions);
  const panes = JSON.stringify([...livePanes].sort());
  useEffect(() => {
    const wanted = JSON.parse(signature) as CoordinatorSession[];
    if (!wanted.length) return;
    let live = true;
    const timer = setTimeout(() => {
      void loadWorkBoard()
        .then(async (board) => {
          if (!live) return;
          const stale = staleCoordinatorProjects(
            board.projects,
            wanted,
            new Set(JSON.parse(panes) as string[]),
          );
          for (const { project, address } of stale)
            await workCall("project.set", {
              id: project.id,
              name: project.name,
              coordinator: { session: address },
            });
        })
        .catch(() => {});
    }, 3000);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [signature, panes]);
}
