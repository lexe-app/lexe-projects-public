// Only the offline test server substitutes the controls at the stock pickers.
// Keep the normal entry points, composer and release configuration untouched.
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig(({ command, isPreview }) => {
  if (command !== "serve" || isPreview) throw new Error("Test server only");
  return {
    envFile: false,
    server: { host: "127.0.0.1", strictPort: true },
    plugins: [
      {
        name: "offline-privacy",
        enforce: "pre",
        transform(code, id) {
          const replace = (from, to) => {
            if (!code.includes(from))
              throw new Error(`Missing ${from} in ${id}`);
            return code.replace(from, to);
          };
          const picker = '"../test/privacy/FixturePicker.svelte"';
          if (id.endsWith("/src/main.ts")) {
            return replace(
              '"./App.svelte"',
              '"./test/privacy/FixtureShell.svelte"',
            );
          }
          if (id.endsWith("/src/settings/SettingsPage.svelte")) {
            return replace('"../chat/ModelPicker.svelte"', picker).replace(
              ">Model for new chats</h3>",
              ">Models and privacy</h3>",
            );
          }
          if (id.endsWith("/src/chat/Composer.svelte")) {
            return replace('"./ModelPicker.svelte"', picker);
          }
          if (id.endsWith("/src/chat/ChatPage.svelte")) {
            return replace(
              '"./WhoCanRead.svelte"',
              '"../privacy/HistoryDialog.svelte"',
            );
          }
          if (id.endsWith("/src/main/Sidebar.svelte")) {
            const lock = 'import LevelLock from "../chat/LevelLock.svelte";';
            const marker = "{#snippet markers(chat: ChatSummary)}";
            return replace(
              marker,
              `${marker}
              {#if chat.level}<LevelLock level={chat.level} />{/if}`,
            ).replace('<script lang="ts">', `<script lang="ts">\n${lock}`);
          }
        },
      },
      svelte(),
    ],
  };
});
