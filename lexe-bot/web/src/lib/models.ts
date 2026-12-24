import type { CreditsView, ModelView } from "../../wasm/lexe_bot_wasm.js";

/** A one-model list has no other row to mark "With a plan". */
export function onFree(
  models: ModelView[],
  credits?: CreditsView | null,
): boolean {
  return !!credits?.free || models.some((m) => m.with_plan);
}

/**
 * Whether any of `models` has a price. None has before the server first
 * reads them, nor from a server that reads none.
 */
export const hasPrices = (models: ModelView[]): boolean =>
  models.some((model) => model.price !== null);

/**
 * Once prices arrive, hide unpriced models except the current pick and
 * the Free option. A draft can still name a plan model after a lapse.
 */
export function choices(
  models: ModelView[],
  picked: string | null,
  free?: string,
): ModelView[] {
  if (!hasPrices(models)) return models;
  return models.filter(
    (model) => model.price !== null || model.id === picked || model.id === free,
  );
}
