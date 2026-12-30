import { createContext } from "svelte";
import type { PrivacyView, Request } from "../../privacy/controls";

export const [getAdapter, setAdapter] = createContext<{
  readonly view: PrivacyView;
  readonly blocked: PrivacyView | null;
  request: Request;
  dismiss: () => void;
}>();
