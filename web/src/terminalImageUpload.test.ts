import { afterEach, beforeEach, describe, expect, jest, test } from "bun:test";
import type { ConnectionClient } from "./api";
import { setHttpRouter } from "./httpRoute";
import {
  UPLOAD_RETRY_MS,
  uploadTerminalFile,
  uploadTerminalImage,
} from "./terminalImageUpload";

const originalFetch = globalThis.fetch;
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
const client = {
  connectionId: "conn-a",
  generation: 1,
  serverRuntimeGeneration: 3,
  call: async () => undefined,
  isCurrent: () => true,
  acceptsServerGeneration: () => true,
} satisfies ConnectionClient;
const image = new File(["image"], "image.png", { type: "image/png" });

beforeEach(() => {
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { location: { origin: "https://studio.example" } },
  });
});

afterEach(() => {
  setHttpRouter(null);
  globalThis.fetch = originalFetch;
  if (originalWindow) {
    Object.defineProperty(globalThis, "window", originalWindow);
  } else {
    delete (globalThis as { window?: unknown }).window;
  }
});

describe("terminal image upload responses", () => {
  test("uploads native files to the scoped terminal route", async () => {
    let requested = "";
    globalThis.fetch = (async (url: URL) => {
      requested = url.toString();
      return Response.json({ text: "/tmp/a_file.txt" });
    }) as unknown as typeof fetch;

    await expect(
      uploadTerminalFile(client, new File(["hello"], "a file.txt")),
    ).resolves.toBe("/tmp/a_file.txt");
    expect(requested).toContain(
      "/api/connections/conn-a/terminal-upload?connection_generation=3&filename=a+file.txt",
    );
  });
  test("uploads to the home a node page routes the connection to", async () => {
    const home = "https://home.example";
    setHttpRouter(
      (path) => `${home}${path}`,
      () => [home],
    );
    let requested = "";
    globalThis.fetch = (async (url: URL) => {
      requested = url.toString();
      return Response.json({ path: "/tmp/image.png" });
    }) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).resolves.toBe(
      "/tmp/image.png",
    );
    expect(requested).toBe(
      `${home}/api/connections/conn-a/upload-image?connection_generation=3`,
    );
  });

  test("refuses an origin neither the page nor its router names", async () => {
    setHttpRouter(
      (path) => `https://elsewhere.example${path}`,
      () => ["https://home.example"],
    );
    let fetched = false;
    globalThis.fetch = (async () => {
      fetched = true;
      return Response.json({ path: "/tmp/image.png" });
    }) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).rejects.toThrow(
      "invalid upload origin",
    );
    expect(fetched).toBe(false);
  });

  test("returns a validated path", async () => {
    globalThis.fetch = (async () =>
      Response.json({ path: "/tmp/image.png" })) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).resolves.toBe(
      "/tmp/image.png",
    );
  });

  test("prefers the server's shell-safe text over the raw path", async () => {
    globalThis.fetch = (async () =>
      Response.json({
        path: "C:\\Users\\John Doe\\Temp\\image.png",
        text: "'C:/Users/John Doe/Temp/image.png'",
      })) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).resolves.toBe(
      "'C:/Users/John Doe/Temp/image.png'",
    );
  });

  test("rejects malformed JSON instead of silently continuing", async () => {
    globalThis.fetch = (async () =>
      new Response("{", {
        status: 200,
        headers: { "content-type": "application/json" },
      })) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).rejects.toThrow();
  });

  test("surfaces non-JSON HTTP error bodies", async () => {
    globalThis.fetch = (async () =>
      new Response("proxy authentication required", {
        status: 407,
        statusText: "Proxy Authentication Required",
      })) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).rejects.toThrow(
      "proxy authentication required",
    );
  });

  test("uses structured errors from failed JSON responses", async () => {
    globalThis.fetch = (async () =>
      Response.json(
        { error: "image is too large" },
        { status: 413, statusText: "Payload Too Large" },
      )) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).rejects.toThrow(
      "image is too large",
    );
  });

  test("rejects successful responses without a path", async () => {
    globalThis.fetch = (async () =>
      Response.json({})) as unknown as typeof fetch;

    await expect(uploadTerminalImage(client, image)).rejects.toThrow(
      "upload response did not include a path",
    );
  });
});

describe("native file upload connection lifetime", () => {
  test("does not upload through an already stale client", async () => {
    let fetched = false;
    globalThis.fetch = (async () => {
      fetched = true;
      return Response.json({ text: "/tmp/file.txt" });
    }) as unknown as typeof fetch;
    await expect(
      uploadTerminalFile({ ...client, isCurrent: () => false }, image),
    ).rejects.toThrow("connection changed during upload");
    expect(fetched).toBe(false);
  });

  test.each([200, 409])(
    "retains successful paths but rejects stale failures (HTTP %s)",
    async (status) => {
      let current = true;
      globalThis.fetch = (async () => {
        current = false;
        return Response.json(
          status === 200
            ? { text: "/tmp/old-host.txt" }
            : { error: "old error" },
          { status },
        );
      }) as unknown as typeof fetch;
      const result = uploadTerminalFile(
        { ...client, isCurrent: () => current },
        image,
      );
      if (status === 200)
        await expect(result).resolves.toBe("/tmp/old-host.txt");
      else
        await expect(result).rejects.toThrow(
          "connection changed during upload",
        );
    },
  );

  test("returns a successful path for caller recovery if connection changes while decoding", async () => {
    let current = true;
    globalThis.fetch = (async () => ({
      ok: true,
      json: async () => {
        current = false;
        return { text: "/tmp/old-host.txt" };
      },
    })) as unknown as typeof fetch;
    await expect(
      uploadTerminalFile({ ...client, isCurrent: () => current }, image),
    ).resolves.toBe("/tmp/old-host.txt");
  });
});

describe("uploads a network or proxy lost", () => {
  /** Settles the pending promise jobs between fake timer steps. */
  const settle = async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  };

  test("are tried again after a 502 with no body, as a phone on LTE gets", async () => {
    jest.useFakeTimers();
    try {
      const answers = [
        () => new Response("", { status: 502 }),
        () => {
          throw new TypeError("Failed to fetch");
        },
        () => Response.json({ path: "/tmp/photo.jpeg" }),
      ];
      let calls = 0;
      globalThis.fetch = (async () =>
        answers[calls++]!()) as unknown as typeof fetch;
      const upload = uploadTerminalImage(client, image);
      await settle();
      expect(calls).toBe(1);
      jest.advanceTimersByTime(UPLOAD_RETRY_MS[0]);
      await settle();
      expect(calls).toBe(2);
      jest.advanceTimersByTime(UPLOAD_RETRY_MS[1]);
      await expect(upload).resolves.toBe("/tmp/photo.jpeg");
      expect(calls).toBe(3);
    } finally {
      jest.useRealTimers();
    }
  });

  test("say the server did not answer once the tries are spent", async () => {
    jest.useFakeTimers();
    try {
      let calls = 0;
      globalThis.fetch = (async () => {
        calls++;
        return new Response("", { status: 502 });
      }) as unknown as typeof fetch;
      const failed = uploadTerminalImage(client, image).then(
        () => null,
        (error: Error) => error.message,
      );
      for (const wait of UPLOAD_RETRY_MS) {
        await settle();
        jest.advanceTimersByTime(wait);
      }
      expect(await failed).toBe("the server did not answer (502)");
      expect(calls).toBe(UPLOAD_RETRY_MS.length + 1);
    } finally {
      jest.useRealTimers();
    }
  });

  test("are not tried again when the server refused them", async () => {
    let calls = 0;
    globalThis.fetch = (async () => {
      calls++;
      return Response.json({ error: "image is too large" }, { status: 413 });
    }) as unknown as typeof fetch;
    await expect(uploadTerminalImage(client, image)).rejects.toThrow(
      "image is too large",
    );
    expect(calls).toBe(1);
  });
});
