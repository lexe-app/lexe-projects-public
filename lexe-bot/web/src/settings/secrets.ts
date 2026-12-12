import type {
  CreditsView,
  HomeView,
  SecretChangeView,
  SecretFieldView,
  SecretUseView,
  SecretView,
} from "../../wasm/lexe_bot_wasm.js";
import { listed } from "../lib/format";
import { tryingAgain, wakeRefused } from "../main/homes";
import type { ConfirmOptions } from "../ui/confirm";

/** The uses the form offers, each with its honest line. */
export const USES: {
  use: Exclude<SecretUseView, "unknown">;
  label: string;
  line: string;
}[] = [
  {
    use: "request",
    label: "In requests to sites I name",
    line:
      "The agent never sees it. lexe.bot makes the request and gives the " +
      "agent the answer.",
  },
  {
    use: "program",
    label: "In programs on the computer",
    line:
      "Kept out of the chat and the log. A program the agent writes could " +
      "still print it or send it.",
  },
  {
    use: "page",
    label: "Typed into a page",
    line:
      "lexe.bot types it into a field for your agent, only on the sites you " +
      "name. Your agent doesn't see it, but a command it runs could read it " +
      "from the browser afterwards.",
  },
];

/** The id of `home`'s block of secrets in Settings. */
export function secretsBlock(home: string): string {
  return `secrets-${home}`;
}

/** What `secret` is for, in words: "In requests to a.com and b.com". */
export function usesLine(secret: SecretView): string {
  const words: Record<SecretUseView, string | null> = {
    request: `requests to ${listed(secret.sites)}`,
    program: "programs on the computer",
    page: `pages on ${listed(secret.sites)}`,
    unknown: null,
  };
  const uses = secret.uses.flatMap((use) => words[use] ?? []);
  const line = listed(uses) || "a use this version doesn't know";
  return `In ${line}`;
}

/** The refusal of `change` that is about `field`, if it is one. */
export function fieldError(
  change: SecretChangeView | null,
  field: SecretFieldView | null,
): string | null {
  const state = change?.state;
  if (state?.kind !== "failed" || state.field !== field) return null;
  return state.why;
}

/**
 * What a change of `home`'s secrets waits for while it is saving: nothing
 * while the home is online, as the Files page shows its files.
 */
export function savingWait(
  home: HomeView,
  credits: CreditsView | null,
): string | null {
  const name = home.name;
  const state = home.state;
  switch (state.kind) {
    case "online":
    case "halted":
      return null;
    case "asleep": {
      const why = wakeRefused(home, credits) && credits?.why_out_message;
      return `${name} is asleep. ${why || "It saves the change once it wakes."}`;
    }
    case "waking":
      return `${name} is waking. It saves the change once it's up.`;
    case "connecting":
      return `Connecting to ${name}…`;
    case "unreachable":
      return tryingAgain(state.error);
    case "offline":
      return `${name} is offline. It saves the change once it's back.`;
    case "unpaired":
      return `Pair this device with ${name} to change its secrets.`;
    case "no_computer":
      return `${name} has no computer yet. It saves the change once it has one.`;
    case "failed":
      return `${name} didn't start: ${state.error.message}`;
  }
}

/** The question before secret `name` of `home` is deleted. */
export function deleteDialog(home: HomeView, name: string): ConfirmOptions {
  return {
    title: `Delete ${name}?`,
    body:
      `${home.name} forgets its value, and your agent can no longer use ` +
      "it. A request or a program that needs it then fails.",
    confirmLabel: "Delete",
  };
}
