import { createContext } from "svelte";
import type { Controls, Request } from "../../privacy/controls";

export const [getAdapter, setAdapter] = createContext<{
  readonly view: Controls;
  readonly blocked: Controls | null;
  request: Request;
  dismiss: () => void;
}>();
