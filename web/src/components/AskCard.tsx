import { Hand, MessageSquare } from "lucide-react";
import { type ReactNode, useState } from "react";
import {
  REVIEW_USER,
  type ReviewComment,
  type ReviewThread,
} from "../../../shared/review";
import { workAnswerWritesIn } from "../../../shared/work";
import { newClientId } from "../reviewPending";
import "./AskCard.css";

/**
 * A question with its answers as small buttons (a work item's ask, an
 * agent comment's question card): a highlighted line that wraps, never
 * cut short on a phone, its answers under it. A tap sends that answer
 * (`onAnswer`); the buttons wait while one is sent (`sending`) and stay
 * off once it is (`answered`), the one chosen highlighted. `reply`: a
 * last button for an answer in the user's own words. `numbered`: each
 * answer says its digit, the key that taps it (askAnswerKey).
 */
export function AskCard({
  ask,
  answers,
  label,
  chosen = null,
  sending = false,
  answered = false,
  answerTitle,
  onAnswer,
  reply = null,
  numbered = false,
  className = "",
  attributes,
  children,
}: {
  ask: string;
  answers: readonly string[];
  /** Read first by a screen reader: "For you: ", "Question: ". */
  label: string;
  /** The answer sent, or on its way. */
  chosen?: string | null;
  sending?: boolean;
  answered?: boolean;
  /** Each answer's tooltip: what its tap does. */
  answerTitle: (text: string) => string;
  onAnswer: (text: string) => void;
  reply?: { label: string; title: string; onClick: () => void } | null;
  numbered?: boolean;
  className?: string;
  /** Its own data attributes. */
  attributes?: Record<`data-${string}`, string>;
  /** After the answers: the reply box, the status. */
  children?: ReactNode;
}) {
  return (
    <div
      className={`ask-card${answered ? " is-answered" : ""}${className ? ` ${className}` : ""}`}
      {...attributes}
    >
      <p className="ask-card-text">
        <Hand size={12} aria-hidden="true" />
        <span>
          <span className="sr-only">{label}</span>
          {ask}
        </span>
      </p>
      <span className="ask-card-answers" aria-label="Answers">
        {answers.map((text, index) => (
          <button
            key={text}
            type="button"
            className={`ask-card-answer${answered && chosen === text ? " is-sent" : ""}`}
            disabled={sending || answered}
            aria-busy={(sending && chosen === text) || undefined}
            aria-pressed={answered ? chosen === text : undefined}
            data-ask-answer={index + 1}
            title={answerTitle(text)}
            onClick={(event) => {
              event.stopPropagation();
              onAnswer(text);
            }}
            onKeyDown={(event) => event.stopPropagation()}
          >
            {numbered ? (
              <span className="ask-card-key" aria-hidden="true">
                {index + 1}
              </span>
            ) : null}
            {text}
          </button>
        ))}
        {reply ? (
          <button
            type="button"
            className="ask-card-answer is-reply"
            disabled={sending}
            title={reply.title}
            onClick={(event) => {
              event.stopPropagation();
              reply.onClick();
            }}
            onKeyDown={(event) => event.stopPropagation()}
          >
            <MessageSquare size={11} aria-hidden="true" />
            {reply.label}
          </button>
        ) : null}
      </span>
      {children}
    </div>
  );
}

/**
 * A comment's question card as the thread has it: its question and
 * answers (but those saying "I will write it": the thread's Reply is
 * that), answered once the user wrote in the thread after it, with the
 * answer they chose when their reply is one of them; null for a comment
 * with no question.
 */
export function commentAskOf(
  thread: Pick<ReviewThread, "comments">,
  index: number,
): {
  ask: string;
  answers: string[];
  answered: boolean;
  chosen: string | null;
} | null {
  const comment = thread.comments[index];
  const ask = comment?.ask?.trim();
  if (!comment || !ask) return null;
  const answers = (comment.answers ?? []).filter(
    (each) => !workAnswerWritesIn(each),
  );
  const reply = thread.comments
    .slice(index + 1)
    .find((each) => each.author === REVIEW_USER);
  const said = reply?.body.trim().toLowerCase();
  return {
    ask,
    answers,
    answered: !!reply,
    chosen:
      said === undefined
        ? null
        : (answers.find((each) => each.toLowerCase() === said) ?? null),
  };
}

/**
 * An agent comment's question card, under it in its thread: a tap posts
 * that answer as the user's reply in the thread (`onAnswer`, with the
 * reply's id), which reaches the agent as any reply does. Answered (a
 * reply of the user's after it, tapped or written), the answers stay
 * off, the one chosen highlighted. Digits 1 to 6 tap them while the
 * cursor is in the thread (askAnswerKey).
 */
export function CommentAsk({
  thread,
  message,
  onAnswer,
}: {
  thread: ReviewThread;
  message: ReviewComment;
  /** Sends the user's reply; false or a rejection when it was not sent. */
  onAnswer: (text: string, id: string) => Promise<unknown>;
}) {
  const index = thread.comments.indexOf(message);
  const asked = commentAskOf(thread, index);
  const [sending, setSending] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  if (!asked) return null;
  const answer = (text: string) => {
    if (sending || asked.answered) return;
    setSending(text);
    setFailed(null);
    onAnswer(text, newClientId()).then(
      (sent) => {
        setSending(null);
        if (sent === false) setFailed("try again");
      },
      (error: unknown) => {
        setSending(null);
        setFailed(error instanceof Error ? error.message : String(error));
      },
    );
  };
  return (
    <AskCard
      ask={asked.ask}
      answers={asked.answers}
      label="Question: "
      chosen={asked.answered ? asked.chosen : sending}
      sending={!!sending}
      answered={asked.answered}
      answerTitle={(text) => `Answer "${text}": your reply in this thread`}
      onAnswer={answer}
      numbered={!asked.answered}
      className="is-comment"
      attributes={{ "data-ask-comment": message.id }}
    >
      {failed ? (
        <small className="ask-card-status is-error" role="alert">
          Not sent: {failed}
        </small>
      ) : null}
    </AskCard>
  );
}

/**
 * A digit (1 to 6) pressed where the keys are on `stop`, a stop of a
 * thread: taps that answer of the thread's last question card still
 * open, if any. True when it did.
 */
export function askAnswerKey(stop: Element | null, key: string): boolean {
  if (!stop || !/^[1-6]$/.test(key)) return false;
  const thread = stop.closest<HTMLElement>("[data-thread-id]");
  if (!thread) return false;
  // Its own cards, not those of the threads drawn inside it.
  const cards = [
    ...thread.querySelectorAll<HTMLElement>("[data-ask-comment]"),
  ].filter((card) => card.closest("[data-thread-id]") === thread);
  const button = cards[cards.length - 1]?.querySelector<HTMLButtonElement>(
    `[data-ask-answer="${key}"]`,
  );
  if (!button || button.disabled) return false;
  button.click();
  return true;
}
