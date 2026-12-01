import { Check, ChevronDown, CornerDownRight } from "lucide-react";
import { useRef, useState } from "react";
import {
  type WorkItem,
  type WorkProject,
  workProjectFamily,
  workProjectTree,
} from "../../../shared/work";
import { compareSearchMatches, matchSearch, searchTokens } from "../fuzzyMatch";
import { useSystemBack } from "../systemBack";
import type { WorkScope } from "../workScope";
import {
  ActionList,
  type ActionDefinition,
  useActionListBrowsing,
} from "./ActionList";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";

/** A scope the board can show: every project, or one with its subprojects. */
export type WorkProjectChoice = {
  scope: WorkScope;
  name: string;
  /** Its parent's name: a subproject's items show on its parent's board. */
  parent: string | null;
  depth: number;
  /** Its items not done, its subprojects' too. */
  open: number;
  forYou: number;
};

/**
 * The board's scopes in the picker's order, the one `f` / `F` walk: every
 * project first, then the projects as a tree (a subproject under its
 * parent), each counting its subprojects' items.
 */
export function workProjectChoices(
  projects: readonly WorkProject[],
  items: readonly WorkItem[],
): WorkProjectChoice[] {
  const count = (ids: readonly string[] | null) => {
    const shown = ids
      ? items.filter((item) => ids.includes(item.project))
      : items;
    return {
      open: shown.filter((item) => item.state !== "done").length,
      forYou: shown.filter((item) => item.state === "you").length,
    };
  };
  const names = new Map(projects.map((each) => [each.id, each.name]));
  return [
    {
      scope: null,
      name: "All projects",
      parent: null,
      depth: 0,
      ...count(null),
    },
    ...workProjectTree(projects).map(({ project, depth }) => ({
      scope: project.id,
      name: project.name,
      parent: project.parent ? (names.get(project.parent) ?? null) : null,
      depth,
      ...count(workProjectFamily(projects, project.id)),
    })),
  ];
}

/** The scope `by` steps from `scope` in the choices, around the ends. */
export function stepWorkProject(
  choices: readonly WorkProjectChoice[],
  scope: WorkScope,
  by: number,
): WorkScope {
  if (!choices.length) return scope;
  const at = Math.max(
    0,
    choices.findIndex((each) => each.scope === scope),
  );
  const length = choices.length;
  return choices[(((at + by) % length) + length) % length]!.scope;
}

function choiceDetail(choice: WorkProjectChoice): string {
  return [
    choice.parent ? `in ${choice.parent}` : null,
    `${choice.open} open`,
    choice.forYou ? `${choice.forYou} for you` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

/**
 * The head's project name, a button: it opens the projects, searched as
 * typed (fzf-style), Enter or a tap showing one (`p` opens it from the
 * board's keys).
 */
export function WorkProjectPicker({
  label,
  title,
  choices,
  scope,
  open,
  onOpenChange,
  onChoose,
  onDone,
}: {
  /** The scope's name as the head says it (the workspace's, for its own). */
  label: string;
  title: string;
  choices: readonly WorkProjectChoice[];
  scope: WorkScope;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChoose: (scope: WorkScope) => void;
  /** Closed: the keys back to the board. */
  onDone: () => void;
}) {
  const [search, setSearch] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const browse = useActionListBrowsing(inputRef);
  useSystemBack(open, () => onOpenChange(false), "popup");
  const tokens = searchTokens(search);
  const ranked = tokens.length
    ? choices
        .flatMap((choice) => {
          const match = matchSearch(tokens, [choice.name, choice.parent ?? ""]);
          return match ? [{ choice, match }] : [];
        })
        .sort((left, right) => compareSearchMatches(left.match, right.match))
    : choices.map((choice) => ({ choice, match: null }));
  const actions: ActionDefinition[] = ranked.map(({ choice, match }) => ({
    key: `project:${choice.scope ?? ""}`,
    icon:
      choice.scope === scope ? (
        <Check size={14} aria-hidden="true" />
      ) : choice.depth ? (
        <CornerDownRight size={14} aria-hidden="true" />
      ) : null,
    title: choice.name,
    ...(match?.highlights[0] ? { titleHighlights: match.highlights[0] } : {}),
    detail: choiceDetail(choice),
    run: () => {
      onOpenChange(false);
      onChoose(choice.scope);
    },
  }));
  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (next) setSearch("");
        onOpenChange(next);
      }}
    >
      <PopoverTrigger asChild>
        <button
          type="button"
          className="work-scope-name work-scope-trigger"
          aria-label={`Project: ${label} (p)`}
          title={`${title}: pick another project (p, f / F the next / previous)`}
        >
          <span className="work-scope-label">{label}</span>
          <ChevronDown size={12} aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent
        className="themed-select-content work-project-picker"
        align="start"
        collisionPadding={8}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          inputRef.current?.focus({ preventScroll: true });
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          onDone();
        }}
        onEscapeKeyDown={(event) => event.stopPropagation()}
      >
        <ActionList
          className="work-project-picker-list"
          label="Projects"
          groups={[{ heading: "", actions }]}
          search={search}
          onSearch={(next) => {
            setSearch(next);
            browse.searched();
          }}
          onRun={(action) => action.run?.()}
          placeholder="Search a project: Enter shows it"
          emptyText="No project matches."
          // Ranked already: shown in this order.
          rank={() => 1}
          topResults={false}
          inputRef={inputRef}
          onKeyDown={browse.onKeyDown}
        />
      </PopoverContent>
    </Popover>
  );
}
