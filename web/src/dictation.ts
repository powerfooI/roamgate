import { routeHttpUrl } from "./httpRoute";
/**
 * Dictation into the message box: the microphone streams to the voice
 * socket in its dictation mode (server/src/http/voice-socket.ts), the raw
 * words come back while they are said, and the cleaned text when the user
 * stops (voice-dictation.ts on the server). Outside voice chat: nothing is
 * routed or read aloud, the text only goes into the box.
 */
import {
  type ChannelEvent,
  type ChannelSocket,
  VoiceChannel,
} from "./voiceChannel";
import { Downsampler, STREAM_RATE, TAP_WORKLET } from "./voiceChat";
import { activeMicrophoneConstraints } from "./webrtcCall";

/** Audio is sent in pieces this long. */
const CHUNK_MS = 40;

/** What a field takes, as the server's cleaner knows them (voice-dictation.ts). */
export type DictationKind =
  | "chat"
  | "email_body"
  | "email_subject"
  | "search"
  | "url"
  | "code"
  | "name"
  | "email_address"
  | "address"
  | "number"
  | "text";

export type DictationTarget = {
  /** chat (a message to an agent), code (a shell command), text... */
  kind: DictationKind;
  /** The field's label or placeholder; by default from its kind. */
  hint?: string;
  /** Whether the field takes several lines; by default all but code. */
  multiLine?: boolean;
  /** The box's text before and after the cursor. */
  before: string;
  after: string;
};

export type DictationResult = {
  text: string;
  /** False: the words as heard (no cleaner, or it failed). */
  cleaned: boolean;
  /** The server heard no words at all: nothing is typed. */
  nothingHeard?: boolean;
};

export type Dictating = {
  /** Stops listening: resolves to the text to put in the box. */
  finish: () => Promise<DictationResult>;
  /** Drops it: nothing is typed. */
  cancel: () => void;
};

/**
 * Where `text` goes in a box holding `value`, the cursor from `start` to
 * `end`: a space before it unless the cursor follows a space, a line start
 * or an opening bracket; one after it when a word follows. The caret ends
 * after the text.
 */
export function insertDictation(
  value: string,
  start: number,
  end: number,
  text: string,
): { value: string; caret: number } {
  if (!text) return { value, caret: end };
  const before = value.slice(0, start);
  const after = value.slice(end);
  const lead = before && !/[\s([{"'«¿¡]$/.test(before) ? " " : "";
  const trail = /^[\p{L}\p{N}]/u.test(after) ? " " : "";
  const inserted = `${lead}${text}${trail}`;
  return {
    value: `${before}${inserted}${after}`,
    caret: before.length + lead.length + text.length,
  };
}

/** The voice socket's URL from this page. */
function socketUrl(): URL {
  const url = new URL(routeHttpUrl("/api/voice/ws"), location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url;
}

/** The field's hint when it names none. */
function defaultHint(kind: DictationKind): string {
  if (kind === "code") return "Shell command";
  if (kind === "chat") return "Message to the agent";
  return "";
}

/** What is said while the connection opens is kept this long, at most. */
export const BUFFER_SECONDS = 30;
/** The microphone gives nothing this long after the tap: it did not start. */
export const MIC_START_MS = 5000;

/**
 * The page's dictation context, kept between dictations (suspended when
 * none runs) so that a tap does not wait for a new one, and the tap's
 * worklet loaded in it once.
 */
let audio: { context: AudioContext; tap: Promise<void> } | null = null;

function dictationAudio(): { context: AudioContext; tap: Promise<void> } {
  if (audio && audio.context.state !== "closed") return audio;
  const context = new AudioContext();
  const url = URL.createObjectURL(
    new Blob([TAP_WORKLET], { type: "text/javascript" }),
  );
  const tap = context.audioWorklet.addModule(url);
  const made = { context, tap };
  audio = made;
  // Loading failed: the next tap tries again with a new context.
  tap.catch(() => {
    if (audio === made) audio = null;
    void context.close().catch(() => {});
  });
  return made;
}

export type DictationOptions = {
  /**
   * Whether the server connection is still opening: what is said
   * meanwhile is kept and sent once it is open.
   */
  onConnecting?: (connecting: boolean) => void;
  /** It failed once listening (the connection did not open): all dropped. */
  onFailed?: (error: Error) => void;
  /** The voice socket; by default this page's /api/voice/ws. */
  connect?: () => ChannelSocket;
};

/**
 * Starts dictating: resolves once the microphone delivers its first
 * samples, the server connection opening meanwhile. `onHeard` gets the
 * words as heard so far, whole each time; `onLoading` whether the
 * server's listening models are still loading (what is said meanwhile is
 * heard once they are). Everything said from the first samples is sent, in
 * order, once the connection is open and the listening asked for.
 */
export async function startDictation(
  target: DictationTarget,
  onHeard: (text: string) => void,
  onLoading?: (loading: boolean) => void,
  options: DictationOptions = {},
): Promise<Dictating> {
  // In the tap's gesture, before any await: the context may only start in
  // one, and the microphone opens first.
  const { context, tap: tapLoaded } = dictationAudio();
  const resumed = context.resume();
  // Awaited once the microphone is open; not left unhandled before.
  resumed.catch(() => {});
  const media = navigator.mediaDevices.getUserMedia({
    audio: activeMicrophoneConstraints(),
  });
  const opening = VoiceChannel.open({
    connect: options.connect ?? (() => new WebSocket(socketUrl())),
  });

  let channel: VoiceChannel | null = null;
  let stream: MediaStream | null = null;
  let nodes: AudioNode[] = [];
  let released = false;
  /** Started: failures go to onFailed, no longer to the caller. */
  let started = false;
  let failStart: (error: Error) => void = () => {};
  const startFailed = new Promise<never>((_, reject) => {
    failStart = reject;
  });
  startFailed.catch(() => {});

  let session: number | null = null;
  let heard = "";
  let nothingHeard = false;
  let settle: (result: DictationResult) => void = () => {};
  let fail: (error: Error) => void = () => {};
  const result = new Promise<DictationResult>((resolve, reject) => {
    settle = resolve;
    fail = reject;
  });
  // Never left unhandled: cancel drops it.
  result.catch(() => {});

  /** Chunks said before the connection was open, in order. */
  let kept: Int16Array<ArrayBuffer>[] = [];
  let keptSamples = 0;
  let chunk: number[] = [];
  let streaming = true;
  /** Finished before the connection opened: said once it is. */
  let finishing = false;

  const stopStreaming = () => {
    if (!streaming) return;
    streaming = false;
    for (const node of nodes) node.disconnect();
    nodes = [];
    for (const track of stream?.getTracks() ?? []) track.stop();
  };
  const release = () => {
    if (released) return;
    released = true;
    stopStreaming();
    channel?.close();
    kept = [];
    keptSamples = 0;
    // Kept for the next dictation, silent meanwhile.
    void context.suspend().catch(() => {});
  };
  const abort = (error: Error) => {
    if (released) return;
    release();
    fail(error);
    if (started) options.onFailed?.(error);
    else failStart(error);
  };

  const listen = (
    event: ChannelEvent & { cleaned?: boolean; nothing_heard?: boolean },
  ) => {
    if (event.event === "listening") {
      session = event.session ?? null;
      return;
    }
    if (event.session !== undefined && event.session !== session) return;
    if (event.event === "loading") onLoading?.(true);
    else if (event.event === "ready") onLoading?.(false);
    else if (event.event === "partial") {
      heard = event.text ?? "";
      onHeard(heard);
    } else if (event.event === "final")
      settle({ text: event.text ?? "", cleaned: event.cleaned === true });
    else if (event.event === "error") {
      nothingHeard = event.nothing_heard === true;
      fail(new Error(event.error ?? "Dictation failed"));
    }
  };

  opening.then(
    (open) => {
      if (released) {
        open.close();
        return;
      }
      channel = open;
      open.listen(listen);
      open.send({
        op: "listen",
        mode: "dictation",
        language: navigator.language.slice(0, 2).toLowerCase(),
        field: {
          app: "roamgate",
          app_label: "Roamgate",
          kind: target.kind,
          hint: target.hint || defaultHint(target.kind),
          multi_line: target.multiLine ?? target.kind !== "code",
        },
        before: target.before,
        after: target.after,
      });
      // What was said meanwhile, in order, before what comes next.
      for (const samples of kept) open.audio(samples);
      kept = [];
      keptSamples = 0;
      if (finishing) open.send({ op: "finish" });
      options.onConnecting?.(false);
    },
    (error: Error) => abort(error),
  );

  const send = (samples: Int16Array<ArrayBuffer>) => {
    if (channel) {
      channel.audio(samples);
      return;
    }
    kept.push(samples);
    keptSamples += samples.length;
    if (keptSamples > BUFFER_SECONDS * STREAM_RATE)
      abort(new Error("The voice connection did not open"));
  };

  try {
    let firstSamples: () => void = () => {};
    const delivering = new Promise<void>((resolve) => {
      firstSamples = resolve;
    });
    const micStarting = (async () => {
      stream = await media;
      if (released) {
        for (const track of stream.getTracks()) track.stop();
        return;
      }
      await Promise.all([resumed, tapLoaded]);
      if (released) return;
      const tap = new AudioWorkletNode(context, "roamgate-tap");
      const mute = context.createGain();
      mute.gain.value = 0;
      const microphone = context.createMediaStreamSource(stream);
      nodes = [microphone, tap, mute];
      microphone.connect(tap);
      tap.connect(mute).connect(context.destination);
      const downsampler = new Downsampler(context.sampleRate);
      const chunkSamples = (STREAM_RATE * CHUNK_MS) / 1000;
      tap.port.onmessage = (event: MessageEvent<Float32Array>) => {
        if (!streaming) return;
        firstSamples();
        for (const sample of downsampler.push(event.data)) chunk.push(sample);
        if (chunk.length >= chunkSamples) {
          const samples = Int16Array.from(chunk);
          chunk = [];
          send(samples);
        }
      };
      let timer: ReturnType<typeof setTimeout> | null = null;
      await Promise.race([
        delivering,
        new Promise<never>((_, reject) => {
          timer = setTimeout(
            () => reject(new Error("The microphone did not start")),
            MIC_START_MS,
          );
        }),
      ]).finally(() => {
        if (timer) clearTimeout(timer);
      });
    })();
    micStarting.catch(() => {});
    await Promise.race([micStarting, startFailed]);
    if (released) throw new Error("Dictation failed");
  } catch (error) {
    release();
    throw error;
  }
  started = true;
  if (!channel) options.onConnecting?.(true);

  const flushChunk = () => {
    if (!chunk.length) return;
    const samples = Int16Array.from(chunk);
    chunk = [];
    send(samples);
  };
  return {
    finish: async () => {
      flushChunk();
      stopStreaming();
      if (released) throw new Error("Dictation failed");
      if (channel) channel.send({ op: "finish" });
      else finishing = true;
      try {
        return await result;
      } catch (error) {
        if (nothingHeard) return { text: "", cleaned: false, nothingHeard };
        // The connection never opened: nothing was heard to type.
        if (!channel) throw error;
        // What was heard is still the user's: typed as heard.
        return { text: heard.trim(), cleaned: false };
      } finally {
        release();
      }
    },
    cancel: () => {
      stopStreaming();
      // Before the connection opened, the server has nothing to stop.
      channel?.send({ op: "stop" });
      release();
    },
  };
}
