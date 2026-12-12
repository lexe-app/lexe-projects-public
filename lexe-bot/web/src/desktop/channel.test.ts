// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { CLOSE_CODES, DesktopChannel } from "./channel";

/** A channel, what it sent, and what noVNC heard from it. */
function channel() {
  const sent: number[][] = [];
  const opened = new DesktopChannel((data) => sent.push([...data]));
  const messages: number[][] = [];
  const closes: { code: number; clean: boolean }[] = [];
  opened.onmessage = (e) => messages.push([...new Uint8Array(e.data)]);
  opened.onclose = (e) => closes.push({ code: e.code, clean: e.wasClean });
  return { channel: opened, sent, messages, closes };
}

describe("DesktopChannel", () => {
  it("is open from the start, as a socket noVNC attaches", () => {
    const { channel: open } = channel();
    expect(open.readyState).toBe(WebSocket.OPEN);
    expect(open.binaryType).toBe("arraybuffer");
  });

  it("hands noVNC each message as a buffer of just its bytes", () => {
    const { channel: open, messages } = channel();
    open.receive(new Uint8Array([1, 2, 3]));
    open.receive(new Uint8Array([9, 4, 5, 9]).subarray(1, 3));
    expect(messages).toEqual([
      [1, 2, 3],
      [4, 5],
    ]);
  });

  it("sends what noVNC sends, a view or a buffer", () => {
    const { channel: open, sent } = channel();
    open.send(new Uint8Array([9, 1, 2, 9]).subarray(1, 3));
    open.send(new Uint8Array([3]).buffer);
    expect(sent).toEqual([[1, 2], [3]]);
  });

  it("ends once, with the first code, and passes nothing after", async () => {
    const { channel: open, sent, messages, closes } = channel();
    open.end(CLOSE_CODES.tampered);
    open.end(CLOSE_CODES.dropped);
    open.close();
    open.receive(new Uint8Array([1]));
    open.send(new Uint8Array([1]));
    expect(open.readyState).toBe(WebSocket.CLOSED);

    // noVNC hears of it after the call that ended it.
    expect(closes).toEqual([]);
    await Promise.resolve();
    expect(closes).toEqual([{ code: CLOSE_CODES.tampered, clean: false }]);
    expect(messages).toEqual([]);
    expect(sent).toEqual([]);
  });

  it("closes clean as noVNC closes it", async () => {
    const { channel: open, closes } = channel();
    open.close();
    await Promise.resolve();
    expect(closes).toEqual([{ code: CLOSE_CODES.closed, clean: true }]);
  });
});
