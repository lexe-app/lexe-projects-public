import { expect, test } from "vitest";
import { type Account, ApiError, ErrorCode, errorMessage } from "./api";

test("says what the codes the client knows mean", () => {
  const exists = new ApiError(409, ErrorCode.UserExists, "Ignored");
  expect(exists.message).toBe("This root secret already has an account.");
  // hostd's, relayed unchanged.
  const busy = new ApiError(503, ErrorCode.AtCapacity, "Busy; retry later");
  expect(busy.message).toBe("Too busy right now. Try again in a moment.");
});

test("names the key service when it can't be reached", () => {
  const message = new ApiError(503, ErrorCode.NoKmsHost, "Ignored").message;
  expect(message).toContain("lexe.cloud's key service can't be reached");
  expect(message).not.toContain("desktop's host");
});

test("shows the message of other codes", () => {
  const rejection = new ApiError(400, 7, "Invalid email");
  expect(rejection.message).toBe("Invalid email");
  expect(new ApiError(502, undefined).message).toBe(
    "Something went wrong (502). Try again.",
  );
});

test("explains the host's errors in plain words", () => {
  const hosts = [
    ErrorCode.HostUnreachable,
    ErrorCode.NotAwake,
    ErrorCode.WrongRootSecret,
    ErrorCode.Conflict,
    ErrorCode.NoFreeSlot,
    ErrorCode.ContainerFailed,
    ErrorCode.NotOwner,
    ErrorCode.NoProvisionKey,
  ];
  for (const code of hosts) {
    const { message } = new ApiError(403, code, "Tenant 01 is not provisioned");
    expect(message).toMatch(/^Your |^Opening /);
    expect(message).not.toMatch(/tenant|provision|attest/i);
  }
  expect(new ApiError(403, ErrorCode.WrongRootSecret).message).toBe(
    "Your root secret doesn't unlock your desktop's disk: it isn't the root secret your desktop was set up with. Contact Lexe.",
  );
});

test("says whose hold keeps a desktop asleep", () => {
  const held = new ApiError(409, ErrorCode.DesktopHeld, "Ignored");
  const account: Account = {
    user_pk: "00",
    email: null,
    email_verified: false,
    admin: false,
    created_at: 0,
    sponsored_by: null,
  };
  // With no sponsor, only a delete of the account that didn't finish.
  expect(errorMessage(held, account)).toBe(
    "Deleting your account didn't finish. Delete your account again to finish it.",
  );
  const sponsored = { ...account, sponsored_by: { user_pk: "01", name: "x" } };
  expect(errorMessage(held, sponsored)).toBe(held.message);
  expect(held.message).toContain("Whoever provides your desktop");
});
