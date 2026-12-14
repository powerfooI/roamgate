import { useRef, useState } from "react";
import { useSystemBack } from "../systemBack";
import { Check, ChevronsUpDown, Plus, RotateCcw, Trash2 } from "lucide-react";
import {
  MOBILE_TERMINAL_CUSTOM_SPECIAL_KEYS,
  mobileTerminalKeyCombinationBytes,
  type MobileTerminalKeyCombination,
} from "../mobileTerminalKeyCombination";
import {
  MAX_MOBILE_TERMINAL_SHORTCUTS_PER_ROW,
  MAX_MOBILE_TERMINAL_SIDE_SHORTCUTS,
  MOBILE_TERMINAL_SHORTCUT_OPTIONS,
  defaultMobileTerminalShortcutRows,
  defaultMobileTerminalSideShortcuts,
  mobileTerminalShortcutOption,
  normalizeMobileTerminalShortcutRows,
  normalizeMobileTerminalSideShortcuts,
  type MobileTerminalShortcut,
  type MobileTerminalShortcutAction,
  type MobileTerminalShortcutRows,
  type MobileTerminalShortcutSlot,
  type MobileTerminalSideShortcuts,
} from "../mobileTerminalShortcuts";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "./ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import "./MobileShortcutSettings.css";

const OPTION_GROUPS = ["Control", "Basic", "Navigation", "Modified"] as const;
const US_KEY_ROWS = [
  "1234567890",
  "qwertyuiop",
  "asdfghjkl",
  "zxcvbnm",
  "`-=[]\\",
  ";',./",
];
const BASIC_KEYS = ["Escape", "Tab", "Backspace", "Enter", "Space"];
const EXTRA_KEY_GROUPS = {
  "Navigation keys": MOBILE_TERMINAL_CUSTOM_SPECIAL_KEYS.filter(
    (key) => !BASIC_KEYS.includes(key) && !/^F\d+$/.test(key),
  ),
  "Function keys": MOBILE_TERMINAL_CUSTOM_SPECIAL_KEYS.filter((key) =>
    /^F\d+$/.test(key),
  ),
};
let nextShortcutId = 1;

type SelectedSlot =
  | {
      area: "panel";
      rowIndex: number;
      slotIndex: number;
    }
  | {
      area: "side";
      slotIndex: number;
    };

// Keep only edited slots locally. Other tabs can change the remaining slots
// while this page stays open, including after a previous Save.
type ShortcutEdits = Partial<
  Record<number | "side", Record<number, MobileTerminalShortcutSlot>>
>;

function newShortcut(): MobileTerminalShortcut {
  return {
    id: `custom-${Date.now()}-${nextShortcutId++}`,
    label: "Esc",
    action: "escape",
  };
}

function ShortcutKeySelect({
  value,
  ariaLabel,
  onChange,
}: {
  value: Extract<MobileTerminalShortcutAction, string>;
  ariaLabel: string;
  onChange: (action: MobileTerminalShortcutAction) => void;
}) {
  const currentItemRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [activeValue, setActiveValue] = useState<string>(value);
  const currentOption = mobileTerminalShortcutOption(value);

  const setSelectorOpen = (next: boolean) => {
    setOpen(next);
    setSearch("");
    if (next) setActiveValue(value);
  };

  useSystemBack(open, () => setSelectorOpen(false), "popup");

  return (
    <Popover open={open} onOpenChange={setSelectorOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className={`mobile-shortcut-key-trigger ${open ? "is-open" : ""}`}
          role="combobox"
          aria-expanded={open}
          aria-label={ariaLabel}
        >
          <span>{currentOption?.label}</span>
          <ChevronsUpDown size={13} aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent
        className="mobile-shortcut-key-popover"
        align="start"
        sideOffset={4}
        collisionPadding={12}
        data-mobile-shortcut-key-picker
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          requestAnimationFrame(() => currentItemRef.current?.focus());
        }}
      >
        <Command
          className="mobile-shortcut-key-command"
          loop
          value={activeValue}
          onValueChange={setActiveValue}
        >
          <CommandInput
            value={search}
            onValueChange={setSearch}
            placeholder="Search keys..."
            aria-label="Search terminal keys"
          />
          <CommandList>
            <CommandEmpty>No matching keys.</CommandEmpty>
            {OPTION_GROUPS.map((group) => (
              <CommandGroup heading={group} key={group}>
                {MOBILE_TERMINAL_SHORTCUT_OPTIONS.filter(
                  (option) => option.group === group,
                ).map((option) => {
                  const current = option.id === value;
                  return (
                    <CommandItem
                      ref={current ? currentItemRef : undefined}
                      tabIndex={current ? 0 : -1}
                      className="mobile-shortcut-key-option"
                      value={option.id}
                      keywords={[
                        option.label,
                        option.defaultButtonLabel,
                        group,
                      ]}
                      data-current={current ? "true" : "false"}
                      aria-label={`${option.label}${current ? ", selected" : ""}`}
                      key={option.id}
                      onSelect={() => {
                        onChange(option.id);
                        setSelectorOpen(false);
                      }}
                    >
                      <span>{option.label}</span>
                      <kbd>{option.defaultButtonLabel}</kbd>
                      <Check size={13} aria-hidden="true" />
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

function CustomKeyPicker({
  value,
  onChange,
}: {
  value: MobileTerminalKeyCombination;
  onChange: (action: MobileTerminalKeyCombination) => void;
}) {
  const keyButton = (key: string) => {
    const shiftedKey =
      key.length === 1
        ? String.fromCharCode(
            ...mobileTerminalKeyCombinationBytes({
              key,
              ctrl: false,
              alt: false,
              shift: true,
            }),
          )
        : key;
    return (
      <button
        type="button"
        className="mobile-shortcut-keycap"
        key={key}
        aria-label={`Key ${key.length === 1 ? key.toUpperCase() : key}`}
        aria-pressed={value.key === key || value.key === shiftedKey}
        onClick={() => onChange({ ...value, key })}
      >
        {key.length === 1
          ? value.shift
            ? shiftedKey
            : key.toUpperCase()
          : key
              .replace("Arrow", "")
              .replace("Escape", "Esc")
              .replace("Backspace", "Bksp")
              .replace("Page", "Pg")}
      </button>
    );
  };

  return (
    <div className="mobile-shortcut-custom-fields">
      <div className="mobile-shortcut-keyboard-head">
        <span>US keyboard</span>
        <output aria-label="Selected combination" aria-live="polite">
          {mobileTerminalShortcutOption(value)?.label}
        </output>
      </div>
      <div
        className="mobile-shortcut-modifiers"
        role="group"
        aria-label="Custom key modifiers"
      >
        {(["ctrl", "alt", "shift"] as const).map((modifier) => (
          <button
            type="button"
            className="mobile-shortcut-keycap"
            key={modifier}
            aria-pressed={value[modifier]}
            onClick={() => onChange({ ...value, [modifier]: !value[modifier] })}
          >
            {modifier === "ctrl"
              ? "Ctrl"
              : modifier === "alt"
                ? "Alt"
                : "Shift"}
          </button>
        ))}
      </div>
      <div
        className="mobile-shortcut-keyboard"
        role="group"
        aria-label="US keyboard keys"
      >
        {US_KEY_ROWS.map((row) => (
          <div className="mobile-shortcut-keyboard-row" key={row}>
            {Array.from(row, keyButton)}
          </div>
        ))}
        <div className="mobile-shortcut-keyboard-row mobile-shortcut-basic-keys">
          {BASIC_KEYS.map(keyButton)}
        </div>
      </div>
      <details className="mobile-shortcut-more-keys">
        <summary>More keys</summary>
        {Object.entries(EXTRA_KEY_GROUPS).map(([group, keys]) => (
          <div className="mobile-shortcut-key-group" key={group}>
            <div className="mobile-shortcut-keyboard-head">{group}</div>
            <div
              className="mobile-shortcut-extra-keys"
              role="group"
              aria-label={group}
            >
              {keys.map(keyButton)}
            </div>
          </div>
        ))}
      </details>
    </div>
  );
}

export function MobileShortcutSettings({
  rows,
  sideShortcuts,
  onChange,
  onSideChange,
}: {
  rows: MobileTerminalShortcutRows;
  sideShortcuts: MobileTerminalSideShortcuts;
  onChange: (rows: MobileTerminalShortcutRows) => void;
  onSideChange: (shortcuts: MobileTerminalSideShortcuts) => void;
}) {
  const [edits, setEdits] = useState<ShortcutEdits>({});
  const [selectedSlot, setSelectedSlot] = useState<SelectedSlot | null>(null);
  const [saved, setSaved] = useState(false);
  const draft = rows.map((row, i) => Object.assign([...row], edits[i]));
  const sideDraft = Object.assign([...sideShortcuts], edits.side);

  const resetDraft = () => {
    setSaved(false);
    setEdits({});
    setSelectedSlot(null);
  };

  const editSlot = (slot: SelectedSlot, value: MobileTerminalShortcutSlot) => {
    const row = slot.area === "side" ? "side" : slot.rowIndex;
    setEdits((current) => ({
      ...current,
      [row]: { ...current[row], [slot.slotIndex]: value },
    }));
  };

  const shortcutAt = (slot: SelectedSlot) =>
    slot.area === "side"
      ? sideDraft[slot.slotIndex]
      : draft[slot.rowIndex][slot.slotIndex];

  const selectSlot = (slot: SelectedSlot) => {
    setSaved(false);
    if (!shortcutAt(slot)) editSlot(slot, newShortcut());
    setSelectedSlot(slot);
  };

  const selectedShortcut = selectedSlot ? shortcutAt(selectedSlot) : null;
  const updateSelectedShortcut = (
    update: (shortcut: MobileTerminalShortcut) => MobileTerminalShortcut,
  ) => {
    if (selectedSlot && selectedShortcut)
      editSlot(selectedSlot, update(selectedShortcut));
  };

  const clearSelectedSlot = () => {
    if (selectedSlot) editSlot(selectedSlot, null);
    setSelectedSlot(null);
  };

  const updateSelectedAction = (action: MobileTerminalShortcutAction) => {
    const nextOption = mobileTerminalShortcutOption(action);
    updateSelectedShortcut((current) => ({
      ...current,
      action,
      label:
        !current.label.trim() ||
        current.label ===
          mobileTerminalShortcutOption(current.action)?.defaultButtonLabel
          ? (nextOption?.defaultButtonLabel ?? current.label)
          : current.label,
    }));
  };

  const customAction =
    selectedShortcut && typeof selectedShortcut.action === "object"
      ? selectedShortcut.action
      : null;
  const invalidCombinations = [
    ...draft.flatMap((row, rowIndex) =>
      row.map(
        (shortcut, slotIndex) =>
          [shortcut, `Row ${rowIndex + 1}, slot ${slotIndex + 1}`] as const,
      ),
    ),
    ...sideDraft.map(
      (shortcut, slotIndex) =>
        [shortcut, `Right-side slot ${slotIndex + 1}`] as const,
    ),
  ].flatMap(([shortcut, location]) =>
    shortcut &&
    typeof shortcut.action === "object" &&
    !mobileTerminalKeyCombinationBytes(shortcut.action).length
      ? [`${location}: ${mobileTerminalShortcutOption(shortcut.action)?.label}`]
      : [],
  );

  return (
    <div className="mobile-shortcut-settings">
      <div className="mobile-shortcut-slot-board" aria-label="Shortcut slots">
        {draft.map((row, rowIndex) => (
          <section className="mobile-shortcut-slot-row" key={`row-${rowIndex}`}>
            <div className="mobile-shortcut-slot-row-label">
              <strong>Row {rowIndex + 1}</strong>
              <span>
                {row.filter(Boolean).length} /{" "}
                {MAX_MOBILE_TERMINAL_SHORTCUTS_PER_ROW}
              </span>
            </div>
            <div className="mobile-shortcut-slot-grid">
              {row.map((shortcut, slotIndex) => {
                const selected =
                  selectedSlot?.area === "panel" &&
                  selectedSlot.rowIndex === rowIndex &&
                  selectedSlot.slotIndex === slotIndex;
                const option = shortcut
                  ? mobileTerminalShortcutOption(shortcut.action)
                  : null;
                return (
                  <button
                    type="button"
                    className={`mobile-shortcut-slot ${
                      shortcut ? "is-filled" : "is-empty"
                    } ${selected ? "is-selected" : ""}`}
                    aria-label={
                      shortcut
                        ? `Edit row ${rowIndex + 1} slot ${slotIndex + 1}, ${shortcut.label}, ${option?.label ?? "Unknown key"}`
                        : `Add button to row ${rowIndex + 1} slot ${slotIndex + 1}`
                    }
                    aria-pressed={selected}
                    title={
                      shortcut
                        ? `${shortcut.label} · ${option?.label ?? "Unknown key"}`
                        : `Add button to slot ${slotIndex + 1}`
                    }
                    onClick={() =>
                      selectSlot({ area: "panel", rowIndex, slotIndex })
                    }
                    key={`slot-${rowIndex}-${slotIndex}`}
                  >
                    {shortcut ? (
                      <>
                        <strong>{shortcut.label}</strong>
                        <span>{option?.label ?? "Unknown key"}</span>
                      </>
                    ) : (
                      <>
                        <Plus size={15} aria-hidden="true" />
                        <span>{slotIndex + 1}</span>
                      </>
                    )}
                  </button>
                );
              })}
            </div>
          </section>
        ))}
      </div>

      <section
        className="mobile-shortcut-side-board"
        aria-label="Right-side shortcut slots"
      >
        <div className="mobile-shortcut-side-head">
          <div>
            <strong>Right-side buttons</strong>
            <span>Original Up / Dn position, top to bottom</span>
          </div>
          <span>
            {sideDraft.filter(Boolean).length} /{" "}
            {MAX_MOBILE_TERMINAL_SIDE_SHORTCUTS}
          </span>
        </div>
        <div className="mobile-shortcut-side-grid">
          {sideDraft.map((shortcut, slotIndex) => {
            const selected =
              selectedSlot?.area === "side" &&
              selectedSlot.slotIndex === slotIndex;
            const option = shortcut
              ? mobileTerminalShortcutOption(shortcut.action)
              : null;
            return (
              <button
                type="button"
                className={`mobile-shortcut-slot mobile-shortcut-side-slot ${
                  shortcut ? "is-filled" : "is-empty"
                } ${selected ? "is-selected" : ""}`}
                aria-label={
                  shortcut
                    ? `Edit side slot ${slotIndex + 1}, ${shortcut.label}, ${option?.label ?? "Unknown key"}`
                    : `Add button to side slot ${slotIndex + 1}`
                }
                aria-pressed={selected}
                title={
                  shortcut
                    ? `${shortcut.label} · ${option?.label ?? "Unknown key"}`
                    : `Add side button ${slotIndex + 1}`
                }
                onClick={() => selectSlot({ area: "side", slotIndex })}
                key={`side-slot-${slotIndex}`}
              >
                {shortcut ? (
                  <>
                    <strong>{shortcut.label}</strong>
                    <span>{option?.label ?? "Unknown key"}</span>
                  </>
                ) : (
                  <>
                    <Plus size={15} aria-hidden="true" />
                    <span>{slotIndex + 1}</span>
                  </>
                )}
              </button>
            );
          })}
        </div>
      </section>

      <section
        className={`mobile-shortcut-slot-editor ${
          selectedShortcut ? "is-active" : ""
        }`}
      >
        {selectedShortcut && selectedSlot ? (
          <>
            <div className="mobile-shortcut-slot-editor-head">
              <div>
                <strong>
                  {selectedSlot.area === "side"
                    ? `Right-side slot ${selectedSlot.slotIndex + 1}`
                    : `Row ${selectedSlot.rowIndex + 1}, slot ${selectedSlot.slotIndex + 1}`}
                </strong>
                <span>Edit this button in place</span>
              </div>
              <button
                type="button"
                className="ghost is-danger"
                onClick={clearSelectedSlot}
              >
                <Trash2 size={14} />
                Clear slot
              </button>
            </div>
            <div
              className="mobile-shortcut-mode"
              role="group"
              aria-label="Shortcut type"
            >
              <button
                type="button"
                aria-pressed={!customAction}
                onClick={() => {
                  if (customAction) updateSelectedAction("escape");
                }}
              >
                Preset
              </button>
              <button
                type="button"
                aria-pressed={!!customAction}
                onClick={() => {
                  if (!customAction)
                    updateSelectedAction({
                      key: "x",
                      ctrl: true,
                      alt: false,
                      shift: false,
                    });
                }}
              >
                Custom keyboard
              </button>
            </div>
            <div className="mobile-shortcut-slot-editor-fields">
              <label>
                <span>Label</span>
                <input
                  value={selectedShortcut.label}
                  maxLength={10}
                  aria-label={
                    selectedSlot.area === "side"
                      ? `Side slot ${selectedSlot.slotIndex + 1} label`
                      : `Row ${selectedSlot.rowIndex + 1} slot ${selectedSlot.slotIndex + 1} label`
                  }
                  onChange={(event) =>
                    updateSelectedShortcut((current) => ({
                      ...current,
                      label: event.target.value,
                    }))
                  }
                />
              </label>
              {typeof selectedShortcut.action === "string" ? (
                <div className="mobile-shortcut-field">
                  <span>Key</span>
                  <ShortcutKeySelect
                    value={selectedShortcut.action}
                    ariaLabel={
                      selectedSlot.area === "side"
                        ? `Side slot ${selectedSlot.slotIndex + 1} key`
                        : `Row ${selectedSlot.rowIndex + 1} slot ${selectedSlot.slotIndex + 1} key`
                    }
                    onChange={updateSelectedAction}
                  />
                </div>
              ) : null}
              {customAction ? (
                <CustomKeyPicker
                  value={customAction}
                  onChange={updateSelectedAction}
                />
              ) : null}
            </div>
          </>
        ) : (
          <div className="mobile-shortcut-slot-editor-empty">
            Select a filled button to edit it, or select an empty + slot to add
            one.
          </div>
        )}
      </section>

      {invalidCombinations.length > 0 ? (
        <div className="mobile-shortcut-error" role="alert">
          {invalidCombinations.map((combination) => (
            <p key={combination}>
              {combination} cannot be sent with the current terminal encoding.
            </p>
          ))}
          <p>Change the key or modifiers before saving.</p>
        </div>
      ) : null}
      <details className="mobile-shortcut-help">
        <summary>How shortcuts work</summary>
        <p>
          Each button sends one key combination, with no extra Enter. Shift uses
          US key symbols. Ctrl+letter ignores case; some combinations share the
          same bytes (Ctrl+I/Tab, Ctrl+M/Enter). Alt sends an Escape prefix.
          Modified Enter needs application support. Custom PageUp/PageDown sends
          keys to the application; the presets scroll history. Buttons bypass
          browser keyboard shortcuts, but the terminal application decides how
          to handle them. Some Ctrl+number/symbol combinations, Ctrl/Alt+Tab,
          Ctrl/Shift+Escape, and Shift+Backspace cannot be encoded. Cmd/Meta,
          text macros, and multi-step sequences are not supported.
        </p>
      </details>

      <div className="modal-actions mobile-shortcuts-actions">
        <button
          type="button"
          className="ghost mobile-shortcuts-restore"
          onClick={() => {
            setSaved(false);
            const [first, second] = defaultMobileTerminalShortcutRows();
            setEdits({
              0: first,
              1: second,
              side: defaultMobileTerminalSideShortcuts(),
            });
            setSelectedSlot(null);
          }}
        >
          <RotateCcw size={14} />
          Restore defaults
        </button>
        <span role="status">{saved ? "Shortcuts saved." : null}</span>
        <button type="button" className="ghost" onClick={resetDraft}>
          Cancel
        </button>
        <button
          type="button"
          disabled={invalidCombinations.length > 0}
          onClick={() => {
            const nextRows = normalizeMobileTerminalShortcutRows(draft);
            const nextSide = normalizeMobileTerminalSideShortcuts(sideDraft);
            onChange(nextRows);
            onSideChange(nextSide);
            setEdits({});
            setSaved(true);
            setSelectedSlot(null);
          }}
        >
          Save shortcuts
        </button>
      </div>
    </div>
  );
}
