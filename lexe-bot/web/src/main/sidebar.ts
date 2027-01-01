/** What the sidebar shows, apart from how it draws it. */

import type { IconName } from "../ui/icons";

/** A link to one of the account's pages. */
export interface NavLink {
  href: string;
  icon: IconName;
  label: string;
  /** Whether its page shows. */
  current: boolean;
}
