// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  FakeScenario,
  Intent,
  PrivacyChangeView,
} from "../../wasm/lexe_bot_wasm.js";
import type { Route } from "../lib/router.svelte";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 10_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, signed in on a new chat's page, once its credit
 * is read, with Stripe's and wallets' pages opened in a blank tab that
 * records them, and the intents sent from then on.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  const opened: string[] = [];
  const tab = { opener: null, closed: false, location: {}, close: vi.fn() };
  Object.defineProperty(tab.location, "href", {
    set: (url: string) => opened.push(url),
  });
  vi.spyOn(window, "open").mockImplementation(() => tab as unknown as Window);
  const { views, dispatch } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const { toasts } = await import("../ui/toast.svelte");
  await until(() => expect(views.credits).not.toBeNull());
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");
  const account = session.account;

  const target = document.body.appendChild(document.createElement("div"));
  const route = { page: "chat", chat: null } as const;
  let shown = mount(Main, { target, props: { route, account } });
  unmountApp = () => unmount(shown);
  flushSync();
  /** Shows the page of `route`, in place of the one shown. */
  const show = (route: Route) => {
    unmount(shown);
    shown = mount(Main, { target, props: { route, account } });
    flushSync();
  };
  const intents = vi.spyOn(Client.prototype, "dispatch");
  /** The intents sent, of `kind`. */
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === kind);

  const page = () => target.querySelector(".chat-page")!;
  const control = (name: string) =>
    [...target.querySelectorAll<HTMLElement>("button, a")].find(
      (e) => words(e) === name,
    );
  /** The cloud home's row in the sidebar, pill and all. */
  const cloud = () =>
    [...target.querySelectorAll(".home")].find((row) =>
      words(row)?.startsWith("Cloud"),
    );
  /** The words of each toast said, as the app's toaster would show them. */
  const said = () => toasts.map((toast) => toast.message);
  /** The chooser's radio of `name`, picked as a click picks it. */
  const pick = (name: string) => {
    const row = [...target.querySelectorAll(".chooser label.row")].find(
      (label) => words(label.querySelector(".name")) === name,
    );
    const radio = row?.querySelector("input");
    if (!radio) throw new Error(`No row ${name}`);
    radio.checked = true;
    radio.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  /** The label of the model picker it starts, naming the model shown. */
  const picker = (label: string) =>
    target
      .querySelector(`[aria-label^="${label}: "]`)
      ?.getAttribute("aria-label");
  /** Whether the picker labelled `label` waits, and so can't be opened. */
  const waits = (label: string) =>
    target
      .querySelector(`[aria-label^="${label}"]`)
      ?.getAttribute("aria-busy") === "true";
  /**
   * Picks `name` in the picker labelled `label`, once it names
   * its pick and waits on nothing.
   */
  const choose = async (name: string, label = "Model") => {
    const trigger = () =>
      target.querySelector<HTMLElement>(`[aria-label^="${label}: "]`);
    await until(() => expect(trigger()?.getAttribute("aria-busy")).toBeNull());
    trigger()!.click();
    flushSync();
    const row = () =>
      [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].find(
        (r) => words(r.querySelector(".name")) === name,
      );
    await until(() => expect(row()).toBeDefined());
    row()!.click();
    flushSync();
  };
  return {
    views,
    dispatch,
    sent,
    show,
    said,
    pick,
    picker,
    waits,
    choose,
    page,
    control,
    cloud,
    opened,
    tab,
    flushSync,
  };
}

describe("a new chat's page, on the fake", () => {
  it("is the plan, without a plan", { timeout: 30_000 }, async () => {
    const { page, control, cloud } = await start("plan_none");
    const heading = page().querySelector("h2");
    expect(words(heading)).toBe("Start your plan");
    // The credit page's panel, named by the heading, its offer the core's,
    // with a month free.
    const panel = page().querySelector("section.plan");
    expect(panel?.getAttribute("aria-labelledby")).toBe(heading?.id);
    expect([...page().querySelectorAll(".offer p")].map(words)).toEqual([
      "$25 for your first two months",
      "Then $25 a month. Cancel any time.",
    ]);
    expect([...page().querySelectorAll("li")].map(words)).toEqual([
      "Your own cloud computer, storage included",
      "5,000 credits each week. We use these credits before your " +
        "extra credits. Unused weekly credits don't roll over.",
    ]);
    expect(control("Start the plan")?.classList).toContain("wide");
    // Nothing takes a message that nothing could answer.
    expect(page().querySelector("textarea")).toBeNull();
    expect(page().querySelector(".suggestions")).toBeNull();

    // The cloud home offers no wake, which would be refused without the plan.
    expect(words(cloud())).toMatch(/^Cloud Asleep See your credit Desktop$/);
  });

  it("restarts a lapsed plan for a month from today", {
    timeout: 30_000,
  }, async () => {
    const { page, control, cloud, flushSync } = await start("plan_lapsed");
    expect(words(page().querySelector("h2"))).toBe("Your plan has lapsed");
    expect([...page().querySelectorAll("section.plan p")].map(words)).toEqual([
      expect.stringMatching(/^Your plan ended on \w+ \d+(, \d{4})?$/),
      "You turned off renewal.",
      expect.stringMatching(
        /^Cloud's computer and files will be deleted on or after \w+ \d+(, \d{4})?, which /,
      ),
      "12,345 credits",
      "Extra credits are kept, and work again with a plan.",
    ]);
    expect(page().querySelector("li")).toBeNull();
    control("Restart the plan")?.click();
    flushSync();
    expect(words(page().querySelector(".chooser .hint"))).toMatch(
      /^\$25 pays for the plan from today until \w+ \d+(, \d{4})?\.$/,
    );
    expect(page().querySelector("textarea")).toBeNull();
    expect(words(cloud())).toMatch(/^Cloud Asleep See your credit Desktop$/);
  });

  it("pays from a connected wallet", { timeout: 30_000 }, async () => {
    const { views, page, control, flushSync } =
      await start("wallet_charge_slow");
    expect(words(page().querySelector("h2"))).toBe("Start your plan");
    control("Start the plan")?.click();
    flushSync();
    // The wallet connected is picked first.
    const name = views.credits?.methods.wallets[0]?.name;
    control(`Pay $25 with ${name}`)?.click();
    await until(() =>
      expect(words(page().querySelector(".chooser .panel"))).toMatch(
        /^Charging your wallet…/,
      ),
    );
    // The pick holds while it runs.
    const radios = [
      ...page().querySelectorAll<HTMLInputElement>(".chooser input"),
    ];
    expect(radios.filter((radio) => !radio.disabled)).toHaveLength(1);
  });

  it("waits for Stripe's page in the buttons' place, until cancelled", {
    timeout: 30_000,
  }, async () => {
    const { page, control, flushSync } = await start("plan_none");
    control("Start the plan")?.click();
    flushSync();
    const panel = () => words(page().querySelector(".chooser .panel"));
    control("Continue to Stripe")?.click();
    await until(() => expect(panel()).toBe("Opening Stripe…"));
    await until(() =>
      expect(panel()).toBe(
        "Continue on Stripe Waiting for Stripe… Check for updates Cancel",
      ),
    );
    control("Cancel")?.click();
    await until(() => expect(control("Continue to Stripe")).toBeDefined());
    expect(page().querySelector(".chooser .panel")).toBeNull();
  });

  it("turns into the welcome once the plan is paid", {
    timeout: 30_000,
  }, async () => {
    const { page, control, said, opened, cloud, flushSync } =
      await start("checkout_paid");
    control("Start the plan")?.click();
    flushSync();
    control("Continue to Stripe")?.click();
    await until(() => expect(control("Continue on Stripe")).toBeDefined());
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    // Back from Stripe's page, focus is where it was left.
    control("Continue on Stripe")?.focus();

    // The fake pays a few seconds on, with no reload or tap.
    const heading = () => page().querySelector("h2");
    await until(() => expect(words(heading())).toBe("What should we do?"));
    expect(document.activeElement).toBe(heading());
    expect(said()).toEqual([
      expect.stringMatching(/^Paid\. The plan is paid until \w+ \d+/),
    ]);
    expect(page().querySelector("textarea")).not.toBeNull();
    expect(words(cloud())).not.toContain("No plan");
  });

  it("says why a used-up allowance stops it, and takes a message", {
    timeout: 30_000,
  }, async () => {
    const { page, control, cloud } = await start("plan_used_up");
    expect(words(page().querySelector("h2"))).toBe("What should we do?");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "This week's credits are used up. Buy extra credits to " +
        "go on now, or wait for the weekly credits to reset. See your credit",
    );
    expect(control("See your credit")?.getAttribute("href")).toBe("/credits");
    expect(page().querySelector("textarea")).not.toBeNull();
    // The cloud home offers no wake, which the allowance would refuse.
    expect(words(cloud())).toMatch(/^Cloud Asleep See your credit Desktop$/);
  });

  it("says that what is said and kept is private", {
    timeout: 30_000,
  }, async () => {
    const { page } = await start("signed_in");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "Ask about anything. Only you can read your chats and files.",
    );
    expect(page().querySelector("textarea")).not.toBeNull();
  });

  it("suggests what to ask, and sends one as it reads", {
    timeout: 30_000,
  }, async () => {
    const { page, views } = await start("signed_in");
    const chips = () => [
      ...page().querySelectorAll<HTMLElement>(".suggestions button"),
    ];
    const said = [
      "Help me understand my blood test results",
      "What should I check before I sign a job offer?",
      "Help me log my mood every night",
    ];
    await until(() => expect(chips().map(words)).toEqual(said));
    expect(page().querySelector(".opening")).toBeNull();
    chips()[2].click();
    await until(() => expect(views.chat?.title).toBe(said[2]));
  });

  it("suggests first what the mail connected can do", {
    timeout: 30_000,
  }, async () => {
    const { page } = await start("mail_connected");
    const chips = () =>
      [...page().querySelectorAll(".suggestions button")].map(words);
    await until(() =>
      expect(chips()).toEqual([
        "What needs my reply in this week's mail?",
        "Help me understand my blood test results",
        "What should I check before I sign a job offer?",
      ]),
    );
  });

  it("says why a chat's message waits, in the core's words", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, page } = await start("plan_used_up");
    const { waitsForCredit } = await import("../main/homes");
    dispatch({ kind: "send", chat: null, text: "A quick fact", model: null });
    await until(() => expect(views.chat?.pending).toBe(true));
    // Its composer stays, for the chat goes on once there's credit.
    expect(page().querySelector("textarea")).not.toBeNull();
    const cloud = views.homes.find((h) => h.id === views.chat?.home);
    expect(cloud?.state.kind).toBe("asleep");
    const usedUp = {
      label: "Out of credits",
      detail:
        "This week's credits are used up. Buy extra credits " +
        "to go on now, or wait for the weekly credits to reset.",
    };
    expect(waitsForCredit(cloud!, views.credits)).toEqual(usedUp);

    // A wake asked for by name is refused, as the core says.
    dispatch({ kind: "wake", home: cloud!.id });
    const refused = () => views.homes.find((h) => h.id === cloud?.id)!;
    await until(() => expect(refused().state.kind).toBe("failed"));
    expect(waitsForCredit(refused(), views.credits)).toEqual(usedUp);
  });

  it("keeps a chat's composer without a plan", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, page } = await start("plan_none");
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    dispatch({ kind: "open_chat", chat: views.chats[0].id });
    await until(() => expect(page().querySelector("textarea")).not.toBeNull());
    expect(page().querySelector(".plan-welcome")).toBeNull();
  });
});

describe("an account's first chat, on the fake", () => {
  /** The opening's words: its greeting, then each paragraph. */
  const opening = (page: Element) =>
    [...page.querySelectorAll(".opening h2, .opening p")].map(words);
  const tasks = (page: Element) =>
    [...page.querySelectorAll(".suggestions button")].map(words);
  /** What the open chat's messages say, which the page lays out alone. */
  const said = (views: { blocks: { items: readonly unknown[] } }) =>
    JSON.stringify(views.blocks.items);
  const GREETING = "Hi, I'm your agent. Nice to meet you.";
  const QUESTION = "What would you rather not do yourself?";

  it("starts from the opening, by name once the account has one", {
    timeout: 30_000,
  }, async () => {
    const { page, control, dispatch } = await start("first_chat");
    await until(() => expect(opening(page())[0]).toBe(GREETING));
    expect(opening(page())).toEqual([
      GREETING,
      expect.stringMatching(/^I have a computer of my own, /),
      QUESTION,
    ]);
    expect(tasks(page())).toEqual([
      "Compare the three best-reviewed robot vacuums under $400",
      "Help me understand my blood test results",
      "What needs my reply in this week's mail?",
    ]);
    const line =
      "Or connect your mail, and I'll find something to take off your hands.";
    expect(control(line)).toBeDefined();

    dispatch({ kind: "set_about", field: { kind: "name", name: "Sam" } });
    await until(() =>
      expect(opening(page())[0]).toBe(
        "Hi Sam, I'm your agent. Nice to meet you.",
      ),
    );
  });

  async function picked() {
    const app = await start("first_chat");
    const { views, choose } = app;
    await until(() => expect(views.settings).not.toBeNull());
    const { setSettings } = await import("../lib/views.svelte");
    setSettings(views.settings!, { model_fixed: true });
    await until(() => expect(views.settings?.model_fixed).toBe(true));
    expect(views.settings?.new_chat_model).not.toBe("glm-5.3");
    await choose("GLM 5.3");
    await choose("High", "Reasoning effort");
    return app;
  }

  it("sends a task as it reads, whose answer ends with one next step", {
    timeout: 30_000,
  }, async () => {
    const { page, views, sent } = await picked();
    await until(() => expect(opening(page())[0]).toBe(GREETING));
    const task = page().querySelectorAll<HTMLElement>(".suggestions button")[1];
    task.click();
    expect(sent("send_from_opening")).toMatchObject([
      {
        opening: { greeting: GREETING },
        text: words(task),
        model: "glm-5.3",
        effort: "high",
        names_effort: true,
      },
    ]);
    await until(() => expect(views.chat?.title).toBe(words(task)));
    expect(views.chat?.model).toBe("glm-5.3");
    expect(views.chat?.effort).toBe("high");
    // The cloud home wakes first.
    await until(
      () => expect(said(views)).toContain("Shall I connect your mail?"),
      20_000,
    );
    expect(page().querySelector(".opening")).toBeNull();
  });

  it("speaks of a free account's means, and its first task needs none", {
    timeout: 30_000,
  }, async () => {
    const { page, sent, views } = await start("first_chat_free");
    await until(() => expect(opening(page())[0]).toBe(GREETING));
    expect(opening(page())).toEqual([
      GREETING,
      expect.stringMatching(/^I can search the web and read pages for you, /),
      QUESTION,
    ]);
    expect(tasks(page())[0]).toBe("Plan a long weekend in Lisbon for two");
    const [greeting, ...paragraphs] = opening(page());
    const box = page().querySelector("textarea")!;
    box.value = "Help me plan";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(sent("send_from_opening")).toMatchObject([
      { text: "Help me plan", opening: { greeting, paragraphs } },
    ]);
    await until(() => expect(views.chat?.title).toBe("Help me plan"));
  });

  it("connects mail from its quiet line, then starts the chat it promised", {
    timeout: 30_000,
  }, async () => {
    const { control, views, sent, flushSync, dispatch, picker } =
      await picked();
    const line =
      "Or connect your mail, and I'll find something to take off your hands.";
    await until(() => expect(control(line)).toBeDefined());
    control(line)?.click();
    control("Connect")?.click();
    flushSync();
    control("Agree and continue")?.click();
    expect(sent("connect")).toMatchObject([
      {
        opening: { greeting: GREETING },
        first_chat_model: "glm-5.3",
        first_chat_effort: "high",
        first_chat_names_effort: true,
      },
    ]);

    const asked =
      "Look through this week's mail and tell me what you could take off " +
      "my hands.";
    await until(() => expect(said(views)).toContain(asked), 20_000);
    expect(views.chats).toHaveLength(1);
    expect(views.chat?.model).toBe("glm-5.3");
    expect(views.chat?.effort).toBe("high");
    dispatch({ kind: "open_chat", chat: null });
    await until(() => expect(views.chat).toBeNull());
    expect(picker("Model")).not.toBe("Model: GLM 5.3");
  });
});

describe("a model picked on a new chat's page, on the fake", () => {
  /** The fake signed in on a new chat's page, once its settings are read. */
  async function started() {
    const shown = await start("signed_in");
    await until(() => expect(shown.views.settings).not.toBeNull());
    return shown;
  }

  it("is then the settings' model for new chats, and the next new chat's", {
    timeout: 30_000,
  }, async () => {
    const { views, show, picker, choose } = await started();
    expect(views.settings?.model).not.toBe("glm-5.3");
    await choose("GLM 5.3");
    expect(picker("Model")).toBe("Model: GLM 5.3");
    await until(() => expect(views.settings?.model).toBe("glm-5.3"));

    // Settings goes on following the last pick.
    show({ page: "settings", section: "agent" });
    expect(picker("Model for new chats")).toBe(
      "Model for new chats: Last used",
    );
    show({ page: "chat", chat: null });
    expect(picker("Model")).toBe("Model: GLM 5.3");
  });

  it("writes nothing that the settings name already", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, choose } = await started();
    await choose("GLM 5.3");
    await until(() => expect(views.settings?.model).toBe("glm-5.3"));
    await choose("GLM 5.3");
    expect(sent("set_settings")).toHaveLength(1);
  });

  it("keeps a second pick local while remembering the first", {
    timeout: 30_000,
  }, async () => {
    const { views, choose, picker, said, sent, page } =
      await start("privacy_stacked");
    const prefs = () => views.settings?.privacy;
    const first = { kind: "last_used", model: "glm-5.3" } as const;
    await until(() => expect(prefs()?.in_force.tee_only).toBe(false));
    await choose("GLM 5.3");
    await until(() => {
      expect(prefs()?.asked.unlocked_model).toEqual(first);
      expect(prefs()?.last_edit?.outcome.kind).toBe("pending");
    });
    await choose("Kimi K3.1 Pro");
    expect(picker("Model")).toBe("Model: Kimi K3.1 Pro");
    expect(prefs()?.last_edit?.outcome.kind).toBe("pending");

    await until(() => expect(prefs()?.unlocked_model).toEqual(first));
    expect(said()).not.toContain("Wait for the last privacy change to finish.");
    expect(sent("set_privacy")).toMatchObject([
      { change: { kind: "unlocked_model", value: first } },
    ]);

    const box =
      page().querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Hi";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(sent("send")).toMatchObject([
      { text: "Hi", model: "kimi-k3.1-pro" },
    ]);
  });

  it("is the new chat's alone while the settings fix their model", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, picker, choose, page } = await started();
    const { setSettings } = await import("../lib/views.svelte");
    setSettings(views.settings!, { model_fixed: true });
    await until(() => expect(views.settings?.model_fixed).toBe(true));
    const before = views.settings?.model;
    await choose("GLM 5.3");
    expect(picker("Model")).toBe("Model: GLM 5.3");
    // Only the change that fixed it.
    expect(sent("set_settings")).toHaveLength(1);

    // Its first message names it.
    const box =
      page().querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Hi";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(sent("send")).toMatchObject([{ text: "Hi", model: "glm-5.3" }]);
    await until(() => expect(views.chat?.model).toBe("glm-5.3"));
    expect(sent("set_settings")).toHaveLength(1);
    expect(views.settings?.model).toBe(before);
  });

  it("leaves the settings alone, picked in an open chat", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, sent, picker, choose } = await started();
    const before = views.settings?.model;
    dispatch({ kind: "send", chat: null, text: "Hi", model: null });
    await until(() => expect(views.chat?.held).toBe(true));
    await choose("GLM 5.3");
    await until(() => expect(views.chat?.model).toBe("glm-5.3"));
    expect(picker("Model")).toBe("Model: GLM 5.3");
    expect(sent("set_settings")).toEqual([]);
    expect(views.settings?.model).toBe(before);
  });
});

describe("an open chat's model choice, on the fake", () => {
  async function open(scenario: FakeScenario, title = "Three days in Lisbon") {
    const app = await start(scenario);
    const { views, dispatch, page, flushSync } = app;
    const saved = () => views.chats.find((c) => c.title === title);
    await until(() => expect(saved()).toBeDefined());
    const chat = saved()!.id;
    dispatch({ kind: "open_chat", chat });
    await until(() => {
      flushSync();
      expect(views.chat?.id).toBe(chat);
      expect(views.chat?.run).toBe("idle");
      expect(views.models.some((m) => m.id === "glm-5.3")).toBe(true);
      expect(page().querySelector(".composer textarea")).not.toBeNull();
    });
    const composer = () => page().querySelector(".composer")!;
    const box = () => composer().querySelector("textarea")!;
    const send = () =>
      composer().querySelector<HTMLButtonElement>('[aria-label="Send"]')!;
    const enter = () =>
      box().dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
    box().value = "My draft";
    box().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(send().disabled).toBe(false);
    return { ...app, chat, composer, box, send, enter };
  }

  it("sends exactly set_model without a snapshot", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, sent, choose } = await open("connections_none");
    expect(views.chat?.model_choices).toBeUndefined();
    expect(views.chat?.model_selection_seen).toBeUndefined();
    await choose("GLM 5.3");
    expect(sent("set_model")).toEqual([
      { kind: "set_model", chat, model: "glm-5.3" },
    ]);
    expect(sent("select_model")).toEqual([]);
    expect(sent("choose_model")).toEqual([]);
    await until(() => expect(views.chat?.model).toBe("glm-5.3"));
  });

  it("keeps set_model for a non-TEE target even with a snapshot", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, sent, choose } = await open("model_choice_slow");
    expect(views.chat?.model_selection_seen).toBeTruthy();
    views.chat = { ...views.chat!, model_choices: undefined };
    // The fake's catalog normally lists only enclave models.
    views.models = views.models.map((m) =>
      m.id === "glm-5.3" ? { ...m, level: "zdr" } : m,
    );
    await choose("GLM 5.3");
    expect(sent("set_model")).toEqual([
      { kind: "set_model", chat, model: "glm-5.3" },
    ]);
    expect(sent("select_model")).toEqual([]);
    expect(sent("choose_model")).toEqual([]);
  });

  it("keeps select_model for a TEE target with only the legacy snapshot", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, page, sent, choose } = await open("model_choice_slow");
    const seen = views.chat!.model_selection_seen;
    expect(seen).toBeTruthy();
    views.chat = { ...views.chat!, model_choices: undefined };
    await choose("GLM 5.3");
    expect(page().querySelector("dialog")).toBeNull();
    expect(sent("choose_model")).toEqual([]);
    expect(sent("select_model")).toEqual([
      { kind: "select_model", chat, model: "glm-5.3", seen },
    ]);
  });

  it("still holds Send when mounted during a switch", {
    timeout: 30_000,
  }, async () => {
    const app = await open("model_choice_refused");
    const outcome = () => app.views.chat?.model_selection?.outcome.kind;
    await app.choose("GLM 5.3");
    await until(() => expect(outcome()).toBe("pending"));
    app.show({ page: "chat", chat: app.chat });
    expect(outcome()).toBe("pending");
    expect(words(app.composer())).toContain("Switching model…");
    expect(app.waits("Model")).toBe(true);
    expect(app.box().value).toBe("My draft");
    expect(app.send().disabled).toBe(true);
    app.enter();
    expect(app.sent("send")).toEqual([]);
    await until(() => {
      app.flushSync();
      expect(outcome()).toBe("refused");
      expect(app.send().disabled).toBe(false);
    });
    expect(app.composer().querySelector('[role="alert"]')).toBeNull();
  });

  for (const outcome of ["done", "refused", "changed"] as const) {
    it(`holds the draft until another press after ${outcome}`, {
      timeout: 30_000,
    }, async () => {
      const scenario =
        outcome === "refused" ? "model_choice_refused" : "model_choice_slow";
      const {
        views,
        chat,
        sent,
        dispatch,
        flushSync,
        picker,
        waits,
        choose,
        show,
        composer,
        box,
        send,
        enter,
      } = await open(scenario);
      const original = picker("Model");
      const seen = views.chat!.model_choices?.find(
        (m) => m.model === "glm-5.3",
      )?.seen;
      expect(seen).toBeTruthy();
      await choose("GLM 5.3");
      const result = () => views.chat?.model_selection?.outcome;
      await until(() => {
        flushSync();
        expect(result()?.kind).toBe("pending");
        expect(waits("Model")).toBe(true);
      });
      expect(picker("Model")).toBe("Model: GLM 5.3");
      expect(words(composer())).toContain("Switching model…");
      const trigger = () =>
        composer().querySelector<HTMLButtonElement>('[aria-label^="Model: "]')!;
      trigger().click();
      flushSync();
      expect(document.querySelector("[role=menu]")).toBeNull();
      expect(send().disabled).toBe(true);
      send().click();
      enter();
      flushSync();
      expect(sent("send")).toEqual([]);
      expect(box().value).toBe("My draft");

      if (outcome === "changed") {
        dispatch({ kind: "rename", chat, title: "A new title" });
      }
      await until(() => {
        flushSync();
        expect(result()?.kind).toBe(outcome);
        expect(waits("Model")).toBe(false);
      });
      expect(words(composer())).not.toContain("Switching model…");
      expect(sent("choose_model")).toEqual([
        { kind: "choose_model", chat, model: "glm-5.3", seen, warning: "none" },
      ]);
      expect(sent("select_model")).toEqual([]);
      expect(sent("set_model")).toEqual([]);
      expect(sent("send")).toEqual([]);
      expect(box().value).toBe("My draft");
      expect(send().disabled).toBe(false);
      if (outcome === "done") {
        expect(views.chat?.model).toBe("glm-5.3");
        expect(picker("Model")).toBe("Model: GLM 5.3");
        dispatch({ kind: "rename", chat, title: "After the switch" });
        await until(() => {
          flushSync();
          expect(result()?.kind).toBe("changed");
        });
        expect(words(composer())).not.toContain("Choose again.");
        expect(send().disabled).toBe(false);
        enter();
        expect(sent("send")).toMatchObject([{ chat, text: "My draft" }]);
      } else {
        expect(picker("Model")).toBe(original);
        if (outcome === "refused") {
          expect(words(composer().querySelector('[role="alert"]'))).toBe(
            "That model isn't available.",
          );
        } else {
          expect(words(composer())).toContain(
            "The chat changed since you chose a model. Choose again.",
          );
        }
        trigger().click();
        flushSync();
        expect(document.querySelector("[role=menu]")).not.toBeNull();

        // Both revisiting here and mounting afresh see the logged outcome.
        dispatch({ kind: "open_chat", chat: null });
        await until(() => {
          flushSync();
          expect(views.chat).toBeNull();
        });
        dispatch({ kind: "open_chat", chat });
        await until(() => {
          flushSync();
          expect(views.chat?.id).toBe(chat);
          expect(result()?.kind).toBe(outcome);
        });
        const noNotice = () => {
          expect(box().value).toBe("My draft");
          expect(composer().querySelector('[role="alert"]')).toBeNull();
          expect(words(composer())).not.toContain("Choose again.");
        };
        noNotice();
        show({ page: "chat", chat });
        expect(result()?.kind).toBe(outcome);
        noNotice();
      }
    });
  }

  async function direct() {
    const app = await open("privacy_model_choice", "A garden plan");
    const bay = () =>
      app.views.chat?.model_choices?.find((m) => m.model === "bay");
    await until(() => {
      expect(bay()?.level).toBe("unchecked");
      expect(bay()?.seen).toBeTruthy();
      expect(bay()?.warns).toBe(true);
      expect(app.views.blocks.chat).toBe(app.chat);
      expect(app.views.blocks.items.length).toBeGreaterThan(0);
    });
    expect(app.views.chat?.level).toBe("tee");
    return { ...app, bay };
  }

  for (const skip of [false, true]) {
    it(`keeps the draft and records a direct switch with suppression ${skip}`, {
      timeout: 30_000,
    }, async () => {
      const app = await direct();
      const { chat, views, sent, choose, control, flushSync, page, box, send } =
        app;
      const option = app.bay()!;
      const blocks = views.blocks.items;
      await choose("Bay Pro");
      expect(words(page())).toContain("Switch this chat to Bay Pro?");
      expect(words(page())).not.toMatch(/\bZDR\b|zero data retention/i);
      expect(sent("choose_model")).toEqual([]);
      control("Cancel")!.click();
      flushSync();
      expect(sent("choose_model")).toEqual([]);
      expect(box().value).toBe("My draft");
      expect(views.chat?.level).toBe("tee");

      await choose("Bay Pro");
      if (skip)
        page()
          .querySelector<HTMLInputElement>("dialog input[type=checkbox]")!
          .click();
      control("Switch model")!.click();
      flushSync();
      expect(sent("choose_model")).toEqual([
        {
          kind: "choose_model",
          chat,
          model: "bay",
          seen: option.seen,
          warning: skip ? "confirmed_and_suppress" : "confirmed",
        },
      ]);
      await until(() => {
        flushSync();
        expect(views.chat?.model_selection?.outcome.kind).toBe("pending");
        expect(words(page())).toContain("Switching model…");
        expect(send().disabled).toBe(true);
      });
      app.enter();
      expect(sent("send")).toEqual([]);
      expect(box().value).toBe("My draft");

      await until(() => {
        flushSync();
        expect(views.chat?.model).toBe("bay");
        expect(views.chat?.level).toBe("unchecked");
        expect(send().disabled).toBe(false);
        if (skip) {
          expect(views.settings?.privacy?.in_force.warn_on_switch).toBe(false);
          expect(views.chat?.model_selection).toBeUndefined();
        } else {
          expect(views.chat?.model_selection?.outcome.kind).toBe("done");
        }
      });
      expect(sent("send")).toEqual([]);
      expect(views.blocks.items).toEqual(blocks);
      expect(box().value).toBe("My draft");
      const lock =
        page().querySelector<HTMLButtonElement>(".chat-head .level")!;
      expect(words(lock)).toBe("Outside a TEE");
      lock.click();
      flushSync();
      expect(words(page().querySelector("dialog"))).toContain(
        skip
          ? "This chat is recorded as outside a TEE, so its history may have been read there."
          : "This chat was switched to a model outside a TEE, so its history may have been read there.",
      );
      expect(words(page())).not.toMatch(/\bZDR\b|zero data retention/i);
      control("Close")!.click();
      flushSync();
      expect(document.activeElement).toBe(lock);
      if (!skip) {
        send().click();
        expect(sent("send")).toMatchObject([{ chat, text: "My draft" }]);
      }
    });
  }

  it("closes a direct switch warning as soon as the account is relocked", {
    timeout: 30_000,
  }, async () => {
    const { views, choose, control, dispatch, page, sent, flushSync, box } =
      await direct();
    await choose("Bay Pro");
    const confirm = control("Switch model")!;
    expect(confirm).toBeDefined();
    dispatch({
      kind: "set_privacy",
      seen: views.settings!.privacy!.seen,
      change: { kind: "tee_only", value: true },
    });
    await until(() => {
      flushSync();
      expect(views.settings?.privacy?.in_force.tee_only).toBe(true);
      expect(page().querySelector("dialog")).toBeNull();
    });
    confirm.click();
    expect(sent("choose_model")).toEqual([]);
    expect(box().value).toBe("My draft");
  });
});

describe("an effort picked in the composer, on the fake", () => {
  const EFFORT = "Reasoning effort";
  const menu = () => document.querySelector("[role=menu]");

  /** Sends "Hi" from the composer of `page`. */
  function sendHi(page: Element) {
    const box = page.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Hi";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
  }

  it("is then the settings', and the next new chat's", {
    timeout: 30_000,
  }, async () => {
    const { views, show, picker, choose } = await start("signed_in");
    await until(() => expect(picker(EFFORT)).toBe(`${EFFORT}: Default`));
    await choose("High", EFFORT);
    await until(() => expect(views.settings?.effort).toBe("high"));
    show({ page: "settings", section: "agent" });
    show({ page: "chat", chat: null });
    expect(picker(EFFORT)).toBe(`${EFFORT}: High`);
    await choose("Default", EFFORT);
    await until(() => expect(views.settings?.effort ?? null).toBeNull());
    expect(picker(EFFORT)).toBe(`${EFFORT}: Default`);
  });

  it("is an open chat's alone", { timeout: 30_000 }, async () => {
    const { views, dispatch, sent, picker, choose, flushSync } =
      await start("signed_in");
    await until(() => expect(views.settings).not.toBeNull());
    dispatch({ kind: "send", chat: null, text: "Hi", model: null });
    await until(() => expect(views.chat?.held).toBe(true));
    flushSync();
    await choose("High", EFFORT);
    await until(() => expect(views.chat?.effort).toBe("high"));
    flushSync();
    expect(picker(EFFORT)).toBe(`${EFFORT}: High`);
    expect(sent("set_new_chat_effort")).toEqual([]);
    expect(views.settings?.effort ?? null).toBeNull();
  });

  it("names none, its menu shut, until the settings are read", {
    timeout: 30_000,
  }, async () => {
    const { views, picker, waits, page, flushSync } =
      await start("sync_connecting");
    flushSync();
    // The settings as this device last knew them aren't shown for the log's.
    if (views.settings?.loading) {
      expect(picker(EFFORT)).toBeUndefined();
      expect(waits(EFFORT)).toBe(true);
      page().querySelector<HTMLElement>(`[aria-label="${EFFORT}"]`)!.click();
      flushSync();
      expect(menu()).toBeNull();
    }
    await until(() => expect(picker(EFFORT)).toBe(`${EFFORT}: High`));
    expect(waits(EFFORT)).toBe(false);
  });

  it("waits, named, its menu shut, while the settings take it", {
    timeout: 30_000,
  }, async () => {
    const { views, picker, waits, choose, page, flushSync } =
      await start("sync_slow");
    await until(() => expect(picker(EFFORT)).toBe(`${EFFORT}: Default`));
    await choose("High", EFFORT);
    await until(() => expect(waits(EFFORT)).toBe(true));
    expect(picker(EFFORT)).toBe(`${EFFORT}: High`);
    page().querySelector<HTMLElement>(`[aria-label^="${EFFORT}"]`)!.click();
    flushSync();
    expect(menu()).toBeNull();

    await until(() => expect(waits(EFFORT)).toBe(false));
    expect(views.settings?.effort).toBe("high");
    expect(picker(EFFORT)).toBe(`${EFFORT}: High`);
  });

  it("waits in an open chat, and is the chat's own again once refused", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, picker, waits, choose, flushSync } =
      await start("effort_refused");
    dispatch({ kind: "send", chat: null, text: "Hi", model: null });
    await until(() => expect(views.chat?.held).toBe(true));
    flushSync();
    await choose("High", EFFORT);
    // It names the effort asked for until the home answers.
    await until(() => expect(waits(EFFORT)).toBe(true));
    expect(picker(EFFORT)).toBe(`${EFFORT}: High`);

    await until(() => expect(waits(EFFORT)).toBe(false));
    expect(picker(EFFORT)).toBe(`${EFFORT}: Default`);
    expect(views.chat?.effort ?? null).toBeNull();
  });

  it("starts a chat on no effort by Default, though the settings fix one", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, picker, choose, page } = await start("effort_fixed");
    await until(() => expect(picker(EFFORT)).toBe(`${EFFORT}: High`));
    await choose("Default", EFFORT);
    expect(picker(EFFORT)).toBe(`${EFFORT}: Default`);
    sendHi(page());
    const [send] = sent("send") as { effort?: string | null }[];
    expect(send.effort).toBeUndefined();
    expect(send).toMatchObject({ names_effort: true });
    // Its home takes the send at its word, the settings' effort aside.
    await until(() => expect(views.chat?.held).toBe(true));
    expect(views.chat?.effort ?? null).toBeNull();
    expect(views.settings?.effort).toBe("high");
    expect(views.settings?.effort_fixed).toBe(true);
  });
});

describe("connecting a wallet in the plan's chooser, on the fake", () => {
  // The plan to start, and a lapsed plan's way back, for its price.
  const ways = [
    ["plan_none", "Start the plan", "$25"],
    ["plan_lapsed", "Restart the plan", "$25"],
  ] as const;

  for (const [scenario, opens, price] of ways) {
    it(`pays from a wallet connected there, in ${scenario}`, {
      timeout: 30_000,
    }, async () => {
      const { page, control, pick, said, flushSync } = await start(scenario);
      control(opens)?.click();
      flushSync();
      pick("Connect a wallet");
      // The wallets, under their row, with nothing to pay yet.
      expect(control("Lexe")).toBeDefined();
      expect(words(page().querySelector(".chooser .buttons"))).toBe("Cancel");
      control("Lexe")?.click();

      // Lexe's app approves it a few seconds on: the wallet is then picked.
      const pay = `Pay ${price} with Lexe`;
      await until(() => expect(control(pay)).toBeDefined());
      const picked = page().querySelector<HTMLInputElement>(
        ".chooser input:checked",
      );
      expect(words(picked?.closest("label")?.querySelector(".name"))).toBe(
        "Lexe",
      );

      control(pay)?.click();
      const heading = () => page().querySelector("h2");
      await until(() => expect(words(heading())).toBe("What should we do?"));
      expect(said()).toEqual([
        expect.stringMatching(/^Paid\. The plan is paid until /),
      ]);
    });
  }

  it("ends a wallet's flow, and its tab, as it's cancelled", {
    timeout: 30_000,
  }, async () => {
    const { views, control, pick, opened, tab, flushSync } =
      await start("plan_none");
    control("Start the plan")?.click();
    flushSync();
    pick("Connect a wallet");
    control("Coinos")?.click();
    // Its page, in the click's tab.
    await until(() =>
      expect(opened).toEqual([
        expect.stringMatching(/^https:\/\/wallet\.invalid\//),
      ]),
    );
    expect(tab.close).not.toHaveBeenCalled();

    control("Cancel")?.click();
    flushSync();
    expect(tab.close).toHaveBeenCalled();
    await until(() => expect(views.credits?.connect).toBeNull());
    // The chooser stays, its wallets to pick again.
    await until(() => expect(control("Coinos")).toBeDefined());
  });
});

describe("account privacy, on the fake", () => {
  const settings = { page: "settings", section: "agent" } as const;
  const lock = () =>
    document.querySelector<HTMLInputElement>("#tee-models-only");
  const memory = () =>
    document.querySelectorAll<HTMLInputElement>(".privacy [role=switch]")[1];
  const draft = () => {
    const box = document.querySelector<HTMLTextAreaElement>("#composer-text")!;
    box.value = "My draft";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    return box;
  };
  const enter = (box: HTMLTextAreaElement) =>
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );

  it("keeps the ordinary picker and implicit new-chat model without enforcement", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, show, picker, dispatch } = await start("signed_in");
    await until(() => expect(views.settings?.privacy?.seen).toBeTruthy());
    // Even a saved unlocked choice from another device must stay dormant.
    for (const change of [
      { kind: "tee_only", value: false },
      { kind: "unlocked_model", value: { kind: "fixed", model: "glm-5.3" } },
    ] as const) {
      const seen = views.settings!.privacy!.seen;
      dispatch({ kind: "set_privacy", seen, change });
      await until(() => expect(views.settings!.privacy!.seen).not.toBe(seen));
    }
    show(settings);
    expect(lock()).toBeNull();
    expect(picker("Model for new chats")).toBe(
      "Model for new chats: Last used",
    );
    show({ page: "chat", chat: null });
    enter(draft());
    expect(sent("send")).toMatchObject([{ chat: null, model: null }]);
    expect(sent("set_privacy")).toHaveLength(2);
    expect(sent("set_settings")).toEqual([]);
  });

  it("writes each privacy edit against the displayed revision and keeps defaults separate", {
    timeout: 30_000,
  }, async () => {
    const { views, show, sent, choose, control, dispatch } =
      await start("privacy_lock");
    show(settings);
    const prefs = () => views.settings!.privacy!;
    await until(() => expect(lock()?.checked).toBe(true));
    expect(memory().disabled).toBe(true);
    const edit = async (change: PrivacyChangeView, act: () => unknown) => {
      const seen = prefs().seen;
      const count = sent("set_privacy").length;
      await act();
      expect(sent("set_privacy").slice(count)).toEqual([
        { kind: "set_privacy", seen, change },
      ]);
      await until(() => {
        expect(prefs().seen).not.toBe(seen);
        expect(prefs().last_edit?.outcome.kind).toBe("done");
      });
    };
    await choose("GLM 5.3", "When TEE models only is on");
    expect(sent("set_settings")).toMatchObject([
      { model: "glm-5.3", model_fixed: true },
    ]);
    await until(() => expect(prefs().locked_model).toBe("glm-5.3"));
    await edit({ kind: "tee_only", value: false }, () => lock()!.click());
    await until(() => expect(memory().disabled).toBe(false));
    await edit({ kind: "non_tee_memory", value: true }, () => memory().click());
    await edit(
      { kind: "unlocked_model", value: { kind: "fixed", model: "bay" } },
      () => choose("Bay Pro", "When TEE models only is off"),
    );
    // The opt-out itself still belongs to the chat warning.
    await edit({ kind: "warn_on_switch", value: false }, () =>
      dispatch({
        kind: "set_privacy",
        seen: prefs().seen,
        change: { kind: "warn_on_switch", value: false },
      }),
    );
    await until(() =>
      expect(control("Restore switch confirmations")).toBeDefined(),
    );
    await edit({ kind: "warn_on_switch", value: true }, () =>
      control("Restore switch confirmations")!.click(),
    );
    expect(prefs().locked_model).toBe("glm-5.3");
    show({ page: "chat", chat: null });
    enter(draft());
    expect(sent("send")).toMatchObject([{ model: "bay" }]);
    expect(sent("set_settings")).toHaveLength(1);
  });

  it("shows a pending unlock and keeps memory grants disabled until the log", {
    timeout: 30_000,
  }, async () => {
    const { show, views } = await start("privacy_race");
    show(settings);
    await until(() => expect(lock()?.checked).toBe(true));
    lock()!.click();
    await until(() => {
      expect(lock()?.checked).toBe(false);
      expect(words(document.querySelector(".privacy [role=status]"))).toBe(
        "Saving…",
      );
    });
    expect(views.settings?.privacy?.tee_only).toBe(true);
    expect(memory().disabled).toBe(true);
    await until(() => {
      expect(lock()?.checked).toBe(true);
      expect(words(document.querySelector(".privacy [role=status]"))).toBe(
        "Another device changed this setting first.",
      );
    });
    expect(memory().checked).toBe(false);
  });

  it("keeps a queued re-lock in force under a later restriction", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, show, control, flushSync, page, sent } =
      await start("privacy_stacked");
    const prefs = () => views.settings!.privacy!;
    const restore = "Restore switch confirmations";
    const saving = () =>
      words(document.querySelector(".privacy [role=status]"));
    const send = () =>
      page().querySelector<HTMLButtonElement>('[aria-label="Send"]')!;
    const weekend = () => views.chats.find((c) => c.title === "Weekend plans");

    show(settings);
    await until(() => {
      expect(lock()?.checked).toBe(false);
      expect(control(restore)).toBeDefined();
      expect(weekend()).toBeDefined();
    });
    const chat = weekend()!.id;
    dispatch({ kind: "open_chat", chat });
    await until(() => expect(views.chat?.recorded_model).toBe("bay"));
    const seen = prefs().seen;
    lock()!.click();
    await until(() => expect(saving()).toBe("Saving…"));
    control(restore)!.click();
    await until(() => {
      expect(prefs().last_edit).toEqual({
        change: { kind: "warn_on_switch", value: true },
        outcome: { kind: "pending" },
      });
      expect(prefs().seen).toBe(seen);
      expect(lock()?.checked).toBe(true);
      expect(saving()).toBe("Saving…");
      expect(control(restore)).toBeUndefined();
    });

    show({ page: "chat", chat });
    await until(() => {
      expect(views.chat?.recorded_model).toBe("bay");
      expect(words(page())).toContain("This model runs outside a TEE.");
    });
    const box = draft();
    flushSync();
    expect(prefs().seen).toBe(seen);
    expect(send().disabled).toBe(true);
    enter(box);
    expect(sent("send")).toEqual([]);
    expect(box.value).toBe("My draft");
    page().querySelector<HTMLButtonElement>('[aria-label^="Model:"]')!.click();
    await until(() => {
      const models = [...document.querySelectorAll('[role="menuitemradio"]')];
      expect(models.some((row) => words(row)?.includes("GLM 5.3"))).toBe(true);
      const bay = models.find((row) => words(row)?.includes("Bay Pro"));
      expect(bay).toHaveProperty("disabled", true);
    });

    show(settings);
    await until(() => {
      expect(prefs().last_edit?.outcome.kind).toBe("done");
      expect(prefs().tee_only && prefs().warn_on_switch).toBe(true);
      expect(lock()?.checked).toBe(true);
      expect(saving()).toBeUndefined();
    });
  });

  async function heldDraft() {
    const app = await start("privacy_lock");
    const { views, dispatch, flushSync, sent, page } = app;
    const weekend = () => views.chats.find((c) => c.title === "Weekend plans");
    await until(() => expect(weekend()).toBeDefined());
    const chat = weekend()!.id;
    dispatch({ kind: "open_chat", chat });
    const send = () =>
      page().querySelector<HTMLButtonElement>('[aria-label="Send"]')!;
    await until(() => {
      flushSync();
      expect(views.chat?.recorded_model).toBe("bay");
      expect(views.chat?.model_selection_seen).toBeTruthy();
      expect(words(page())).toContain("This model runs outside a TEE.");
      expect(words(page())).toContain("Choose a TEE model");
      expect(app.control("Turn off TEE models only")).toBeDefined();
    });
    const box = draft();
    flushSync();
    expect(send().disabled).toBe(true);
    send().click();
    enter(box);
    flushSync();
    expect(sent("send")).toEqual([]);
    expect(box.value).toBe("My draft");
    return { ...app, chat, send };
  }

  it("keeps the draft until a TEE choice is confirmed and Send is pressed again", {
    timeout: 30_000,
  }, async () => {
    const { chat, views, sent, send, choose, flushSync } = await heldDraft();
    await choose("GLM 5.3");
    await until(() => {
      flushSync();
      expect(views.chat?.recorded_model).toBe("glm-5.3");
      expect(send().disabled).toBe(false);
    });
    expect(views.chat?.level).toBe("zdr");
    expect(sent("choose_model")).toMatchObject([
      { chat, model: "glm-5.3", warning: "none" },
    ]);
    expect(sent("send")).toEqual([]);
    send().click();
    expect(sent("send")).toMatchObject([{ chat, text: "My draft" }]);
  });

  it("links to Settings without unlocking or losing the draft", {
    timeout: 30_000,
  }, async () => {
    const { chat, views, show, control, sent, send, flushSync } =
      await heldDraft();
    control("Turn off TEE models only")!.click();
    expect(location.pathname).toBe("/settings/agent");
    expect(sent("set_privacy")).toEqual([]);
    show(settings);
    expect(lock()?.checked).toBe(true);
    lock()!.click();
    show({ page: "chat", chat });
    await until(() => {
      flushSync();
      expect(views.settings?.privacy?.tee_only).toBe(false);
      expect(send().disabled).toBe(false);
    });
    expect(sent("send")).toEqual([]);
    const box = document.querySelector<HTMLTextAreaElement>("#composer-text")!;
    expect(box.value).toBe("My draft");
    enter(box);
    expect(sent("send")).toMatchObject([{ chat, text: "My draft" }]);
  });

  it("points to another home when changing the model cannot help", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, page, sent, flushSync } =
      await start("privacy_lock");
    const laptop = () => views.homes.find((h) => h.kind === "machine");
    await until(() => expect(laptop()?.enforces_tee_only).toBe(true));
    dispatch({ kind: "select_home", home: laptop()!.id });
    await until(() => {
      flushSync();
      expect(words(page())).toContain(
        "Start a new chat on a home that uses a TEE.",
      );
    });
    expect(words(page())).not.toContain("Choose a TEE model");
    expect(words(page())).toContain("Turn off TEE models only");
    const box = draft();
    enter(box);
    expect(sent("send")).toEqual([]);
    expect(box.value).toBe("My draft");
  });
});
