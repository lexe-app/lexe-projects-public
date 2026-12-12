/**
 * What the browser trusts hosts by: the release log built into the site
 * (`vite.config.ts`), never one the control plane names. The relay brings
 * only the proofs, which the built-in keys must have signed.
 */

import type { LogPolicy, TrustPolicy } from "./api";

declare const __LOG_POLICY__: LogPolicy;

/** The built-in log's policy, with no floor. */
export const LOG_POLICY: LogPolicy = { ...__LOG_POLICY__, floor: null };

/**
 * The policy to verify a host by, from what the relay sent with its
 * document: the built-in log's, with the relayed proofs, or in dev builds
 * the fake evidence of `hostd --platform none`. Throws if the relay names
 * another log, or another kind of policy.
 */
export function trustPolicy(
  relayed: TrustPolicy,
  builtIn: LogPolicy = LOG_POLICY,
  dev: boolean = import.meta.env.DEV,
): TrustPolicy {
  if (relayed.kind === "fake") {
    if (dev) return relayed;
    throw new Error("The host's evidence is fake, which only dev builds use.");
  }
  if (relayed.kind !== "log" || !sameLog(relayed.policy, builtIn)) {
    throw new Error(
      "The control plane vouched for the host by another release log than this site trusts.",
    );
  }
  const { proof, revocations } = relayed;
  return { kind: "log", policy: { ...builtIn }, proof, revocations };
}

/** Whether `a` and `b` name the same log, keys and witnesses, floors aside. */
function sameLog(a: LogPolicy, b: LogPolicy): boolean {
  const fields = new Set([...Object.keys(a), ...Object.keys(b)]);
  fields.delete("floor");
  return [...fields].every(
    (field) => JSON.stringify(a[field]) === JSON.stringify(b[field]),
  );
}
