// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type {
  BlockContent,
  OutputPart,
  ToolStatus,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import Icon from "../ui/Icon.svelte";
import ToolCall from "./ToolCall.svelte";

type Call = Extract<BlockContent, { kind: "tool_call" }>;

let keys = 0;

/**
 * A card of a call of `name`, a command unless it says, which gave back
 * `output`, in `status`, working since `working_since` if it works, and
 * exited with `exit_code` if it did.
 */
function card(
  output: string | OutputPart[],
  status: ToolStatus = "done",
  working_since: number | null = null,
  exit_code: number | null = null,
  name = "shell",
) {
  const content: Call = {
    kind: "tool_call",
    node: "n",
    name,
    title: { action: "Ran", detail: "cat notes.txt" },
    repeats: null,
    input: JSON.stringify({ command: "cat notes.txt" }),
    status,
    exit_code,
    working_since,
    output:
      typeof output === "string" ? [{ kind: "text", text: output }] : output,
    effects: [],
    watch: false,
    branches: null,
  };
  // Whether a card is open outlives it, so give each card its own key.
  return render(ToolCall, { key: `k${keys++}`, chat: "c", content });
}

const words = (e: Element | null) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** `e`'s words as they show, without those for screen readers alone. */
function shown(e: Element | null) {
  const copy = e?.cloneNode(true) as Element | undefined;
  for (const hidden of copy?.querySelectorAll(".sr-only") ?? []) {
    hidden.remove();
  }
  return words(copy ?? null);
}

describe("a tool call's card", () => {
  it("starts closed in every status, whatever its output", () => {
    const statuses: ToolStatus[] = [
      "writing",
      "waiting",
      "denied",
      "running",
      "done",
      "failed",
    ];
    for (const status of statuses) {
      for (const text of ["a", Array(13).fill("a line").join("\n")]) {
        const { target } = card(text, status);
        const toggle = target.querySelector(".toggle");
        expect(toggle?.getAttribute("aria-expanded")).toBe("false");
        expect(target.querySelector("pre.output")).toBeNull();
      }
    }
  });

  it("shows on its pill, working, a spinner, and from 5 s its clock", () => {
    vi.useFakeTimers({ now: 100_000 });
    try {
      // Written, then run, it counts from when it first showed.
      for (const status of ["writing", "running"] as const) {
        const { target } = card([], status, Date.now() - 4_000);
        const pill = () => target.querySelector(".pill");
        expect(pill()?.querySelector(".spinner")).not.toBeNull();
        expect(shown(pill())).toBe("");
        const label = words(pill()?.querySelector(".sr-only") ?? null);
        expect(label).toBe("Working");

        vi.advanceTimersByTime(8_000);
        flushSync();
        expect(shown(pill())).toBe("12 s");
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("names on its pill only what its title doesn't say", () => {
    const pill = (status: ToolStatus) =>
      shown(card([], status).target.querySelector(".pill"));
    expect(pill("writing")).toBe("");
    expect(pill("waiting")).toBe("Waiting for you");
    expect(pill("denied")).toBe("Denied");
    expect(pill("failed")).toBe("Failed");
  });

  it("shows a finished call's kind, and only a wait stands out", () => {
    const icon = (target: Element) =>
      target.querySelector(".icon svg")?.innerHTML;
    const search = render(Icon, { name: "search" }).target;

    // A finished call has its kind's icon, and no pill but for screen
    // readers.
    const done = card([], "done", null, null, "web_search").target;
    expect(icon(done)).toBe(search.querySelector("svg")?.innerHTML);
    expect(done.querySelector(".pill")).toBeNull();
    expect(words(done.querySelector(".toggle > .sr-only"))).toBe("Done");
    // Its action is quieter than a reply's words, but for a wait's.
    const waits = (status: ToolStatus) =>
      card([], status).target.querySelector(".action")?.classList;
    expect(waits("done")?.contains("waits")).toBe(false);
    expect(waits("waiting")?.contains("waits")).toBe(true);

    // A failure is said, in no color, as is a denial.
    const tones = (status: ToolStatus, output = "") => {
      const { target } = card(output, status, null, null, "read_page");
      const pill = target.querySelector(".pill");
      return ["ok", "warn", "bad"].filter((t) => pill?.classList.contains(t));
    };
    expect(tones("failed", "403 Forbidden")).toEqual([]);
    expect(tones("denied")).toEqual([]);
    expect(tones("waiting")).toEqual(["warn"]);
    const failed = card("403 Forbidden", "failed", null, null, "read_page");
    expect(shown(failed.target.querySelector(".pill"))).toBe("Failed");
    expect(words(failed.target.querySelector(".why"))).toBe("403 Forbidden");
  });

  it("names a command's exit status on its pill, not as a failure", () => {
    const text = "Tue Dec  1 09:00:00 UTC 2026\n\nCommand exited with code 1";
    const { target } = card(text, "failed", null, 1);
    const pill = target.querySelector(".pill");
    expect(shown(pill)).toBe("Exit 1");
    expect(pill?.classList.contains("bad")).toBe(false);
    expect(words(target.querySelector(".why"))).toBe(
      "Tue Dec 1 09:00:00 UTC 2026",
    );
  });

  it("says a command's exit status once, and any other reason", () => {
    const exited = "Command exited with code 3";
    for (const text of [exited, `\n\n \n\n${exited}`]) {
      const quiet = card(text, "failed", null, 3);
      expect(shown(quiet.target.querySelector(".pill"))).toBe("Exit 3");
      expect(quiet.target.querySelector(".why")).toBeNull();
      // Opened, its output shows as it is.
      quiet.target.querySelector<HTMLElement>(".toggle")?.click();
      flushSync();
      expect(words(quiet.target.querySelector("pre.output"))).toBe(exited);
    }
    // Any other status is the line, after output or none.
    for (const why of [
      "Command timed out after 30 seconds",
      "Command was killed",
      "The command's runner failed; its exit status is unknown.",
    ]) {
      for (const text of [why, `starting\n\n${why}`]) {
        const { target } = card(text, "failed");
        expect(shown(target.querySelector(".pill"))).toBe("Failed");
        expect(words(target.querySelector(".why"))).toBe(why);
      }
    }
    // As is a command's refusal, and another tool's first line.
    const refused = "Invalid timeout: must be a finite number of seconds";
    expect(words(card(refused, "failed").target.querySelector(".why"))).toBe(
      refused,
    );
    const read = card("No such file\n\nTry list", "failed", null, null, "read");
    expect(words(read.target.querySelector(".why"))).toBe("No such file");
  });

  it("shows, closed, why it failed on a line, and the files it gave back", () => {
    const file = {
      hash: "h",
      name: "notes.txt",
      media_type: "text/plain",
      size: 5,
    };
    const { target } = card(
      [
        { kind: "text", text: "\n  cat: notes.txt: No such file \nor folder" },
        { kind: "file", file },
      ],
      "failed",
    );
    expect(words(target.querySelector(".toggle .why"))).toBe(
      "cat: notes.txt: No such file",
    );
    expect(words(target.querySelector(".files"))).toContain("notes.txt");
    expect(card("x".repeat(5_000), "failed").text()).toContain(
      `${"x".repeat(199)}…`,
    );
    expect(card("No such file").target.querySelector(".why")).toBeNull();
  });

  it("shows a long line whole once opened", () => {
    const long = card("a".repeat(250_000));
    long.target.querySelector<HTMLElement>(".toggle")?.click();
    flushSync();
    expect(long.target.querySelector("pre.output")?.textContent).toBe(
      "a".repeat(250_000),
    );
    expect(long.text()).not.toContain("Show all");
  });
});
