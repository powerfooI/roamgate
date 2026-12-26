import { useEffect, useState } from "react";
import { ArrowLeft, FileText, Folder, RefreshCw } from "lucide-react";
import { call, reason } from "./LocalChats";

type Entry = {
  path: string;
  name?: string;
  type?: string;
  kind?: string;
  status?: string;
  old_path?: string;
  additions?: number;
  deletions?: number;
};
type Result = { entries?: Entry[]; text?: string | null; truncated?: boolean };

export function ProjectFiles({
  id,
  changes,
}: {
  id: string;
  changes: boolean;
}) {
  const [directory, setDirectory] = useState("");
  const [file, setFile] = useState<Entry>();
  const [result, setResult] = useState<Result>();
  const [error, setError] = useState("");
  const [version, reload] = useState(0);
  useEffect(() => {
    let live = true;
    setResult(undefined);
    setError("");
    const op = changes
      ? file
        ? "diff"
        : "changes"
      : file
        ? "preview"
        : "files";
    void call<Result>(op, {
      id,
      path: file?.path ?? directory,
      ...(changes && file ? { kind: file.kind, old_path: file.old_path } : {}),
    }).then(
      (value) => {
        if (live) setResult(value);
      },
      (err) => {
        if (live) setError(reason(err));
      },
    );
    return () => {
      live = false;
    };
  }, [changes, directory, file, id, version]);
  function back() {
    if (file) setFile(undefined);
    else setDirectory(directory.split("/").slice(0, -1).join("/"));
  }
  return (
    <section className="project-files">
      <header>
        {file || directory ? (
          <button type="button" className="ghost" title="Back" onClick={back}>
            <ArrowLeft size={18} />
          </button>
        ) : null}
        <strong>
          {file?.path ||
            directory ||
            (changes ? "Working tree" : "Project files")}
        </strong>
        <button
          className="ghost"
          title="Refresh"
          type="button"
          onClick={() => reload((v) => v + 1)}
        >
          <RefreshCw size={16} />
        </button>
      </header>
      <div key={file?.path ?? directory}>
        {error ? (
          <p role="alert">{error}</p>
        ) : !result ? (
          <p>Loading...</p>
        ) : file ? (
          result.text == null ? (
            <p>This file has no text preview.</p>
          ) : (
            <pre>
              {changes
                ? result.text.split("\n").map((line, index) => (
                    <span
                      key={index}
                      className={
                        line.startsWith("+")
                          ? "added"
                          : line.startsWith("-")
                            ? "removed"
                            : ""
                      }
                    >
                      {line + "\n"}
                    </span>
                  ))
                : result.text}
            </pre>
          )
        ) : !result.entries?.length ? (
          <p>
            {changes ? "No changes in this project." : "This folder is empty."}
          </p>
        ) : (
          result.entries.map((entry) => (
            <button
              key={entry.path + entry.kind}
              type="button"
              className="project-file"
              onClick={() =>
                entry.type === "directory"
                  ? setDirectory(entry.path)
                  : setFile(entry)
              }
            >
              {entry.type === "directory" ? (
                <Folder size={17} />
              ) : (
                <FileText size={17} />
              )}
              <span>{entry.name || entry.path}</span>
              {changes && (
                <>
                  <small>{entry.kind}</small>
                  {entry.additions != null && (
                    <small className="added">+{entry.additions}</small>
                  )}
                  {entry.deletions != null && (
                    <small className="removed">-{entry.deletions}</small>
                  )}
                </>
              )}
            </button>
          ))
        )}
        {result?.truncated && <p>Showing a limited preview.</p>}
      </div>
    </section>
  );
}
