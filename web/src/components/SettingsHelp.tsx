import { useState } from "react";
import { Info } from "lucide-react";
import { useSystemBack } from "../systemBack";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";

export function SettingsHelp({
  label,
  description,
  descriptionId,
  className = "configuration-help",
}: {
  label: string;
  description: string;
  descriptionId?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  useSystemBack(open, () => setOpen(false), "popup");
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className={className}
          aria-label={label}
          title={label}
        >
          <Info size={15} aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent
        className="configuration-help-content"
        aria-label={label}
        aria-describedby={descriptionId}
        collisionPadding={12}
      >
        {description}
      </PopoverContent>
    </Popover>
  );
}
