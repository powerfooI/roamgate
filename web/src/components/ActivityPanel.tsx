import { Activity, Suspense, useEffect, useState } from "react";
import type { ActivityInspectorRequest } from "../activityTimelineOpen";
import { lazyWithReload } from "../lazyWithReload";

const ActivityTimeline = lazyWithReload("activity-timeline", () =>
  import("./ActivityTimeline").then((module) => ({
    default: module.ActivityTimeline,
  })),
);

/** Load on first visit. Switching tabs keeps the date and zoom, but pauses polling. */
export function ActivityPanel({
  visible,
  request,
  standalone,
  onClose,
}: {
  visible: boolean;
  request?: ActivityInspectorRequest;
  standalone?: boolean;
  onClose: () => void;
}) {
  const [visited, setVisited] = useState(false);
  useEffect(() => {
    if (visible) setVisited(true);
  }, [visible]);
  if (!visible && !visited) return null;
  return (
    <Activity mode={visible ? "visible" : "hidden"}>
      <Suspense fallback={null}>
        <ActivityTimeline
          request={request}
          standalone={standalone}
          onClose={onClose}
        />
      </Suspense>
    </Activity>
  );
}
