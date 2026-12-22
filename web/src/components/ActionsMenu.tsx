import {
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { ChevronRight } from "lucide-react";
import { observeClampedContextMenu } from "./contextMenuPosition";

export type ActionsMenuItem = {
  key: string;
  label: string;
  /** What the row shows instead of its label's text (a chip); the label
   * stays its name for assistive technology. */
  labelNode?: ReactNode;
  danger?: boolean;
  disabled?: boolean;
  /** Optional leading icon or indicator before the label. */
  leading?: ReactNode;
  /** Right-aligned plain-text detail (shortcut, label). */
  detail?: string;
  /** Right-aligned rich metadata (status badge, compact usage readout). */
  meta?: ReactNode;
  /** A second line under the row (explanation, usage bars). */
  extra?: ReactNode;
  /** Extra class name for row-specific styling. */
  className?: string;
  /** The row's tooltip. */
  title?: string;
  action: () => void;
};

export type ActionsMenuGroup = {
  key?: string;
  label: string;
  /** Optional one-line explanation under the group heading. */
  description?: string;
  /** Omit the group heading (for a standalone footer action). */
  hideTitle?: boolean;
  /** Collapsible disclosure section (expands in place without closing). */
  collapsible?: boolean;
  /** Initial collapsed state when `collapsible` is true (default true). */
  defaultCollapsed?: boolean;
  items: ActionsMenuItem[];
  danger?: boolean;
  className?: string;
};

// Shared anchored popup menu (right-click, long-press, keyboard, toolbar).
// Mirrors the file explorer menu behavior: outside click / Escape / scroll
// closes, arrows navigate, focus returns to the trigger on close.
export function ActionsMenu({
  x,
  y,
  header,
  groups,
  className,
  onClose,
}: {
  x: number;
  y: number;
  header?: {
    title: string;
    subtitle?: string;
    /** A line under the subtitle (the session's account usage). */
    extra?: ReactNode;
  };
  groups: ActionsMenuGroup[];
  className?: string;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const [expanded, setExpanded] = useState<Record<string, boolean>>(() => {
    const initial: Record<string, boolean> = {};
    for (const group of groups) {
      if (group.collapsible) {
        initial[group.key ?? group.label] = group.defaultCollapsed === false;
      }
    }
    return initial;
  });

  useEffect(() => {
    const previousFocus = document.activeElement as HTMLElement | null;
    const close = () => onCloseRef.current();
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close();
    };
    const onScroll = (e: Event) => {
      if (
        ref.current &&
        e.target instanceof Node &&
        ref.current.contains(e.target)
      )
        return;
      close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        close();
        return;
      }
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
      const buttons = Array.from(
        ref.current?.querySelectorAll<HTMLButtonElement>(
          "[role='menuitem']:not(:disabled)",
        ) ?? [],
      );
      const currentIndex = buttons.indexOf(
        document.activeElement as HTMLButtonElement,
      );
      if (!buttons.length || currentIndex < 0) return;
      e.preventDefault();
      const nextIndex =
        e.key === "Home"
          ? 0
          : e.key === "End"
            ? buttons.length - 1
            : e.key === "ArrowDown"
              ? (currentIndex + 1) % buttons.length
              : (currentIndex - 1 + buttons.length) % buttons.length;
      buttons[nextIndex]?.focus();
    };
    const t = setTimeout(() => {
      window.addEventListener("mousedown", onDown);
      window.addEventListener("keydown", onKey);
      window.addEventListener("scroll", onScroll, true);
      ref.current
        ?.querySelector<HTMLButtonElement>("[role='menuitem']:not(:disabled)")
        ?.focus();
    }, 0);
    return () => {
      clearTimeout(t);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", onScroll, true);
      if (previousFocus?.isConnected) {
        previousFocus.focus({ preventScroll: true });
      }
    };
  }, []);

  useLayoutEffect(() => {
    const menu = ref.current;
    if (!menu) return;
    return observeClampedContextMenu(menu, { left: x, top: y });
  }, [x, y]);

  const renderItem = (item: ActionsMenuItem) => (
    <button
      key={item.key}
      type="button"
      className={`context-menu-item${item.danger ? " is-danger" : ""}${item.extra ? " has-extra" : ""}${item.className ? ` ${item.className}` : ""}`}
      title={item.title}
      role="menuitem"
      disabled={item.disabled}
      onClick={() => {
        onClose();
        item.action();
      }}
    >
      <span className="context-menu-item-main">
        {item.leading ? (
          <span className="context-menu-item-leading">{item.leading}</span>
        ) : null}
        <span
          className="context-menu-item-label"
          aria-label={item.labelNode ? item.label : undefined}
        >
          {item.labelNode ?? item.label}
        </span>
      </span>
      {item.meta ? (
        <span className="context-menu-item-detail">{item.meta}</span>
      ) : item.detail ? (
        <span className="context-menu-item-detail">{item.detail}</span>
      ) : null}
      {item.extra ? (
        <span className="context-menu-item-extra">{item.extra}</span>
      ) : null}
    </button>
  );

  return (
    <div
      ref={ref}
      className={`context-menu${header ? " context-menu--grouped" : ""}${className ? ` ${className}` : ""}`}
      style={{ position: "fixed", left: x, top: y, zIndex: 1000 }}
      role="menu"
    >
      {header ? (
        <div className="context-menu-header">
          <strong title={header.title}>{header.title}</strong>
          {header.subtitle ? <small>{header.subtitle}</small> : null}
          {header.extra ? (
            <div className="context-menu-header-extra">{header.extra}</div>
          ) : null}
        </div>
      ) : null}
      {groups.map((group) => {
        const groupKey = group.key ?? group.label;
        const isOpen = group.collapsible
          ? (expanded[groupKey] ?? group.defaultCollapsed === false)
          : true;
        return (
          <div
            key={groupKey}
            className={`context-menu-group${group.danger ? " is-danger" : ""}${group.className ? ` ${group.className}` : ""}`}
          >
            {group.collapsible ? (
              <>
                <button
                  type="button"
                  role="menuitem"
                  className="context-menu-item context-menu-disclosure"
                  aria-expanded={isOpen}
                  onClick={() =>
                    setExpanded((prev) => ({
                      ...prev,
                      [groupKey]: !(
                        prev[groupKey] ?? group.defaultCollapsed === false
                      ),
                    }))
                  }
                >
                  <span className="context-menu-disclosure-head">
                    <span className="context-menu-item-label">
                      {group.label}
                    </span>
                    <ChevronRight
                      size={14}
                      className="context-menu-disclosure-chevron"
                      aria-hidden="true"
                    />
                  </span>
                  {group.description ? (
                    <span className="context-menu-disclosure-desc">
                      {group.description}
                    </span>
                  ) : null}
                </button>
                {isOpen ? (
                  <div className="context-menu-subitems">
                    {group.items.map(renderItem)}
                  </div>
                ) : null}
              </>
            ) : (
              <>
                {!group.hideTitle &&
                (groups.length > 1 || group.description) ? (
                  <div className="context-menu-group-title">{group.label}</div>
                ) : null}
                {group.description ? (
                  <div className="context-menu-group-desc">
                    {group.description}
                  </div>
                ) : null}
                {group.items.map(renderItem)}
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}
