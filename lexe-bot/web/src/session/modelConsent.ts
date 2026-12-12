/**
 * What the step before an account's first use on a device says, as the
 * app's does: where what the person sends goes, and that continuing agrees
 * to the terms and the privacy policy.
 */

import { PRIVACY_POLICY, TERMS } from "../connections/connections";

export const MODEL_CONSENT = {
  title: "Before you start",
  /** Where what the person sends goes, a paragraph each. */
  lines: [
    "To answer you, your agent sends what you write, your files and what " +
      "it reads to an AI model. The models run in hardware enclaves at " +
      "Tinfoil. Neither Tinfoil nor Lexe can read what is sent.",
    "When your agent searches the web, the words of the search go on to " +
      "the search provider Exa, without your identity.",
    "Nothing of yours is used for ads or to train a model.",
  ],
  /** The agreement, in parts: words, or a document named as a link to it. */
  agreement: [
    "By continuing you agree to the ",
    { text: "Terms", href: TERMS },
    " and the ",
    { text: "Privacy Policy", href: PRIVACY_POLICY },
    ".",
  ],
  agree: "Agree and continue",
  signOut: "Sign out",
} as const;
