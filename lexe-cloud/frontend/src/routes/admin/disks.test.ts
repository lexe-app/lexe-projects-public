import { expect, test } from "vitest";
import type { CloudDisk, FleetDisk, UserRow } from "../../lib/api";
import {
  belongsTo,
  disksSummary,
  diskType,
  shortName,
  sortDisks,
} from "./disks";

const ALICE =
  "df27f7b5667ca2ef3278a928c03807bb5e2827d3aa509d0a596e4378b65933a4";
const BOB = "7b3e843cd481ce58fa75aeea6274c7ed7716cf836c24348a7e865488fd506d1e";
const HOST = "94fc847c17c5fdb6b949c3c0aab2d9fe";

const cloud: CloudDisk = {
  size_gb: 32,
  sku: "StandardSSD_LRS",
  attached_to: null,
  created_at: 1_700_000_000,
  tagged_user: null,
};
const owned = (name: string): FleetDisk => ({
  name,
  owner: { kind: "desktop", user_pk: ALICE, instance_id: "01".repeat(16) },
  cloud,
});
const ownerless = (name: string): FleetDisk => ({
  name,
  owner: null,
  cloud: { ...cloud, tagged_user: BOB },
});
const missing = (name: string): FleetDisk => ({ ...owned(name), cloud: null });

const alice: UserRow = {
  user_pk: ALICE,
  email: "alice@example.com",
  email_verified: false,
  gate_email: null,
  admin: false,
  sponsor_name: null,
  sponsored_by: null,
  balance_cents: 0,
  desktops: 1,
  sent_bytes: 0,
  created_at: 1_700_000_000,
  frozen_at: null,
};

test("orders the disks amiss first, each as given", () => {
  const disks = [owned("a"), ownerless("b"), owned("c"), missing("d")];
  const names = sortDisks(disks).map((disk) => disk.name);
  expect(names).toEqual(["b", "d", "a", "c"]);
});

test("sums up the disks, or warns of those amiss", () => {
  const host: FleetDisk = {
    name: `lexe-cloud-${HOST}-os`,
    owner: { kind: "host", host_id: HOST },
    cloud: { ...cloud, size_gb: 64, sku: "Premium_LRS" },
  };
  expect(disksSummary([owned("a"), host])).toEqual({
    total: "2 disks, 96 GB.",
    status: "Every one belongs to an account or a host.",
    warning: false,
  });
  expect(disksSummary([owned("a"), ownerless("b"), missing("c")])).toEqual({
    total: "2 disks, 64 GB.",
    status: "1 belongs to no account or host, and 1 desktop's disk is missing.",
    warning: true,
  });
  expect(disksSummary([ownerless("a"), ownerless("b")]).status).toBe(
    "2 belong to no account or host.",
  );
  expect(disksSummary([missing("a"), missing("b")])).toEqual({
    total: "No disks.",
    status: "2 desktops' disks are missing.",
    warning: true,
  });
  expect(disksSummary([])).toEqual({
    total: "No disks.",
    status: "",
    warning: false,
  });
});

test("names what a disk belongs to", () => {
  const users = [alice];
  expect(belongsTo(owned("a"), users)).toEqual({
    text: "alice@example.com",
    warning: false,
  });
  // As the users table shows an account without an email.
  expect(belongsTo(owned("a"), [{ ...alice, email: null }]).text).toBe(
    "df27f7b5…",
  );
  const host: FleetDisk = {
    ...owned("a"),
    owner: { kind: "host", host_id: HOST },
  };
  expect(belongsTo(host, users).text).toBe("Host 94fc847c…");
  expect(belongsTo(ownerless("a"), users)).toEqual({
    text: "No account, tagged 7b3e843c…",
    warning: true,
  });
  const untagged = { ...ownerless("a"), cloud };
  expect(belongsTo(untagged, users).text).toBe("No account");
});

test("names disk types in words, or as the cloud does", () => {
  expect(diskType("StandardSSD_LRS")).toBe("Standard SSD");
  expect(diskType("Premium_LRS")).toBe("Premium SSD");
  expect(diskType("UltraSSD_LRS")).toBe("UltraSSD_LRS");
});

test("shortens the ids in names", () => {
  expect(shortName(`lexe-cloud-disk-${HOST}`)).toBe(
    "lexe-cloud-disk-94fc847c…",
  );
  expect(shortName(`lexe-cloud-${HOST}-os`)).toBe("lexe-cloud-94fc847c…-os");
  expect(shortName("lexe-cloud-check-1700000000")).toBe(
    "lexe-cloud-check-1700000000",
  );
});
