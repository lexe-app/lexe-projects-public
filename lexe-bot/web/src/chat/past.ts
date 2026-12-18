import { confirmDialog } from "../ui/confirm";

/**
 * Whether to go on with `action` past `effects`, which the agent did and
 * can't take back, such as an email sent. Asks the user only if there are
 * any.
 */
export async function confirmPastEffects(
  action: "Go back" | "Edit" | "Regenerate" | "Start a new chat",
  effects: readonly string[],
): Promise<boolean> {
  if (!effects.length) return true;
  const done = effects.join("; ");
  return confirmDialog({
    title: `${action} anyway?`,
    body: `What the agent did after this point stays done: ${done}.`,
    confirmLabel: action,
    danger: false,
  });
}
