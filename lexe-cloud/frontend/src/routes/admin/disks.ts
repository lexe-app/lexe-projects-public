/** The disks section: its order, its summary and how it names things. */

import type { FleetDisk, StrayKind, UserRow } from "../../lib/api";
import { short } from "../../lib/format";

/** Whether nothing accounts for the disk, or the cloud doesn't have it. */
export function isAmiss(disk: FleetDisk): boolean {
  return disk.owner === null || disk.cloud === null;
}

/** Those amiss first, each in the order given. */
export function sortDisks(disks: FleetDisk[]): FleetDisk[] {
  return disks.toSorted((a, b) => Number(isAmiss(b)) - Number(isAmiss(a)));
}

/**
 * The line above the table: how many disks the cloud has and how big they
 * are, then that every one belongs to an account or a host, or else, as a
 * warning, how many belong to none and how many are missing.
 */
export function disksSummary(disks: FleetDisk[]): {
  total: string;
  status: string;
  warning: boolean;
} {
  const listed = disks.flatMap((disk) => (disk.cloud ? [disk.cloud] : []));
  const gb = listed.reduce((sum, disk) => sum + disk.size_gb, 0);
  const total = listed.length
    ? `${plural(listed.length, "disk", "disks")}, ${gb.toLocaleString("en-US")} GB.`
    : "No disks.";

  const ownerless = disks.filter((disk) => disk.cloud && !disk.owner).length;
  const missing = disks.length - listed.length;
  const problems = [];
  if (ownerless) {
    problems.push(
      `${ownerless} ${ownerless === 1 ? "belongs" : "belong"} to no account or host`,
    );
  }
  if (missing) {
    problems.push(
      missing === 1
        ? "1 desktop's disk is missing"
        : `${missing} desktops' disks are missing`,
    );
  }
  if (problems.length) {
    return { total, status: `${problems.join(", and ")}.`, warning: true };
  }
  const status = listed.length
    ? "Every one belongs to an account or a host."
    : "";
  return { total, status, warning: false };
}

/**
 * What the disk belongs to: the account as the users table shows it, its
 * email or else its short key; its host; or, as a warning, no account,
 * with the user its tag names.
 */
export function belongsTo(
  disk: FleetDisk,
  users: UserRow[],
): { text: string; warning: boolean } {
  const owner = disk.owner;
  if (owner?.kind === "desktop") {
    const user = users.find((user) => user.user_pk === owner.user_pk);
    return { text: user?.email ?? short(owner.user_pk), warning: false };
  }
  if (owner?.kind === "host") {
    return { text: `Host ${short(owner.host_id)}`, warning: false };
  }
  const tagged = disk.cloud?.tagged_user;
  const text = tagged ? `No account, tagged ${short(tagged)}` : "No account";
  return { text, warning: true };
}

/** The disk types Azure names, in words. */
const DISK_TYPES: Record<string, string> = {
  Premium_LRS: "Premium SSD",
  StandardSSD_LRS: "Standard SSD",
};

/** A disk's type in words, or as the cloud names it if it's another. */
export function diskType(sku: string): string {
  return DISK_TYPES[sku] ?? sku;
}

/** A stray's kind in words. */
export function strayKind(kind: StrayKind): string {
  return kind === "vm" ? "VM" : "Network interface";
}

/**
 * A name in the cloud with the ids in it shortened, as
 * `lexe-cloud-disk-1a2b3c4d…`.
 */
export function shortName(name: string): string {
  return name.replace(/[0-9a-f]{32}/g, short);
}

function plural(n: number, one: string, many: string): string {
  return `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
}
