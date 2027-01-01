/** Invented models, prices and conversations for the offline UI fixture. */
import type {
  AccountView,
  Block,
  ChatSummary,
  ChatView,
  HomeView,
  ModelView,
  SettingsView,
} from "../../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../credits";
import { verificationView } from "../verification";
import type { FixtureControls } from "./adapter";

function model(
  id: string,
  name: string,
  level: ModelView["level"],
  cost: number,
): ModelView {
  const price = { per_words: String(cost), per_tokens: String(cost * 715) };
  return {
    id,
    name,
    level,
    default: id === "birch",
    price: { reads: price, recent: price, writes: price },
    relative_cost: cost,
    sees_images: true,
    with_plan: null,
    efforts: [],
  };
}

export const birch = model("birch", "Birch", "tee", 1);
export const pine = model("pine", "Pine Plus", "tee", 2);
export const bay = model("bay", "Bay Pro", "zdr", 4);
const models = [birch, bay, pine];

export const account: AccountView = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  email_change: null,
  no_recovery_code: false,
  recovery_change: null,
  attach: null,
  sync: { state: { kind: "live" }, first_sync: false, withheld: 0, forged: 0 },
  erases: false,
  erases_entries: false,
  keep_unlocked: null,
  file_cache: "off",
  model_consent: false,
  sends_feedback: false,
};

export const settings: SettingsView = {
  model: birch.id,
  model_fixed: true,
  new_chat_model: birch.id,
  mode: "ask",
  send: {
    mode: "ask",
    label: "Before the agent sends mail",
    detail: "The agent asks before sending mail.",
    mail: "",
    confirm: { title: "", body: "", action: "" },
  },
  memory: true,
  about: {
    name: null,
    max_name_chars: 60,
    tz: null,
    name_changed: null,
    tz_changed: null,
  },
  deposit: { kind: "not_kept", reason: { kind: "never_opened" } },
  earlier_deposits: [],
  verification: verificationView(),
  version: "Offline fixture",
};

export const home: HomeView = {
  id: "cloud",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "asleep" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: "tee",
  enclave: null,
};

const trip: ChatSummary = {
  id: "a1",
  home: home.id,
  title: "A weekend by the lake",
  updated_at: 0,
  run: "idle",
  pending: false,
  held: true,
  unread: false,
  bot: null,
  level: "zdr",
};
const walk: ChatSummary = {
  ...trip,
  id: "b2",
  title: "Saturday walk",
  level: "tee",
};
export const chats = [trip, walk];

export function conversation(summary: ChatSummary, model: string): ChatView {
  return {
    ...summary,
    model,
    model_quiet: false,
    cost: null,
    waiting_since: null,
    browser: false,
    incognito: null,
  };
}

export function messages(id: string): Block[] {
  const lake = id === trip.id;
  const asked = lake
    ? "When should we visit the lake?"
    : "Suggest a short walk for Saturday.";
  const text = lake
    ? "You prefer quiet mornings. Try the north shore before breakfast."
    : "The garden path is flat and takes about half an hour.";
  return [
    {
      key: "u",
      at: null,
      content: {
        kind: "user",
        node: "u",
        mine: true,
        attachments: [],
        text: asked,
        shown: [
          { kind: "paragraph", inlines: [{ kind: "text", text: asked }] },
        ],
        routine: null,
        continues: false,
        branches: null,
        cost: null,
      },
    },
    {
      key: "a",
      at: null,
      content: {
        kind: "assistant",
        node: "a",
        streaming: false,
        branches: null,
        markdown: [{ kind: "paragraph", inlines: [{ kind: "text", text }] }],
        model: lake ? bay.name : birch.name,
      },
    },
  ];
}

export const initial: FixtureControls = {
  preferences: {
    tee_only: true,
    non_tee_memory: false,
    warn_on_switch: true,
    locked_model_fixed: true,
    locked_model: birch.id,
    unlocked_model: { kind: "fixed", model: bay.id },
    non_tee_memory_allowed: false,
    asked: {
      tee_only: true,
      non_tee_memory: false,
      warn_on_switch: true,
      unlocked_model: { kind: "fixed", model: bay.id },
    },
    in_force: {
      tee_only: true,
      warn_on_switch: true,
      non_tee_memory_allowed: false,
    },
    seen: "fixture",
    last_edit: null,
  },
  models,
  home,
  eligible: models.map((m) => m.id),
  credits: creditsView(null),
  memory: settings.memory,
  chat: conversation(trip, bay.id),
};
