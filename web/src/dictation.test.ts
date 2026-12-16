import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { BUFFER_SECONDS, insertDictation, startDictation } from "./dictation";
import { Downsampler } from "./voiceChat";

describe("insertDictation", () => {
  test("an empty box takes the text as it is", () => {
    expect(insertDictation("", 0, 0, "Hello.")).toEqual({
      value: "Hello.",
      caret: 6,
    });
  });

  test("after a word, a space first; before one, a space after", () => {
    expect(insertDictation("Salut ça va", 5, 5, "Gwenaëlle,")).toEqual({
      value: "Salut Gwenaëlle, ça va",
      caret: 16,
    });
  });

  test("no space after a space, a line start or an opening bracket", () => {
    expect(insertDictation("Note: ", 6, 6, "done").value).toBe("Note: done");
    expect(insertDictation("one\n", 4, 4, "two").value).toBe("one\ntwo");
    expect(insertDictation("(", 1, 1, "aside").value).toBe("(aside");
  });

  test("a selection is replaced", () => {
    expect(insertDictation("say foo now", 4, 7, "bar")).toEqual({
      value: "say bar now",
      caret: 7,
    });
  });

  test("nothing said changes nothing", () => {
    expect(insertDictation("keep", 2, 2, "")).toEqual({
      value: "keep",
      caret: 2,
    });
  });
});

/** A socket the test opens and answers (voiceChannel.test.ts has its like). */
class FakeSocket {
  readyState = 0;
  bufferedAmount = 0;
  binaryType: BinaryType = "blob";
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  sent: (string | Int16Array)[] = [];
  send(data: string | ArrayBufferView<ArrayBuffer>) {
    this.sent.push(
      typeof data === "string"
        ? data
        : new Int16Array(
            data.buffer.slice(
              data.byteOffset,
              data.byteOffset + data.byteLength,
            ),
          ),
    );
  }
  close() {
    this.readyState = 3;
  }
  open() {
    this.readyState = 1;
    this.onopen?.(new Event("open"));
  }
  tell(event: object) {
    this.onmessage?.({ data: JSON.stringify(event) } as MessageEvent);
  }
  ops() {
    return this.sent
      .filter((data): data is string => typeof data === "string")
      .map((data) => JSON.parse(data).op);
  }
  audio() {
    return this.sent.filter(
      (data): data is Int16Array => typeof data !== "string",
    );
  }
}

class FakeNode {
  connect<T>(next: T) {
    return next;
  }
  disconnect() {}
}

let taps: FakeTap[] = [];
let modulesAdded = 0;
let tracksStopped = 0;

class FakeTap extends FakeNode {
  port: {
    onmessage: ((event: MessageEvent<Float32Array>) => void) | null;
  } = { onmessage: null };
  constructor() {
    super();
    taps.push(this);
  }
  /** The worklet hands the page a block of the microphone. */
  deliver(data: Float32Array) {
    this.port.onmessage?.({ data } as MessageEvent<Float32Array>);
  }
}

class FakeContext {
  state = "suspended";
  sampleRate = 48_000;
  destination = new FakeNode();
  audioWorklet = {
    addModule: async () => {
      modulesAdded += 1;
    },
  };
  async resume() {
    this.state = "running";
  }
  async suspend() {
    this.state = "suspended";
  }
  async close() {
    this.state = "closed";
  }
  createGain() {
    return Object.assign(new FakeNode(), { gain: { value: 1 } });
  }
  createMediaStreamSource() {
    return new FakeNode();
  }
}

const fakeStream = () =>
  ({
    getTracks: () => [
      {
        stop: () => {
          tracksStopped += 1;
        },
      },
    ],
  }) as unknown as MediaStream;

const settled = async () => {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
};

/** 40 ms of the microphone at 48 kHz, its level `level`. */
const block = (level: number) => new Float32Array(1920).fill(level);

/** The 16 kHz samples the dictation makes of `blocks`. */
function downsampled(blocks: Float32Array[]): number[] {
  const downsampler = new Downsampler(48_000);
  const all: number[] = [];
  for (const each of blocks) all.push(...downsampler.push(each));
  return all;
}

/** Those samples in the 40 ms chunks sent while streaming. */
function chunked(all: number[]): number[][] {
  const chunks: number[][] = [];
  for (let at = 0; at + 640 <= all.length; at += 640)
    chunks.push(all.slice(at, at + 640));
  return chunks;
}

const target = { kind: "chat" as const, before: "", after: "" };

describe("startDictation", () => {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  beforeEach(() => {
    taps = [];
    tracksStopped = 0;
    for (const [key, value] of Object.entries({
      AudioContext: FakeContext,
      AudioWorkletNode: FakeTap,
      navigator: {
        language: "en-US",
        mediaDevices: { getUserMedia: async () => fakeStream() },
      },
    })) {
      saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key));
      Object.defineProperty(globalThis, key, {
        value,
        configurable: true,
        writable: true,
      });
    }
  });
  afterEach(() => {
    for (const [key, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete (globalThis as Record<string, unknown>)[key];
    }
    saved.clear();
  });

  test("what is said before the connection opens is sent after the listen, in order", async () => {
    const socket = new FakeSocket();
    const connecting: boolean[] = [];
    let started = false;
    const starting = startDictation(target, () => {}, undefined, {
      connect: () => socket,
      onConnecting: (now) => connecting.push(now),
    }).then((dictating) => {
      started = true;
      return dictating;
    });
    await settled();
    expect(taps.length).toBe(1);
    // Listening once the microphone delivers, not before.
    expect(started).toBe(false);
    const blocks = Array.from({ length: 30 }, (_, i) => block((i % 7) / 10));
    for (const each of blocks.slice(0, 20)) taps[0]!.deliver(each);
    const dictating = await starting;
    // Listening while the server is not reached yet: said so.
    expect(connecting).toEqual([true]);
    expect(socket.sent).toEqual([]);

    socket.open();
    await settled();
    expect(connecting).toEqual([true, false]);
    expect(socket.ops()).toEqual(["listen"]);
    expect(typeof socket.sent[0]).toBe("string");
    for (const each of blocks.slice(20)) taps[0]!.deliver(each);
    expect(socket.audio().map((chunk) => [...chunk])).toEqual(
      chunked(downsampled(blocks)),
    );

    const finishing = dictating.finish();
    socket.tell({ event: "listening", session: 1, resume: "r" });
    socket.tell({ event: "final", session: 1, text: "Hello.", cleaned: true });
    expect(await finishing).toEqual({ text: "Hello.", cleaned: true });
    expect(socket.ops()).toEqual(["listen", "finish"]);
    expect(tracksStopped).toBe(1);
  });

  test("finished before the connection opens: all of it is sent, then finish", async () => {
    const socket = new FakeSocket();
    const starting = startDictation(target, () => {}, undefined, {
      connect: () => socket,
    });
    await settled();
    const blocks = Array.from({ length: 5 }, (_, i) => block(i / 10));
    for (const each of blocks) taps[0]!.deliver(each);
    const dictating = await starting;
    const finishing = dictating.finish();
    await settled();
    expect(socket.sent).toEqual([]);
    socket.open();
    await settled();
    expect(socket.ops()).toEqual(["listen", "finish"]);
    expect(typeof socket.sent[0]).toBe("string");
    expect(typeof socket.sent[socket.sent.length - 1]).toBe("string");
    expect(socket.audio().flatMap((chunk) => [...chunk])).toEqual(
      downsampled(blocks),
    );
    socket.tell({ event: "listening", session: 2, resume: "r" });
    socket.tell({ event: "final", session: 2, text: "Yes.", cleaned: true });
    expect((await finishing).text).toBe("Yes.");
  });

  test("the tap's worklet is loaded once across dictations", async () => {
    const before = modulesAdded;
    for (let i = 0; i < 2; i += 1) {
      const socket = new FakeSocket();
      const starting = startDictation(target, () => {}, undefined, {
        connect: () => socket,
      });
      await settled();
      taps[taps.length - 1]!.deliver(block(0.1));
      socket.open();
      (await starting).cancel();
      await settled();
    }
    expect(taps.length).toBe(2);
    expect(modulesAdded - before).toBeLessThanOrEqual(1);
    expect(modulesAdded).toBe(1);
    expect(tracksStopped).toBe(2);
  });

  test("a connection that does not open drops what was kept and says so", async () => {
    const socket = new FakeSocket();
    const failed: string[] = [];
    const starting = startDictation(target, () => {}, undefined, {
      connect: () => socket,
      onFailed: (error) => failed.push(error.message),
    });
    await settled();
    taps[0]!.deliver(block(0.1));
    const dictating = await starting;
    socket.onerror?.(new Event("error"));
    await settled();
    expect(failed).toEqual(["The voice connection failed"]);
    expect(tracksStopped).toBe(1);
    expect(socket.sent).toEqual([]);
    await expect(dictating.finish()).rejects.toThrow();
  });

  test("a connection failing before the microphone starts fails the start", async () => {
    const socket = new FakeSocket();
    const starting = startDictation(target, () => {}, undefined, {
      connect: () => socket,
    });
    socket.onerror?.(new Event("error"));
    await expect(starting).rejects.toThrow("The voice connection failed");
    await settled();
    // The microphone that opened meanwhile is let go.
    expect(tracksStopped).toBe(1);
  });

  test("what is kept is capped: a connection that never opens fails", async () => {
    const socket = new FakeSocket();
    const failed: string[] = [];
    const starting = startDictation(target, () => {}, undefined, {
      connect: () => socket,
      onFailed: (error) => failed.push(error.message),
    });
    await settled();
    const tap = taps[0]!;
    tap.deliver(block(0));
    await starting;
    for (let i = 0; i < BUFFER_SECONDS * 25 + 2; i += 1) tap.deliver(block(0));
    expect(failed).toEqual(["The voice connection did not open"]);
    socket.open();
    await settled();
    expect(socket.sent).toEqual([]);
  });
});
