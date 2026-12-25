import { bytesToHex } from "@noble/hashes/utils.js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ApiError, type Desktop, ErrorCode } from "../api";
import { deriveUserKey } from "../keys";
import {
  getAttestation,
  postProvision,
  postProvisionKey,
  postSession,
} from "./api";
import { connectDesktop, desktopWake } from "./desktop";
import { LOG_POLICY } from "./policy";
import { reconnect, retryWake } from "./reconnect";
import { newClientKey, type SessionRequest, transcript } from "./session";

vi.mock("./api", async (original) => ({
  ...(await original<typeof import("./api")>()),
  getAttestation: vi.fn(),
  postProvision: vi.fn(),
  postProvisionKey: vi.fn(),
  postSession: vi.fn(),
}));
const verify = vi.hoisted(() => vi.fn());
vi.mock("../../../wasm/lexe_cloud_wasm.js", () => ({
  default: vi.fn(),
  verify_desktop_wake: verify,
}));

const root = new Uint8Array(32);
const user = deriveUserKey(root);
const wake = desktopWake(
  {
    instance_id: "01".repeat(16),
    data_disk_id: "02".repeat(16),
    placement: { tenant_id: "03".repeat(16) },
  } as Desktop,
  user,
);
const open = (strict = false) =>
  connectDesktop(wake, true, root, async () => "token", vi.fn(), strict);

const sockets = vi.fn();
const seal = vi.fn();
const ecdsa = { name: "ECDSA", namedCurve: "P-256" };
let signer: CryptoKey;
let admission: "wake" | "legacy";

async function answer(request: SessionRequest) {
  const host = await newClientKey();
  const signed = transcript(request, host.publicKey);
  const sig = await crypto.subtle.sign(
    { name: "ECDSA", hash: "SHA-256" },
    signer,
    signed,
  );
  return {
    session_id: "04".repeat(16),
    host_pk: bytesToHex(host.publicKey),
    sig: bytesToHex(new Uint8Array(sig)),
  };
}

beforeEach(async () => {
  vi.resetAllMocks();
  vi.stubGlobal("location", { protocol: "https:", host: "localhost" });
  vi.stubGlobal(
    "WebSocket",
    class {
      constructor(url: string) {
        sockets(url);
      }
    },
  );
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  const cert = await crypto.subtle.generateKey(ecdsa, false, ["sign"]);
  signer = cert.privateKey;
  const spki = await crypto.subtle.exportKey("spki", cert.publicKey);
  admission = "wake";
  vi.mocked(getAttestation).mockImplementation(async (_, _id, nonce) => ({
    doc: { nonce, admission: "wake" },
    tls_cert: btoa("cert"),
    collateral: null,
    policy: { kind: "log", policy: LOG_POLICY, proof: {}, revocations: [] },
    newer_release: null,
  }));
  // Stand in for a selected image. The session and both signatures use
  // real keys, and only this handle supplies the certificate key.
  verify.mockImplementation(
    (doc, nonce, _cert, _policy, _collateral, proposal, required) => {
      expect(JSON.parse(doc).nonce).toBe(nonce);
      expect(JSON.parse(proposal)).toEqual(wake);
      if (required && admission !== "wake") throw new Error("Strict");
      const { owner, container_id, instance_id, data_disk_id } = wake;
      return {
        owner: () => owner,
        key_request: () =>
          JSON.stringify({
            tenant_id: container_id,
            instance_id,
            data_disk_id,
            nonce,
          }),
        report: () =>
          JSON.stringify({
            tls_spki: bytesToHex(new Uint8Array(spki)),
            admission,
            floor: { version: "0.1.0", tree_size: 3 },
          }),
        seal,
      };
    },
  );
  vi.mocked(postSession).mockImplementation((_, _id, request) =>
    answer(request),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

it("uses the same verification for provisioning, screen and sound, then rechecks on reconnect", async () => {
  vi.mocked(postSession).mockRejectedValueOnce(
    new ApiError(403, ErrorCode.NotOwner),
  );
  const key = {
    data_disk: "existing" as const,
    sig: "signature",
    provision_pk: "pk",
  };
  vi.mocked(postProvisionKey).mockResolvedValue(key);
  const sealed = { tenant_id: wake.container_id, sealed: "sealed" };
  seal.mockReturnValue(JSON.stringify(sealed));
  const opened = await open();
  // The display copy cannot change which certificate or challenge
  // the sound channel uses.
  expect(opened.attested).not.toHaveProperty("handle");
  opened.attested.host.tls_spki = "00";
  opened.attested.host.admission = "legacy";
  opened.attested.nonce = "00".repeat(32);
  await opened.openSound();
  expect(verify).toHaveBeenCalledOnce();
  const nonce = vi.mocked(getAttestation).mock.calls[0][2];
  expect(postProvisionKey).toHaveBeenCalledExactlyOnceWith(
    "token",
    wake.instance_id,
    {
      tenant_id: wake.container_id,
      instance_id: wake.instance_id,
      data_disk_id: wake.data_disk_id,
      nonce,
    },
  );
  expect(seal).toHaveBeenCalledExactlyOnceWith(
    JSON.stringify(key),
    root,
    false,
  );
  expect(postProvision).toHaveBeenCalledExactlyOnceWith(
    "token",
    wake.instance_id,
    sealed,
  );
  expect(
    vi.mocked(postSession).mock.calls.map(([, , req]) => req.stream),
  ).toEqual(["screen", "screen", "sound"]);
  for (const [, instance, request] of vi.mocked(postSession).mock.calls) {
    expect(instance).toBe(wake.instance_id);
    expect(request).toMatchObject({ nonce, tenant_id: wake.container_id });
  }
  const retry = () =>
    retryWake(
      wake,
      () => ({ ...wake }),
      async () => {},
      async (original) => {
        expect(original).toBe(wake);
        await open();
        return true;
      },
    );
  expect(await reconnect(retry, [0], async () => {})).toBe(true);
  expect(verify).toHaveBeenCalledTimes(2);
  const next = vi.mocked(getAttestation).mock.calls[1][2];
  expect(next).not.toBe(nonce);
  expect(vi.mocked(postSession).mock.calls[3][2].nonce).toBe(next);
  expect(sockets).toHaveBeenCalledTimes(3);
});

it("rejects a switched account, challenge, certificate or stream before opening a socket", async () => {
  await expect(
    connectDesktop(wake, true, new Uint8Array(32).fill(8), vi.fn(), vi.fn()),
  ).rejects.toThrow("owner");
  expect(verify).not.toHaveBeenCalled();
  vi.mocked(postSession).mockImplementationOnce((_, _id, req) =>
    answer({ ...req, stream: "sound" }),
  );
  await expect(open()).rejects.toThrow("signature");
  vi.mocked(postSession).mockImplementationOnce((_, _id, req) =>
    answer({ ...req, stream: undefined }),
  );
  await expect(open()).rejects.toThrow("signature");
  vi.mocked(postSession).mockImplementationOnce((_, _id, req) =>
    answer({ ...req, nonce: "00".repeat(32) }),
  );
  await expect(open()).rejects.toThrow("signature");
  signer = (await crypto.subtle.generateKey(ecdsa, false, ["sign"])).privateKey;
  await expect(open()).rejects.toThrow("signature");
  expect(sockets).not.toHaveBeenCalled();
});

it("retains legacy sessions without accepting a relay's claim or downgrading strict policy", async () => {
  admission = "legacy";
  const opened = await open();
  expect(opened.attested.host.admission).toBe("legacy");
  expect(vi.mocked(postSession).mock.calls[0][2].stream).toBeUndefined();
  await expect(open(true)).rejects.toThrow("Strict");
  expect(postSession).toHaveBeenCalledOnce();
  expect(postProvisionKey).not.toHaveBeenCalled();
});
