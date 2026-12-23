/** Shared by Vite's initial HTML and the mounted client. */
export function appName(client: string | undefined): string {
  const tag = deploymentTag(client);
  return tag ? `lexe.bot ${tag}` : "lexe.bot";
}

/** The fake supplies store pictures, so it keeps the production wordmark. */
export function deploymentTag(client: string | undefined): string | null {
  if (client === "staging") return "Staging";
  if (client === "dev") return "Dev";
  return null;
}
