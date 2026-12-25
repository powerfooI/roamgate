import type { AgentTask } from "../../../shared/agentSession";
import "./FailedTaskNote.css";

/**
 * Whether a finished task has nothing of its own to show but its failure:
 * a subagent whose spawn was refused (an unknown agent type) never wrote
 * a conversation, so its error and what it was asked are all there is.
 */
export function showsFailure(task: AgentTask): boolean {
  return task.status === "failed" && !!(task.summary || task.prompt);
}

/** A failed task's error, its type and the prompt it was given (folded). */
export function FailedTaskNote({ task }: { task: AgentTask }) {
  return (
    <div className="failed-task-note" role="alert">
      <p className="failed-task-note-lead">
        {task.agentId
          ? "It failed before writing any conversation."
          : "It never started."}
      </p>
      {task.summary ? (
        <pre className="failed-task-note-error">{task.summary}</pre>
      ) : null}
      <dl className="failed-task-note-facts">
        <dt>Task</dt>
        <dd>{task.title}</dd>
        {task.detail ? (
          <>
            <dt>Type</dt>
            <dd>{task.detail}</dd>
          </>
        ) : null}
      </dl>
      {task.prompt ? (
        <details className="failed-task-note-prompt">
          <summary>The prompt it was given</summary>
          <pre>{task.prompt}</pre>
        </details>
      ) : null}
    </div>
  );
}
