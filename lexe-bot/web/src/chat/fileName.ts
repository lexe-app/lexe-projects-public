/** A file's name, as a chip shows it. */

/** The longest name a chip shows whole, in characters. */
const LONGEST = 28;

/**
 * `name`, cut in the middle if long, keeping the end of the name with its
 * extension: `quarterly-report-fo…june.pdf`.
 */
export function shortName(name: string): string {
  const chars = [...name];
  if (chars.length <= LONGEST) return name;
  const dot = name.lastIndexOf(".");
  const extension = dot > 0 ? [...name.slice(dot)].length : 0;
  const tail = Math.min(Math.max(extension + 4, 8), LONGEST / 2);
  const head = LONGEST - 1 - tail;
  return `${chars.slice(0, head).join("")}…${chars.slice(-tail).join("")}`;
}
