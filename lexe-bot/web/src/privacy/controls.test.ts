// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import { forgetDrafts } from "../chat/drafts.svelte";
import { navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { creditsView, freeView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import { bay, birch, initial, pine, settings } from "../test/privacy/data";
import FixtureShell from "../test/privacy/FixtureShell.svelte";
import ChatPrivacy from "./ChatPrivacy.svelte";
import {
  allHomesEnforce,
  type Controls,
  type Request,
  sendHold,
} from "./controls";
import PrivacySettings from "./PrivacySettings.svelte";

vi.mock(
  "../chat/ModelPicker.svelte",
  () => import("../test/privacy/FixturePicker.svelte"),
);
vi.mock("../chat/WhoCanRead.svelte", () => import("./HistoryDialog.svelte"));

sizeMessageList();
afterEach(() => {
  forgetDrafts();
  vi.unstubAllGlobals();
});

it("requires a report from every visible home", () => {
  const home = initial.home!;
  const enforcing = { ...home, enforces_tee_only: true };
  expect(allHomesEnforce([])).toBe(false);
  expect(allHomesEnforce([enforcing, home])).toBe(false);
  expect(
    allHomesEnforce([enforcing, { ...home, enforces_tee_only: false }]),
  ).toBe(false);
  expect(allHomesEnforce([enforcing])).toBe(true);
});

it("checks the destination and exact choice even with a missing home or listing", () => {
  const enforcing = { ...initial.home!, enforces_tee_only: true };
  const locked = { ...settings, privacy: initial.preferences };
  const models = [birch];
  expect(sendHold(enforcing, locked, models, "missing")).toBe("unknown");
  expect(sendHold(enforcing, locked, models, birch.id)).toBeNull();
  expect(sendHold(initial.home!, locked, models, "missing")).toBeNull();
  expect(
    sendHold({ ...enforcing, level: null }, locked, models, birch.id),
  ).toBe("waiting");
});

const unlocked: Controls = {
  ...initial,
  preferences: {
    ...initial.preferences,
    tee_only: false,
    asked: { ...initial.preferences.asked, tee_only: false },
    in_force: { ...initial.preferences.in_force, tee_only: false },
  },
  chat: { id: "b2", model: birch.id, level: "tee" },
};

function click(element: HTMLElement) {
  element.click();
  flushSync();
}

const trigger = (label = "Model") =>
  document.querySelector<HTMLButtonElement>(
    `button[aria-label^="${label}: "]`,
  )!;
const rows = () => [
  ...document.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]'),
];
const names = () =>
  rows().map((row) => row.querySelector(".name")?.textContent);

async function open(label?: string) {
  click(trigger(label));
  await vi.waitFor(() => {
    expect(document.querySelector('[role="menu"]')).toBeTruthy();
    if (rows().some((r) => !r.disabled)) {
      expect(document.activeElement?.role).toBe("menuitemradio");
    }
  });
}

async function choose(model: ModelView, label?: string) {
  await open(label);
  click(rows()[names().indexOf(model.name)]);
}

function show(view = unlocked) {
  const onrequest = vi.fn<Request>();
  const page = render(ChatPrivacy, {
    view,
    blocked: null,
    onrequest,
    ondismiss: vi.fn(),
  });
  return { ...page, onrequest };
}

const skip = () =>
  document.querySelector<HTMLInputElement>('dialog input[type="checkbox"]')!;

describe("Switching this chat", () => {
  it("restores a switch warning while the edit is queued", async () => {
    const prefs = unlocked.preferences;
    const page = show({
      ...unlocked,
      preferences: {
        ...prefs,
        warn_on_switch: false,
        last_edit: {
          change: { kind: "warn_on_switch", value: true },
          outcome: { kind: "pending" },
        },
      },
    });
    await choose(bay);
    expect(page.text()).toContain("Switch this chat to Bay Pro?");
    expect(page.onrequest).not.toHaveBeenCalled();
  });

  it("explains why a non-TEE choice is excluded during a queued re-lock", async () => {
    const prefs = unlocked.preferences;
    const page = show({
      ...unlocked,
      chat: { ...unlocked.chat!, model: bay.id, level: "zdr" },
      preferences: {
        ...prefs,
        asked: { ...prefs.asked, tee_only: true },
        in_force: { ...prefs.in_force, tee_only: true },
        last_edit: {
          change: { kind: "tee_only", value: true },
          outcome: { kind: "pending" },
        },
      },
    });
    await open();
    expect(names()).toEqual([birch.name, pine.name]);
    expect(page.text()).toContain(
      "Bay Pro is a non-TEE model. TEE models only is on.",
    );
  });

  it("explains the switch and discards a cancelled opt-out", async () => {
    const page = show();
    await open();
    expect(names()).toEqual([birch.name, pine.name, bay.name]);
    const groups = [...document.querySelectorAll("fieldset")];
    expect(groups.map((g) => g.querySelector("legend")?.textContent)).toEqual([
      "TEE",
      "Non-TEE",
    ]);
    expect(groups[1].textContent).toContain("ZDR");
    expect(groups[1].textContent).toContain("host can read");
    click(rows()[2]);
    expect(document.activeElement?.textContent?.trim()).toBe("Cancel");
    expect(page.text()).toContain("Switch this chat to Bay Pro?");
    for (const words of [
      "history",
      "attachments",
      "memories quoted",
      "can’t undo",
    ]) {
      expect(page.text()).toContain(words);
    }

    click(skip());
    page.click("Cancel");
    expect(page.onrequest).not.toHaveBeenCalled();
    expect(trigger().textContent?.trim()).toBe(birch.name);
    await choose(bay);
    expect(skip().checked).toBe(false);
    page.click("Switch model");
    expect(page.onrequest.mock.calls.map(([, change]) => change)).toEqual([
      { kind: "confirmed", chat: "b2", model: bay.id, skip: false },
    ]);
    // The owner hasn't accepted it.
    expect(trigger().textContent?.trim()).toBe(birch.name);
    await choose(bay);
    expect(skip().checked).toBe(false);
  });

  it("closes the warning on Back without saving the checkbox", async () => {
    const page = show();
    await choose(bay);
    click(skip());
    window.dispatchEvent(new PopStateEvent("popstate"));
    flushSync();
    expect(document.querySelector("dialog")).toBeNull();
    expect(page.onrequest).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger());
  });

  it("ignores a stale chat, model, history, setting or offer", async () => {
    const page = show();
    for (const change of [
      { chat: { ...unlocked.chat!, id: "c3" } },
      { chat: { ...unlocked.chat!, model: pine.id } },
      { chat: { ...unlocked.chat! } },
      { preferences: initial.preferences },
      { eligible: [birch.id] },
      { models: [birch, { ...bay, with_plan: "With a plan" }] },
    ]) {
      await choose(bay);
      click(skip());
      const confirm = page.control("Switch model");
      page.set({ view: { ...unlocked, ...change } });
      expect(document.querySelector("dialog")).toBeNull();
      click(confirm);
      expect(page.onrequest).not.toHaveBeenCalled();
      page.set({ view: { ...unlocked } });
    }
  });

  it("does not offer to unlock an unchecked model", () => {
    const view: Controls = {
      ...initial,
      models: [birch, { ...bay, level: "unchecked" }],
    };
    const onrequest = vi.fn<Request>();
    // Keep a single snapshot identity through render's reactive props.
    const props = Object.freeze({
      view,
      blocked: view,
      onrequest,
      ondismiss: vi.fn(),
    });
    const page = render(ChatPrivacy, props);
    expect(page.text()).toContain("hasn’t been checked");
    expect(page.text()).not.toContain("Turn off TEE models only");
    page.click("Choose a TEE model");
    page.click(birch.name);
    expect(onrequest.mock.calls[0][1]).toEqual({
      kind: "tee",
      chat: "a1",
      model: birch.id,
    });
  });

  it("keeps a Free pick local to this chat", async () => {
    const plan = { ...bay, with_plan: "With a plan" };
    const view = { ...unlocked, models: [birch, plan] };
    const page = show(view);
    await open();
    expect(rows()[1].disabled).toBe(true);
    click(rows()[1]);
    expect(page.onrequest).not.toHaveBeenCalled();
    click(rows()[0]);
    expect(page.onrequest.mock.calls[0][1]).toEqual({
      kind: "tee",
      chat: "b2",
      model: birch.id,
    });
    page.leave();

    render(PrivacySettings, { view, onrequest: page.onrequest });
    expect(trigger("When TEE models only is on").disabled).toBe(true);
    expect(trigger("When TEE models only is off").disabled).toBe(true);
  });

  it("excludes unknown, unchecked or ambiguous choices", async () => {
    const unknown = { ...pine, level: "future" } as unknown as ModelView;
    const unchecked = { ...bay, level: "unchecked" } as const;
    const page = show({
      ...unlocked,
      models: [birch, unknown, unchecked],
      eligible: [],
      chat: { ...unlocked.chat!, model: "missing" },
    });
    expect(trigger().textContent?.trim()).toBe("Unavailable model");
    await open();
    expect(names()).toEqual([birch.name]);
    expect(rows()[0].disabled).toBe(true);
    for (const change of [
      { credits: null },
      { credits: creditsView(null, { free: freeView("Free") }) },
      {
        models: [birch, bay, { ...bay, level: "tee" } as const],
        eligible: [bay.id],
      },
    ]) {
      page.set({ view: { ...unlocked, ...change } });
      await open();
      expect(rows().every((r) => r.disabled)).toBe(true);
    }
    expect(page.onrequest).not.toHaveBeenCalled();
  });
});

function go(path: string) {
  navigate(path);
  flushSync();
}

function shell(path: string) {
  vi.stubGlobal("Notification", { permission: "default" });
  go(path);
  return render(FixtureShell, {});
}

const switches = () => [
  ...document.querySelectorAll<HTMLInputElement>(
    '.privacy input[role="switch"]',
  ),
];

describe("Offline Settings and chat", () => {
  it("only requests a change and respects ordinary memory", () => {
    const onrequest = vi.fn<Request>();
    const page = render(PrivacySettings, {
      view: { ...unlocked, memory: false },
      onrequest,
    });
    const [only, memory] =
      page.target.querySelectorAll<HTMLInputElement>('[role="switch"]');
    expect(memory.disabled).toBe(true);
    click(only);
    expect(onrequest.mock.calls[0][1]).toEqual({
      kind: "tee_only",
      value: true,
    });
    expect(only.checked).toBe(false);
  });

  it("preserves defaults and exposed history on relock", async () => {
    const page = shell("/settings/agent");
    const locked = "When TEE models only is on";
    const off = "When TEE models only is off";
    const [only, memory] = switches();
    expect(only.checked).toBe(true);
    expect(memory.checked).toBe(false);
    expect(memory.disabled).toBe(true);
    expect(page.text()).toContain("read and change memory");
    await open(locked);
    expect(names()).toEqual(["Last used", birch.name, pine.name]);
    click(rows()[2]);
    await choose(birch, off);
    click(only);
    click(memory);
    expect(memory.checked).toBe(true);
    click(only);
    click(memory);
    expect(memory.checked).toBe(false);
    expect(trigger(locked).textContent?.trim()).toBe(pine.name);
    expect(trigger(off).textContent?.trim()).toBe(birch.name);
    await open(off);
    click(rows()[0]);
    expect(trigger(off).textContent?.trim()).toBe("Last used");
    expect(trigger(locked).textContent?.trim()).toBe(pine.name);
    go("/chat/a1");
    expect(views.chat?.model).toBe(bay.id);
    await open();
    expect(names()).toEqual([birch.name, pine.name]);
    for (const row of rows()) {
      expect(row.querySelector(".level")?.textContent).toContain(
        "whoever runs the model",
      );
    }
    click(rows()[0]);
    expect(views.chat?.level).toBe("zdr");
    click(page.target.querySelector<HTMLButtonElement>("button.level")!);
    expect(page.text()).toContain("can’t undo earlier sharing");
  });

  it("asks again until an explicit opt-out and after restore", async () => {
    const page = shell("/settings/agent");
    click(switches()[0]);
    go("/chat/b2");
    await choose(bay);
    page.click("Switch model");
    expect(views.chat?.model).toBe(bay.id);
    await choose(birch);
    await choose(bay);
    click(skip());
    page.click("Switch model");
    await choose(birch);
    await choose(bay);
    expect(document.querySelector("dialog")).toBeNull();
    expect(views.chat?.id).toBe("b2");
    expect(views.chat?.model).toBe(bay.id);

    go("/settings/agent");
    page.click("Restore switch confirmations");
    go("/chat/b2");
    await choose(birch);
    await choose(bay);
    expect(skip().checked).toBe(false);
  });

  it("keeps drafts on dismiss, unlock and a TEE pick", async () => {
    const page = shell("/chat/a1");
    const send = () =>
      click(
        page.target.querySelector<HTMLButtonElement>(
          'form.composer [type="submit"]',
        )!,
      );
    const draft = "Can we go by train?";
    const box =
      page.target.querySelector<HTMLTextAreaElement>("#composer-text")!;
    page.fill("#composer-text", draft);
    await tick();
    send();
    expect(page.text()).toContain("Message not sent");
    page.click("Dismiss");
    expect(views.chat?.model).toBe(bay.id);
    expect(box.value).toBe(draft);
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    flushSync();
    page.click("Turn off TEE models only");
    expect(views.chat?.model).toBe(bay.id);
    expect(box.value).toBe(draft);

    go("/settings/agent");
    click(switches()[0]);
    go("/chat/a1");
    send();
    const choose = page.control("Choose a TEE model");
    choose.focus();
    click(choose);
    expect(document.activeElement).toBe(page.control("Dismiss"));
    expect(views.chat?.model).toBe(bay.id);
    page.click(pine.name);
    expect(views.chat?.model).toBe(pine.id);
    expect(views.chat?.id).toBe("a1");
    expect(views.blocks.items).toHaveLength(2);
    expect(
      page.target.querySelector<HTMLTextAreaElement>("#composer-text")?.value,
    ).toBe(draft);
  });
});
