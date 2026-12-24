import { afterEach, describe, expect, it, vi } from "vitest";

/** The client's file calls, as a test answers them. */
const client = {
  writeFile: vi.fn(),
  cancelUpload: vi.fn(),
};
vi.mock("../lib/views.svelte", () => ({ connected: async () => client }));

const { PIECE, transfers, upload, writeBytes } = await import(
  "./transfers.svelte"
);

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 5_000, interval: 10 });
/** A file of `pieces` pieces. */
const file = (pieces: number) =>
  new File([new Uint8Array(pieces * PIECE)], "big.bin");
const broke = {
  kind: "network",
  message: "The connection to this computer broke. Try again.",
};

afterEach(() => {
  transfers.splice(0);
  vi.resetAllMocks();
});

describe("an upload that fails", () => {
  it("tells the home to drop what it gathered", async () => {
    client.writeFile
      .mockResolvedValueOnce({ upload: "u1", taken: PIECE })
      .mockRejectedValueOnce(broke);
    upload("home", "", [file(3)], []);
    await until(() =>
      expect(transfers.map((t) => t.state)).toEqual([
        { kind: "failed", why: broke.message },
      ]),
    );
    expect(client.writeFile).toHaveBeenCalledTimes(2);
    expect(client.cancelUpload).toHaveBeenCalledExactlyOnceWith("home", "u1");
  });

  it("has nothing to drop before its first piece is taken", async () => {
    client.writeFile.mockRejectedValueOnce(broke);
    upload("home", "", [file(3)], []);
    await until(() => expect(transfers[0]?.state.kind).toBe("failed"));
    expect(client.cancelUpload).not.toHaveBeenCalled();
  });
});

describe("a write a piece at a time", () => {
  /** Has the home take each piece, whole, as part of upload "u1". */
  const takePieces = () =>
    client.writeFile.mockImplementation(
      async (_home, _path, _upload, offset: number, data: Uint8Array) => ({
        upload: "u1",
        taken: offset + data.length,
      }),
    );

  it("sends each piece at its offset, and says which is the last", async () => {
    takePieces();
    const bytes = new Uint8Array(2.5 * PIECE);
    bytes[0] = 1;
    bytes[PIECE] = 2;
    bytes[2 * PIECE] = 3;
    const wrote = vi.fn(() => true);
    const data = new Blob([bytes]);
    expect(await writeBytes("home", "a.bin", data, true, wrote)).toBe(true);

    const calls = client.writeFile.mock.calls.map(
      ([home, path, upload, offset, piece, last, replace]) => [
        home,
        path,
        upload,
        offset,
        piece.length,
        piece[0],
        last,
        replace,
      ],
    );
    expect(calls).toEqual([
      ["home", "a.bin", null, 0, PIECE, 1, false, true],
      ["home", "a.bin", "u1", PIECE, PIECE, 2, false, true],
      ["home", "a.bin", "u1", 2 * PIECE, PIECE / 2, 3, true, true],
    ]);
    expect(wrote.mock.calls).toEqual([[PIECE], [2 * PIECE], [2.5 * PIECE]]);
    expect(client.cancelUpload).not.toHaveBeenCalled();
  });

  it("has the home drop the rest if a piece fails, and throws why", async () => {
    client.writeFile
      .mockResolvedValueOnce({ upload: "u1", taken: PIECE })
      .mockRejectedValueOnce(broke);
    const data = new Blob([new Uint8Array(3 * PIECE)]);
    await expect(writeBytes("home", "a.bin", data, false)).rejects.toBe(broke);
    expect(client.writeFile).toHaveBeenCalledTimes(2);
    expect(client.cancelUpload).toHaveBeenCalledExactlyOnceWith("home", "u1");
  });

  it("stops where it is told to, and has the home drop the rest", async () => {
    takePieces();
    const data = new Blob([new Uint8Array(3 * PIECE)]);
    const whole = await writeBytes("home", "a.bin", data, false, () => false);
    expect(whole).toBe(false);
    expect(client.writeFile).toHaveBeenCalledOnce();
    expect(client.cancelUpload).toHaveBeenCalledExactlyOnceWith("home", "u1");
  });

  it("is whole if told to stop after the last piece", async () => {
    takePieces();
    const data = new Blob(["a"]);
    const whole = await writeBytes("home", "a.bin", data, false, () => false);
    expect(whole).toBe(true);
    expect(client.cancelUpload).not.toHaveBeenCalled();
  });

  it("writes an empty file in one call", async () => {
    takePieces();
    expect(await writeBytes("home", "a.bin", new Blob([]), false)).toBe(true);
    expect(client.writeFile).toHaveBeenCalledExactlyOnceWith(
      "home",
      "a.bin",
      null,
      0,
      new Uint8Array(0),
      true,
      false,
    );
  });
});
