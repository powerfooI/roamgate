import { MessageSquare, Terminal } from "lucide-react";
import { projectsUrl } from "../workspaceRoute";
import "./WorkspaceModeSwitch.css";

type Props = { mode: "native" } | { mode: "herdr"; nodeHome: string | null };

export function WorkspaceModeSwitch(props: Props) {
  const chat = (
    <>
      <MessageSquare size={15} aria-hidden="true" /> Native Chat
    </>
  );
  const herdr = (
    <>
      <Terminal size={16} aria-hidden="true" /> Herdr
    </>
  );
  return (
    <nav className="workspace-mode-switch" aria-label="Workspace mode">
      {props.mode === "native" ? (
        <span aria-current="page">{chat}</span>
      ) : (
        <a href={projectsUrl(props.nodeHome)}>{chat}</a>
      )}
      {props.mode === "herdr" ? (
        <span aria-current="page">{herdr}</span>
      ) : (
        <a href="/?herdr=1">{herdr}</a>
      )}
    </nav>
  );
}
