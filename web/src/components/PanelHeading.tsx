import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import "./PanelHeading.css";

export function PanelHeading({
  icon: Icon,
  title,
  subtitle,
  id,
}: {
  icon: LucideIcon;
  title: string;
  subtitle?: ReactNode;
  id?: string;
}) {
  return (
    <div className="panel-heading">
      <Icon size={18} aria-hidden="true" />
      <div>
        <h2 id={id}>{title}</h2>
        {subtitle && <p>{subtitle}</p>}
      </div>
    </div>
  );
}
