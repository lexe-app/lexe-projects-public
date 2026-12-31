// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SettingsOverview } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const kind = vi.hoisted(() => ({ value: "prod" }));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient: () => new Promise(() => {}),
  get clientKind() {
    return kind.value;
  },
}));

beforeEach(() => {
  vi.resetModules();
  kind.value = "prod";
  vi.stubGlobal("Notification", { permission: "default" });
});
afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

const control = (id: string) => document.getElementById(id)!;
const words = (node: Element | null) =>
  node?.textContent?.replace(/\s+/g, " ").trim();

const order = [
  [
    "Agent",
    "Model for new chats",
    "Effort for new chats",
    "Before it changes things",
    "Send mail and invites",
    "Memory",
    "Privacy",
    "Bots and routines",
  ],
  ["You", "Name", "Time zone"],
  ["Connections", "alex@example.com", "TickTick", "Connect a service"],
  ["Homes", "Cloud", "Work laptop", "Add a computer"],
  [
    "Account",
    "Recovery code",
    "Email",
    "Password",
    "Account number",
    "Credits",
    "Shared links",
    "Lock",
    "Sign out",
    "Delete account",
  ],
  [
    "This device",
    "Appearance",
    "Notifications",
    "Copies of files",
    "Keep this browser unlocked",
    "Get lexe.bot for Mac",
  ],
  ["Verification", "What this device checked"],
];

async function pictured() {
  const app = await startApp("signed_in", "/settings");
  await until(() => expect(app.views.settings?.overview).toBeTruthy());
  const { picturedSettings } = await import("../test/settings");
  const { navigate } = await import("../lib/router.svelte");
  const fixture = await picturedSettings();
  app.views.session = { kind: "ready", account: fixture.account };
  app.views.settings = fixture.settings;
  app.views.homes = fixture.homes;
  app.views.bots = fixture.bots ?? null;
  app.flushSync();
  return { ...app, navigate, fixture };
}

describe("the Settings overview", () => {
  it("draws the pictured 30 rows in client and keyboard order, and returns to their openers", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync } = await pictured();
    const cards = [...target.querySelectorAll(".overview section")];
    expect(
      cards.map((card) => [
        words(card.querySelector("h2")),
        ...[...card.querySelectorAll(".label")].map(words),
      ]),
    ).toEqual(order);
    expect(target.querySelectorAll(".overview .setting")).toHaveLength(30);
    expect(words(control("credits").querySelector(".value"))).toBe(
      "Plan · 15,345 left",
    );
    expect(target.querySelector(".overview .setting p")).toBeNull();

    const details = [
      ...target.querySelectorAll<HTMLAnchorElement>(".overview a.setting"),
    ].map(({ id }) => id);
    for (const id of details) {
      control(id).focus();
      control(id).click();
      await until(() => {
        flushSync();
        expect(target.querySelector(".overview .setting")).toBeNull();
      });
      const back = target.querySelector<HTMLAnchorElement>(
        `a[href="/settings#${encodeURIComponent(id)}"]`,
      )!;
      expect(words(back)).toBe("Settings");
      back.click();
      await until(() => {
        flushSync();
        expect(document.activeElement).toBe(control(id));
      });
    }

    control("name").click();
    await until(() =>
      expect(words(target.querySelector(".detail h1"))).toBe("Name"),
    );
    history.back();
    await until(() => expect(document.activeElement).toBe(control("name")));

    control("sign_out").click();
    await until(() =>
      expect(words(document.querySelector("dialog h2"))).toBe(
        "Sign out of this device?",
      ),
    );
  });

  it("shows one checked radio in each option detail", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync, views, fixture } = await pictured();
    views.settings = {
      ...fixture.settings,
      mode: "ask",
      send: { ...fixture.settings.send, mode: "ask" },
    };
    for (const [id, name, count, chosen] of [
      ["time_zone", "tz", 2, /^Same as my device/],
      ["approval", "mode", 2, /^Ask me first$/],
      ["sending", "send", 2, /^Ask me first$/],
      ["appearance", "theme", 3, /^System$/],
      ["copies_of_files", "file-cache", 4, /^Up to 100 MB$/],
    ] as const) {
      control(id).click();
      await until(() => expect(target.querySelector(".detail")).toBeTruthy());
      const inputs = [
        ...target.querySelectorAll<HTMLInputElement>(
          `input[type=radio][name="${name}"]`,
        ),
      ];
      expect(inputs).toHaveLength(count);
      const checked = inputs.filter((input) => input.checked);
      expect(checked).toHaveLength(1);
      expect(words(checked[0].closest("label"))).toMatch(chosen);
      target.querySelector<HTMLAnchorElement>(".detail header a")!.click();
      flushSync();
      expect(control(id)).toBeTruthy();
    }
  });

  it("filters device rows and follows closed client gates", {
    timeout: 30_000,
  }, async () => {
    kind.value = "fake";
    vi.stubGlobal("Notification", undefined);
    const { target, views, flushSync, fixture } = await pictured();
    expect(control("mac_download")).toBeNull();
    expect(control("notifications")).toBeNull();
    expect(control("share_feedback")).toBeNull();

    const gated = ["privacy", "effort", "shared_links"];
    const overview = fixture.settings.overview;
    views.settings = {
      ...fixture.settings,
      overview: {
        ...overview,
        cards: overview.cards.map((card) => ({
          ...card,
          rows: card.rows.filter((row) => !gated.includes(row.item.kind)),
        })),
      },
    };
    flushSync();
    expect(gated.map(control)).toEqual([null, null, null]);
    expect(target.querySelectorAll(".overview .setting")).toHaveLength(25);
  });

  it("opens each warning at the relevant control and updates both dots with the client warning list", {
    timeout: 30_000,
  }, async () => {
    const { target, navigate, fixture, views, flushSync } = await pictured();
    const { attentionId } = await import("./overview");
    const google = fixture.homes.find((home) => home.kind === "cloud")!;
    const laptop = fixture.homes.find((home) => home.kind === "machine")!;
    const warnings: SettingsOverview["attention"] = [
      { label: "Make a new recovery code", target: { kind: "recovery_code" } },
      { label: "Change your email", target: { kind: "email" } },
      {
        label: "Connect Google again",
        target: {
          kind: "connection",
          home: google.id,
          connection: google.connections[0].id,
        },
      },
      {
        label: "Sign in to TickTick again",
        target: {
          kind: "connector",
          home: google.id,
          connector: google.connectors[0].id,
        },
      },
      {
        label: "Check Cloud’s key",
        target: { kind: "routine_key", routine: "routine" },
      },
      {
        label: "Turn on the sandbox",
        target: { kind: "home_sandbox", home: laptop.id },
      },
      {
        label: "Update the computer",
        target: { kind: "home_update", home: laptop.id },
      },
    ];
    const changeWarnings = (attention: SettingsOverview["attention"]) => {
      views.settings = {
        ...fixture.settings,
        overview: { ...fixture.settings.overview, attention },
      };
      flushSync();
    };
    const dots = async (count: number) => {
      navigate("/");
      flushSync();
      const account = target.querySelector<HTMLElement>(".sidebar .account")!;
      expect(account.querySelectorAll(".settings-dot")).toHaveLength(count);
      const description = (node: Element) => {
        const id = node.getAttribute("aria-describedby");
        return id ? words(document.getElementById(id)) : null;
      };
      const expected = count ? "Needs your attention" : null;
      expect(description(account)).toBe(expected);
      account.click();
      flushSync();
      const settings = Array.from(
        target.querySelectorAll("[role=menuitem]"),
      ).find((item) => words(item) === "Settings")!;
      expect(settings.querySelectorAll(".settings-dot")).toHaveLength(count);
      expect(description(settings)).toBe(expected);
      account.click();
      flushSync();
    };
    changeWarnings(warnings);
    await dots(1);
    navigate("/settings");
    flushSync();

    for (const [i, warning] of warnings.entries()) {
      const id = `warning-${attentionId(warning.target)}`;
      const row = control(id);
      expect(words(row)).toBe(warning.label);
      row.click();
      await until(() =>
        expect(words(target.querySelector(".detail h1"))).toBe(
          [
            "Recovery code",
            "Email",
            "Google",
            "TickTick",
            "Cloud's key",
            "Work laptop",
            "Work laptop",
          ][i],
        ),
      );
      const dialog = target.querySelector<HTMLDialogElement>("dialog[open]");
      if (dialog) dialog.close();
      changeWarnings(warnings.slice(i + 1));
      navigate("/settings");
      flushSync();
      expect(control(id)).toBeNull();
    }
    await dots(0);
  });

  it("keeps a denied request across reload, and clears both dots when the request is off", {
    timeout: 30_000,
  }, async () => {
    let permission: NotificationPermission = "default";
    vi.stubGlobal("Notification", {
      get permission() {
        return permission;
      },
      requestPermission: async () => (permission = "denied"),
    });
    const first = await startApp("signed_in", "/settings?detail=notifications");
    await first.shows("Notify me when the agent finishes or needs my OK");
    first.target.querySelector<HTMLInputElement>(".notify input")!.click();
    await first.shows("Your browser blocks notifications");
    first.unload();
    vi.resetModules();

    const next = await startApp("signed_in");
    const { navigate } = await import("../lib/router.svelte");
    await until(() =>
      expect(
        next.target.querySelector(".account .settings-dot"),
      ).not.toBeNull(),
    );
    next.target.querySelector<HTMLElement>(".account")!.click();
    next.flushSync();
    const menu = next.target.querySelector<HTMLElement>(
      "[role=menuitem] .settings-dot",
    )!;
    expect(menu).not.toBeNull();
    menu.closest("button")!.click();
    await next.shows("Allow notifications in your browser");
    control("warning-notifications").click();
    await next.shows("Your browser blocks notifications");
    const input = next.target.querySelector<HTMLInputElement>(".notify input")!;
    expect(input.checked).toBe(true);
    input.click();
    await until(() => expect(input.checked).toBe(false));
    navigate("/settings");
    next.flushSync();
    expect(control("warning-notifications")).toBeNull();
    navigate("/");
    next.flushSync();
    expect(next.target.querySelector(".account .settings-dot")).toBeNull();
  });

  it.each([
    ["/settings/agent", "agent-title"],
    ["/settings/account", "account-title"],
    ["/settings/device", "this_device-title"],
    ["/settings#homes", "homes-title"],
    ["/settings/account#add-email", "add-email"],
  ])(
    "focuses the matching place from %s",
    { timeout: 30_000 },
    async (path, id) => {
      await startApp("email_none", path);
      await until(() => expect(document.activeElement?.id).toBe(id));
    },
  );
});
