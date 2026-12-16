import { MoreHorizontal } from "lucide-react";
import { useState } from "react";
import { createPortal } from "react-dom";
import { shortModelName } from "../../../shared/agentModels";
import type { ConnectionClient } from "../api";
import { useSessionProfile } from "../sessionProfiles";
import { useWorkOwnedCount } from "../work";
import { openWork } from "../workOpen";
import { ActionsMenu, type ActionsMenuItem } from "./ActionsMenu";
import type { ChatWork } from "./ChatWork";

/**
 * A phone's chat header keeps the session's name, its state, its subagents
 * and its account: the rest is here, behind ⋯. The model the session runs
 * heads the menu; then search, the session's Work items and Add to Work,
 * Suspend and Refresh.
 */
export function ChatHeaderMore({
  client,
  paneId,
  modelEnabled,
  agentStatus,
  work,
  searchOpen,
  onSearch,
  onSuspend,
  onRefresh,
}: {
  client: ConnectionClient;
  paneId: string;
  /** The pane runs an agent whose transcript may name its model. */
  modelEnabled: boolean;
  agentStatus: string | undefined;
  work: ChatWork | null;
  searchOpen: boolean;
  onSearch: () => void;
  /** Suspend to the shell; null when it cannot now, undefined without it. */
  onSuspend?: (() => void) | null;
  /** Reload the conversation; null while it loads. */
  onRefresh: (() => void) | null;
}) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const profile = useSessionProfile(client, paneId, modelEnabled, agentStatus);
  const model = modelEnabled ? profile.data?.model : undefined;
  const count = useWorkOwnedCount(work?.address ?? null);
  const close = () => setMenu(null);
  const items: ActionsMenuItem[] = [
    {
      key: "search",
      label: searchOpen ? "Close the search" : "Search the conversation",
      action: () => {
        close();
        onSearch();
      },
    },
  ];
  if (work) {
    if (count > 0)
      items.push({
        key: "work-items",
        label: "Work items this session owns",
        detail: `${count} not done`,
        action: () => {
          close();
          openWork({ owner: work.address });
        },
      });
    items.push({
      key: "work-add",
      label: "Add to Work",
      action: () => {
        close();
        work.add();
      },
    });
  }
  if (onSuspend !== undefined)
    items.push({
      key: "suspend",
      label: "Suspend to the shell",
      detail: "fg brings it back",
      disabled: !onSuspend,
      action: () => {
        close();
        onSuspend?.();
      },
    });
  items.push({
    key: "refresh",
    label: "Refresh",
    disabled: !onRefresh,
    action: () => {
      close();
      onRefresh?.();
    },
  });
  return (
    <>
      <button
        type="button"
        className="agent-history-icon agent-chat-more"
        aria-label="More session actions"
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        title="More"
        onClick={(event) => {
          if (menu) {
            close();
            return;
          }
          const rect = event.currentTarget.getBoundingClientRect();
          setMenu({ x: rect.left, y: rect.bottom + 4 });
        }}
      >
        <MoreHorizontal size={16} />
      </button>
      {menu
        ? createPortal(
            <ActionsMenu
              x={menu.x}
              y={menu.y}
              header={
                model
                  ? {
                      title: "Session",
                      subtitle: `Model: ${shortModelName(model)}`,
                    }
                  : undefined
              }
              groups={[
                { key: "session", label: "Session", hideTitle: true, items },
              ]}
              onClose={close}
            />,
            document.body,
          )
        : null}
    </>
  );
}
