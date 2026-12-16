import type { ModelView } from "../../wasm/lexe_bot_wasm.js";

/**
 * Whether any of `models` has a price. None has before the server first
 * reads them, nor from a server that reads none.
 */
export const hasPrices = (models: ModelView[]): boolean =>
  models.some((model) => model.price !== null);

/**
 * Those of `models` to choose from, where `picked` is the chosen one's id.
 * A model without a price isn't offered while others have one, but stays
 * while it is the chosen one, so that the choice shows.
 */
export function choices(
  models: ModelView[],
  picked: string | null,
): ModelView[] {
  if (!hasPrices(models)) return models;
  return models.filter((model) => model.price !== null || model.id === picked);
}
