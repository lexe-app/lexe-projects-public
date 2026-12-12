/**
 * Opening a desktop from `/app/desktop`, from as soon as its host is ready,
 * even while its disk attaches: verify the host, and ask it for a session;
 * if it doesn't know the desktop, give it the host secret derived from the
 * root secret, sealed to a key the attested host signed, then ask again. A
 * host knows a desktop once given its host secret since the desktop woke,
 * and starts it once its disk arrives.
 */

import { ApiError, ErrorCode, type HostdTenantState } from "../api";
import type { ProvisionKeyResponse, SealedProvisionRequest } from "./api";
import { sleep } from "./reconnect";

/** What opening is doing, for the page to say. */
export type Step =
  | "connecting"
  | "sending"
  | "attaching"
  | "formatting"
  | "unlocking"
  | "starting";

/**
 * While its host starts the desktop without this Open, as for an unattended
 * wake, or after the relay stopped waiting for it, Open looks at it this
 * often, this many times.
 */
export const FOLLOW_POLL_MS = 1_000;
const FOLLOW_POLLS = 120;

/** What opening does, against the desktop's host, and asks of the page. */
export interface OpenSteps<Host, Channel> {
  /**
   * Whether the desktop is awake, so that its host likely knows it. Else it
   * wakes, its host ready while its disk attaches.
   */
  awake: boolean;
  /** Verifies the desktop's host. */
  verify(): Promise<Host>;
  /** Agrees a session with `host` and opens the desktop's channel. */
  session(host: Host): Promise<Channel>;
  /** The desktop on its host, `null` if the host has none. */
  tenant(): Promise<HostdTenantState | null>;
  /** A key from `host` to seal the host secret to. */
  provisionKey(host: Host): Promise<ProvisionKeyResponse>;
  /** The host secret sealed to `key`. Throws unless `host` signed `key`. */
  seal(host: Host, key: ProvisionKeyResponse): Promise<SealedProvisionRequest>;
  /** Gives the host the sealed host secret; resolves once the desktop runs. */
  provision(sealed: SealedProvisionRequest): Promise<void>;
  onStep(step: Step): void;
}

/** The open desktop, and the host it was verified on. */
export interface Opened<Host, Channel> {
  host: Host;
  channel: Channel;
}

/** The host still waits for the desktop's disk, after Open waited too. */
export class DiskNotAttachedError extends Error {
  constructor() {
    super(
      "Your desktop's disk isn't attached to its host yet. Try again in a moment.",
    );
  }
}

/**
 * Opens the desktop, giving its host the host secret first if it needs it.
 * Its host formats a blank disk unasked.
 */
export async function openDesktop<Host, Channel>(
  steps: OpenSteps<Host, Channel>,
  wait: (ms: number) => Promise<void> = sleep,
): Promise<Opened<Host, Channel>> {
  let host: Host;
  if (steps.awake) {
    host = await steps.verify();
    steps.onStep("connecting");
    try {
      return { host, channel: await steps.session(host) };
    } catch (e) {
      // The relay asks for the desktop's owner, so the host doesn't know it.
      if (!(e instanceof ApiError && e.code === ErrorCode.NotOwner)) throw e;
    }
    await provision(steps, host, wait);
  } else {
    // Its host may be starting it already, as for an unattended wake.
    const [verified, tenant] = await Promise.all([
      steps.verify(),
      steps.tenant(),
    ]);
    host = verified;
    if (tenant && tenant.state !== "failed") {
      await follow(steps, tenant, wait);
    } else {
      await provision(steps, host, wait);
    }
  }

  steps.onStep("connecting");
  return { host, channel: await steps.session(host) };
}

/**
 * Gives `host` the host secret, and waits for the desktop to run. A host
 * that doesn't see the disk yet starts the desktop once it arrives.
 */
async function provision<Host, Channel>(
  steps: OpenSteps<Host, Channel>,
  host: Host,
  wait: (ms: number) => Promise<void>,
): Promise<void> {
  steps.onStep("sending");
  const key = await steps.provisionKey(host);
  const sealed = await steps.seal(host, key);

  steps.onStep(STARTS[key.data_disk]);
  try {
    await steps.provision(sealed);
  } catch (e) {
    // The relay stopped waiting for the desktop, which may yet start.
    if (!(e instanceof ApiError && e.code === ErrorCode.HostUnreachable)) {
      throw e;
    }
    return follow(steps, await steps.tenant(), wait);
  }
}

/** What the host does with the host secret, by what it signed of the disk. */
const STARTS: Record<ProvisionKeyResponse["data_disk"], Step> = {
  blank: "formatting",
  existing: "unlocking",
  absent: "starting",
};

/** Follows the desktop's start on its host until it runs. */
async function follow<Host, Channel>(
  steps: OpenSteps<Host, Channel>,
  tenant: HostdTenantState | null,
  wait: (ms: number) => Promise<void>,
): Promise<void> {
  for (let polls = 0; ; polls++) {
    if (tenant?.state === "running") return;
    // It failed, or was put to sleep.
    if (!tenant || tenant.state === "failed") {
      throw new Error(
        "Your desktop didn't start. Try again, and if it fails again, contact Lexe.",
      );
    }
    const disk = tenant.state === "waiting_for_disk";
    steps.onStep(disk ? "attaching" : "starting");
    if (polls === FOLLOW_POLLS) {
      throw disk
        ? new DiskNotAttachedError()
        : new Error("Your desktop is slow to start. Try again in a moment.");
    }
    await wait(FOLLOW_POLL_MS);
    tenant = await steps.tenant();
  }
}
