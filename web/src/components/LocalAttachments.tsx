import { useEffect, useRef, useState } from "react";
import { FileText, ImageOff, Paperclip, X } from "lucide-react";
import { bridge } from "../api";
import { blobBase64 } from "../renderedCapture";
import { ImageLightbox } from "./ImageLightbox";
import { ImagePickButton } from "./ImagePickButton";
import "./LocalAttachments.css";

export type ChatAttachment = {
  id: string;
  name: string;
  size: number;
  mime: string | null;
};

const MiB = 1024 * 1024;
export function attachmentError(files: File[]) {
  if (files.length > 8) return "Attach up to 8 files at a time.";
  for (const file of files) {
    if (!file.size) return file.name + " is empty.";
    if (file.size > 5 * MiB)
      return file.name + " exceeds the 5 MiB file limit.";
  }
  if (files.reduce((total, file) => total + file.size, 0) > 8 * MiB)
    return "Attach up to 8 MiB per message.";
  return "";
}

export async function encodeAttachments(
  files: File[],
  chat: string,
  message: string,
  progress: (percent: number) => void,
) {
  const body = new Blob(files);
  const chunk = 384 * 1024;
  let offset = 0;
  while (offset + chunk < body.size) {
    const data = await blobBase64(body.slice(offset, offset + chunk));
    await bridge.call(
      "bridge.native",
      {
        op: "attachment_chunk",
        id: chat,
        message_id: message,
        offset,
        data,
      },
      120000,
    );
    offset += chunk;
    progress(Math.floor((100 * offset) / body.size));
  }
  return {
    attachments: files.map(({ name, size }) => ({ name, size })),
    offset,
    data: await blobBase64(body.slice(offset)),
  };
}

export function AttachButton({
  add,
  disabled,
}: {
  add: (files: File[]) => void;
  disabled: boolean;
}) {
  const picker = useRef<HTMLInputElement>(null);
  return (
    <>
      <button
        type="button"
        title="Attach files"
        aria-label="Attach files"
        className="ghost"
        disabled={disabled}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => picker.current?.click()}
      >
        <Paperclip size={17} />
      </button>
      <input
        ref={picker}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          add(Array.from(e.currentTarget.files ?? []));
          e.currentTarget.value = "";
        }}
      />
      {!disabled && (
        <ImagePickButton onPick={add} className="ghost local-camera" />
      )}
    </>
  );
}

function FileInfo({ file }: { file: Pick<File, "name" | "size"> }) {
  return (
    <span className="local-file-info" title={file.name}>
      <span dir="auto">{file.name}</span>
      <small>
        {file.size < 1024
          ? file.size + " B"
          : file.size < MiB
            ? Math.ceil(file.size / 1024) + " KiB"
            : (file.size / MiB).toFixed(1) + " MiB"}
      </small>
    </span>
  );
}

function Picture({ src, name }: { src: string; name: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        className="local-picture"
        type="button"
        title={name}
        aria-label={"View " + name}
        onClick={() => setOpen(true)}
      >
        <img src={src} alt={name} />
      </button>
      {open && (
        <ImageLightbox src={src} name={name} onClose={() => setOpen(false)} />
      )}
    </>
  );
}

function DraftIcon({ file }: { file: File }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!/^image\/(png|jpeg|webp|gif)$/i.test(file.type)) return;
    const src = URL.createObjectURL(file);
    setUrl(src);
    return () => URL.revokeObjectURL(src);
  }, [file]);
  return url ? <Picture name={file.name} src={url} /> : <FileText size={19} />;
}

export function DraftAttachments({
  files,
  remove,
  disabled,
}: {
  files: File[];
  remove?: (index: number) => void;
  disabled: boolean;
}) {
  return (
    <div className="local-draft-files" aria-label="Attachments" role="group">
      {files.map((file, index) => (
        <div key={index + "-" + file.name} className="local-file">
          <DraftIcon file={file} />
          <FileInfo file={file} />
          {remove && (
            <button
              type="button"
              title={"Remove " + file.name}
              aria-label={"Remove " + file.name}
              className="ghost"
              disabled={disabled}
              onClick={() => remove(index)}
            >
              <X size={15} />
            </button>
          )}
        </div>
      ))}
    </div>
  );
}

// Keep full images out of conversation polling. Fetch visible ones one at
// a time so opening a chat cannot flood a slow bridge with large responses.
let imageQueue = Promise.resolve();
function SavedImage({ file, chat }: { file: ChatAttachment; chat: string }) {
  const host = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState("");
  const [failed, setFailed] = useState(false);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    let live = true;
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        imageQueue = imageQueue.then(async () => {
          if (!live) return;
          try {
            const result: { mime: string; data: string } = await bridge.call(
              "bridge.native",
              { op: "attachment", id: chat, attachment_id: file.id },
              60000,
            );
            if (!/^image\/(png|jpeg|webp|gif)$/.test(result.mime))
              throw new Error("Invalid image");
            if (live) setUrl("data:" + result.mime + ";base64," + result.data);
          } catch {
            if (live) setFailed(true);
          }
        });
      },
      { rootMargin: "240px" },
    );
    observer.observe(host.current!);
    return () => {
      live = false;
      observer.disconnect();
    };
  }, [chat, file.id, attempt]);
  return (
    <div className="local-saved-image" ref={host}>
      {url ? (
        <Picture name={file.name} src={url} />
      ) : failed ? (
        <button
          type="button"
          title={file.name}
          onClick={() => {
            setFailed(false);
            retry((n) => n + 1);
          }}
        >
          <ImageOff size={16} />
          Retry image
        </button>
      ) : (
        <span role="status">Loading image...</span>
      )}
    </div>
  );
}

export function SentAttachments({
  chat,
  files,
}: {
  chat: string;
  files: ChatAttachment[];
}) {
  return (
    <div className="local-sent-files">
      {files.map((file) =>
        file.mime ? (
          <SavedImage key={file.id} file={file} chat={chat} />
        ) : (
          <div className="local-file" key={file.id}>
            <FileText size={19} />
            <FileInfo file={file} />
          </div>
        ),
      )}
    </div>
  );
}
