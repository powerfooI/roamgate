import {
  Activity,
  ClipboardList,
  FileDiff,
  FolderTree,
  GitGraph,
  GitPullRequest,
  History,
  type LucideIcon,
} from "lucide-react";
import type { InspectorView } from "../workspaceResource";
import type { ShortcutId } from "../shortcutBindings";

/** The tab strip: each view's name, icon and the shortcut that opens it. */
export const VIEW_TABS: Record<
  InspectorView,
  {
    label: string;
    icon: LucideIcon;
    shortcut?: ShortcutId;
  }
> = {
  files: { label: "Files", icon: FolderTree, shortcut: "files.toggle" },
  changes: { label: "Changes", icon: FileDiff, shortcut: "diff.toggle" },
  commits: { label: "Commits", icon: GitGraph },
  history: { label: "History", icon: History },
  activity: { label: "Activity", icon: Activity, shortcut: "activity.open" },
  work: { label: "Work", icon: ClipboardList, shortcut: "work.board" },
  reviews: {
    label: "Reviews",
    icon: GitPullRequest,
    shortcut: "reviews.inbox",
  },
};
