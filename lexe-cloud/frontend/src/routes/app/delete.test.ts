import { expect, test } from "vitest";
import { deleteWarning } from "./delete";

const DELETES =
  "This deletes your account and your desktop, with its disk and everything on it.";
const KEPT = "We keep your payment history. It can't be undone.";

test("says an awake desktop stops, before the credit it loses", () => {
  const awake = "Your desktop is awake, and deleting your account stops it.";
  expect(deleteWarning(true, 495)).toBe(
    `${DELETES} ${awake} Your credit of $4.95 is lost. ${KEPT}`,
  );
  expect(deleteWarning(true, 0)).toBe(`${DELETES} ${awake} ${KEPT}`);
});

test("says nothing of an asleep desktop", () => {
  expect(deleteWarning(false, 495)).toBe(
    `${DELETES} Your credit of $4.95 is lost. ${KEPT}`,
  );
  expect(deleteWarning(false, 0)).toBe(`${DELETES} ${KEPT}`);
});
