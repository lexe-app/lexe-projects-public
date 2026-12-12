import { describe, expect, it } from "vitest";
import { BAD_FRAME, SealedChannel } from "./channel";
import { Direction, Sealer } from "./session";

/** The part of an open WebSocket the channel uses. */
class FakeSocket {
  binaryType: BinaryType = "blob";
  protocol = "";
  readyState: number = WebSocket.OPEN;
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  closedWith: number | undefined;
  /** What was sent as text, which is not sealed. */
  texts: string[] = [];

  send(data: unknown): void {
    if (typeof data === "string") this.texts.push(data);
  }

  close(code?: number): void {
    this.closedWith = code;
  }
}

/**
 * A channel over a fake socket, the host's end that seals what it sends
 * through it, and what the channel has handed noVNC.
 */
async function open() {
  const key = await crypto.subtle.generateKey(
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
  const socket = new FakeSocket();
  const channel = new SealedChannel(socket as unknown as WebSocket, key);
  const delivered: string[] = [];
  channel.onmessage = (event) =>
    delivered.push(new TextDecoder().decode(event.data));

  const sealer = new Sealer(key, Direction.HostToClient);
  const host = {
    /** Seals each of `texts` in turn, then sends them in that order. */
    async send(...texts: string[]) {
      const sealed = [];
      for (const text of texts) {
        sealed.push(await sealer.seal(new TextEncoder().encode(text)));
      }
      for (const data of sealed) socket.onmessage?.({ data });
    },
  };
  return { channel, socket, host, delivered };
}

/** Long enough for the channel to open what was sent. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

describe("the desktop's channel", () => {
  it("holds what arrives while paused, and hands it over in order", async () => {
    const { channel, host, delivered } = await open();
    await host.send("a");
    await expect.poll(() => delivered).toEqual(["a"]);

    channel.pause();
    await host.send("b", "c", "d");
    await settle();
    expect(delivered).toEqual(["a"]);

    // What was held comes at once, before anything after it.
    channel.resume();
    expect(delivered).toEqual(["a", "b", "c", "d"]);
    await host.send("e");
    await expect.poll(() => delivered).toEqual(["a", "b", "c", "d", "e"]);
  });

  it("loses nothing and keeps order however pauses fall", async () => {
    const { channel, host, delivered } = await open();
    const sent = Array.from({ length: 60 }, (_, i) => `${i}`);
    for (const [i, text] of sent.entries()) {
      // Pauses and resumes, some while messages are still being opened.
      if (i % 7 === 3) channel.pause();
      if (i % 11 === 5) channel.resume();
      if (i % 13 === 0) channel.pause();
      await host.send(text);
      if (i % 5 === 0) await settle();
    }
    channel.resume();
    await expect.poll(() => delivered).toEqual(sent);
  });

  it("still closes on a message that fails to open while paused", async () => {
    const { channel, socket, host, delivered } = await open();
    channel.pause();
    await host.send("a");
    socket.onmessage?.({ data: new ArrayBuffer(32) });
    await expect.poll(() => socket.closedWith).toBe(BAD_FRAME);
    expect(channel.tampered).toBe(true);

    // What opened before it is still noVNC's.
    channel.resume();
    expect(delivered).toEqual(["a"]);
  });

  it("reports input to the relay in the clear, while open", async () => {
    const { channel, socket } = await open();
    channel.reportInput();
    expect(socket.texts).toEqual(["input"]);
    socket.readyState = WebSocket.CLOSING;
    channel.reportInput();
    expect(socket.texts).toEqual(["input"]);
  });
});
