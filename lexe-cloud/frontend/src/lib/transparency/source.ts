/**
 * Where the source is published, which `/transparency` links: built into
 * the site (`vite.config.ts`), and null until it is public.
 */

declare const __SOURCE_URL__: string | null;

export const SOURCE_URL: string | null = __SOURCE_URL__;
