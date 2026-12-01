import {
  type AgentChatAgents,
  CONVERSATION_AGENTS,
  type ConversationAgent,
  agentDisplayName,
} from "../../shared/agentChat";
import type { ConnectionClient } from "./api";
import { agentChatAgents, switchAgentChat } from "./agentChat";
import type { Notice } from "./store";

/** One agent of the switcher's menu. */
export type AgentSwitchItem = {
  agent: ConversationAgent;
  label: string;
  detail?: string;
  disabled: boolean;
};

/**
 * The switcher's agents: the one running is marked current, one the pane's
 * host does not have is disabled and says so. Until the host was asked
 * (`known` null) or when it cannot tell, an agent is offered.
 */
export function agentSwitchItems(
  current: string | null | undefined,
  known: AgentChatAgents | null,
): AgentSwitchItem[] {
  return CONVERSATION_AGENTS.map((agent) => {
    const label = agentDisplayName(agent);
    if ((current ?? "claude") === agent) {
      return { agent, label, detail: "Current", disabled: true };
    }
    const choice = known?.agents.find((each) => each.agent === agent);
    if (choice?.installed === false) {
      return {
        agent,
        label,
        detail: `Not installed on ${known?.host ?? "this host"}`,
        disabled: true,
      };
    }
    return { agent, label, disabled: false };
  });
}

/** Asks the pane's host which agents it has; null when it cannot say. */
export async function loadAgentChoices(
  client: ConnectionClient,
  paneId: string,
): Promise<AgentChatAgents | null> {
  try {
    return await agentChatAgents(client, paneId);
  } catch {
    return null;
  }
}

/**
 * Switches the conversation to `agent` from the switcher: a refusal is
 * said once, as the switch's own notice (the conversation stays on its
 * agent); nothing is retried.
 */
export async function runAgentSwitch(
  client: ConnectionClient,
  paneId: string,
  agent: ConversationAgent,
  notify: (notice: Notice) => void,
): Promise<boolean> {
  try {
    const result = await switchAgentChat(client, paneId, agent, {
      reason: "manual",
    });
    if (result.ok) return true;
    notify({ kind: "error", message: result.reason });
  } catch (error) {
    notify({
      kind: "error",
      message: `Could not switch to ${agentDisplayName(agent)}`,
      detail: error instanceof Error ? error.message : String(error),
    });
  }
  return false;
}
