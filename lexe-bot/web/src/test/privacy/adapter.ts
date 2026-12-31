import { createContext } from "svelte";
import type { ChatView } from "../../../wasm/lexe_bot_wasm.js";
import type {
  AccountChange,
  ChooseModel,
  Controls,
  Request,
} from "../../privacy/controls";

export type FixtureControls = Controls & {
  chat: Pick<ChatView, "id" | "model"> | null;
};

export const [getAdapter, setAdapter] = createContext<{
  readonly view: FixtureControls;
  readonly blocked: FixtureControls | null;
  request: Request<AccountChange | ChooseModel>;
  dismiss: () => void;
}>();
