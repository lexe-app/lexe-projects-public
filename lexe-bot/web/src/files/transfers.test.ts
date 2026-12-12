import { afterEach, describe, expect, it, vi } from "vitest";

/** The client's file calls, as a test answers them. */
const client = {
  writeFile: vi.fn(),
  cancelUpload: vi.fn(),
};
vi.mock("../lib/views.svelte", () => ({ connected: async () => client }));

const { PIECE, transfers, upload } = await import("./transfers.svelte");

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
