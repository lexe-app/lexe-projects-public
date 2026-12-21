// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  EnclaveCheckView,
  HomeKind,
  HomeView,
  ModelView,
  PrivacyLevelView,
} from "../../wasm/lexe_bot_wasm.js";
import { enclaveReport } from "../test/verification";
import { levelIcon, turnLevel, whoCanRead } from "./level";

const now = new Date(2026, 11, 8, 12).getTime();
const ENCLAVE = "The model runs in a hardware enclave at Tinfoil.";
const CHECKS = (name: string) =>
  `${ENCLAVE} ${name} checks that enclave before sending anything.`;
const TOOLS =
  "What the agent's tools read in this chat goes to the same enclave.";

/** A home whose way to the models is `level`, as its checker reports. */
function home(
  kind: HomeKind,
  enclave: EnclaveCheckView | null,
  level: PrivacyLevelView | null = "tee",
): HomeView {
  const name = kind === "cloud" ? "Cloud" : "Work laptop";
  // The fields the level reads.
  return { name, kind, level, enclave } as HomeView;
}

describe("whoCanRead", () => {
  it("says when a TEE chat's home last checked the enclave", () => {
    const verified = { state: "verified", report: enclaveReport() } as const;
    expect(whoCanRead("tee", home("cloud", verified), now)).toEqual({
      answer: "Only you.",
      lines: [`${CHECKS("Cloud")} It last checked on Dec 8, 9:02 AM.`, TOOLS],
      verification: true,
    });
  });

  it("says the checker's state while it hasn't verified", () => {
    const sheet = (state: "checking" | "failed" | "unknown") =>
      whoCanRead("tee", home("machine", { state }), now).lines[0];
    // A computer's report, which nothing vouches for, says it by its name.
    expect(sheet("checking")).toBe(
      `${CHECKS("Work laptop")} Work laptop's checker is verifying ` +
        "Tinfoil's enclave.",
    );
    expect(sheet("failed")).toBe(
      `${CHECKS("Work laptop")} Work laptop has no report from its checker. ` +
        "Nothing goes to a model unchecked, so if the checker has failed, " +
        "the agent can't answer until the checker recovers.",
    );
    expect(sheet("unknown")).toBe(
      `${CHECKS("Work laptop")} Work laptop reported a state that this ` +
        "version of the app can't show. Update the app.",
    );
  });

  it("says a TEE chat can't go on where its home now calls directly", () => {
    const direct = home("machine", { state: "direct" }, "unchecked");
    expect(whoCanRead("tee", direct, now)).toEqual({
      answer: "Only you.",
      lines: [
        "The model ran in a hardware enclave at Tinfoil. Work laptop now " +
          "sends to its provider directly, so this chat can't go on there. " +
          "Start a new chat to go on.",
        TOOLS,
      ],
      verification: false,
    });
  });

  it("links only a cloud home's TEE chat to what was checked", () => {
    const laptop = whoCanRead("tee", home("machine", null), now);
    expect(laptop).toEqual({
      answer: "Only you.",
      // With no report, the chat's level alone says the home checks.
      lines: [CHECKS("Work laptop"), TOOLS],
      verification: false,
    });
  });

  it("says whoever runs the model reads a chat that isn't TEE", () => {
    const sends =
      "Work laptop sends this chat to the model address it was set up " +
      "with. Nothing was checked there.";
    const direct = home("machine", null, "unchecked");
    for (const level of ["unchecked", "zdr"] as const) {
      expect(whoCanRead(level, direct, now)).toEqual({
        answer: "You, and whoever runs the model.",
        lines: [sends],
        verification: false,
      });
    }
    expect(whoCanRead("zdr", home("machine", null), now).lines).toEqual([
      sends,
    ]);
  });

  it("says an unchecked chat went unchecked on a home that now checks", () => {
    const went =
      "Earlier messages in this chat went from Work laptop to the model " +
      "address it was set up with. Nothing was checked there.";
    for (const level of ["tee", null] as const) {
      const sheet = whoCanRead("unchecked", home("machine", null, level), now);
      expect(sheet.lines).toEqual([went]);
    }
    // A home the client doesn't know, in the sentence's middle.
    expect(whoCanRead("unchecked", undefined, now).lines).toEqual([
      "Earlier messages in this chat went from the chat's home to the " +
        "model address it was set up with. Nothing was checked there.",
    ]);
  });
});

describe("levelIcon", () => {
  it("closes the lock for TEE alone", () => {
    expect(levelIcon("tee")).toBe("lock");
    expect(levelIcon("zdr")).toBe("lock-open");
    expect(levelIcon("unchecked")).toBe("lock-open");
  });
});

describe("turnLevel", () => {
  const model = (level: PrivacyLevelView) => ({ level }) as ModelView;
  const tee = home("cloud", null);

  it("is the least private of the home's way and the model's", () => {
    const direct = home("machine", null, "unchecked");
    expect(turnLevel(model("tee"), tee)).toBe("tee");
    expect(turnLevel(model("zdr"), tee)).toBe("zdr");
    expect(turnLevel(model("tee"), direct)).toBe("unchecked");
    expect(turnLevel(model("zdr"), direct)).toBe("unchecked");
  });

  it("goes no more private than the chat's level", () => {
    expect(turnLevel(model("tee"), tee, "unchecked")).toBe("unchecked");
    expect(turnLevel(model("tee"), tee, "zdr")).toBe("zdr");
    expect(turnLevel(model("zdr"), tee, "tee")).toBe("zdr");
    expect(turnLevel(model("tee"), tee, "tee")).toBe("tee");
  });

  it("ranks a level it doesn't know as the least private", () => {
    const future = "sealed" as string as PrivacyLevelView;
    expect(turnLevel(model(future), tee)).toBe("unchecked");
    expect(turnLevel(model("tee"), tee, future)).toBe("unchecked");
    expect(turnLevel(model("tee"), home("cloud", null, future))).toBe(
      "unchecked",
    );
  });

  it("is unknown while the home's way is", () => {
    expect(turnLevel(model("tee"), null)).toBeNull();
    expect(turnLevel(model("tee"), home("machine", null, null))).toBeNull();
  });
});
