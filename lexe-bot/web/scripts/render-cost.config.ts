// Build the web client in release mode for `scripts/render-cost.mjs`.
// Let `?fake=<name>` select the fake client's scenario as it does in dev mode.

import { type ConfigEnv, mergeConfig, type Plugin } from "vite";
import base from "../vite.config";

const GATE = 'if (!env.DEV) return "signed_out";';

const scenarios: Plugin = {
  name: "render-cost-scenarios",
  enforce: "pre",
  transform(code, id) {
    if (!id.endsWith("/src/lib/client.ts")) return;
    if (!code.includes(GATE))
      throw new Error("Expected a DEV check in client.ts");
    return code.replace(GATE, "");
  },
};

export default (env: ConfigEnv) =>
  mergeConfig(typeof base === "function" ? base(env) : base, {
    plugins: [scenarios],
  });
