import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import "./PanelEmptyState.css";

export function PanelEmptyState({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: LucideIcon;
  title: string;
  description: string;
  children?: ReactNode;
}) {
  return (
    <div className="panel-empty-state">
      <Icon size={24} aria-hidden="true" />
      <h3>{title}</h3>
      <p>{description}</p>
      {children && <div>{children}</div>}
    </div>
  );
}
