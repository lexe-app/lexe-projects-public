import { bytesToHex } from "@noble/hashes/utils.js";
import { describe, expect, it } from "vitest";
import { deriveUserKey } from "../keys";
import {
  agree,
  Direction,
  deriveKey,
  frameNonce,
  newClientKey,
  Opener,
  Sealer,
  signRequest,
  transcript,
} from "./session";

/** Core's `session::test::request(0)`. */
function request() {
  const key = deriveUserKey(new Uint8Array(32));
  const tenantId = "01".repeat(16);
  return signRequest(
    key,
    tenantId,
    new Uint8Array(65).fill(2),
    "03".repeat(32),
  );
}

const fill = (len: number, byte: number) =>
  new Uint8Array(len).fill(byte) as Uint8Array<ArrayBuffer>;

async function rawKey(key: CryptoKey): Promise<string> {
  return bytesToHex(new Uint8Array(await crypto.subtle.exportKey("raw", key)));
}

// The vectors are core's snapshots (`core/src/session.rs`).
describe("session", () => {
  it("signs requests as core does", () => {
    expect(request().user_sig).toBe(
      "7c6925a2305a4de694ced187eafb692ef12ae0778be6b5812804567bcbfbb77a" +
        "b85f53b0c68637dc51bb8286d7d590806f296d4b6409c6a9ff83d7070e7c6e02",
    );
  });

  it("derives the key as core does", async () => {
    const signed = transcript(request(), fill(65, 5));
    expect(bytesToHex(signed.subarray(0, 21))).toBe(
      bytesToHex(new TextEncoder().encode("lexe.cloud session v1")),
    );
    expect(signed.length).toBe(21 + 32 + 16 + 65 + 65);

    const key = await deriveKey(fill(32, 7), signed, true);
    expect(await rawKey(key)).toBe(
      "e985673744584fc2d106163328e8aa7f6d403172ea83df461919c09aa1084b66",
    );
  });

  it("derives core's separate keys for the screen and sound", async () => {
    for (const [stream, expected] of [
      [
        "screen",
        "a83c7b65be2c5834b3621b328944420359856d64caf58d215ed99331686e05cd",
      ],
      [
        "sound",
        "4683c65d0e9bc7045c3d4f5d31a57cd7a32da676c2874934e35f325cbed06151",
      ],
    ] as const) {
      const signed = transcript({ ...request(), stream }, fill(65, 5));
      const key = await deriveKey(fill(32, 7), signed, true);
      expect(await rawKey(key)).toBe(expected);
    }
  });

  it("frames messages as hostd does", async () => {
    expect(bytesToHex(frameNonce(Direction.HostToClient, 0x0102))).toBe(
      "010000000000000000000102",
    );

    const transcript = new TextEncoder().encode("transcript");
    const key = await deriveKey(fill(32, 7), transcript);
    const sealer = new Sealer(key, Direction.HostToClient);
    const first = await sealer.seal(new TextEncoder().encode("first"));
    const second = await sealer.seal(new TextEncoder().encode("second"));
    expect(bytesToHex(new Uint8Array(second))).toBe(
      "6ee8f7e2994181a3c9db43ddbe856689e6e075bb3780",
    );

    // Opened in order, and one way only.
    const open = (direction: Direction, message: ArrayBuffer) =>
      new Opener(key, direction).open(new Uint8Array(message));
    await expect(open(Direction.HostToClient, second)).rejects.toThrow();
    await expect(open(Direction.ClientToHost, first)).rejects.toThrow();
    const opener = new Opener(key, Direction.HostToClient);
    const decode = (payload: ArrayBuffer) => new TextDecoder().decode(payload);
    expect(decode(await opener.open(new Uint8Array(first)))).toBe("first");
    expect(decode(await opener.open(new Uint8Array(second)))).toBe("second");
  });

  it("agrees a key only with the attested certificate's key", async () => {
    // hostd's certificate key, and its answer to a request.
    const ecdsa = { name: "ECDSA", namedCurve: "P-256" };
    const ecdh = { name: "ECDH", namedCurve: "P-256" };
    const certKey = await crypto.subtle.generateKey(ecdsa, false, ["sign"]);
    const spki = new Uint8Array(
      await crypto.subtle.exportKey("spki", certKey.publicKey),
    );
    const client = await newClientKey();
    const userKey = deriveUserKey(new Uint8Array(32));
    const nonce = "03".repeat(32);
    const request = signRequest(
      userKey,
      "01".repeat(16),
      client.publicKey,
      nonce,
    );
    const host = await crypto.subtle.generateKey(ecdh, false, ["deriveBits"]);
    const hostPk = new Uint8Array(
      await crypto.subtle.exportKey("raw", host.publicKey),
    );
    const signed = transcript(request, hostPk);
    const sign = async (key: CryptoKey) =>
      new Uint8Array(
        await crypto.subtle.sign(
          { name: "ECDSA", hash: "SHA-256" },
          key,
          signed,
        ),
      );
    const response = {
      session_id: "04".repeat(16),
      host_pk: bytesToHex(hostPk),
      sig: bytesToHex(await sign(certKey.privateKey)),
    };

    // Both ends derive the same key.
    const key = await agree(request, response, client, spki);
    const clientPk = await crypto.subtle.importKey(
      "raw",
      client.publicKey as Uint8Array<ArrayBuffer>,
      ecdh,
      false,
      [],
    );
    const shared = await crypto.subtle.deriveBits(
      { name: "ECDH", public: clientPk },
      host.privateKey,
      256,
    );
    const hostKey = await deriveKey(new Uint8Array(shared), signed);
    const sealed = await new Sealer(hostKey, Direction.HostToClient).seal(
      new TextEncoder().encode("hello"),
    );
    const opened = await new Opener(key, Direction.HostToClient).open(
      new Uint8Array(sealed),
    );
    expect(new TextDecoder().decode(opened)).toBe("hello");

    // Another key's signature, or a substituted host key, opens nothing.
    const other = await crypto.subtle.generateKey(ecdsa, false, ["sign"]);
    const forged = {
      ...response,
      sig: bytesToHex(await sign(other.privateKey)),
    };
    await expect(agree(request, forged, client, spki)).rejects.toThrow(
      "does not verify",
    );
    const swapped = { ...response, host_pk: bytesToHex(client.publicKey) };
    await expect(agree(request, swapped, client, spki)).rejects.toThrow(
      "does not verify",
    );
  });
});
