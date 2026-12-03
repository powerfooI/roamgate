import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Cpu, Gauge, TriangleAlert } from "lucide-react";
import { shortModelName } from "../../../shared/agentModels";
import { ModelLabel } from "./ModelChip";
import type { ConnectionClient } from "../api";
import {
  activeLimit,
  modelTitle,
  resetTime,
  retrySession,
  usageSummary,
  useSessionProfile,
} from "../sessionProfiles";
import { ActionsMenu, type ActionsMenuGroup } from "./ActionsMenu";
import { UsageMeter } from "./UsageMeter";
import { type AccountUsageBoard, useAccountUsage } from "../accountUsage";
import { authWords, type MenuMeter, menuMeter } from "../usageView";
import { openUsageView } from "../usageViewOpen";
import type { SessionProfile } from "../sessionProfiles";
import { useLimitPause } from "../limitPauses";
import { shortcutLabel } from "../shortcutPreferences";
import {
  accountTitle,
  runningWords,
  type SessionAccount,
  sessionAccountOf,
  useSessionAccounts,
} from "../sessionAccounts";
import "./ProfileChip.css";

/**
 * The pane session's agent profile, compact enough for a chat's header
 * row: a chip with its model when it is not the default (so the user sees
 * what they spend on), or with `showModel` the model it runs whatever the
 * profile (a terminal's, whose chat header does not say it; a lone
 * profile's chip then only says it), a "Run with:" menu for the other
 * profiles, and,
 * when the session stopped on a usage limit, "Limit · 5:20 PM" (the whole
 * message in its title; its menu offers Retry and Continue with each
 * profile) and a short "Use <profile>" for the likeliest one.
 */
export function ProfileChip({
  client,
  paneId,
  enabled,
  agentStatus,
  showModel = false,
  onError,
}: {
  client: ConnectionClient;
  paneId: string;
  /** The pane runs a Claude (terminal or conversation mode). */
  enabled: boolean;
  agentStatus: string | undefined;
  /** Say the model the session runs (the pane shows its terminal). */
  showModel?: boolean;
  onError?: (message: string) => void;
}) {
  const profile = useSessionProfile(client, paneId, enabled, agentStatus);
  const account = sessionAccountOf(
    useSessionAccounts(),
    client.connectionId,
    paneId,
  );
  // Paused by the limit: its own chip says so; the menu keeps its choices.
  const paused = !!useLimitPause(client.connectionId, paneId);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const chipRef = useRef<HTMLButtonElement | null>(null);
  const room = usePaneRoom(chipRef);
  const data = profile.data;
  if (!enabled || !data?.session_id) return null;
  const model = showModel && data.model ? shortModelName(data.model) : null;
  if (data.profiles.length < 2)
    return model ? (
      <span
        className="terminal-pane-action profile-chip is-labelled is-model"
        title={modelTitle(data)}
        aria-label={`Model: ${model}`}
      >
        <Cpu size={14} aria-hidden="true" />
        <ModelLabel label={model} />
      </span>
    ) : null;
  const current = data.profile ?? data.default;
  const notDefault = current !== data.default;
  const others = data.profiles.filter((each) => each.name !== current);
  const limit = activeLimit(profile);
  // The likeliest way on: back to the default, else the first other.
  const next =
    others.find((each) => each.default && notDefault) ?? others[0] ?? null;
  const report = (result: { ok: boolean; reason?: string }) => {
    if (!result.ok && result.reason) onError?.(result.reason);
  };
  const run = (name: string, afterLimit: boolean) => {
    void profile
      .switchTo(name, afterLimit ? limit?.resets_at : null)
      .then(report);
  };
  const retry = () => void retrySession(client, paneId).then(report);
  const open = (event: React.MouseEvent<HTMLElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    setMenu({ x: rect.left, y: rect.bottom + 4 });
  };
  // Exact figures when the session runs Roamgate's Claude mod.
  const usage = usageSummary(data.usage);
  const resets = limit ? resetTime(limit) : "";
  const limitTitle = limit
    ? `${limit.message}${resets ? `\nResets ${resets} here.` : ""}`
    : "";
  // Said when it names an account, or an agent the profile does not (agy).
  const saysRunning = !!account?.account || account?.agent === "agy";
  const shown = profileParts(
    room,
    !!limit && !paused,
    !!next,
    notDefault || !!profile.switching || !!model || saysRunning,
  );
  const label = !shown.chipLabel
    ? null
    : profile.switching
      ? `${profile.switching}...`
      : (model ?? (notDefault ? (data.label ?? current) : null));
  // The account it runs on: "Claude · work" (just the account at phone
  // width), when no switch or model says something else.
  const running = runningWords(account);
  const accountShown =
    shown.chipLabel && !profile.switching && !model && running && saysRunning
      ? running.agent
      : "";
  const menuInput: Omit<ProfileMenuInput, "board"> = {
    data,
    current,
    usage: usage ?? "",
    account,
    limitResets: limit ? resets : null,
    switching: !!profile.switching,
    close: () => setMenu(null),
    actions: {
      retry,
      run: (name, afterLimit) => run(name, afterLimit),
      pin: (pinned) => void profile.pin(pinned).then(report),
      move: (name) => void profile.switchTo(name, null, true).then(report),
      openUsage: openUsageView,
    },
  };
  return (
    <>
      {limit && !paused ? (
        <>
          <button
            type="button"
            className="terminal-pane-action is-labelled profile-limit"
            title={limitTitle}
            aria-label={`Usage limit hit${resets ? `, resets ${resets}` : ""}: options`}
            aria-haspopup="menu"
            onClick={open}
          >
            <TriangleAlert size={13} aria-hidden="true" />
            {shown.limitLabel ? (
              <span>{resets ? `Limit · ${resets}` : "Limit"}</span>
            ) : null}
          </button>
          {next && shown.next ? (
            <button
              type="button"
              className="terminal-pane-action is-labelled profile-next"
              title={`Continue with ${next.name}${next.label !== next.name ? ` (${next.label})` : ""}`}
              aria-label={`Continue with ${next.name}`}
              disabled={!!profile.switching}
              onClick={() => run(next.name, !next.default)}
            >
              <span>Use {next.name}</span>
            </button>
          ) : null}
        </>
      ) : null}
      <button
        ref={chipRef}
        type="button"
        className={`terminal-pane-action profile-chip${label || accountShown ? " is-labelled" : ""}${label && notDefault ? " is-other" : ""}`}
        title={`${data.model ? `Model: ${data.model}\n` : ""}${
          notDefault
            ? `Runs with the ${current} profile (${data.label ?? current}); default: ${data.default}${data.returns_at ? `. Back to ${data.returns_to} at ${new Date(data.returns_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}` : ""}`
            : `Runs with the ${current} profile`
        }${account?.account ? `\n${accountTitle(account)}` : ""}${usage ? `\n${usage}` : ""}`}
        aria-label={
          notDefault ? `Profile: ${current}` : "Run with another profile"
        }
        aria-haspopup="menu"
        onClick={open}
      >
        <Gauge size={14} aria-hidden="true" />
        {accountShown && running ? (
          running.account ? (
            <span className="profile-chip-account">
              <span className="profile-chip-agent">{running.agent} · </span>
              {running.account}
            </span>
          ) : (
            <span className="profile-chip-account">{running.agent}</span>
          )
        ) : label ? (
          <ModelLabel label={label} />
        ) : null}
      </button>
      {menu
        ? createPortal(
            <ProfileMenu
              x={menu.x}
              y={menu.y}
              input={menuInput}
              onClose={() => setMenu(null)}
            />,
            document.body,
          )
        : null}
    </>
  );
}

/** The open menu: reads the accounts' usage from the shared board (the
 * server's pushes keep it; nothing is fetched on open). */
function ProfileMenu({
  x,
  y,
  input,
  onClose,
}: {
  x: number;
  y: number;
  input: Omit<ProfileMenuInput, "board">;
  onClose: () => void;
}) {
  const board = useAccountUsage();
  const { header, groups } = profileMenu({ ...input, board });
  return (
    <ActionsMenu
      x={x}
      y={y}
      header={header}
      onClose={onClose}
      groups={groups}
    />
  );
}

/** What the profile menu needs to build itself. */
export type ProfileMenuInput = {
  data: SessionProfile;
  current: string;
  /** What the session's Claude mod says of its usage, if anything. */
  usage: string;
  /** The account the session runs on, as the server says it. */
  account?: SessionAccount;
  /** The usage limit's reset time when the session stopped on one ("" for
   * none known), null when it did not. */
  limitResets: string | null;
  switching: boolean;
  board: AccountUsageBoard;
  close: () => void;
  actions: {
    retry: () => void;
    run: (name: string, afterLimit: boolean) => void;
    pin: (pinned: boolean) => void;
    move: (name: string) => void;
    openUsage: () => void;
  };
  now?: Date;
};

/** An account's usage in a menu row: its 5h and 7d bars (the Usage
 * view's meters, compact), or why there is no reading. */
function AccountBars({
  name,
  meter,
  now,
}: {
  name: string;
  meter: MenuMeter;
  now: Date;
}) {
  if (!meter.bars.length)
    return (
      <span className="profile-menu-usage-note" data-level={meter.level}>
        {meter.text}
      </span>
    );
  return (
    <>
      {meter.bars.map((bar) => (
        <UsageMeter
          key={bar.label}
          profile={name}
          label={bar.label}
          utilization={bar.utilization}
          resetsAt={bar.resets_at}
          compact
          now={now}
        />
      ))}
    </>
  );
}

/** An account profile's usage, from the shared board: the row's second
 * line and its tooltip (every window). */
function accountUsage(
  board: AccountUsageBoard,
  profile: { name: string; agent: string; account?: { id: string } },
  now: Date,
): { extra?: React.ReactNode; title?: string } {
  if (!profile.account) return {};
  const meter = menuMeter(
    board.get(`${profile.agent}/${profile.account.id}`),
    now,
  );
  if (!meter) return {};
  return {
    extra: <AccountBars name={profile.name} meter={meter} now={now} />,
    title: meter.title,
  };
}

/** The profile menu: its header (the session's profile, and its account's
 * usage when it runs on one) and its groups (the limit's choices, the
 * account moves and every profile to run with, each account with its 5h
 * and weekly use, and the Usage view). */
export function profileMenu({
  data,
  current,
  usage,
  account,
  limitResets,
  switching,
  board,
  close,
  actions,
  now = new Date(),
}: ProfileMenuInput): {
  header: { title: string; subtitle: string; extra?: React.ReactNode };
  groups: ActionsMenuGroup[];
} {
  const others = data.profiles.filter((each) => each.name !== current);
  const limit = limitResets !== null;
  const resets = limitResets ?? "";
  const currentProfile = data.profiles.find((each) => each.name === current);
  const usageOf = (profile: {
    name: string;
    agent: string;
    account?: { id: string };
  }) => accountUsage(board, profile, now);
  const anyAccount = data.profiles.some((each) => each.account);
  const groups: ActionsMenuGroup[] = [
    ...(limit
      ? [
          {
            label: resets ? `Usage limit, resets ${resets}` : "Usage limit",
            items: [
              {
                key: "retry",
                label: `Retry with ${current}`,
                detail: "Sends continue (the limit may be over)",
                disabled: switching,
                action: () => {
                  close();
                  actions.retry();
                },
              },
              ...others.map((each) => ({
                key: `continue-${each.name}`,
                label: `Continue with ${each.name}`,
                ...(each.label !== each.name ? { detail: each.label } : {}),
                ...usageOf(each),
                disabled: switching,
                action: () => {
                  close();
                  actions.run(each.name, !each.default);
                },
              })),
            ],
          },
        ]
      : []),
    ...(anyAccount
      ? [
          {
            label: data.pinned
              ? `Account: pinned to ${current}`
              : `Account: ${current}`,
            items: [
              {
                key: "pin",
                label: data.pinned ? "Unpin" : `Pin to ${current}`,
                detail: data.pinned
                  ? "Let the account chain move it"
                  : "The account chain leaves it here but at the hard cap",
                action: () => {
                  close();
                  actions.pin(!data.pinned);
                },
              },
              ...data.profiles
                .filter((each) => each.account && each.name !== current)
                .map((each) => ({
                  key: `move-${each.name}`,
                  label: `Move to ${each.name}`,
                  detail: authWords(each.account?.auth) || undefined,
                  ...usageOf(each),
                  disabled: switching,
                  action: () => {
                    close();
                    actions.move(each.name);
                  },
                })),
            ],
          },
        ]
      : []),
    {
      label: "Run with",
      items: data.profiles.map((each) => ({
        key: each.name,
        label: `Run with: ${each.name}`,
        detail:
          each.label !== each.name
            ? `${each.label}${each.default ? ", default" : ""}`
            : each.default
              ? "Default"
              : each.account
                ? authWords(each.account.auth) || undefined
                : undefined,
        ...usageOf(each),
        disabled: each.name === current || switching,
        action: () => {
          close();
          actions.run(each.name, false);
        },
      })),
    },
    ...(anyAccount
      ? [
          {
            label: "Usage",
            items: [
              {
                key: "usage-view",
                label: "Open the Usage view",
                detail: shortcutLabel("usage.open"),
                action: () => {
                  close();
                  actions.openUsage();
                },
              },
            ],
          },
        ]
      : []),
  ];
  // The account it runs on: its own, or the one clauth runs the normal
  // configuration on (its bars too, when that is a profile here).
  const onAccount = account?.account
    ? data.profiles.find((each) => each.name === account.account)
    : undefined;
  // When the server says what it runs on, that account's bars only (an
  // agy session never shows a Claude account's); else its profile's.
  const own = account
    ? onAccount
      ? usageOf(onAccount)
      : {}
    : currentProfile?.account
      ? usageOf(currentProfile)
      : {};
  // What runs now, said from the pane's running agent (not the profile:
  // a conversation moved to agy runs agy whatever its profile).
  const running = runningWords(account);
  const runs = running
    ? running.account
      ? `${running.agent} on ${running.account}`
      : running.agent
    : current;
  return {
    header: {
      title: "Profile",
      subtitle: `Now: ${runs}${usage ? ` · ${usage}` : ""}`,
      ...(own.extra ? { extra: own.extra } : {}),
    },
    groups,
  };
}

/** Rough widths (px) of what the profile adds to the pane's toolbar. */
const WIDTH = { limitLabel: 115, next: 95, chipLabel: 85 };

/**
 * What fits beside the chat header's own content, most useful first: the
 * limit's reset time, the "Use <profile>" shortcut, the profile's model.
 * Everything stays in the menu and the titles. In Zen the header's middle
 * is under Zen's tab, so only the pane's right half (less what the header
 * keeps there) is room.
 */
export function profileParts(
  room: number,
  limit: boolean,
  next: boolean,
  chipLabel: boolean,
) {
  let left = room;
  const take = (wanted: boolean, width: number) => {
    if (!wanted || left < width) return false;
    left -= width;
    return true;
  };
  const limitLabel = take(limit, WIDTH.limitLabel);
  return {
    limitLabel,
    next: take(limit && next, WIDTH.next),
    chipLabel: take(chipLabel, WIDTH.chipLabel),
  };
}

/** The room (px) the pane gives the profile's words, kept up to date. */
function usePaneRoom(ref: React.RefObject<HTMLElement | null>): number {
  const [room, setRoom] = useState(Number.POSITIVE_INFINITY);
  useEffect(() => {
    const toolbar = ref.current?.closest(".terminal-pane-toolbar");
    const pane = toolbar?.parentElement;
    if (!pane) return;
    const measure = () => {
      const width = pane.getBoundingClientRect().width;
      const zen = !!pane.closest(".app.zen");
      // Zen: its tab hangs over the middle; the header's actions (about
      // 160px) and the toolbar's icons (about 120px) need the right half.
      setRoom(Math.max(0, zen ? width / 2 - 300 : width - 620));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane);
    return () => observer.disconnect();
  });
  return room;
}
