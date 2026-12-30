export const demoBuild = import.meta.env.VITE_LEXE_BOT_CLIENT === "demo";

export type DemoAction = "pause" | "resume" | "next";

export type DemoPlayback = {
  chats: string[];
  index: number;
  phase: "empty" | "loading" | "playing" | "paused" | "ended" | "failed";
};

export function demoStoryPath(index: number): string {
  return `/?story=${index}`;
}

export function demoStartIndex(search: string): number | undefined {
  const values = new URLSearchParams(search).getAll("story");
  if (values.length !== 1) return;
  const value = values[0];
  const index = Number(value);
  // WASM story indices are 32-bit. Keep larger inputs from wrapping.
  if (!Number.isInteger(index) || index < 0 || index > 0xffff_ffff) return;
  return String(index) === value ? index : undefined;
}
