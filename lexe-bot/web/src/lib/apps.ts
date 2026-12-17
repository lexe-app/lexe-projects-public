/** Staging's app builds, on GitHub. */
export const STAGING_BUILDS =
  "https://github.com/lexe-app/lexe-projects/releases/tag/lexe-bot-staging";

/** The Mac app, as `origin`'s deployment serves it. */
export function macAppZip(origin: string) {
  return `${origin}/releases/app/macos/lexe.bot.zip`;
}
