import { useCloseGlobalMenuForDialog } from "./useCloseGlobalMenuForDialog";
import { lazyWithReload } from "../lazyWithReload";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { Suspense, useCallback, useEffect, useRef, useState } from "react";
import {
  ChartGantt,
  Gauge,
  FileSearch,
  MessageCircleQuestionMark,
  PhoneCall,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  Focus,
  Keyboard,
  LogOut,
  Palette,
  Plug,
  RefreshCw,
  SlidersHorizontal,
  Server,
  Settings,
  Speech,
  Wifi,
  ClipboardList,
  GitPullRequest,
} from "lucide-react";
import packageJson from "../../package.json";
import { ACTIVITY_ENTRY, openActivityTimeline } from "../activityTimelineOpen";
import { USAGE_ENTRY, openUsageView } from "../usageViewOpen";
import { ARCHIVE_SEARCH_ENTRY, openArchiveSearch } from "../archiveSearchOpen";
import { MR_REVIEWS_ENTRY, openMrReviews } from "../mrReviewsOpen";
import { openWork, WORK_ENTRY } from "../workOpen";
import { askCompanion, callCompanion } from "../companionCallOpen";
import { voiceFronting } from "../voiceFrontFlag";
import { logoutBrowserSession } from "../api";
import { connectionHttpPath } from "../connectionHttp";
import { isPageHttpOrigin } from "../httpRoute";
import { useLayoutPreferences } from "../layoutPreferences";
import { shortcutLabel, useShortcutPreferences } from "../shortcutPreferences";
import { shallowEqual, store, useStoreSelector } from "../store";
import { useConnectionClient } from "../useConnectionClient";
import type {
  ConfigurationProps,
  ConfigurationTab,
} from "./ConfigurationDialog";
import { OPEN_APP_MENU, OPEN_CONFIGURATION } from "../configurationOpen";
import { ConfigurationLoadingDialog } from "./ConfigurationLoadingDialog";
import { HerdrSetupCard } from "./HerdrSetupCard";
import { MobileSheetHandle } from "./MobileSheetHandle";
import "./ConfigMenu.css";
import { type ComponentPropsWithRef, useLayoutEffect } from "react";

const ConfigurationDialog = lazyWithReload("configuration", () =>
  import("./ConfigurationDialog").then((module) => ({
    default: module.ConfigurationDialog,
  })),
);
const APP_VERSION = packageJson.version;
const RELEASES_URL = "https://github.com/powerfooI/roamgate/releases";
export const CONFIG_MENU_ID = "roamgate-config-menu";

/** The gap between the menu and the button it opens under, and the screen's edges. */
const ANCHOR_GAP = 6;
const VIEWPORT_MARGIN = 8;

/**
 * Where the menu opened from another button (Zen's) goes: under it, its
 * right edge on the button's, kept inside the viewport. Boxes in the
 * viewport's pixels; `zoom` is the page's zoom (the UI scale), which a
 * fixed box's own coordinates are multiplied by.
 */
export function anchoredMenuPosition(
  anchor: { top: number; bottom: number; left: number; right: number },
  menu: { width: number },
  viewport: { width: number; height: number },
  zoom = 1,
) {
  const width = Math.min(menu.width, viewport.width - 2 * VIEWPORT_MARGIN);
  const left = Math.min(
    Math.max(anchor.right - width, VIEWPORT_MARGIN),
    viewport.width - VIEWPORT_MARGIN - width,
  );
  const top = Math.min(anchor.bottom + ANCHOR_GAP, viewport.height / 2);
  return {
    left: left / zoom,
    top: top / zoom,
    maxHeight: (viewport.height - top - VIEWPORT_MARGIN) / zoom,
  };
}

/** The menu's box, in the top bar, or portaled to `portal` (anchored). */
function MenuSurface({
  portal,
  ...props
}: ComponentPropsWithRef<"div"> & { portal: Element | null }) {
  const surface = <div {...props} />;
  return portal ? createPortal(surface, portal) : surface;
}

export function reloadApplicationPage(
  target: Pick<Location, "reload"> = window.location,
) {
  target.reload();
}

type ConfigMenuProps = ConfigurationProps & {
  zenMode: boolean;
  onZenModeChange: (zenMode: boolean) => void;
  onShowShortcuts: () => void;
};

export function ConfigMenu({
  zenMode,
  onZenModeChange,
  onShowShortcuts,
  ...configuration
}: ConfigMenuProps) {
  const s = useStoreSelector(
    (state) => ({
      bridgeStatus: state.bridgeStatus,
      activeConnectionId: state.activeConnectionId,
      defaultConnectionId: state.defaultConnectionId,
      connectionPaused: state.connectionPaused,
      status: state.status,
      updateInfo: state.updateInfo,
      updateInstalling: state.updateInstalling,
    }),
    shallowEqual,
  );
  const connectionClient = useConnectionClient();
  const layout = useLayoutPreferences();
  useShortcutPreferences();
  const updateAvailable = !!s.updateInfo?.update_available;
  const canInstallUpdate = updateAvailable && s.updateInfo?.can_auto_update;
  const updateVersion = s.updateInfo?.latest_version;
  const clientCount =
    !s.connectionPaused && s.status === "connected"
      ? s.bridgeStatus?.clients
      : null;
  const [open, setOpen] = useState(false);
  // The button outside the top bar the menu was opened from (Zen's): the
  // menu opens under it, over everything, and the top bar stays hidden.
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  useCloseGlobalMenuForDialog(open, setOpen);
  const [expanded, setExpanded] = useState(false);
  const [configurationTab, setConfigurationTab] =
    useState<ConfigurationTab | null>(null);
  useEffect(() => {
    const show = (event: Event) => {
      setOpen(false);
      setConfigurationTab(
        (event as CustomEvent<ConfigurationTab>).detail ?? "Appearance",
      );
    };
    window.addEventListener(OPEN_CONFIGURATION, show);
    return () => window.removeEventListener(OPEN_CONFIGURATION, show);
  }, []);
  useEffect(() => {
    // Zen's menu button opens (or closes) this menu without the hidden top
    // bar: under that button, which keeps the focus. Without one, focus goes
    // to the top bar's button, which shows the top bar while it is open.
    const show = (event: Event) => {
      const from = (event as CustomEvent<HTMLElement | null>).detail;
      const anchored = from instanceof HTMLElement ? from : null;
      setExpanded(false);
      setLogoutError("");
      setAnchor(anchored);
      setOpen((value) => !value);
      if (!anchored)
        window.requestAnimationFrame(() =>
          triggerRef.current?.focus({ preventScroll: true }),
        );
    };
    window.addEventListener(OPEN_APP_MENU, show);
    return () => window.removeEventListener(OPEN_APP_MENU, show);
  }, []);
  const [connectionDetailsOpen, setConnectionDetailsOpen] = useState(false);
  const [health, setHealth] = useState<{
    socket?: string;
    auth_required?: boolean;
  } | null>(null);
  const [loggingOut, setLoggingOut] = useState(false);
  const [logoutError, setLogoutError] = useState("");
  const [herdrInfo, setHerdrInfo] = useState<{
    version: string;
    protocol: number;
  } | null>(null);
  const [herdrUnavailable, setHerdrUnavailable] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const anchorRef = useRef<HTMLElement | null>(null);
  anchorRef.current = anchor;
  /** Focus back on the button the menu was opened from. */
  const refocus = useCallback(() => {
    window.requestAnimationFrame(() => {
      const from = anchorRef.current;
      if (from?.isConnected) from.focus({ preventScroll: true });
      else triggerRef.current?.focus();
    });
  }, []);
  const closeMenu = () => {
    setOpen(false);
    refocus();
  };
  const closeConfiguration = useCallback(() => {
    setConfigurationTab(null);
    refocus();
  }, [refocus]);
  // Opened from Zen's button: under it, out of the hidden top bar (a phone
  // keeps its bottom sheet).
  const anchored = open && !!anchor && !layout.mobile;

  useLayoutEffect(() => {
    if (!anchored || !anchor) return;
    const position = () => {
      const menu = dropdownRef.current;
      if (!menu || !anchor.isConnected) return;
      const zoom = Number(getComputedStyle(document.documentElement).zoom) || 1;
      const { left, top, maxHeight } = anchoredMenuPosition(
        anchor.getBoundingClientRect(),
        menu.getBoundingClientRect(),
        { width: window.innerWidth, height: window.innerHeight },
        zoom,
      );
      menu.style.left = `${left}px`;
      menu.style.top = `${top}px`;
      menu.style.maxHeight = `${maxHeight}px`;
    };
    position();
    window.addEventListener("resize", position);
    window.addEventListener("scroll", position, true);
    return () => {
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", position, true);
    };
  }, [anchored, anchor]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setHealth(null);
    setHerdrInfo(null);
    setHerdrUnavailable(false);
    fetch("/api/health", { credentials: "same-origin", cache: "no-store" })
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null)
      .then((info) => {
        if (!cancelled) setHealth(info);
      });
    if (connectionClient.isCurrent()) {
      const url = new URL(
        connectionHttpPath(
          connectionClient.connectionId,
          "/herdr-info",
          connectionClient.serverRuntimeGeneration,
        ),
        window.location.origin,
      );
      if (isPageHttpOrigin(url.origin))
        fetch(url, { credentials: "same-origin", cache: "no-store" })
          .then((r) => (r.ok ? r.json() : null))
          .catch(() => null)
          .then((info) => {
            if (cancelled || !connectionClient.isCurrent()) return;
            if (info) setHerdrInfo(info);
            else setHerdrUnavailable(true);
          });
    }
    const onDown = (event: MouseEvent) => {
      const target = event.target as Node;
      // Zen's menu button toggles the menu itself (OPEN_APP_MENU).
      if (target instanceof Element && target.closest(".zen-island-menu"))
        return;
      if (dropdownRef.current?.contains(target)) return;
      if (ref.current && !ref.current.contains(target)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      refocus();
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey, { capture: true });
    return () => {
      cancelled = true;
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey, { capture: true });
    };
  }, [connectionClient, open, refocus]);

  return (
    <>
      <div className="config-menu" ref={ref}>
        <button
          ref={triggerRef}
          className={`topbar-button menu-button ${open ? "is-active" : ""}`}
          onClick={() => {
            setExpanded(false);
            setLogoutError("");
            setAnchor(null);
            setOpen((value) => !value);
          }}
          aria-label={updateAvailable ? "Menu, update available" : "Menu"}
          aria-controls={open ? CONFIG_MENU_ID : undefined}
          aria-expanded={open}
          aria-haspopup="dialog"
        >
          Menu{updateAvailable ? <span className="menu-update-dot" /> : null}
        </button>
        {open ? (
          <MenuSurface
            portal={
              anchored ? (anchor?.closest(".app") ?? document.body) : null
            }
            id={CONFIG_MENU_ID}
            ref={dropdownRef}
            className={`config-dropdown mobile-sheet${expanded ? " is-expanded" : ""}${anchored ? " is-anchored" : ""}`}
            role="dialog"
            aria-label="Application menu"
          >
            <MobileSheetHandle
              label={
                expanded ? "Show fewer menu options" : "Show more menu options"
              }
              expanded={expanded}
              onExpand={() => setExpanded(true)}
              onCollapse={() => setExpanded(false)}
              onClose={closeMenu}
              onClick={() => setExpanded((value) => !value)}
            />
            <div className="config-dropdown-content">
              <div className="config-summary">
                <div>
                  <strong>Roamgate</strong>
                  <span>Version {APP_VERSION}</span>
                </div>
                <span
                  className={`config-connection-summary status-${s.connectionPaused ? "paused" : s.status}`}
                >
                  <span className="status-dot" />
                  {s.connectionPaused ? "Paused" : s.status}
                  {typeof clientCount === "number"
                    ? ` · ${clientCount} client${clientCount === 1 ? "" : "s"}`
                    : ""}
                </span>
              </div>
              <div className="config-section">
                <ConfigMenuItem
                  icon={<Settings size={15} />}
                  label="Configuration"
                  description="Appearance, behavior, connections, and agent integrations"
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    setConfigurationTab("Appearance");
                  }}
                />
                {voiceFronting() ? (
                  <ConfigMenuItem
                    icon={<PhoneCall size={15} />}
                    label="Call the companion"
                    description={`Talk with the one agent in charge of your sessions${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("companion.call")}`}`}
                    className="config-menu-item-row"
                    onClick={() => {
                      setOpen(false);
                      callCompanion();
                    }}
                  />
                ) : null}
                {voiceFronting() ? (
                  <ConfigMenuItem
                    icon={<MessageCircleQuestionMark size={15} />}
                    label="Ask the companion"
                    description={`Type a question, no call: the answer is written${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("companion.ask")}`}`}
                    className="config-menu-item-row"
                    onClick={() => {
                      setOpen(false);
                      askCompanion();
                    }}
                  />
                ) : null}
                <ConfigMenuItem
                  icon={<ChartGantt size={15} />}
                  label={ACTIVITY_ENTRY.title}
                  description={`${ACTIVITY_ENTRY.detail}${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("activity.open")}`}`}
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    openActivityTimeline();
                  }}
                />
                <ConfigMenuItem
                  icon={<Gauge size={15} />}
                  label={USAGE_ENTRY.title}
                  description={`${USAGE_ENTRY.detail}${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("usage.open")}`}`}
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    openUsageView();
                  }}
                />
                <ConfigMenuItem
                  icon={<FileSearch size={15} />}
                  label={ARCHIVE_SEARCH_ENTRY.title}
                  description={ARCHIVE_SEARCH_ENTRY.detail}
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    openArchiveSearch();
                  }}
                />
                <ConfigMenuItem
                  icon={<GitPullRequest size={15} />}
                  label={MR_REVIEWS_ENTRY.title}
                  description={`${MR_REVIEWS_ENTRY.detail}${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("reviews.inbox")}`}`}
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    openMrReviews();
                  }}
                />
                <ConfigMenuItem
                  icon={<ClipboardList size={15} />}
                  label={WORK_ENTRY.title}
                  description={`${WORK_ENTRY.detail}${layout.mobile ? "" : ` \u00b7 ${shortcutLabel("work.board")}`}`}
                  className="config-menu-item-row"
                  onClick={() => {
                    setOpen(false);
                    openWork();
                  }}
                />
                {layout.mobile ? null : (
                  <ConfigMenuItem
                    icon={<Keyboard size={15} />}
                    label="Shortcut cheat sheet"
                    description={`Read-only overview \u00b7 ${shortcutLabel("shortcuts.show")}`}
                    className="config-menu-item-row"
                    onClick={() => {
                      setOpen(false);
                      onShowShortcuts();
                    }}
                  />
                )}
                <div className="config-preference-row">
                  <span className="config-item-icon">
                    <Focus size={15} />
                  </span>
                  <div className="config-item-copy">
                    <strong>Zen mode</strong>
                    <span>
                      {zenMode ? "Enabled" : "Disabled"}
                      {layout.mobile
                        ? " · only the pane and its message box"
                        : ` · ${shortcutLabel("zen.toggle")}`}
                    </span>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-label="Zen mode"
                    aria-checked={zenMode}
                    className={"settings-switch" + (zenMode ? " is-on" : "")}
                    onClick={() => {
                      onZenModeChange(!zenMode);
                      setOpen(false);
                    }}
                  >
                    <span />
                  </button>
                </div>
              </div>
              <div className="config-section">
                <div className="config-title">Help & updates</div>
                <ConfigMenuItem
                  icon={<ExternalLink size={15} />}
                  label="Changelog"
                  description="Recent changes on GitHub"
                  onClick={() => {
                    setOpen(false);
                    window.open(RELEASES_URL, "_blank", "noopener,noreferrer");
                  }}
                />
                <ConfigMenuItem
                  icon={<RefreshCw size={15} />}
                  label="Reload page"
                  description="Refresh the application"
                  onClick={() => {
                    setOpen(false);
                    reloadApplicationPage();
                  }}
                />
                <ConfigMenuItem
                  icon={<Download size={15} />}
                  label={
                    canInstallUpdate
                      ? s.updateInstalling
                        ? "Updating..."
                        : `Update to ${updateVersion}`
                      : updateAvailable
                        ? `Version ${updateVersion} available`
                        : "Check for updates"
                  }
                  description={
                    canInstallUpdate
                      ? "Install and restart"
                      : updateAvailable
                        ? "Automatic install unavailable"
                        : "Check the release server"
                  }
                  primary={canInstallUpdate}
                  disabled={s.updateInstalling}
                  onClick={() => {
                    setOpen(false);
                    void store.updateOrCheck();
                  }}
                />
              </div>
              <div className="config-section">
                <div className="config-title">Runtime</div>
                <div className="config-runtime-row">
                  <span className="config-item-icon">
                    <Server size={15} />
                  </span>
                  <div className="config-item-copy">
                    <strong>Herdr server</strong>
                    <span>
                      {herdrInfo?.version
                        ? `Version ${herdrInfo.version}`
                        : herdrUnavailable
                          ? "Unavailable"
                          : "Loading server information"}
                    </span>
                  </div>
                  <code>
                    {typeof herdrInfo?.protocol === "number"
                      ? `Protocol ${herdrInfo.protocol}`
                      : "-"}
                  </code>
                </div>
                {herdrUnavailable ? (
                  <HerdrSetupCard
                    key={connectionClient.connectionId}
                    enabled={
                      !s.connectionPaused &&
                      s.activeConnectionId === s.defaultConnectionId
                    }
                    compact
                  />
                ) : null}
                <button
                  type="button"
                  className="config-details-toggle"
                  aria-expanded={connectionDetailsOpen}
                  onClick={() => setConnectionDetailsOpen((value) => !value)}
                >
                  <span className="config-item-icon">
                    <Wifi size={15} />
                  </span>
                  <span>Connection details</span>
                  {connectionDetailsOpen ? (
                    <ChevronDown size={15} />
                  ) : (
                    <ChevronRight size={15} />
                  )}
                </button>
                {connectionDetailsOpen ? (
                  <div className="config-details">
                    <ConfigRow label="URL" value={location.origin} />
                    <ConfigRow label="Socket" value={health?.socket ?? "-"} />
                  </div>
                ) : null}
              </div>
              {health?.auth_required ? (
                <div className="config-section">
                  <ConfigMenuItem
                    icon={<LogOut size={15} />}
                    label={loggingOut ? "Logging out..." : "Log out"}
                    description="End this browser session only"
                    className="config-menu-item-row"
                    disabled={loggingOut}
                    onClick={async () => {
                      setLoggingOut(true);
                      setLogoutError("");
                      try {
                        await logoutBrowserSession();
                      } catch {
                        setLogoutError(
                          "Could not log out. Check your connection and try again.",
                        );
                        setLoggingOut(false);
                      }
                    }}
                  />
                  {logoutError ? (
                    <p className="config-logout-error" role="alert">
                      {logoutError}
                    </p>
                  ) : null}
                </div>
              ) : null}
              {layout.mobile ? (
                <div className="mobile-sheet-more" aria-hidden={!expanded}>
                  <div className="mobile-sheet-more-content">
                    <div className="config-section">
                      <div className="config-title">Quick settings</div>
                      {(
                        [
                          ["Appearance", Palette],
                          ["Behavior", SlidersHorizontal],
                          ["Connection", Server],
                          ["Integrations", Plug],
                          ["Speech", Speech],
                        ] as const
                      ).map(([name, Icon]) => (
                        <ConfigMenuItem
                          key={name}
                          icon={<Icon size={15} />}
                          label={name}
                          onClick={() => {
                            setOpen(false);
                            setConfigurationTab(name);
                          }}
                        />
                      ))}
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          </MenuSurface>
        ) : null}
      </div>
      {/* Escape both topbar120 and the transformed phone app context. This
          includes loading and all Configuration detail dialogs. */}
      {configurationTab
        ? createPortal(
            <Suspense
              fallback={
                <ConfigurationLoadingDialog onClose={closeConfiguration} />
              }
            >
              <ConfigurationDialog
                {...configuration}
                initialTab={configurationTab}
                onClose={closeConfiguration}
              />
            </Suspense>,
            document.body,
          )
        : null}
    </>
  );
}

function ConfigMenuItem({
  icon,
  label,
  description,
  onClick,
  disabled = false,
  primary = false,
  className,
}: {
  icon: ReactNode;
  label: string;
  description?: string;
  onClick: () => void;
  disabled?: boolean;
  primary?: boolean;
  className?: string;
}) {
  return (
    <button
      type="button"
      className={`config-menu-item${primary ? " is-primary" : ""}${className ? ` ${className}` : ""}`}
      onClick={onClick}
      disabled={disabled}
    >
      <span className="config-item-icon">{icon}</span>
      <span className="config-item-copy">
        <strong>{label}</strong>
        {description ? <span>{description}</span> : null}
      </span>
      <ChevronRight size={15} />
    </button>
  );
}
function ConfigRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="config-row">
      <span>{label}</span>
      <code title={value}>{value}</code>
    </div>
  );
}
