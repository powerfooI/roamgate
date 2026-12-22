import { Cpu } from "lucide-react";
import { shortModelName } from "../../../shared/agentModels";
import { agentName } from "../sessionAccounts";
import { ModelLabel } from "./ModelChip";
import "./ModelStepChip.css";

/** How a model step's model reads before its endpoint names one: the
 * family's GPT models ("GPT astra"). */
export function stepFamilyLabel(family: string): string {
  return shortModelName(`gpt-${family}`);
}

/** Who answers a step ("Codex"). */
export function providerName(provider: string): string {
  return agentName(provider);
}

/**
 * A model Claude Code can run on, not an account: the model's name
 * ("GPT 6.3 astra") with its provider as a badge ("Codex"). The account
 * menu's "Other models" rows and the account chain's model steps.
 */
export function ModelStepChip({
  label,
  provider,
  className,
}: {
  /** The model's short name (shortModelName, or stepFamilyLabel). */
  label: string;
  provider: string;
  className?: string;
}) {
  return (
    <span
      className={`model-step-chip${className ? ` ${className}` : ""}`}
      title={`${label}, answered by ${providerName(provider)}: Claude Code stays`}
    >
      <Cpu size={12} aria-hidden="true" />
      <ModelLabel className="model-step-chip-name" label={label} />
      <span className="model-step-chip-provider">{providerName(provider)}</span>
    </span>
  );
}
