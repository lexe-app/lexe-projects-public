/// <reference types="vite/client" />

/** The build's settings, which `lib/client.ts` reads. */
interface ImportMetaEnv {
  readonly LEXE_BOT_DEMO_MANIFEST?: string;
  readonly LEXE_BOT_DEMO_STORIES?: string;
  readonly VITE_LEXE_BOT_CLIENT?: string;
  readonly VITE_LEXE_BOT_CLOUD_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
