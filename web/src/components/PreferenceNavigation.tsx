import { useRef, useState } from "react";
import {
  ArrowLeft,
  Compass,
  History,
  GitBranch,
  Keyboard,
  LayoutDashboard,
  MessagesSquare,
  Mic,
  Palette,
  Plug,
  Search,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  SquareTerminal,
  Users,
  Wifi,
  LockKeyhole,
} from "lucide-react";
import { passwordManagerIgnore } from "../passwordManagerIgnore";
import { ThemedSelect } from "./ThemedSelect";

// Both layouts use the same categories and search terms. Include the words
// people see on individual controls even when the category is named differently.
const sections = [
  {
    name: "Appearance",
    icon: Palette,
    group: "General",
    terms: "theme color accent scale dark light",
  },
  {
    name: "Layout",
    icon: LayoutDashboard,
    group: "General",
    terms: "desktop mobile breakpoint sidebar order flat",
  },
  {
    name: "Terminal",
    icon: SquareTerminal,
    group: "General",
    terms: "font size color theme",
  },
  {
    name: "Behavior",
    icon: SlidersHorizontal,
    group: "General",
    terms:
      "task notifications push updates chat vim workspace switcher option alt",
  },
  {
    name: "Speech",
    icon: Mic,
    group: "General",
    terms: "voice audio dictation microphone",
  },
  {
    name: "Sessions",
    icon: MessagesSquare,
    group: "Agents",
    terms:
      "automatic tab renaming claude conversation mode start stop idle resume restart usage limit fallback delay messages",
  },
  {
    name: "Permissions & trust",
    icon: LockKeyhole,
    group: "Agents",
    terms:
      "trusted folders share approvals timeout deny unanswered reviewer rules auto mode exceptions blocked",
  },
  {
    name: "Profiles & accounts",
    icon: Users,
    group: "Agents",
    terms: "sign in clauth chain usage limits quota claude",
  },
  {
    name: "Integrations",
    icon: Plug,
    group: "Agents",
    terms: "plugins hooks agy maki claude code mod codex install submit keys",
  },
  {
    name: "Keyboard shortcuts",
    icon: Keyboard,
    group: "Input",
    terms: "presets bindings hotkeys",
  },
  {
    name: "Mobile terminal shortcuts",
    icon: Smartphone,
    group: "Input",
    terms: "phone custom keys",
  },
  {
    name: "Models & credentials",
    icon: Compass,
    group: "Ranger",
    terms: "assistant provider api key token",
  },
  {
    name: "Workspace access",
    icon: ShieldCheck,
    group: "Ranger",
    terms: "assistant high permission allowed workspaces",
  },
  {
    name: "Instance",
    icon: Server,
    group: "Server",
    terms:
      "name title suffix worktree command sites scripts copy home node redirect",
  },
  {
    name: "Connection",
    icon: Wifi,
    group: "Server",
    terms: "terminal transport android",
  },
  {
    name: "Automatic branch updates",
    icon: GitBranch,
    group: "Server",
    terms: "sync repositories git merge",
  },
  {
    name: "History & backup",
    icon: History,
    group: "Server",
    terms: "local git commit storage",
  },
] as const;

export type ConfigurationSection = (typeof sections)[number]["name"];

const options = sections.map(({ name, group }) => ({
  value: name,
  label: group === "Ranger" ? `Ranger · ${name}` : name,
}));

// Fuzzy matching across an entire category's keywords makes even short
// queries match most pages. Use the same word matches in both layouts.
function matchSection(value: string, query: string) {
  const item = sections.find(({ name }) => name === value);
  if (!item) return 0;
  const text = [item.group, item.name, item.terms].join(" ").toLowerCase();
  return query
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .every((word) => text.includes(word))
    ? 1
    : 0;
}

function nextIndex(key: string, index: number, count: number) {
  switch (key) {
    case "ArrowDown":
    case "ArrowRight":
      return (index + 1) % count;
    case "ArrowUp":
    case "ArrowLeft":
      return (index + count - 1) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return undefined;
  }
}

export function PreferenceNavigation({
  section,
  onSelect,
  onClose,
}: {
  section: ConfigurationSection;
  onSelect: (section: ConfigurationSection) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const visible = sections.filter(({ name }) => matchSection(name, query));
  const focusItem = (index: number) =>
    list.current?.querySelectorAll("button")[index]?.focus();
  const select = (name: ConfigurationSection) => {
    onSelect(name);
    if (query) {
      setQuery("");
      window.requestAnimationFrame(() =>
        list.current
          ?.querySelector<HTMLButtonElement>("[aria-current]")
          ?.focus(),
      );
    }
  };

  return (
    <aside className="configuration-sidebar">
      <button
        className="configuration-back"
        type="button"
        onClick={onClose}
        aria-label="Back to workspace"
      >
        <ArrowLeft size={16} aria-hidden="true" />
        <span>Back to workspace</span>
        <kbd aria-hidden="true">Esc</kbd>
      </button>
      <nav
        className="configuration-nav"
        aria-label="Preferences"
        onKeyDown={(event) => {
          if (
            event.key === "Escape" &&
            query &&
            !event.nativeEvent.isComposing
          ) {
            event.preventDefault();
            event.stopPropagation();
            setQuery("");
            event.currentTarget.querySelector("input")?.focus();
          }
        }}
      >
        <h2>Preferences</h2>
        <label className="configuration-search">
          <Search size={15} aria-hidden="true" />
          <input
            {...passwordManagerIgnore}
            autoComplete="off"
            placeholder="Search settings"
            aria-label="Search settings"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing || !visible.length) return;
              if (event.key === "Enter" && query.trim()) {
                event.preventDefault();
                select(visible[0].name);
              }
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                focusItem(event.key === "ArrowDown" ? 0 : visible.length - 1);
              }
            }}
          />
        </label>
        <div className="configuration-sections" ref={list}>
          {!visible.length ? <p role="status">No matching settings</p> : null}
          {visible.map(({ name, icon: Icon, group }, index) => (
            <div key={name}>
              {group !== visible[index - 1]?.group ? (
                <div className="configuration-group">{group}</div>
              ) : null}
              <button
                type="button"
                aria-current={section === name ? "page" : undefined}
                onClick={() => select(name)}
                onKeyDown={(event) => {
                  if (
                    event.altKey ||
                    event.metaKey ||
                    event.ctrlKey ||
                    event.shiftKey
                  )
                    return;
                  const next = nextIndex(event.key, index, visible.length);
                  if (next === undefined) return;
                  event.preventDefault();
                  focusItem(next);
                  if (!query) onSelect(visible[next].name);
                }}
              >
                <Icon size={16} aria-hidden="true" />
                {name}
              </button>
            </div>
          ))}
        </div>
      </nav>
      <ThemedSelect
        className="configuration-picker"
        contentClassName="configuration-options"
        aria-label="Preference categories"
        searchPlaceholder="Search settings"
        filter={matchSection}
        emptyText="No matching settings"
        options={options}
        value={section}
        onChange={(name) => onSelect(name as ConfigurationSection)}
      />
    </aside>
  );
}
