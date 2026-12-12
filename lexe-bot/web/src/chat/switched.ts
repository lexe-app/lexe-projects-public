/**
 * The version the user last switched to, until the open chat shows it, or
 * until its turn shows open, as the core then drops the switch: its chat, and
 * the node it begins with. The chat's page then shows the message the version
 * hangs from at the top of its view.
 */
export const switched: { to: { chat: string; node: string } | null } = {
  to: null,
};
