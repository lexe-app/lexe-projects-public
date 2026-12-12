// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ClientKind } from "../lib/client";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import FakeMail from "./FakeMail.svelte";

const kind = vi.hoisted(() => ({ value: "fake" as ClientKind }));
vi.mock("../lib/client", () => ({
  get clientKind() {
    return kind.value;
  },
}));

const fetch = vi.fn<typeof globalThis.fetch>();
vi.stubGlobal("fetch", fetch);
afterEach(() => {
  fetch.mockReset();
});

const MAIL = {
  to: "new@example.com",
  subject: "Your lexe.bot code",
  text: "Your code is 1234-5678.",
};
/** What the note says of a server that kept the mail. */
const KEPT = "Mail to this address is kept here, not sent.";

/** The note on a server of `serverKind`, its mail shown once answered. */
async function showMail(serverKind: ClientKind, answer: () => Response) {
  kind.value = serverKind;
  fetch.mockImplementation(async () => answer());
  const page = render(FakeMail, { email: "new@example.com" });
  page.click("Show the mail");
  await turns();
  return page;
}

describe("where to find a mailed code", () => {
  it("is the fake's code, on the fake", () => {
    kind.value = "fake";
    const { lines, text } = render(FakeMail, { email: "new@example.com" });
    expect(lines()).toEqual(["Demo: the code is 1234-5678."]);
    expect(text()).not.toContain("Show the mail");
  });

  for (const serverKind of ["dev", "staging"] as const) {
    it(`is the server's last mail, on ${serverKind}`, async () => {
      const { lines } = await showMail(serverKind, () => Response.json(MAIL));
      expect(fetch).toHaveBeenCalledWith("/fake/mail?to=new%40example.com");
      expect(lines()).toEqual([KEPT, "Your lexe.bot code"]);
      expect(document.querySelector("pre")?.textContent).toBe(MAIL.text);
    });
  }

  it("says when there is none yet", async () => {
    const none = () => new Response(null, { status: 404 });
    const { lines } = await showMail("dev", none);
    expect(lines()).toEqual([KEPT, "No mail yet."]);
  });

  it("says when it couldn't be read", async () => {
    const failed = () => new Response(null, { status: 500 });
    const { lines } = await showMail("dev", failed);
    expect(lines()).toEqual([KEPT, "The mail couldn't be read."]);
  });

  it("shows none of another address's mail", async () => {
    const page = await showMail("dev", () => Response.json(MAIL));
    expect(page.lines()).toContain("Your lexe.bot code");
    page.set({ email: "other@example.com" });
    expect(page.lines()).toEqual([KEPT]);
    expect(page.text()).toContain("Show the mail");
  });

  it("drops an answer that comes after the address changed", async () => {
    kind.value = "staging";
    let answer = (_: Response) => {};
    fetch.mockImplementation(
      () => new Promise<Response>((resolve) => (answer = resolve)),
    );
    const page = render(FakeMail, { email: "new@example.com" });
    page.click("Show the mail");
    page.set({ email: "other@example.com" });
    answer(Response.json(MAIL));
    await turns();
    expect(page.lines()).toEqual([KEPT]);
  });

  it("shows the latest, each time it's asked for", async () => {
    let n = 0;
    const page = await showMail("staging", () =>
      Response.json({ ...MAIL, subject: `Mail ${++n}` }),
    );
    page.click("Show the mail");
    await turns();
    expect(page.lines()).toContain("Mail 2");
  });
});
