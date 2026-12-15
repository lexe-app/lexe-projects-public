// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import AddComputer from "./AddComputer.svelte";

describe("adding a computer", () => {
  it("says why the core refused a computer, in its words", () => {
    // As the core refuses a computer whose lexebot is too old.
    // Its owner: the client's an_outdated_lexebot_is_refused_in_these_words.
    const message = "Update lexebot on that computer, then try again.";
    const account = {
      number: "1234 567 894",
      attach: { kind: "failed", error: { kind: "other", message } },
    } as unknown as AccountView;
    const { lines, control } = render(AddComputer, { account });
    expect(lines()).toContain(message);
    control("Done");
  });
});
