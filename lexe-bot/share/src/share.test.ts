import { describe, expect, it, vi } from "vitest";
import vectors from "../../core/tests/share-vectors.json";
import { MAX_SEALED_LEN, openShare, parseLink, readSealed } from "./share.ts";

const sample = vectors[0];
const sealed = () => new Uint8Array(Buffer.from(sample.sealed, "base64url"));
const id = "0123456789abcdef".repeat(2);

describe("sealed shares", () => {
  it.each(
    vectors.map(({ document }, index) => [document.file_name, index] as const),
  )("opens the Rust vector for %s", async (_, index) => {
    const vector = vectors[index];
    const doc = await openShare(
      vector.key,
      new Uint8Array(Buffer.from(vector.sealed, "base64url")),
    );
    expect(doc).toEqual({
      fileName: vector.document.file_name,
      title: vector.document.title,
      mediaType: vector.document.media_type,
      data: new Uint8Array(Buffer.from(vector.document.data, "base64url")),
    });
  });

  it.each([
    ["version", 0],
    ["envelope version", 1],
    ["per-copy randomness", 2],
    ["ciphertext", 34],
    ["tag", -1],
  ] as const)("refuses a changed %s", async (_, byte) => {
    const changed = sealed();
    changed[byte < 0 ? changed.length + byte : byte] ^= 1;
    await expect(openShare(sample.key, changed)).rejects.toThrow();
  });

  it("refuses the wrong key", async () => {
    const different = Buffer.from(sample.key, "base64url");
    different[0] ^= 1;
    await expect(
      openShare(different.toString("base64url"), sealed()),
    ).rejects.toThrow();
  });

  it("refuses an overlong copy before deriving a key", async () => {
    const loadKey = vi.spyOn(crypto.subtle, "importKey");
    try {
      const bytes = new Uint8Array(MAX_SEALED_LEN + 1);
      bytes[0] = 1;
      await expect(openShare(sample.key, bytes)).rejects.toThrow(
        "exceeds limit",
      );
      expect(loadKey).not.toHaveBeenCalled();
    } finally {
      loadKey.mockRestore();
    }
  });

  it("refuses and cancels an oversized stream without a length header", async () => {
    const cancel = vi.fn();
    const stream = new ReadableStream({
      start(controller) {
        controller.enqueue(new Uint8Array(MAX_SEALED_LEN));
        controller.enqueue(new Uint8Array(1));
      },
      cancel,
    });
    await expect(readSealed(new Response(stream))).rejects.toThrow(
      "exceeds limit",
    );
    expect(cancel).toHaveBeenCalledOnce();
  });

  it("cancels a body whose declared length already exceeds the limit", async () => {
    const cancel = vi.fn();
    const response = new Response(new ReadableStream({ cancel }), {
      headers: { "Content-Length": String(MAX_SEALED_LEN + 1) },
    });
    await expect(readSealed(response)).rejects.toThrow("exceeds limit");
    expect(cancel).toHaveBeenCalledOnce();
  });
});

describe("share links", () => {
  const key = sample.key;

  it("accepts the exact fragment spelling", () => {
    expect(parseLink(`/${id}#k=${key}`)).toEqual({ id, key });
  });

  it.each([
    ["missing fragment", `/${id}`],
    ["empty fragment", `/${id}#`],
    ["key in the path", `/${id}/${key}`],
    ["key in the query", `/${id}?k=${key}`],
    ["empty query before fragment", `/${id}?#k=${key}`],
    ["query before fragment", `/${id}?p=1#k=${key}`],
    ["extra fragment parameter", `/${id}#k=${key}&a=b`],
    ["alternate fragment name", `/${id}#K=${key}`],
    ["short key", `/${id}#k=${key.slice(1)}`],
    ["long key", `/${id}#k=${key}A`],
    ["noncanonical key", `/${id}#k=${key.slice(0, -1)}B`],
    ["invalid base64url alphabet", `/${id}#k=+${key.slice(1)}`],
    ["padding", `/${id}#k=${key}=`],
    ["short ID", `/${id.slice(1)}#k=${key}`],
    ["uppercase ID", `/${id.toUpperCase()}#k=${key}`],
    ["ID outside the hex alphabet", `/x${id.slice(1)}#k=${key}`],
    ["trailing slash", `/${id}/#k=${key}`],
  ])("refuses a link with %s", (_, link) => {
    expect(parseLink(link) === null).toBe(true);
  });
});
