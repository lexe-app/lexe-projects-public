import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SealedChannel } from "./channel";
import {
  BUFFER_S,
  DesktopSound,
  MAX_BEHIND_S,
  PacketReader,
  rtpPayload,
  Schedule,
} from "./sound.svelte";

/** An RTP packet carrying `payload`, as GStreamer's `rtpopuspay` sends. */
function rtp(payload: number[], seq = 0): Uint8Array {
  const header = [0x80, 0x60, seq >> 8, seq & 0xff, 0, 0, 0, 0, 1, 2, 3, 4];
  return Uint8Array.from([...header, ...payload]);
}

/** `packet` behind its 16-bit length, as the encoder sends each. */
function framed(packet: Uint8Array): Uint8Array {
  return Uint8Array.from([packet.length >> 8, packet.length & 0xff, ...packet]);
}

describe("the sound's packets", () => {
  it("come out whole, however the stream is cut", () => {
    const packets = [rtp([1, 2, 3]), rtp([4]), rtp(new Array(300).fill(5))];
    const stream = Uint8Array.from(packets.flatMap((p) => [...framed(p)]));

    for (const cut of [1, 2, 7, 15, stream.length]) {
      const reader = new PacketReader();
      const read = [];
      for (let at = 0; at < stream.length; at += cut) {
        read.push(...reader.push(stream.subarray(at, at + cut)));
      }
      expect(read).toEqual(packets);
    }
  });

  it("carry Opus behind RTP's header, CSRCs, extension and padding", () => {
    expect(rtpPayload(rtp([7, 8, 9]))).toEqual(Uint8Array.from([7, 8, 9]));

    // Two CSRCs, an extension of one word, and two bytes of padding.
    const full = Uint8Array.from([
      0xb2,
      0x60,
      0,
      1,
      0,
      0,
      0,
      0,
      1,
      2,
      3,
      4,
      ...[5, 6, 7, 8, 9, 10, 11, 12],
      ...[0xbe, 0xde, 0, 1, 1, 2, 3, 4],
      7,
      8,
      9,
      0,
      2,
    ]);
    expect(rtpPayload(full)).toEqual(Uint8Array.from([7, 8, 9]));

    // Not RTP version 2, or cut short.
    expect(rtpPayload(Uint8Array.from([0x40, ...rtp([1]).slice(1)]))).toBe(
      null,
    );
    expect(rtpPayload(rtp([]).slice(0, 11))).toBe(null);
  });
});

describe("the sound's schedule", () => {
  const FRAME = 0.02;

  it("plays a buffer behind the clock, and again after silence", () => {
    const schedule = new Schedule();
    expect(schedule.at(10, FRAME)).toBeCloseTo(10 + BUFFER_S);
    // Frames that arrive in time follow each other.
    expect(schedule.at(10.02, FRAME)).toBeCloseTo(10 + BUFFER_S + FRAME);
    expect(schedule.at(10.04, FRAME)).toBeCloseTo(10 + BUFFER_S + 2 * FRAME);

    // Jitter within the buffer changes nothing.
    expect(schedule.at(10.15, FRAME)).toBeCloseTo(10 + BUFFER_S + 3 * FRAME);

    // After silence, which sends nothing, it starts a buffer behind again.
    expect(schedule.at(20, FRAME)).toBeCloseTo(20 + BUFFER_S);
  });

  it("catches up after a burst by dropping what arrives late", () => {
    const schedule = new Schedule();
    // A second held up arrives at once: only its first 200 ms or so play.
    const played = [];
    for (let i = 0; i < 50; i++) played.push(schedule.at(10, FRAME));
    const kept = played.filter((at) => at !== null);
    expect(kept.length).toBe(Math.ceil(MAX_BEHIND_S / FRAME) + 1);
    expect(played.slice(kept.length).every((at) => at === null)).toBe(true);

    // As the sound goes on in time, it is dropped until the buffer is back
    // to its size, well within a second of the burst...
    let now = 10;
    let at: number | null = null;
    while (at === null) {
      now += FRAME;
      at = schedule.at(now, FRAME);
    }
    expect(now - 10).toBeCloseTo(MAX_BEHIND_S + FRAME, 1);
    expect(now - 10).toBeLessThan(0.5);
    // ...and then plays a buffer behind the clock, as before the burst.
    expect(at - now).toBeLessThanOrEqual(BUFFER_S + 1e-9);
    for (let i = 1; i <= 50; i++) {
      expect(schedule.at(now + i * FRAME, FRAME)).toBeCloseTo(at + i * FRAME);
    }
  });
});

/** The part of a sealed channel the sound uses. */
class FakeChannel {
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent<ArrayBuffer>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  closed = false;

  close(): void {
    this.closed = true;
  }

  /** The host's end opens the channel. */
  open(): void {
    this.onopen?.(new Event("open"));
  }

  /** The host's end sends `bytes`, opened. */
  send(bytes: Uint8Array): void {
    const data = bytes.slice().buffer;
    this.onmessage?.({ data } as MessageEvent<ArrayBuffer>);
  }

  /** The host's end goes. */
  drop(): void {
    this.onclose?.(new Event("close") as CloseEvent);
  }
}

/** Every Opus packet decoded, and every frame played, in order. */
const decoded: number[][] = [];
const played: number[] = [];

/** A decoder whose every packet decodes at once to a 20 ms frame. */
class FakeDecoder {
  static supported = true;
  state = "unconfigured";
  readonly #output: (data: AudioData) => void;

  static async isConfigSupported(config: AudioDecoderConfig) {
    return { supported: FakeDecoder.supported, config };
  }

  constructor(init: AudioDecoderInit) {
    this.#output = init.output;
  }

  configure(config: AudioDecoderConfig): void {
    expect(config).toEqual({
      codec: "opus",
      sampleRate: 48000,
      numberOfChannels: 2,
    });
    this.state = "configured";
  }

  decode(chunk: { data: Uint8Array }): void {
    decoded.push([...chunk.data]);
    this.#output({
      numberOfChannels: 2,
      numberOfFrames: 960,
      sampleRate: 48000,
      copyTo: () => {},
      close: () => {},
    } as unknown as AudioData);
  }

  close(): void {
    this.state = "closed";
  }
}

/** An audio context, running unless the page has had no click or key. */
class FakeContext {
  static allowed = true;
  state: AudioContextState = FakeContext.allowed ? "running" : "suspended";
  currentTime = 1;
  destination = {};

  async resume(): Promise<void> {
    if (FakeContext.allowed) this.state = "running";
  }

  async close(): Promise<void> {
    this.state = "closed";
  }

  createBuffer() {
    return { getChannelData: () => new Float32Array(960) };
  }

  createBufferSource() {
    return { connect: () => {}, start: (at: number) => played.push(at) };
  }
}

/**
 * A desktop's sound over fake channels, which open at the host's end's
 * word: the sound, the channels it asked for so far, and the latest.
 */
function openSound() {
  const channels: FakeChannel[] = [];
  const opened = new DesktopSound(async () => {
    const channel = new FakeChannel();
    channels.push(channel);
    return channel as unknown as SealedChannel;
  });
  const latest = () => channels.at(-1);
  return { sound: opened, channels, latest };
}

/** The stream of Opus packets `payloads`. */
function stream(...payloads: number[][]): Uint8Array {
  return Uint8Array.from(
    payloads.flatMap((payload, seq) => [...framed(rtp(payload, seq))]),
  );
}

describe("the desktop's sound", () => {
  let stored: Map<string, string>;

  beforeEach(() => {
    stored = new Map();
    decoded.length = 0;
    played.length = 0;
    FakeDecoder.supported = true;
    FakeContext.allowed = true;
    vi.stubGlobal("AudioDecoder", FakeDecoder);
    vi.stubGlobal("AudioContext", FakeContext);
    vi.stubGlobal(
      "EncodedAudioChunk",
      class {
        data: Uint8Array;
        constructor(init: { data: Uint8Array }) {
          this.data = init.data;
        }
      },
    );
    vi.stubGlobal("navigator", { userActivation: { hasBeenActive: false } });
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => stored.set(key, value),
      removeItem: (key: string) => stored.delete(key),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("plays what arrives once the user clicks, a buffer behind", async () => {
    const { sound, latest } = openSound();
    await vi.waitFor(() => expect(latest()).toBeDefined());
    expect(sound.available).toBe(false);
    latest()?.open();
    expect(sound.available).toBe(true);

    // Before a click or a key, nothing plays.
    latest()?.send(stream([1, 1]));
    expect(decoded).toEqual([]);

    sound.start();
    // Cut mid-packet, as the channel may deliver it.
    const sent = stream([2, 2], [3, 3, 3]);
    latest()?.send(sent.subarray(0, 5));
    latest()?.send(sent.subarray(5));
    expect(decoded).toEqual([
      [2, 2],
      [3, 3, 3],
    ]);
    expect(played[0]).toBeCloseTo(1 + BUFFER_S);
    expect(played[1]).toBeCloseTo(1 + BUFFER_S + 0.02);
  });

  it("plays at once in a page the user clicked in", async () => {
    vi.stubGlobal("navigator", { userActivation: { hasBeenActive: true } });
    const { latest } = openSound();
    await vi.waitFor(() => expect(latest()).toBeDefined());
    latest()?.open();
    latest()?.send(stream([4]));
    expect(decoded).toEqual([[4]]);
  });

  it("is muted per browser, and then keeps no channel open", async () => {
    const { sound, channels, latest } = openSound();
    await vi.waitFor(() => expect(latest()).toBeDefined());
    latest()?.open();
    sound.start();
    expect(sound.muted).toBe(false);

    sound.toggle();
    expect(sound.muted).toBe(true);
    expect(latest()?.closed).toBe(true);
    expect(sound.available).toBe(true);

    // Remembered, and the next screen's sound opens only to learn it has
    // any.
    const next = openSound();
    expect(next.sound.muted).toBe(true);
    await vi.waitFor(() => expect(next.latest()).toBeDefined());
    next.latest()?.open();
    expect(next.sound.available).toBe(true);
    expect(next.latest()?.closed).toBe(true);

    // Unmuting opens a new channel, under a new session.
    sound.toggle();
    expect(sound.muted).toBe(false);
    await vi.waitFor(() => expect(channels.length).toBe(2));
    latest()?.open();
    latest()?.send(stream([5]));
    expect(decoded).toEqual([[5]]);
    expect(stored.size).toBe(0);
  });

  it("has none from a host without it, and asks once", async () => {
    let asked = 0;
    const sound = new DesktopSound(async () => {
      asked++;
      throw new Error("Not found");
    });
    await vi.waitFor(() => expect(asked).toBe(1));
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(asked).toBe(1);
    expect(sound.available).toBe(false);

    // A channel that closes before it opens, as one refused by a host
    // without the route through the relay.
    const { sound: refused, channels, latest } = openSound();
    await vi.waitFor(() => expect(latest()).toBeDefined());
    latest()?.drop();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(refused.available).toBe(false);
    expect(channels.length).toBe(1);
  });

  it("has none in a browser without AudioDecoder or Opus", async () => {
    for (const without of ["AudioDecoder", "Opus"]) {
      if (without === "AudioDecoder") vi.stubGlobal("AudioDecoder", undefined);
      else FakeDecoder.supported = false;
      const { sound, channels } = openSound();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(channels).toEqual([]);
      expect(sound.available).toBe(false);
      vi.stubGlobal("AudioDecoder", FakeDecoder);
    }
  });

  it("stops for good when its channel drops, until the screen reopens", async () => {
    const { sound, channels, latest } = openSound();
    await vi.waitFor(() => expect(latest()).toBeDefined());
    latest()?.open();
    latest()?.drop();
    expect(sound.available).toBe(false);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(channels.length).toBe(1);

    // And when the screen closes.
    const next = openSound();
    await vi.waitFor(() => expect(next.latest()).toBeDefined());
    next.latest()?.open();
    next.sound.close();
    expect(next.latest()?.closed).toBe(true);
  });
});
