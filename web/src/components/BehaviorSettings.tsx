import { Bell, Download, Keyboard, MessageSquare, Option } from "lucide-react";
import { setDefaultPaneView, useDefaultPaneView } from "../paneView";
import { setVimKeys, useVimKeys } from "../vimKeys";
import { detectShortcutPlatform } from "../shortcutBindings";
import { shallowEqual, store, useStoreSelector } from "../store";
import {
  setTerminalOptionAsMeta,
  useTerminalOptionAsMeta,
} from "../terminalOptionKey";
import { LayoutDashboard } from "lucide-react";
import { setPaneJumpScope, usePaneJumpScope } from "../paneJumpScope";
import { shortcutLabel } from "../shortcutPreferences";

export function BehaviorSettings() {
  const s = useStoreSelector(
    (state) => ({
      taskNotificationPermission: state.taskNotificationPermission,
      taskNotificationsEnabled: state.taskNotificationsEnabled,
      taskNotificationPreferences: state.taskNotificationPreferences,
      taskNotificationTransport: state.taskNotificationTransport,
      taskNotificationBusy: state.taskNotificationBusy,
      automaticUpdateChecksEnabled: state.automaticUpdateChecksEnabled,
    }),
    shallowEqual,
  );
  const optionAsMeta = useTerminalOptionAsMeta();
  const applePlatform = detectShortcutPlatform() === "mac";
  const defaultPaneView = useDefaultPaneView();
  const paneJumpScope = usePaneJumpScope();
  const composerVim = useVimKeys();
  const notificationStatus = s.taskNotificationBusy
    ? "Saving..."
    : s.taskNotificationPermission === "unsupported"
      ? "Unsupported"
      : s.taskNotificationPermission === "denied"
        ? "Blocked by browser permissions"
        : s.taskNotificationsEnabled
          ? s.taskNotificationTransport === "push"
            ? "On · Background push"
            : "On · Active page only"
          : "Off";

  return (
    <>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Download size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Automatic update checks</strong>
          <span>{s.automaticUpdateChecksEnabled ? "Enabled" : "Disabled"}</span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Automatic update checks"
          aria-checked={s.automaticUpdateChecksEnabled}
          className={
            "settings-switch" + (s.automaticUpdateChecksEnabled ? " is-on" : "")
          }
          onClick={() =>
            store.setAutomaticUpdateChecksEnabled(
              !s.automaticUpdateChecksEnabled,
            )
          }
        >
          <span />
        </button>
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <MessageSquare size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Open agents as a chat</strong>
          <span>
            {defaultPaneView === "chat"
              ? "An agent pane shows its chat once the agent starts"
              : "An agent pane shows its terminal"}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Open agents as a chat"
          aria-checked={defaultPaneView === "chat"}
          className={
            "settings-switch" + (defaultPaneView === "chat" ? " is-on" : "")
          }
          onClick={() =>
            setDefaultPaneView(defaultPaneView === "chat" ? "terminal" : "chat")
          }
        >
          <span />
        </button>
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Keyboard size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Vim keys in agent chats</strong>
          <span>
            {composerVim
              ? "Message boxes start in insert mode; :w sends"
              : "Message boxes are plain text boxes"}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Vim keys in agent chats"
          aria-checked={composerVim}
          className={"settings-switch" + (composerVim ? " is-on" : "")}
          onClick={() => setVimKeys(!composerVim)}
        >
          <span />
        </button>
      </div>
      <div className="config-preference-row">
        <span className="config-item-icon">
          <Bell size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Task notifications</strong>
          <span className="config-notification-status">
            {notificationStatus}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Task notifications"
          aria-disabled={s.taskNotificationBusy}
          aria-checked={s.taskNotificationsEnabled}
          className={
            "settings-switch" + (s.taskNotificationsEnabled ? " is-on" : "")
          }
          onClick={() => {
            if (!s.taskNotificationBusy)
              void store.setTaskNotificationsEnabled(
                !s.taskNotificationsEnabled,
              );
          }}
        >
          <span />
        </button>
      </div>
      {s.taskNotificationsEnabled &&
        (
          [
            ["blocked", "Task needs attention"],
            ["completed", "Task completed"],
            [
              "quietWithAndroidApp",
              "Mute Web Push while the Android app is connected",
            ],
          ] as const
        ).map(([kind, label]) => (
          <div className="config-preference-row" key={kind}>
            <div className="config-item-copy">
              <strong>{label}</strong>
            </div>
            <button
              type="button"
              role="switch"
              aria-label={label}
              aria-checked={s.taskNotificationPreferences[kind]}
              aria-disabled={s.taskNotificationBusy}
              className={
                "settings-switch" +
                (s.taskNotificationPreferences[kind] ? " is-on" : "")
              }
              onClick={() => {
                if (!s.taskNotificationBusy)
                  void store.setTaskNotificationPreference(
                    kind,
                    !s.taskNotificationPreferences[kind],
                  );
              }}
            >
              <span />
            </button>
          </div>
        ))}
      <div className="config-preference-row">
        <span className="config-item-icon">
          <LayoutDashboard size={15} />
        </span>
        <div className="config-item-copy">
          <strong>Switch between workspaces</strong>
          <span>
            {`${shortcutLabel("panes.recent")} lists ${
              paneJumpScope === "workspaces"
                ? "one entry per workspace"
                : "recent panes"
            }`}
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-label="Switch between workspaces"
          aria-checked={paneJumpScope === "workspaces"}
          className={
            "settings-switch" + (paneJumpScope === "workspaces" ? " is-on" : "")
          }
          onClick={() =>
            setPaneJumpScope(
              paneJumpScope === "workspaces" ? "panes" : "workspaces",
            )
          }
        >
          <span />
        </button>
      </div>
      {applePlatform ? (
        <div className="config-preference-row">
          <span className="config-item-icon">
            <Option size={15} />
          </span>
          <div className="config-item-copy">
            <strong>Option key as Alt in terminals</strong>
            <span>
              {optionAsMeta
                ? "Option sends Alt-modified keys"
                : "Option types characters such as @, [ and ~"}
            </span>
          </div>
          <button
            type="button"
            role="switch"
            aria-label="Option key as Alt in terminals"
            aria-checked={optionAsMeta}
            className={"settings-switch" + (optionAsMeta ? " is-on" : "")}
            onClick={() => setTerminalOptionAsMeta(!optionAsMeta)}
          >
            <span />
          </button>
        </div>
      ) : null}
    </>
  );
}
