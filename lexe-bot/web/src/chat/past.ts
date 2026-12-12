import { confirmDialog } from "../ui/confirm";

/**
 * Whether to go on with `action` past `effects`, which the agent did and
 * can't take back, such as an email sent. Asks the user only if there are
 * any.
 */
export async function confirmPastEffects(
  action: "Rewind" | "Edit" | "Regenerate" | "Fork",
  effects: readonly string[],
): Promise<boolean> {
  if (!effects.length) return true;
  return confirmDialog({
    title: `${action} past what the agent did?`,
    body: `The chat goes back, but this stays done: ${effects.join("; ")}.`,
    confirmLabel: action,
    danger: false,
  });
}
