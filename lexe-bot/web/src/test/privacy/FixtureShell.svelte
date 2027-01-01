<script lang="ts">
import type { Client, Intent, PrivacyChangeView, SettingsOverview } from "../../../wasm/lexe_bot_wasm.js";
import { composerKey } from "../../chat/composer";
import { draftOf } from "../../chat/drafts.svelte";
import { device } from "../../lib/device.svelte";
import { parseRoute, router } from "../../lib/router.svelte";
import { connect, views } from "../../lib/views.svelte";
import Main from "../../main/Main.svelte";
import type {
  AccountChange,
  ChooseModel,
  Request,
} from "../../privacy/controls";
import { type FixtureControls, setAdapter } from "./adapter";
import {
  account,
  bay,
  birch,
  chats,
  conversation,
  home,
  initial,
  messages,
  settings,
} from "./data";

// Main renders synthetic views. No client subscribes or receives intents.
views.session = { kind: "ready", account };
views.credits = initial.credits;
views.chats = chats;
views.homes = [{ ...home, enforces_tee_only: true }];
views.models = initial.models;

let preferences = $state.raw(initial.preferences);
const overview: SettingsOverview = {
  cards: [{ kind: "agent", title: "Agent", rows: [{ item: { kind: "privacy" }, label: "Privacy", value: null }] }],
  attention: [],
  blocked_notifications: { label: "Allow notifications in your browser", target: { kind: "notifications" } },
};
$effect.pre(() => { views.settings = { ...settings, privacy: preferences, overview }; });
connect({
  subscribe() {},
  dispatch(intent: Intent) {
    if (intent.kind === "set_privacy") changePreference(intent.change);
    else if (intent.kind === "set_settings") {
      preferences = {
        ...preferences,
        locked_model: intent.model,
        locked_model_fixed: intent.model_fixed,
      };
    }
  },
} as unknown as Client);
const selected = $state<Record<string, string>>({ a1: bay.id, b2: birch.id });
let blocked = $state.raw<FixtureControls | null>(null);

const path = $derived(parseRoute(router.path));
const summary = $derived(
  chats.find((c) => path.page === "chat" && path.chat === c.id),
);
const route = $derived(
  summary || path.page === "settings"
    ? path
    : ({ page: "settings", section: "agent" } as const),
);
const chat = $derived(summary && conversation(summary, selected[summary.id]));
const view = $derived<FixtureControls>({
  ...initial,
  preferences,
  chat: chat ?? null,
});

$effect.pre(() => {
  views.chat = chat ?? null;
  views.blocks = chat
    ? { chat: chat.id, items: messages(chat.id) }
    : { chat: null, items: [] };
});

function changePreference(change: PrivacyChangeView) {
  const values = { ...preferences.asked, [change.kind]: change.value };
  const memory = settings.memory && !values.tee_only && values.non_tee_memory;
  preferences = {
    ...preferences,
    ...values,
    non_tee_memory_allowed: memory,
    asked: values,
    in_force: {
      tee_only: values.tee_only,
      warn_on_switch: values.warn_on_switch,
      non_tee_memory_allowed: memory,
    },
  };
}

const request: Request<AccountChange | ChooseModel> = (snapshot, change) => {
  if (snapshot !== view) return;
  switch (change.kind) {
    case "locked_model":
      preferences = {
        ...preferences,
        locked_model: change.model ?? preferences.locked_model,
        locked_model_fixed: change.model !== null,
      };
      break;
    case "tee_only":
    case "non_tee_memory":
    case "warn_on_switch":
    case "unlocked_model":
      changePreference(change);
      break;
    case "choose_model":
      if (change.chat !== chat?.id) return;
      selected[change.chat] = change.model;
      if (change.warning === "confirmed_and_suppress") {
        changePreference({ kind: "warn_on_switch", value: false });
      }
      break;
  }
};

setAdapter({
  get view() {
    return view;
  },
  get blocked() {
    return blocked;
  },
  request,
  dismiss: () => (blocked = null),
});

// Stop both composer entry points before the ordinary handler clears a draft.
function stop(event: Event) {
  event.preventDefault();
  event.stopImmediatePropagation();
  if (
    chat &&
    draftOf(chat.id).sendable &&
    chat.model === bay.id &&
    preferences.in_force.tee_only
  ) {
    blocked = view;
  }
}

function enter(event: KeyboardEvent) {
  const touch = window.matchMedia("(pointer: coarse)").matches;
  if (
    event.target instanceof HTMLElement &&
    event.target.id === "composer-text" &&
    composerKey(event, { sendWith: device.sendWith, touch }) === "send"
  ) {
    stop(event);
  }
}
</script>

<svelte:window
  onsubmitcapture={(event) => {
    if (
      event.target instanceof HTMLFormElement &&
      event.target.matches(".composer")
    ) {
      stop(event);
    }
  }}
  onkeydowncapture={enter}
/>

<Main {account} {route} />
