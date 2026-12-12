/** The release log's entries, arranged for the transparency page. */

import type { Timestamp } from "../api";
import type { ImageRelease, LogEntry } from "./api";

export interface Release {
  /** Its position in the log. */
  index: number;
  published_at: Timestamp;
  version: string;
  image: ImageRelease;
  /** Why Lexe revoked it, if it did. */
  revoked: string | null;
}

export interface Revocation {
  index: number;
  published_at: Timestamp;
  image_id: string;
  reason: string;
  /** The release it revokes, if that is in the log. */
  version: string | null;
}

/** The log's releases, newest first, and its revocations, oldest first. */
export function arrange(entries: LogEntry[]): {
  releases: Release[];
  revocations: Revocation[];
} {
  const releases: Release[] = [];
  const revocations: Revocation[] = [];
  entries.forEach(({ published_at, event }, index) => {
    if ("release" in event) {
      releases.push({ index, published_at, ...event.release, revoked: null });
    } else {
      revocations.push({
        index,
        published_at,
        ...event.revocation,
        version: null,
      });
    }
  });
  for (const revocation of revocations) {
    const release = releases.find(
      (r) => r.image.image_id === revocation.image_id,
    );
    if (release) {
      release.revoked = revocation.reason;
      revocation.version = release.version;
    }
  }
  return { releases: releases.reverse(), revocations };
}

/**
 * The first release a second machine has rebuilt to the same image: from
 * 0.0.5 until 1c12c0554d3b, the warm-up's file lists were in the build
 * machine's directory order, and nobody has tried the four before. It is
 * also the first to name a commit of the source's own repository, not of
 * Lexe's.
 */
export const FIRST_REPRODUCIBLE = "0.0.35";

/** Whether no machine but its builder has rebuilt release `version`. */
export function builderBound(version: string): boolean {
  return precedes(version, FIRST_REPRODUCIBLE);
}

/**
 * Whether version `a` precedes `b`, as semver orders them: by major, minor
 * and patch, then a pre-release (a staging trial, `0.1.1-20261211`) before
 * its plain version, and pre-releases by their identifiers in turn. Build
 * metadata is ignored.
 */
export function precedes(a: string, b: string): boolean {
  const [x, y] = [a, b].map((version) => {
    const plain = version.split("+")[0];
    const dash = plain.indexOf("-");
    const core = dash === -1 ? plain : plain.slice(0, dash);
    const pre = dash === -1 ? null : plain.slice(dash + 1).split(".");
    return { core: core.split(".").map(Number), pre };
  });
  const i = x.core.findIndex((n, j) => n !== y.core[j]);
  if (i !== -1) return x.core[i] < y.core[i];

  // A pre-release precedes its plain version.
  if (!x.pre || !y.pre) return !!x.pre && !y.pre;
  for (let j = 0; j < Math.min(x.pre.length, y.pre.length); j++) {
    const order = compareIdentifiers(x.pre[j], y.pre[j]);
    if (order !== 0) return order < 0;
  }
  return x.pre.length < y.pre.length;
}

/** Semver's order of pre-release identifiers: numbers by value, before words. */
function compareIdentifiers(a: string, b: string): number {
  const [m, n] = [a, b].map((s) => (/^[0-9]+$/.test(s) ? Number(s) : null));
  if (m !== null && n !== null) return m - n;
  if (m !== null) return -1;
  if (n !== null) return 1;
  return a < b ? -1 : a > b ? 1 : 0;
}
