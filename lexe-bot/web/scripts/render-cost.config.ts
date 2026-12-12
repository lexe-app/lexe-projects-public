// The web client's release build, but with the fake starting in the scenario
// that `?fake=<name>` names, as under Vite's dev server: for
// `scripts/render-cost.mjs`, which measures what drawing a reply costs.

import { type ConfigEnv, mergeConfig, type Plugin } from "vite";
import base from "../vite.config";

const GATE = 'if (!env.DEV) return "signed_out";';

const scenarios: Plugin = {
  name: "render-cost-scenarios",
  enforce: "pre",
  transform(code, id) {
    if (!id.endsWith("/src/lib/client.ts")) return;
    if (!code.includes(GATE)) throw new Error("client.ts has no DEV gate");
    return code.replace(GATE, "");
  },
};

export default (env: ConfigEnv) =>
  mergeConfig(typeof base === "function" ? base(env) : base, {
    plugins: [scenarios],
  });
