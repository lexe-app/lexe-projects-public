import type { PlaceCardView } from "../../wasm/lexe_bot_wasm.js";

/**
 * The web's map link for `place`: a search of its name and address, made
 * here and never taken from the model; or none if it has no address.
 */
export function mapUrl(place: PlaceCardView): string | null {
  if (!place.address) return null;
  const query = encodeURIComponent(`${place.name}, ${place.address}`);
  return `https://www.google.com/maps/search/?api=1&query=${query}`;
}

/** The host a page link names, as "rate.example", which its link reads. */
export function pageHost(href: string): string {
  return new URL(href).hostname.replace(/^www\./, "");
}
