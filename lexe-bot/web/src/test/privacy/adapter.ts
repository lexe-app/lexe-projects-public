import { createContext } from "svelte";
import type {
  AccountChange,
  ChooseModel,
  Controls,
  Request,
} from "../../privacy/controls";

export const [getAdapter, setAdapter] = createContext<{
  readonly view: Controls;
  readonly blocked: Controls | null;
  request: Request<AccountChange | ChooseModel>;
  dismiss: () => void;
}>();
