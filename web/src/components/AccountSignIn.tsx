import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Copy } from "lucide-react";
import type { ConnectionClient } from "../api";
import { markAccountSignedIn } from "../accountUsage";
import { focusDialogElement } from "./dialogFocus";
import "./AgentProfilesSettings.css";

/** How an account's sign-in state reads (settings.profiles.get's auth). */
export const AUTH_WORDS: Record<string, string> = {
  signed_in: "Signed in",
  signed_out: "Signed out",
  needs_relogin: "Sign in again",
  unknown: "Sign-in unknown",
};

/** What agent_profile.account.login.start answers. */
export type AccountLoginStart =
  | {
      kind: "link";
      login: string;
      url: string;
      paste: "code" | "address";
    }
  | { kind: "terminal"; message: string };

/** What a sign-in calls: the connection whose account it signs in. */
export type SignInClient = Pick<ConnectionClient, "call" | "isCurrent">;

/** An account to sign in: its profile, and the usage board's key of its
 * account (`claude/perso`), whose stale "signed out" reading a sign-in
 * clears until the next one. */
export type SignInTarget = { profile: string; usageKey?: string };

/**
 * An account profile's sign-in: the link to open and the code to paste
 * back, or for agy, a check once it is signed in inside agy. Starts the
 * sign-in (agent_profile.account.login.start) as it shows. The link is a
 * plain link: a browser opens it in a tab, the Android app in the
 * system browser (its WebView hands every outside address to it).
 * Configuration, the profile menu and the Usage view all sign in with it.
 */
export function AccountLogin({
  client,
  target,
  onDone,
  onSignedIn,
}: {
  client: SignInClient;
  target: SignInTarget;
  /** Closed, signed in or not. */
  onDone: () => void;
  /** Signed in (before onDone). */
  onSignedIn?: () => void;
}) {
  const { profile, usageKey } = target;
  const formRef = useRef<HTMLFormElement | null>(null);
  const [started, setStarted] = useState<AccountLoginStart | null>(null);
  const [pasted, setPasted] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [auth, setAuth] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setStarted(null);
    setProblem(null);
    setAuth(null);
    setPasted("");
    client
      .call("agent_profile.account.login.start", { profile })
      .then((result) => {
        if (live && client.isCurrent()) setStarted(result as AccountLoginStart);
      })
      .catch((e: Error) => {
        if (live && client.isCurrent()) setProblem(e.message);
      });
    return () => {
      live = false;
    };
  }, [client, profile]);

  // Wherever it opens (under a row of a long list), it is seen.
  useEffect(() => {
    formRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [profile]);

  const complete = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const result = (await client.call(
        "agent_profile.account.login.complete",
        {
          profile,
          ...(started?.kind === "link"
            ? { login: started.login, code: pasted.trim() }
            : {}),
        },
      )) as { auth: string };
      if (!client.isCurrent()) return;
      setAuth(result.auth);
      if (result.auth === "signed_in") {
        if (usageKey) markAccountSignedIn(usageKey);
        onSignedIn?.();
        onDone();
      }
    } catch (e) {
      if (client.isCurrent()) setProblem((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      ref={formRef}
      className="agent-profiles-editor agent-profiles-login"
      aria-label={`Sign ${profile} in`}
      onSubmit={(event) => {
        event.preventDefault();
        void complete();
      }}
    >
      <strong>Sign {profile} in</strong>
      {started?.kind === "link" ? (
        <>
          <span>
            Open this link in your browser and sign in to the account; the page
            then gives{" "}
            {started.paste === "code"
              ? "a code"
              : "nothing (it does not load): copy its address from the address bar"}
            .
          </span>
          <span className="agent-profiles-login-link">
            <a href={started.url} target="_blank" rel="noreferrer noopener">
              Open the sign-in page
            </a>
            <button
              type="button"
              className="ghost"
              aria-label="Copy the sign-in link"
              onClick={() => void navigator.clipboard?.writeText(started.url)}
            >
              <Copy size={14} aria-hidden="true" />
            </button>
          </span>
          <label>
            {started.paste === "code"
              ? "The code the page shows"
              : "The address the page ended on"}
            <input
              value={pasted}
              required
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setPasted(event.target.value)}
            />
          </label>
        </>
      ) : started?.kind === "terminal" ? (
        <span>{started.message}</span>
      ) : problem ? null : (
        <span role="status">Starting...</span>
      )}
      {auth && auth !== "signed_in" ? (
        <em role="alert">{AUTH_WORDS[auth] ?? auth}</em>
      ) : null}
      {problem ? <em role="alert">{problem}</em> : null}
      <div className="agent-profiles-editor-actions">
        <button type="button" className="ghost" onClick={onDone}>
          Close
        </button>
        <button type="submit" disabled={busy || !started}>
          {started?.kind === "terminal" ? "Check the sign-in" : "Sign in"}
        </button>
      </div>
    </form>
  );
}

/** The sign-in of an account, over the page (from the profile menu, which
 * closes as it starts it). */
export function AccountSignInDialog({
  client,
  target,
  onClose,
  onSignedIn,
}: {
  client: SignInClient;
  target: SignInTarget;
  onClose: () => void;
  onSignedIn?: () => void;
}) {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  // Its opener re-renders (a pane's chip polls): focus is taken once.
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  useEffect(() => {
    const cancelFocus = focusDialogElement(dialogRef.current);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      closeRef.current();
    };
    window.addEventListener("keydown", onKeyDown, { capture: true });
    return () => {
      cancelFocus();
      window.removeEventListener("keydown", onKeyDown, { capture: true });
    };
  }, []);
  // At the document root: a pane's toolbar must not clip or cover it.
  return createPortal(
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div
        ref={dialogRef}
        className="modal account-sign-in-modal"
        role="dialog"
        aria-modal="true"
        aria-label={`Sign ${target.profile} in`}
        tabIndex={-1}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <AccountLogin
          client={client}
          target={target}
          onDone={onClose}
          onSignedIn={onSignedIn}
        />
      </div>
    </div>,
    document.body,
  );
}
