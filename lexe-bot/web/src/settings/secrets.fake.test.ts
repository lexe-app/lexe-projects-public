// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, Intent } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** A value typed in the form, which nothing holds once the client has it. */
const VALUE = "not-a-real-secret-0000";
/** The line under the use "Typed into a page". */
const PAGE_LINE =
  "lexe.bot types the secret into a field for your agent, only on the sites " +
  "you name. Your agent doesn't see the secret, but a command it runs could " +
  "read the secret from the browser afterwards.";
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();
/** The values of the page's fields. */
const held = () =>
  [...document.querySelectorAll("input, textarea")].map(
    (f) => (f as HTMLInputElement).value,
  );

afterEach(() => vi.restoreAllMocks());
// For the chat whose card shows a typed secret.
sizeMessageList();

/**
 * Settings on the fake's `scenario`, with the cloud home asleep and keeping
 * secrets: each home's block of secrets, its controls, and the intents sent
 * since.
 */
async function start(scenario: FakeScenario = "secrets_kept") {
  const app = await startApp(scenario, "/settings/homes");
  const { views, target, flushSync } = app;
  const { navigate } = await import("../lib/router.svelte");
  const { detailPath } = await import("./places");
  const openHome = async (name: string) => {
    await until(() =>
      expect(views.homes.some((home) => home.name === name)).toBe(true),
    );
    navigate(
      detailPath(`home/${views.homes.find((home) => home.name === name)!.id}`),
    );
    flushSync();
  };
  await openHome("Cloud");
  const block = (name: string) => {
    const home = views.homes.find((h) => h.name === name);
    return target.querySelector<HTMLElement>(`#secrets-${home?.id}`);
  };
  await until(() => {
    flushSync();
    expect(block("Cloud")?.querySelector("li")).toBeTruthy();
  });

  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === kind);
  const cloud = () => block("Cloud")!;
  const listed = () =>
    [...cloud().querySelectorAll("li")].map((li) => [
      words(li.querySelector(".name")),
      words(li.querySelector(".small")),
    ]);
  const press = (button: string, within: Element = cloud()) => {
    [...within.querySelectorAll("button")]
      .find((b) => words(b) === button)!
      .click();
    flushSync();
  };
  const input = (label: string) => {
    const field = [...cloud().querySelectorAll("label")].find((l) =>
      words(l)?.startsWith(label),
    )!;
    const id = field.getAttribute("for");
    return (
      id ? cloud().querySelector(`#${id}`) : field.querySelector("input")
    ) as HTMLInputElement;
  };
  const type = (label: string, text: string) => {
    const field = input(label);
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const tick = (label: string) => {
    input(label).click();
    flushSync();
  };
  /** The row of secret `name`. */
  const row = (name: string) =>
    [...cloud().querySelectorAll("li")].find(
      (li) => words(li.querySelector(".name")) === name,
    )!;
  /** Each row's buttons. */
  const rowButtons = () =>
    [...cloud().querySelectorAll("li")].map((li) =>
      [...li.querySelectorAll("button")].map(words),
    );
  /** Wakes the cloud home, and waits until its status offers Edit. */
  const wake = async () => {
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    app.dispatch({ kind: "wake", home });
    await until(() => {
      flushSync();
      expect(rowButtons().flat()).toContain("Edit");
    });
    return home;
  };
  const dialog = () => document.querySelector("dialog");
  /** Answers the dialog with its button `name`, and lets the page see it. */
  const answer = async (name: string) => {
    press(name, dialog()!);
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
  };
  return {
    ...app,
    openHome,
    block,
    sent,
    cloud,
    listed,
    row,
    rowButtons,
    wake,
    press,
    input,
    type,
    tick,
    answer,
  };
}

describe("a cloud home's secrets, in Settings on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("lists each by name, its uses and sites, while the home sleeps", {
    timeout: 30_000,
  }, async () => {
    const { block, listed, cloud, views, openHome } = await start();
    expect(views.homes.find((h) => h.name === "Cloud")?.state.kind).toBe(
      "asleep",
    );
    expect(words(cloud().querySelector("h4"))).toBe("Secrets");
    expect(listed()).toEqual([
      ["deploy-key", "In programs on the computer"],
      ["shop-password", "In pages on accounts.shop.example"],
      ["weather-key", "In requests to api.weather.example"],
    ]);
    await openHome("Work laptop");
    expect(words(block("Work laptop"))).toBe(
      "Secrets Only Cloud keeps secrets.",
    );
  });

  it("shows a refusal by its field, and lets go of the value while the save wakes the home", {
    timeout: 30_000,
  }, async () => {
    const { cloud, listed, press, input, type, tick, sent, flushSync, target } =
      await start();
    press("Add a secret");
    const value = input("Value");
    expect(value.type).toBe("password");
    expect(value.autocomplete).toBe("off");
    expect(words(cloud().querySelector("form"))).toContain(
      "The agent never sees the secret. lexe.bot makes the request and " +
        "passes the answer to the agent.",
    );
    expect(words(cloud().querySelector("form"))).toContain(
      "lexe.bot keeps the secret out of the chat and the copy of your chats. " +
        "A program the agent writes could still print or send the secret.",
    );
    expect(words(cloud().querySelector("form"))).toContain(PAGE_LINE);

    type("Name", "Mail Key");
    type("Value", VALUE);
    tick("In requests to sites I name");
    type("Sites, one per line", "api.mail.example");
    press("Save");
    await until(() => {
      flushSync();
      const name = input("Name");
      expect(name.getAttribute("aria-invalid")).toBe("true");
      const note = cloud().querySelector(`#${name.id}-note`);
      expect(note?.className).toContain("error-text");
    });

    type("Name", "mail-key");
    press("Save");
    expect(sent("put_secret").at(-1)).toMatchObject({
      name: "mail-key",
      uses: ["request"],
      sites: "api.mail.example",
    });
    await until(() => {
      flushSync();
      expect(words(cloud().querySelector(".callout"))).toMatch(
        /^Cloud is (asleep|waking)\./,
      );
    });
    expect(input("Name").value).toBe("mail-key");
    expect(input("Value").value).toBe("");
    expect(held()).not.toContain(VALUE);
    await until(() => {
      flushSync();
      expect(listed().map(([name]) => name)).toEqual([
        "deploy-key",
        "mail-key",
        "shop-password",
        "weather-key",
      ]);
      expect(cloud().querySelector("form")).toBeNull();
    });
    expect(target.innerHTML).not.toContain(VALUE);
    expect(held()).not.toContain(VALUE);
  });

  it("shows the home's refusal over an empty value, the name and sites kept", {
    timeout: 30_000,
  }, async () => {
    const { cloud, press, input, type, tick, flushSync, target } =
      await start("secrets_full");
    press("Add a secret");
    type("Name", "mail-key");
    type("Value", VALUE);
    tick("In requests to sites I name");
    type("Sites, one per line", "api.mail.example");
    press("Save");
    await until(() => {
      flushSync();
      expect(words(cloud().querySelector("form [role=alert]"))).toBe(
        "Cloud keeps at most 50 secrets, so delete a secret first",
      );
    });
    expect(input("Name").value).toBe("mail-key");
    expect(input("Sites, one per line").value).toBe("api.mail.example");
    expect(input("Value").value).toBe("");
    const note = cloud().querySelector(`#${input("Value").id}-note`);
    expect(words(note)).toBe("Type the value again.");
    expect(target.innerHTML).not.toContain(VALUE);
    expect(held()).not.toContain(VALUE);
  });

  it("deletes one once asked", {
    timeout: 30_000,
  }, async () => {
    const { cloud, listed, press, answer, sent, flushSync } = await start();
    const deploy = [...cloud().querySelectorAll("li")][0]!;
    press("Delete", deploy);
    expect(words(document.querySelector("dialog h2"))).toBe(
      "Delete deploy-key?",
    );
    await answer("Delete");
    expect(sent("delete_secret")).toEqual([
      expect.objectContaining({ name: "deploy-key" }),
    ]);
    await until(() => {
      flushSync();
      expect(listed().map(([name]) => name)).toEqual([
        "shop-password",
        "weather-key",
      ]);
    });
  });

  it("edits a secret's uses once the home says it takes that, with no value", {
    timeout: 30_000,
  }, async () => {
    const {
      cloud,
      listed,
      row,
      rowButtons,
      wake,
      press,
      type,
      tick,
      sent,
      flushSync,
    } = await start();
    const form = () => cloud().querySelector("form");
    const heading = () => words(form()?.querySelector("h5"));
    expect(rowButtons()).toEqual([["Delete"], ["Delete"], ["Delete"]]);
    const home = await wake();
    expect(rowButtons()).toEqual([
      ["Edit", "Delete"],
      ["Edit", "Delete"],
      ["Edit", "Delete"],
    ]);

    const buttons = () => [...cloud().querySelectorAll("button")].map(words);
    press("Edit", row("weather-key"));
    expect(heading()).toBe("Edit weather-key");
    expect(buttons()).not.toContain("Add a secret");
    press("Cancel");
    press("Add a secret");
    expect(heading()).toBe("Add a secret");
    press("Edit", row("weather-key"));
    expect(heading()).toBe("Edit weather-key");
    expect(cloud().querySelectorAll("form")).toHaveLength(1);
    expect(buttons()).not.toContain("Add a secret");
    expect(form()?.querySelector("[type=password]")).toBeNull();

    tick("Typed into a page");
    type("Sites, one per line", "api.weather.example\nwww.weather.example");
    press("Save");
    expect(sent("set_secret_uses")).toEqual([
      {
        kind: "set_secret_uses",
        home,
        name: "weather-key",
        uses: ["request", "page"],
        sites: "api.weather.example\nwww.weather.example",
      },
    ]);
    const sites = "api.weather.example and www.weather.example";
    await until(() => {
      flushSync();
      expect(listed()).toContainEqual([
        "weather-key",
        `In requests to ${sites} and pages on ${sites}`,
      ]);
      expect(form()).toBeNull();
    });
  });

  it("shows a bad site on its field, and the home's refusal of a secret since deleted", {
    timeout: 30_000,
  }, async () => {
    const {
      cloud,
      listed,
      row,
      wake,
      press,
      input,
      type,
      tick,
      answer,
      flushSync,
    } = await start();
    await wake();
    press("Edit", row("deploy-key"));
    tick("In requests to sites I name");
    type("Sites, one per line", "api.deploy.example:443");
    press("Save");
    await until(() => {
      flushSync();
      const sites = input("Sites, one per line");
      expect(sites.getAttribute("aria-invalid")).toBe("true");
      const note = cloud().querySelector(`#${sites.id}-note`);
      expect(words(note)).toMatch(/^api\.deploy\.example:443 isn't a site's/);
    });

    press("Delete", row("deploy-key"));
    await answer("Delete");
    await until(() => {
      flushSync();
      expect(listed().map(([name]) => name)).not.toContain("deploy-key");
    });
    type("Sites, one per line", "api.deploy.example");
    press("Save");
    await until(() => {
      flushSync();
      expect(words(cloud().querySelector("form [role=alert]"))).toBe(
        "No secret is named deploy-key",
      );
    });
  });

  it("shows the sites for requests or pages, and for a page that the site is the exact one", {
    timeout: 30_000,
  }, async () => {
    const { cloud, press, type, tick, sent } = await start();
    const sites = () => cloud().querySelector("textarea");
    const note = () => words(cloud().querySelector(`#${sites()?.id}-note`));
    press("Add a secret");
    expect(sites()).toBeNull();
    tick("In programs on the computer");
    expect(sites()).toBeNull();
    tick("In requests to sites I name");
    expect(sites()).not.toBeNull();
    expect(note()).toBeUndefined();
    tick("In requests to sites I name");
    expect(sites()).toBeNull();
    tick("Typed into a page");
    expect(note()).toBe(
      "For a page, enter the page's exact site, such as accounts.example.com.",
    );

    type("Name", "bank-password");
    type("Value", VALUE);
    type("Sites, one per line", "login.bank.example");
    press("Save");
    expect(sent("put_secret").at(-1)).toMatchObject({
      name: "bank-password",
      uses: ["program", "page"],
      sites: "login.bank.example",
    });
  });

  it("titles a typed secret's card by its site, never by the secret", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, flushSync } = await startApp("secrets_kept");
    await shows("Signing in to the shop");
    [...target.querySelectorAll("a")]
      .find((a) => words(a)?.includes("Signing in to the shop"))
      ?.click();
    // The call is among the turn's steps, which open to show it.
    const steps = () => target.querySelector<HTMLElement>(".steps .toggle");
    await until(() => expect(steps()).not.toBeNull());
    steps()!.click();
    const titles = () =>
      [...target.querySelectorAll(".toggle")].map((t) => words(t) ?? "");
    const typed = "Typed a secret into accounts.shop.example";
    await until(() => {
      flushSync();
      expect(titles().some((t) => t.startsWith(typed))).toBe(true);
    });
    expect(titles().filter((t) => t.includes("shop-password"))).toEqual([]);
  });
});
