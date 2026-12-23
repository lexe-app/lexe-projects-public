/** A file's name, as a chip shows it. */

/** The longest name a chip shows whole, in characters. */
const LONGEST = 28;

/**
 * `name`, cut in the middle if longer than `longest` characters, keeping the
 * end of the name with its extension: `quarterly-report-fo…june.pdf`.
 */
export function shortName(name: string, longest = LONGEST): string {
  const chars = [...name];
  if (chars.length <= longest) return name;
  const dot = name.lastIndexOf(".");
  const extension = dot > 0 ? [...name.slice(dot)].length : 0;
  const tail = Math.min(Math.max(extension + 4, 8), longest / 2);
  const head = longest - 1 - tail;
  return `${chars.slice(0, head).join("")}…${chars.slice(-tail).join("")}`;
}
