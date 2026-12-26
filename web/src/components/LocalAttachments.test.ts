import { expect, mock, test } from "bun:test";
import { inIsolatedChild } from "../testIsolated";

if (
  inIsolatedChild(
    import.meta.path,
    "Native Chat validates and chunks attachments",
    "ROAMGATE_ATTACHMENT_TEST",
    30000,
  )
) {
  const chunks: { offset: number; data: string; message_id: string }[] = [];
  mock.module("../api", () => ({
    bridge: {
      call: async (
        method: string,
        params: (typeof chunks)[number] & { op: string; id: string },
      ) => {
        expect(method).toBe("bridge.native");
        expect(params.op).toBe("attachment_chunk");
        expect(params.id).toBe("chat");
        chunks.push(params);
        return { ok: true };
      },
    },
  }));
  const { attachmentError, encodeAttachments } = await import(
    "./LocalAttachments"
  );

  test("small files travel on Send in the order selected", async () => {
    const files = [new File(["abc"], "a.txt"), new File(["x"], "b.txt")];
    const send = await encodeAttachments(files, "chat", "small", () => {});
    expect(send.attachments).toEqual([
      { name: "a.txt", size: 3 },
      { name: "b.txt", size: 1 },
    ]);
    expect(send.offset).toBe(0);
    expect(atob(send.data)).toBe("abcx");
    expect(chunks).toHaveLength(0);
  });

  test("large files cross a chunk boundary without changing any bytes", async () => {
    const n = 384 * 1024;
    const files = [
      new File(["x".repeat(n - 1)], "sample.txt"),
      new File(["ab"], "second.txt"),
    ];
    const progress: number[] = [];
    const send = await encodeAttachments(files, "chat", "large", (n) =>
      progress.push(n),
    );
    expect(send.offset).toBe(n);
    expect(chunks).toHaveLength(1);
    expect(chunks[0]!.offset).toBe(0);
    expect(chunks[0]!.message_id).toBe("large");
    expect(atob(chunks[0]!.data).slice(-2)).toBe("xa");
    expect(atob(send.data)).toBe("b");
    expect(progress).toEqual([99]);
  });

  test("reject an invalid batch before upload", () => {
    const file = new File([new Uint8Array(5 * 1024 * 1024)], "a.pdf");
    expect(attachmentError([file])).toBe("");
    expect(attachmentError([file, file])).toContain("8 MiB");
    expect(attachmentError([new File([file, "a"], "b.pdf")])).toContain(
      "5 MiB",
    );
    expect(attachmentError(Array(9).fill(file))).toContain("8 files");
    expect(attachmentError([new File([], "empty")])).toContain("empty");
  });
}
