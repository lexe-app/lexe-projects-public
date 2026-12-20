/** Display helpers. Timestamps are unix seconds. */

/** The first 8 characters of a hex id or key, for tables. */
export function short(hex: string): string {
  return `${hex.slice(0, 8)}…`;
}

/** Groups of 8 characters, for reading a long hex string aloud or copying. */
export function grouped(hex: string): string {
  return hex.replace(/(.{8})(?=.)/g, "$1 ");
}

export function date(secs: number): string {
  return new Date(secs * 1000).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/** The UTC day `secs` is in, said as one: `Nov 12, 2026, UTC`. */
export function utcDay(secs: number): string {
  const day = new Date(secs * 1000).toLocaleDateString(undefined, {
    dateStyle: "medium",
    timeZone: "UTC",
  });
  return `${day}, UTC`;
}

/** The time of day alone, as `date` gives it. */
export function time(secs: number): string {
  return new Date(secs * 1000).toLocaleTimeString(undefined, {
    timeStyle: "short",
  });
}

/** A countdown's seconds left: `m:ss`. */
export function clock(secs: number): string {
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}

/** How long ago `secs` was, coarsely: "5 min ago". */
export function ago(secs: number, now = Date.now() / 1000): string {
  const elapsed = Math.max(0, now - secs);
  if (elapsed < 60) return "just now";
  if (elapsed < 3600) return `${Math.floor(elapsed / 60)} min ago`;
  if (elapsed < 86_400) return `${Math.floor(elapsed / 3600)} h ago`;
  return `${Math.floor(elapsed / 86_400)} d ago`;
}

/** MiB as GiB, to one decimal. */
export function gib(mib: number): string {
  return `${(mib / 1024).toFixed(1)} GiB`;
}

/** Bytes as GB, 10^9 bytes, to two decimals. */
export function gb(bytes: number): string {
  return `${(bytes / 1e9).toFixed(2)} GB`;
}
