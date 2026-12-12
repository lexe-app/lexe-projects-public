/**
 * The desktop's sound. The desktop's encoder sends Opus, 48 kHz stereo in
 * 20 ms packets, each in RTP behind its 16-bit length (RFC 4571), through
 * hostd on a sealed channel of its own, under a session of its own
 * (`lexe_cloud_core::session`). The page decodes it with WebCodecs'
 * `AudioDecoder` and plays it through Web Audio a little behind the clock,
 * to ride out the network's jitter. Nothing goes from the page to the
 * desktop.
 */

import type { SealedChannel } from "./channel";

/** What the desktop's encoder sends. */
export const OPUS: AudioDecoderConfig = {
  codec: "opus",
  sampleRate: 48_000,
  numberOfChannels: 2,
};

/**
 * How far behind the clock the page plays what arrives, in seconds: enough
 * to ride out the network's jitter.
 */
export const BUFFER_S = 0.12;

/**
 * How much further behind the page may fall, as when what was held up
 * arrives at once, before it drops what arrives late until it is back:
 * little enough that a video's sound stays near its picture.
 */
export const MAX_BEHIND_S = 0.2;

/** Where this browser remembers that it muted the desktop. */
const MUTED_KEY = "lexe-cloud.sound-muted";

/** Whether this browser can play the desktop's sound. */
export async function canDecode(): Promise<boolean> {
  if (typeof AudioDecoder === "undefined") return false;
  if (typeof AudioContext === "undefined") return false;
  try {
    return (await AudioDecoder.isConfigSupported(OPUS)).supported === true;
  } catch {
    return false;
  }
}

/**
 * Splits the encoder's stream, in whatever pieces the channel delivers it,
 * into its RTP packets, each of which comes behind its 16-bit big-endian
 * length.
 */
export class PacketReader {
  #pending = new Uint8Array(0);

  /** The packets that `chunk` completes, in order. */
  push(chunk: Uint8Array): Uint8Array[] {
    const data = this.#pending.length ? concat(this.#pending, chunk) : chunk;
    const packets: Uint8Array[] = [];
    let at = 0;
    while (data.length - at >= 2) {
      const len = (data[at] << 8) | data[at + 1];
      if (data.length - at - 2 < len) break;
      packets.push(data.subarray(at + 2, at + 2 + len));
      at += 2 + len;
    }
    this.#pending = data.slice(at);
    return packets;
  }
}

function concat(a: Uint8Array, b: Uint8Array): Uint8Array {
  const joined = new Uint8Array(a.length + b.length);
  joined.set(a);
  joined.set(b, a.length);
  return joined;
}

/**
 * The payload of RTP packet `packet` (RFC 3550): what follows its header,
 * CSRCs and extension, less its padding. `null` unless it is RTP version 2.
 */
export function rtpPayload(packet: Uint8Array): Uint8Array | null {
  if (packet.length < 12 || packet[0] >> 6 !== 2) return null;
  let start = 12 + 4 * (packet[0] & 0x0f);
  if (packet[0] & 0x10) {
    if (packet.length < start + 4) return null;
    start += 4 + 4 * ((packet[start + 2] << 8) | packet[start + 3]);
  }
  const padding = packet[0] & 0x20 ? packet[packet.length - 1] : 0;
  const end = packet.length - padding;
  return start <= end ? packet.subarray(start, end) : null;
}

/**
 * When each decoded frame plays, on the audio clock: [`BUFFER_S`] behind
 * the clock from the first frame, and again whenever it runs dry, as it
 * does through silence, for which the encoder sends next to nothing. Once
 * it falls more than [`MAX_BEHIND_S`] further behind, it drops what arrives
 * until it is back [`BUFFER_S`] behind, a fraction of a second later.
 */
export class Schedule {
  /** When the next frame plays: as the last one scheduled ends. */
  #next = 0;
  #dropping = false;

  /**
   * When a frame of `duration` seconds, decoded at `now`, plays, or `null`
   * to drop it.
   */
  at(now: number, duration: number): number | null {
    if (this.#next <= now) this.#next = now + BUFFER_S;
    const behind = this.#next - now - BUFFER_S;
    if (behind > MAX_BEHIND_S) this.#dropping = true;
    if (this.#dropping) {
      if (behind > 0) return null;
      this.#dropping = false;
    }
    const at = this.#next;
    this.#next += duration;
    return at;
  }
}

/**
 * The sound of an open desktop, from as its screen opens until it closes:
 * a new screen gets a new one. Opens its channel at once, if the browser
 * can decode it, and plays it once the user has clicked or typed in the
 * page, as browsers ask. A channel that fails to open or drops leaves the
 * desktop without sound until its screen opens again. Muted, it keeps no
 * channel open, so that nothing is sent for it.
 */
export class DesktopSound {
  /** Whether the desktop has sound: once its channel first opened. */
  available = $state(false);
  /** Whether this browser muted the desktop's sound. */
  muted = $state(false);

  /** Opens a channel for the sound, under a new session. */
  readonly #open: () => Promise<SealedChannel>;
  /** Counts the channels asked for: an older one is closed once it opens. */
  #generation = 0;
  #channel: SealedChannel | null = null;
  #reader = new PacketReader();
  #context: AudioContext | null = null;
  #schedule = new Schedule();
  #decoder: AudioDecoder | null = null;
  /** Of the next packet to decode, in microseconds. */
  #timestamp = 0;
  #closed = false;

  constructor(open: () => Promise<SealedChannel>) {
    this.#open = open;
    this.muted = localStorage.getItem(MUTED_KEY) !== null;
    // A page the user has clicked in may play at once.
    if (!this.muted && navigator.userActivation?.hasBeenActive) {
      this.#startContext();
    }
    void this.#connect(true);
  }

  /** Starts the sound, if it plays: on the user's click or key. */
  start(): void {
    if (!this.muted && !this.#closed) this.#startContext();
  }

  /** Mutes or unmutes the sound: on the user's click. */
  toggle(): void {
    if (!this.available) return;
    this.muted = !this.muted;
    if (this.muted) {
      localStorage.setItem(MUTED_KEY, "1");
      this.#disconnect();
    } else {
      localStorage.removeItem(MUTED_KEY);
      this.#startContext();
      void this.#connect(false);
    }
  }

  /** Stops the sound for good, as its screen closes. */
  close(): void {
    this.#closed = true;
    this.#disconnect();
  }

  /**
   * Opens the channel. The first time, it opens even if muted, to learn
   * whether the desktop has sound, and closes once it does.
   */
  async #connect(first: boolean): Promise<void> {
    if ((first && !(await canDecode())) || this.#closed) return;
    const generation = ++this.#generation;
    let channel: SealedChannel;
    try {
      channel = await this.#open();
    } catch (e) {
      // As from a host on a release without sound.
      console.warn("Sound:", e);
      if (generation === this.#generation) this.#gone();
      return;
    }
    if (generation !== this.#generation || this.#closed) {
      channel.close();
      return;
    }
    this.#channel = channel;
    this.#reader = new PacketReader();
    channel.onopen = () => {
      this.available = true;
      if (this.muted) this.#disconnect();
    };
    channel.onmessage = (event) => this.#receive(new Uint8Array(event.data));
    channel.onclose = () => {
      if (generation === this.#generation) this.#gone();
    };
  }

  /** The channel failed or dropped: no sound until the screen reopens. */
  #gone(): void {
    this.available = false;
    this.#disconnect();
  }

  /** Closes the channel, if any, and stops what plays. */
  #disconnect(): void {
    this.#generation++;
    this.#channel?.close();
    this.#channel = null;
    if (this.#decoder?.state !== "closed") this.#decoder?.close();
    this.#decoder = null;
    void this.#context?.close();
    this.#context = null;
  }

  /** Creates the audio context, or resumes it if it was not allowed to. */
  #startContext(): void {
    if (this.#context) {
      if (this.#context.state === "suspended") void this.#context.resume();
      return;
    }
    this.#context = new AudioContext({
      latencyHint: "interactive",
      sampleRate: OPUS.sampleRate,
    });
    this.#schedule = new Schedule();
  }

  /** Decodes the packets `chunk` completes, once the sound plays. */
  #receive(chunk: Uint8Array): void {
    for (const packet of this.#reader.push(chunk)) {
      const opus = rtpPayload(packet);
      if (!opus?.length || this.#context?.state !== "running") continue;
      this.#decoder ??= this.#newDecoder();
      const timestamp = this.#timestamp;
      this.#timestamp += 20_000;
      this.#decoder.decode(
        new EncodedAudioChunk({ type: "key", timestamp, data: opus }),
      );
    }
  }

  #newDecoder(): AudioDecoder {
    const decoder = new AudioDecoder({
      output: (data) => this.#play(data),
      error: (e) => {
        console.warn("Sound:", e);
        this.#gone();
      },
    });
    decoder.configure(OPUS);
    return decoder;
  }

  /** Schedules a decoded frame, or drops it if it is late. */
  #play(data: AudioData): void {
    try {
      const context = this.#context;
      if (!context) return;
      const { numberOfChannels, numberOfFrames, sampleRate } = data;
      const at = this.#schedule.at(
        context.currentTime,
        numberOfFrames / sampleRate,
      );
      if (at === null) return;
      const buffer = context.createBuffer(
        numberOfChannels,
        numberOfFrames,
        sampleRate,
      );
      for (let planeIndex = 0; planeIndex < numberOfChannels; planeIndex++) {
        const plane = buffer.getChannelData(planeIndex);
        data.copyTo(plane, { planeIndex, format: "f32-planar" });
      }
      const source = context.createBufferSource();
      source.buffer = buffer;
      source.connect(context.destination);
      source.start(at);
    } finally {
      data.close();
    }
  }
}
