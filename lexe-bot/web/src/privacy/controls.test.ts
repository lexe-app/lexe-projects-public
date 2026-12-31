// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ModelChoiceOption, ModelView } from "../../wasm/lexe_bot_wasm.js";
import { forgetDrafts } from "../chat/drafts.svelte";
import { navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { BOX, boxText } from "../test/box";
import { creditsView, freeView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import type { FixtureControls } from "../test/privacy/adapter";
import { bay, birch, initial, pine, settings } from "../test/privacy/data";
import FixtureBlockedSend from "../test/privacy/FixtureBlockedSend.svelte";
import FixtureShell from "../test/privacy/FixtureShell.svelte";
import ChatPrivacy from "./ChatPrivacy.svelte";
import {
  type AccountChange,
  allHomesEnforce,
  type ChooseModel,
  type Request,
  sendHold,
} from "./controls";
import PrivacySettings from "./PrivacySettings.svelte";

vi.mock(
  "../chat/ModelPicker.svelte",
  () => import("../test/privacy/FixturePicker.svelte"),
);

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

const unlocked: FixtureControls = {
  ...initial,
  preferences: {
    ...initial.preferences,
    tee_only: false,
    asked: { ...initial.preferences.asked, tee_only: false },
    in_force: { ...initial.preferences.in_force, tee_only: false },
  },
  chat: { id: "b2", model: birch.id },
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

const options: ModelChoiceOption[] = [
  {
    model: birch.id,
    level: "tee",
    seen: "seen-birch",
    warns: false,
    unavailable: null,
  },
  {
    model: bay.id,
    level: "unchecked",
    seen: "seen-bay",
    warns: true,
    unavailable: null,
  },
  {
    model: pine.id,
    level: "zdr",
    seen: null,
    warns: false,
    unavailable: "This home can’t switch to Pine Plus.",
  },
  {
    model: "missing",
    level: null,
    seen: null,
    warns: false,
    unavailable: "This model’s route is unknown.",
  },
];

function show(restrictions = unlocked.preferences.in_force) {
  const onchoose = vi.fn<(intent: ChooseModel) => void>();
  const page = render(ChatPrivacy, {
    chat: "b2",
    options,
    models: unlocked.models,
    value: birch.id,
    switching: false,
    restrictions,
    onchoose,
  });
  return { ...page, onchoose };
}

const skip = () =>
  document.querySelector<HTMLInputElement>('dialog input[type="checkbox"]')!;

describe("Switching this chat", () => {
  it("uses each option’s home exposure and reason, with names from the catalog", async () => {
    const page = show();
    await open();
    expect(names()).toEqual([birch.name, bay.name, pine.name, "missing"]);
    const [tee, unchecked, outside, unknown] = rows();
    expect(tee.textContent).toContain("In a TEE");
    expect(unchecked.textContent).toContain("Outside a TEE · Unchecked route");
    expect(unchecked.querySelector(".cost")).toBeNull();
    expect(outside.textContent).toContain("Outside a TEE");
    expect(outside.textContent).toContain(options[2].unavailable);
    expect(unknown.textContent).toContain("Exposure unknown");
    expect(unknown.textContent).toContain(options[3].unavailable);
    for (const row of [outside, unknown]) {
      expect(row.disabled).toBe(true);
      click(row);
    }
    expect(page.onchoose).not.toHaveBeenCalled();
    expect(page.text()).not.toMatch(/\bZDR\b|zero data retention/i);
  });

  it("uses the exact option snapshot for a TEE model or a pick with warnings off", async () => {
    const page = show();
    await choose(birch);
    page.set({ options: [options[0], { ...options[1], warns: false }] });
    await choose(bay);
    expect(page.onchoose.mock.calls.flat()).toEqual([
      {
        kind: "choose_model",
        chat: "b2",
        model: birch.id,
        seen: "seen-birch",
        warning: "none",
      },
      {
        kind: "choose_model",
        chat: "b2",
        model: bay.id,
        seen: "seen-bay",
        warning: "none",
      },
    ]);
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("describes a direct route and only names new shared memory with consent", async () => {
    const page = show();
    await choose(bay);
    expect(document.activeElement).toBe(page.control("Cancel"));
    expect(page.text()).toContain("Switch this chat to Bay Pro?");
    for (const words of [
      "Whoever runs the model can read your next message.",
      "without checking the route",
      "history, attachments, summaries and tool results",
      "memories quoted",
      "Switching back can’t undo what you send.",
    ]) {
      expect(page.text()).toContain(words);
    }
    expect(page.text()).not.toContain("new shared memory");
    expect(page.text()).not.toMatch(/\bZDR\b|zero data retention/i);
    click(skip());
    page.click("Cancel");
    expect(page.onchoose).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger());
    expect(trigger().textContent?.trim()).toBe(birch.name);

    page.set({
      restrictions: {
        ...unlocked.preferences.in_force,
        non_tee_memory_allowed: true,
      },
    });
    await choose(bay);
    expect(skip().checked).toBe(false);
    expect(page.text()).toContain("It can also include new shared memory.");
    page.click("Switch model");
    expect(page.onchoose.mock.calls.flat()).toEqual([
      {
        kind: "choose_model",
        chat: "b2",
        model: bay.id,
        seen: "seen-bay",
        warning: "confirmed",
      },
    ]);
  });

  it("closes the warning on Back without saving the checkbox", async () => {
    const page = show();
    await choose(bay);
    click(skip());
    window.dispatchEvent(new PopStateEvent("popstate"));
    flushSync();
    expect(document.querySelector("dialog")).toBeNull();
    expect(page.onchoose).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger());
  });

  it("invalidates an open warning when its chat, snapshot, offer or lock changes", async () => {
    const page = show();
    for (const change of [
      { chat: "c3" },
      { options: [options[0], { ...options[1], seen: "new-snapshot" }] },
      { options: [options[0]] },
      { restrictions: initial.preferences.in_force },
    ]) {
      await choose(bay);
      click(skip());
      const confirm = page.control("Switch model");
      page.set(change);
      expect(document.querySelector("dialog")).toBeNull();
      expect(document.activeElement).toBe(trigger());
      click(confirm);
      expect(page.onchoose).not.toHaveBeenCalled();
      page.set({
        chat: "b2",
        options,
        restrictions: unlocked.preferences.in_force,
      });
    }
  });

  it("does not offer to unlock an unchecked model in the blocked-send dialog", () => {
    const view: FixtureControls = {
      ...initial,
      models: [birch, { ...bay, level: "unchecked" }],
    };
    const onrequest = vi.fn<Request<AccountChange | ChooseModel>>();
    const page = render(FixtureBlockedSend, {
      view,
      onrequest,
      ondismiss: vi.fn(),
    });
    expect(page.text()).toContain("hasn’t been checked");
    expect(page.text()).not.toContain("Turn off TEE models only");
    page.click("Choose a TEE model");
    page.click(birch.name);
    expect(onrequest.mock.calls[0][1]).toEqual({
      kind: "choose_model",
      chat: "a1",
      model: birch.id,
      seen: view.preferences.seen,
      warning: "none",
    });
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

  it("keeps defaults disabled on Free", () => {
    render(PrivacySettings, {
      view: {
        ...unlocked,
        credits: creditsView(null, { free: freeView("Free") }),
      },
      onrequest: vi.fn<Request>(),
    });
    expect(trigger("When TEE models only is on").disabled).toBe(true);
    expect(trigger("When TEE models only is off").disabled).toBe(true);
  });

  it("preserves defaults and exposed history on relock", async () => {
    const page = shell("/settings?detail=privacy");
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
      expect(row.textContent).toContain("In a TEE");
    }
    click(rows()[0]);
    expect(views.chat?.level).toBe("zdr");
    click(page.target.querySelector<HTMLButtonElement>("button.level")!);
    expect(page.text()).toContain("Nothing was checked there.");
  });

  it("asks again until an explicit opt-out and after restore", async () => {
    const page = shell("/settings?detail=privacy");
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

    go("/settings?detail=privacy");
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
    const box = page.target.querySelector<HTMLElement>(BOX)!;
    page.fill(BOX, draft);
    await tick();
    send();
    expect(page.text()).toContain("Message not sent");
    page.click("Dismiss");
    expect(views.chat?.model).toBe(bay.id);
    expect(boxText(box)).toBe(draft);
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    flushSync();
    page.click("Turn off TEE models only");
    expect(views.chat?.model).toBe(bay.id);
    expect(boxText(box)).toBe(draft);

    go("/settings?detail=privacy");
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
    expect(boxText(page.target.querySelector(BOX)!)).toBe(draft);
  });
});
