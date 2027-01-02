// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { BOX, boxText, fillBox } from "../test/box";
import { sizeMessageList } from "../test/list";
import { toasts } from "../ui/toast.svelte";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const TYPED = "typed-private-words";
const UNSENT = "unsent-private-words";
const IMAGE = "image-private-bytes.png";
/** What the fake titles a chat of `TYPED`, and ends its reply with. */
const TITLE = "Going through the notes";
const REPLY = "Ask me any time to change it.";

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();
const nameOf = (e: Element) => e.getAttribute("aria-label") ?? words(e);

sizeMessageList();

const made = new Set<string>();
beforeEach(() => {
  vi.resetModules();
  localStorage.clear();
  sessionStorage.clear();
  made.clear();
  const { createObjectURL, revokeObjectURL } = URL;
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
    const url = createObjectURL.call(URL, blob);
    made.add(url);
    return url;
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
    made.delete(url);
    revokeObjectURL.call(URL, url);
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "visibilityState");
});

/** An image of one pixel. */
function png() {
  const data =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwAD" +
    "hgGAWjR9awAAAABJRU5ErkJggg==";
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new File([bytes], IMAGE, { type: "image/png" });
}

/** The app, once its homes are known. */
async function start(scenario: FakeScenario = "incognito", path = "/") {
  const app = await startApp(scenario, path);
  const { target, views, dispatch, flushSync } = app;
  await until(() => {
    flushSync();
    expect(views.homes.some((home) => home.selected)).toBe(true);
    expect(target.querySelector(BOX)).not.toBeNull();
  });

  const controls = (within: ParentNode = document) =>
    [
      ...within.querySelectorAll<HTMLElement>("button, a, [role^=menuitem]"),
    ].filter((e) => !e.closest("[hidden]"));
  const control = (name: string, within?: ParentNode) =>
    controls(within).find((e) => nameOf(e) === name);
  const press = (name: string, within?: ParentNode) => {
    const found = control(name, within);
    if (!found) {
      const names = controls(within).map(nameOf).join(", ");
      throw new Error(`No "${name}" among ${names}`);
    }
    found.click();
    flushSync();
  };
  const head = () => target.querySelector(".chat-head")!;
  const box = () => target.querySelector(BOX)!;
  const type = (text: string) => {
    fillBox(box(), text);
    flushSync();
  };
  const dialog = () => document.querySelector("dialog[open]");
  const menu = () =>
    [...document.querySelectorAll("[role^=menuitem]")].map(nameOf);
  const rows = () => [
    ...target.querySelectorAll<HTMLElement>(".sidebar .chats button.row"),
  ];

  const pick = (...files: File[]) => {
    const picker = target.querySelector<HTMLInputElement>(".composer input")!;
    Object.defineProperty(picker, "files", {
      value: files,
      configurable: true,
    });
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };

  /** Starts a chat from the menu beside "New chat". */
  const begin = async () => {
    const before = views.chat?.id;
    press("More ways to start a chat");
    await until(() => expect(control("New incognito chat")).toBeDefined());
    press("New incognito chat");
    await until(() => {
      flushSync();
      expect(views.chat?.incognito).toBeTruthy();
      expect(views.chat?.id).not.toBe(before);
      expect(control("End incognito chat", head())).toBeDefined();
    });
    return views.chat!.id;
  };
  /** Waits for what `seen` says of the page. */
  const sees = (seen: () => void) =>
    until(() => {
      flushSync();
      seen();
    });
  const send = (text: string) => {
    type(text);
    press("Send");
  };
  const idle = () => sees(() => expect(views.chat?.run).toBe("idle"));
  /** Sends `TYPED` and allows what it asks, to its reply and its title. */
  const wholeTurn = async () => {
    send(TYPED);
    await sees(() => expect(control("Allow")).toBeDefined());
    press("Allow");
    await sees(() => {
      expect(app.text()).toContain(REPLY);
      expect(views.chat?.title).toBe(TITLE);
      expect(views.chat?.run).toBe("idle");
    });
  };
  /** Ends the chat that shows. */
  const end = async () => {
    press("End incognito chat", head());
    press("End incognito chat", dialog()!);
    await sees(() => expect(rows()).toEqual([]));
  };
  /** Starts the chats on the computer that asks its provider directly. */
  const onLaptop = async () => {
    const laptop = views.homes.find((home) => home.name === "Work laptop")!;
    dispatch({ kind: "select_home", home: laptop.id });
    await sees(() => {
      const selected = views.homes.find((home) => home.selected);
      expect(selected?.id).toBe(laptop.id);
    });
  };
  return {
    ...app,
    control,
    controls,
    press,
    head,
    box,
    type,
    dialog,
    menu,
    rows,
    pick,
    begin,
    sees,
    send,
    idle,
    wholeTurn,
    end,
    onLaptop,
  };
}

/** All that the browser would keep of the page, past its memory. */
function kept(): string {
  const stores = [localStorage, sessionStorage].map((store) =>
    Object.keys(store).map((key) => [key, store.getItem(key)]),
  );
  const { href } = location;
  return JSON.stringify([stores, href, history.state, document.title]);
}

const leaving = () => {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
};

describe("starting an incognito chat", () => {
  it("is offered only where the home takes one", async () => {
    const { control } = await start("signed_in");
    expect(control("New chat")).toBeDefined();
    expect(control("More ways to start a chat")).toBeUndefined();
  });

  it("opens an empty one, with the focus in its box", async () => {
    const app = await start();
    const { views, text, box, rows, head, sees } = app;
    expect(rows()).toEqual([]);
    await app.begin();

    await sees(() => expect(box().contains(document.activeElement)).toBe(true));
    expect(location.pathname).toBe("/");
    expect(boxText(box())).toBe("");
    expect(views.blocks.items).toEqual([]);
    expect(views.chat?.run).toBe("idle");
    expect(text()).toContain(
      "lexe.bot and your devices do not save this chat.",
    );

    // Its row and its header carry the mask.
    expect(rows()).toHaveLength(1);
    const mask = rows()[0].querySelector("[role=img]");
    expect(mask?.getAttribute("aria-label")).toBe("Incognito chat");
    expect(words(head().querySelector("h1"))).toBe(views.chat?.title);
    expect(app.control("Incognito chat", head())).toBeDefined();
  });

  it("explains itself at its mask", async () => {
    const { begin, press, head, dialog, control, sees } = await start();
    await begin();
    press("Incognito chat", head());
    const paragraphs = [...dialog()!.querySelectorAll("p")].map(words);
    expect(paragraphs.join(" ")).toBe(
      "lexe.bot and your devices do not save this chat. End it or close " +
        "this tab, window or app to lose it. The model's host may briefly " +
        "cache what it reads to answer faster. On a TEE route this cache is " +
        "inside the enclave. Outside a TEE, the host reads what you send and " +
        "may keep what its safety checks flag. Actions stay done, including " +
        "files the agent writes or mail it sends. Your operating system can " +
        "make a memory copy in swap or a crash dump.",
    );
    expect(document.activeElement).toBe(control("Close", dialog()!));
    press("Close", dialog()!);
    await sees(() => expect(dialog()).toBeNull());
    expect(document.activeElement).toBe(control("Incognito chat", head()));
  });
});

describe("an incognito chat's composer", () => {
  it("has the client alone hold its text and images", async () => {
    const app = await start();
    const { views, target, type, pick, sees, press } = app;
    const id = await app.begin();
    const { draftOf } = await import("./drafts.svelte");
    const files = () => [...target.querySelectorAll(".composer .files li")];
    const held = () => views.chat!.incognito!;

    type(UNSENT);
    pick(png());
    await sees(() => {
      expect(held().text).toBe(UNSENT);
      expect(held().images).toHaveLength(1);
      expect(files()).toHaveLength(1);
      expect(target.querySelector(".composer .files .spinner")).toBeNull();
    });
    expect(draftOf(id).text).toBe("");
    expect(draftOf(id).files).toEqual([]);
    expect(kept()).not.toMatch(/private/);

    // The client refuses another kind of file, and says why.
    pick(new File(["%PDF"], "plan.pdf", { type: "application/pdf" }));
    await sees(() => expect(app.text()).toContain("JPEG, PNG, GIF and WebP"));
    expect(held().images).toHaveLength(1);

    press(`Remove ${IMAGE}`);
    await sees(() => expect(held().images).toHaveLength(0));
    expect(files()).toEqual([]);
    expect(boxText(app.box())).toBe(UNSENT);
  });

  it("keeps each chat's draft apart", async () => {
    const app = await start();
    const first = await app.begin();
    app.type(UNSENT);
    await app.begin();
    expect(boxText(app.box())).toBe("");

    const row = app.rows().find((row) => !row.hasAttribute("aria-current"));
    row?.click();
    await app.sees(() => {
      expect(app.views.chat?.id).toBe(first);
      expect(boxText(app.box())).toBe(UNSENT);
    });
  });

  it("gets back a message that its home refuses", async () => {
    const app = await start();
    await app.begin();
    const message = `${TYPED} is too large`;
    app.send(message);
    await app.sees(() => {
      expect(boxText(app.box())).toBe(message);
      expect(app.text()).toContain(
        "This incognito chat is too large to continue. Try sending fewer " +
          "or smaller images, or start a new incognito chat.",
      );
    });
    expect(app.control("Try again")).toBeUndefined();
    expect(kept()).not.toMatch(/private/);
  });
});

describe("an incognito chat's model", () => {
  it("is confirmed before a message goes outside a TEE", async () => {
    const app = await start();
    const { views, dialog, press, sees, control } = app;
    await app.onLaptop();
    await app.begin();
    const { confirm } = views.chat!.incognito!;
    expect(confirm?.level).not.toBe("tee");

    app.send("quick");
    await sees(() => expect(dialog()).not.toBeNull());
    const asked = words(dialog())!;
    expect(asked).toContain(
      "Whoever runs the model can read your next message. This home " +
        "connects directly without checking the route.",
    );
    expect(asked).not.toMatch(/ZDR/i);
    expect(dialog()!.querySelector("input")).toBeNull();
    expect(document.activeElement).toBe(control("Cancel", dialog()!));

    press("Cancel", dialog()!);
    expect(views.blocks.items).toEqual([]);
    expect(boxText(app.box())).toBe("quick");

    press("Send", app.target);
    press("Send", dialog()!);
    await sees(() => expect(views.blocks.items.length).toBeGreaterThan(1));
    await app.idle();
    expect(boxText(app.box())).toBe("");

    // Confirmed once, the next message goes at once.
    app.send("quick");
    expect(dialog()).toBeNull();
    await sees(() => {
      const sent = views.blocks.items.filter((b) => b.content.kind === "user");
      expect(sent).toHaveLength(2);
    });
  });

  it("asks nothing in a TEE", async () => {
    const app = await start();
    await app.begin();
    app.send("quick");
    expect(app.dialog()).toBeNull();
    await app.sees(() =>
      expect(app.views.blocks.items.length).toBeGreaterThan(1),
    );
  });
});

describe("an incognito chat's turn", () => {
  it("asks for approval, goes on, and titles the chat", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    await app.begin();
    app.send(TYPED);
    await app.sees(() => expect(app.control("Allow")).toBeDefined());
    expect(app.control("Deny")).toBeDefined();
    expect(app.control("Always allow")).toBeUndefined();
    app.press("Allow");
    await app.sees(() => {
      expect(app.text()).toContain(REPLY);
      expect(app.views.chat?.title).toBe(TITLE);
    });
    await app.idle();

    // Of what a saved chat's messages offer, only the copy.
    const list = app.target.querySelector("[aria-label=Messages]")!;
    const offered = app.controls(list).map(nameOf).join(", ");
    expect(offered).toMatch(/Copy/);
    expect(offered).not.toMatch(
      /Edit|Fork|Try again|Regenerate|Report|Share|feedback|Continue/i,
    );
  });

  it("stops", async () => {
    const app = await start();
    await app.begin();
    app.send("long");
    await app.sees(() => {
      const last = app.views.blocks.items.at(-1)?.content;
      expect(last?.kind === "assistant" && last.streaming).toBe(true);
    });

    // The next message waits beside Stop, whatever is pressed.
    app.send(UNSENT);
    const send = app.control("Send") as HTMLButtonElement;
    expect(send.disabled).toBe(true);
    app.press("Stop");
    await app.sees(() => {
      const last = app.views.blocks.items.at(-1)?.content;
      expect(last?.kind).toBe("turn_end");
    });
    await app.sees(() => expect(send.disabled).toBe(false));
    expect(boxText(app.box())).toBe(UNSENT);
    expect(toasts).toEqual([]);
    expect(app.control("Continue")).toBeUndefined();
    expect(app.control("Try again")).toBeUndefined();
  });

  it("answers a question beside what the box holds", async () => {
    const app = await start();
    await app.begin();
    app.send("choose");
    await app.sees(() => expect(app.control("Medium")).toBeDefined());
    await app.idle();
    app.type(UNSENT);
    app.press("Medium");
    await app.sees(() => {
      const said = app.views.blocks.items.flatMap(({ content }) =>
        content.kind === "user" ? [content.text] : [],
      );
      expect(said).toEqual(["choose", "Medium"]);
    });
    expect(boxText(app.box())).toBe(UNSENT);
    expect(app.views.chat!.incognito!.text).toBe(UNSENT);
  });

  it("notifies of nothing, and counts nothing", async () => {
    const shown = vi.fn();
    const ask = vi.fn();
    vi.stubGlobal(
      "Notification",
      class {
        static permission = "granted";
        static requestPermission = ask;
        constructor(...of: unknown[]) {
          shown(...of);
        }
      },
    );
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    const app = await start();
    localStorage.setItem("lexe-bot:notify", "on");
    await app.begin();
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      value: "hidden",
    });
    document.dispatchEvent(new Event("visibilitychange"));
    await app.wholeTurn();
    expect(shown).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
    expect(document.title).toBe("Incognito chat · lexe.bot");
    const row = app.views.chats.find((chat) => chat.incognito);
    expect(row?.unread).toBeFalsy();
  });
});

describe("an incognito chat's browser", () => {
  /** The live view, open from the header on the shop that a turn browses. */
  async function browse() {
    const app = await start();
    const id = await app.begin();
    const watch = "See the agent's browser";
    expect(app.control(watch)).toBeUndefined();
    app.send("browse");
    await app.sees(() => {
      expect(app.control(watch, app.head())).toBeDefined();
      expect(app.control("Watch", app.target)).toBeDefined();
    });

    app.press(watch, app.head());
    const view = () => document.querySelector("dialog.live");
    await app.sees(() => {
      expect(view()?.querySelector("img")?.src).toMatch(/^blob:/);
      expect(words(view())).toContain("Sign in · Shop shop.example");
    });
    /** Nothing of the page is drawn or held. */
    const forgot = () => {
      expect(document.querySelector("dialog img")).toBeNull();
      expect([...made]).toEqual([]);
      expect(words(view()) ?? "").not.toMatch(/Shop|shop\.example/);
    };
    return { ...app, id, watch, view, forgot };
  }

  it("shows live until the run ends", async () => {
    const app = await browse();
    const { view, press, control, sees, dispatch, id, target } = app;
    press("Take control", view()!);
    await sees(() => expect(control("Give back control")).toBeDefined());

    dispatch({ kind: "stop", chat: id });
    await sees(() => {
      expect(words(view())).toContain(
        "The agent's private browser closed as its run ended.",
      );
      app.forgot();
    });
    expect(words(view()!.querySelector("[role=status]"))).toBe("Closed");
    expect(control("Keyboard", view()!)).toBeUndefined();
    const take = control("Take control", view()!) as HTMLButtonElement;
    expect(take.disabled).toBe(true);

    press("Close", view()!);
    await sees(() => expect(view()).toBeNull());
    await app.idle();
    expect(control(app.watch)).toBeUndefined();
    expect(control("Watch", target)).toBeUndefined();
  });

  for (const how of ["end_incognito", "lock", "sign_out"] as const) {
    it(`is drawn nowhere after ${how}`, async () => {
      const { dispatch, id, view, forgot, sees } = await browse();
      dispatch(
        how === "end_incognito" ? { kind: how, chat: id } : { kind: how },
      );
      await sees(() => {
        expect(view()).toBeNull();
        forgot();
      });
      expect(document.body.innerHTML).not.toMatch(/shop/i);
      expect(document.body.innerHTML).not.toContain(id);
      expect(kept()).not.toMatch(/shop/i);
    });
  }
});

describe("ending an incognito chat", () => {
  it("asks first, with Cancel focused", async () => {
    const app = await start();
    await app.begin();
    app.press("End incognito chat", app.head());
    expect(words(app.dialog())).toBe(
      "End this incognito chat? Its messages and drafts will disappear. " +
        "Actions the agent already took stay done. Cancel End incognito chat",
    );
    const cancel = app.control("Cancel", app.dialog()!);
    expect(document.activeElement).toBe(cancel);
    cancel!.click();
    await app.sees(() => expect(app.dialog()).toBeNull());
    expect(app.rows()).toHaveLength(1);
  });

  it("clears all of it, and goes back to the list", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    expect(leaving()).toBe(false);
    const id = await app.begin();
    expect(leaving()).toBe(true);

    app.send("picture");
    await app.sees(() => {
      const images = app.target.querySelectorAll(".chat-page img");
      expect(images.length).toBeGreaterThan(2);
      expect(app.views.chat?.title).toBe("Three enamel mugs");
    });
    await app.idle();
    app.pick(png());
    app.type(UNSENT);
    await app.sees(() =>
      expect(app.views.chat?.incognito?.images).toHaveLength(1),
    );
    await app.end();

    await app.sees(() => {
      expect(app.views.chat).toBeNull();
      expect([...made]).toEqual([]);
      expect(nameOf(document.activeElement!)).toBe("New chat");
    });
    expect(boxText(app.box())).toBe("");
    expect(app.target.querySelectorAll(".composer .files li")).toHaveLength(0);
    expect(document.body.innerHTML).not.toMatch(/private|enamel/);
    expect(document.body.innerHTML).not.toContain(id);
    expect(leaving()).toBe(false);
  });

  it("leaves the other incognito chats", async () => {
    const app = await start();
    await app.begin();
    const second = await app.begin();
    app.press("End incognito chat", app.head());
    app.press("End incognito chat", app.dialog()!);
    await app.sees(() => expect(app.rows()).toHaveLength(1));
    expect(app.views.chats.some(({ id }) => id === second)).toBe(false);
    expect(leaving()).toBe(true);
  });
});

describe("what the browser keeps of an incognito chat", () => {
  it("is nothing, of a whole chat or after a reload", {
    timeout: 30_000,
  }, async () => {
    const pushed = vi.spyOn(history, "pushState");
    const replaced = vi.spyOn(history, "replaceState");
    const app = await start();
    const id = await app.begin();
    app.pick(png());
    await app.sees(() =>
      expect(app.views.chat?.incognito?.images).toHaveLength(1),
    );
    await app.wholeTurn();
    app.type(UNSENT);
    await app.sees(() => expect(app.views.chat?.incognito?.text).toBe(UNSENT));

    const traces = [id, "private", TITLE, REPLY, "summary"];
    const entries = JSON.stringify([pushed.mock.calls, replaced.mock.calls]);
    for (const trace of traces) {
      expect(kept()).not.toContain(trace);
      expect(entries).not.toContain(trace);
    }
    expect(document.title).toBe("Incognito chat · lexe.bot");

    // A reload starts over from what the browser kept.
    const { state } = history;
    app.unload();
    vi.resetModules();
    const again = await startApp("incognito", "/", state);
    await until(() => {
      again.flushSync();
      expect(again.target.querySelector(BOX)).not.toBeNull();
    });
    expect(again.views.chat).toBeNull();
    expect(boxText(again.target.querySelector(BOX)!)).toBe("");
    for (const trace of traces.slice(0, 2)) {
      expect(document.body.innerHTML).not.toContain(trace);
      expect(kept()).not.toContain(trace);
    }
    expect(leaving()).toBe(false);
  });

  it("has Back and Forward reopen no chat that ended", async () => {
    const app = await start();
    const id = await app.begin();
    app.press("Credits");
    await app.sees(() => expect(location.pathname).toBe("/credits"));

    // The entry still shows the chat while it lives.
    history.back();
    await app.sees(() => expect(app.views.chat?.id).toBe(id));
    history.forward();
    await app.sees(() => expect(location.pathname).toBe("/credits"));
    app.press(`More for ${app.views.chats.find((c) => c.incognito)!.title}`);
    await app.sees(() => expect(app.menu()).toEqual(["End incognito chat"]));
    app.press("End incognito chat");
    app.press("End incognito chat", app.dialog()!);
    await app.sees(() => expect(app.rows()).toEqual([]));

    history.back();
    await app.sees(() => {
      expect(location.pathname).toBe("/");
      expect(app.target.querySelector(BOX)).not.toBeNull();
    });
    expect(app.views.chat).toBeNull();
    expect(app.text()).not.toContain("do not save this chat");
  });
});

describe("what an incognito chat lacks", () => {
  it("is offered, found and attached nowhere", async () => {
    const app = await start();
    await app.begin();
    await app.wholeTurn();

    expect(app.control("Chat actions")).toBeUndefined();
    app.press(`More for ${TITLE}`);
    await app.sees(() => expect(app.menu()).toEqual(["End incognito chat"]));
    app.press(`More for ${TITLE}`);
    for (const name of ["Rename chat", "Export", "Share"]) {
      expect(app.control(name)).toBeUndefined();
    }

    app.press("Share feedback");
    await app.sees(() => expect(app.dialog()).not.toBeNull());
    expect(app.dialog()!.textContent).not.toContain(TITLE);
    expect(app.dialog()!.querySelector("input[type=checkbox]")).toBeNull();
    app.press("Cancel", app.dialog()!);

    const search = app.target.querySelector<HTMLInputElement>(
      ".sidebar input[type=search]",
    )!;
    search.value = TYPED;
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await app.sees(() =>
      expect(app.views.search).toMatchObject({ kind: "hits", query: TYPED }),
    );
    expect(app.target.querySelectorAll(".sidebar .hit")).toHaveLength(0);
  });
});

describe("an incognito chat and the account", () => {
  for (const kind of ["lock", "sign_out"] as const) {
    it(`is gone after a ${kind}`, { timeout: 30_000 }, async () => {
      const app = await start();
      const id = await app.begin();
      await app.wholeTurn();
      app.type(UNSENT);
      app.press("End incognito chat", app.head());

      app.dispatch({ kind });
      await app.sees(() => {
        expect(app.views.session?.kind).not.toBe("ready");
        expect(app.dialog()).toBeNull();
        expect(app.views.chats).toEqual([]);
      });
      expect(app.views.chat).toBeNull();
      for (const trace of [id, "private", TITLE, "ncognito"]) {
        expect(document.body.innerHTML).not.toContain(trace);
        expect(kept()).not.toContain(trace);
      }
      expect(leaving()).toBe(false);
    });
  }
});
