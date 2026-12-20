/**
 * Typed client for the control plane's API under `/api/v1`. The types
 * mirror `lexe_cloud_core::api`; timestamps are unix seconds and ids hex.
 */

import { checkBuild } from "./build.svelte";
import type { DiskExpiry } from "./credits/api";
import { type SignedRequest, signRequest, type UserKey } from "./keys";

// --- Types --- //

/** Unix seconds. */
export type Timestamp = number;

/**
 * `DEPLOY_ENVIRONMENT`: `dev` fakes the fleet and the money, `staging` runs
 * the real fleet on fake money, and `prod` is real.
 */
export type DeployEnv = "dev" | "staging" | "prod";

/** The deployment serving the site. */
export interface Site {
  deploy_env: DeployEnv;
  /** Whether anyone may sign up, rather than only the keys it admits. */
  signup_open: boolean;
  /**
   * The git tree id of the source it was built from: a commit with that
   * tree builds this site. Absent if built from no commit.
   */
  source_tree?: string;
  /** Whether it takes an email address, which it mails a code to verify. */
  takes_email: boolean;
}

export interface AuthResponse {
  token: string;
  expires_at: Timestamp;
}

/** An account that provides desktops for its users and pays for them. */
export interface Sponsor {
  user_pk: string;
  /** As in `Provided by <name>`. */
  name: string;
}

/** A code mailed to the account's unverified email. */
export interface EmailCode {
  /**
   * The server kept the mail for `GET /fake/mail` and sent none: in dev and
   * on staging, or to an address reserved for testing.
   */
  mail_kept: boolean;
  /** The mail provider refused the mail: it no longer sends to the address. */
  refused: boolean;
}

export interface Account {
  user_pk: string;
  /** For receipts, once verified. */
  email: string | null;
  /** Whether a code mailed to `email` was entered. */
  email_verified: boolean;
  /**
   * While `email` is unverified, the code last mailed to it, for the 10
   * minutes it works. A restart of the server forgets it.
   */
  email_code?: EmailCode;
  admin: boolean;
  created_at: Timestamp;
  /** Who provides the account's desktop, if a sponsor does. */
  sponsored_by: Sponsor | null;
}

export type Tier = "shared" | "dedicated";

/** What a host takes: desktops of a tier, or homes awake without their
 * desktops. */
export type HostTier = Tier | "service_only";

export type DesktopState =
  | "coming_soon"
  | "asleep"
  | "waking"
  | "awake"
  | "sleeping";

export interface Desktop {
  instance_id: string;
  data_disk_id: string;
  tier: Tier;
  state: DesktopState;
  /** Where it runs, while it wakes, is awake or goes to sleep. */
  placement: {
    host_id: string;
    tenant_id: string;
    /** hostd's attested endpoint, once the host has an address. */
    hostd_url: string | null;
    /** The host passed attestation, so it may be provisioned, even waking. */
    host_ready: boolean;
  } | null;
  /**
   * Why its last wake got no host, while it is asleep after such a wake,
   * until its next begins. A newer server may send another reason.
   */
  wake_failure?: "no_capacity" | "host_failed";
  /**
   * When the fleet puts it to sleep, whatever keeps it awake, so that it
   * wakes on a newer release: while it is awake on an older one, if the
   * fleet sets a deadline for that.
   */
  sleeps_at?: Timestamp;
  /**
   * How long it stays awake without its user's input, in seconds, before the
   * fleet puts it to sleep: its sponsor's idle timeout, or else the fleet's.
   * Absent where it never sleeps idle.
   */
  idle_timeout_secs?: number;
  created_at: Timestamp;
  /** Who provides it, if a sponsor does. */
  sponsored_by: Sponsor | null;
  /** Its user last turned unattended wakes on here: a hint, never a reason
   * for a browser to deposit unasked. */
  unattended: boolean;
}

/** `lexe_cloud_core::measure::Measurements`: tagged by platform. */
export type Measurements = { platform: string } & Record<string, string>;

/** `lexe_cloud_core::hostd_api::ContainerState`: what hostd reports. */
export type HostdTenantState =
  | { state: "waiting_for_disk" | "starting" | "running" }
  | { state: "failed"; message: string };

export interface FleetTenant {
  tenant_id: string;
  instance_id: string;
  user_pk: string;
  state: "waking" | "awake" | "sleeping" | "asleep";
  /** Once its client has provisioned it. */
  provisioned: HostdTenantState | null;
  /** While its host reports it, as it runs. */
  load: {
    /** Of its host's CPU. */
    cpu_percent: number;
    mem_used_mib: number;
  } | null;
  /** Everything its desktop has sent, in bytes; dev's fleet counts none. */
  sent_bytes: number | null;
}

/** A home awake without its desktop. */
export interface FleetServiceOnly {
  id: string;
  instance_id: string;
  user_pk: string;
  state: FleetTenant["state"];
  /** Once its client has provisioned it. */
  provisioned: HostdTenantState | null;
}

export interface FleetHost {
  host_id: string;
  tier: HostTier;
  state: "booting" | "ready" | "draining" | "deleting";
  release: string;
  /** What the release predicts, if the control plane knows it. */
  measurements: Measurements | null;
  /** The control plane's latest check of the host's attestation. */
  attestation: { checked_at: Timestamp; error: string | null } | null;
  capacity: number;
  tenants: FleetTenant[];
  /** Its homes awake without their desktops, on the service-only tier. */
  service_only: FleetServiceOnly[];
  load: {
    cpu_percent: number;
    mem_used_mib: number;
    mem_total_mib: number;
  } | null;
  booted_at: Timestamp;
  /** It runs the key service, so it takes no desktops. */
  key_host: boolean;
}

export interface FleetRelease {
  version: string;
  image_id: string;
  release_date: string;
  debug: boolean;
  status: "current" | "superseded" | "revoked" | "untrusted";
  /** How many hosts run it. */
  hosts: number;
}

export interface FleetResponse {
  hosts: FleetHost[];
  /** Newest first. */
  releases: FleetRelease[];
}

/** What a disk belongs to. */
export type DiskOwner =
  | { kind: "desktop"; user_pk: string; instance_id: string }
  | { kind: "host"; host_id: string };

/** A disk, as the cloud lists it. */
export interface CloudDisk {
  size_gb: number;
  /** The cloud's name for its type, as `StandardSSD_LRS`. */
  sku: string;
  /** The VM it is attached to, by name. */
  attached_to: string | null;
  created_at: Timestamp;
  /** The user its tag names, as tagged. */
  tagged_user: string | null;
}

export interface FleetDisk {
  /** Its name in the cloud. */
  name: string;
  /** `null` if nothing in the database accounts for it. */
  owner: DiskOwner | null;
  /** `null` if the cloud has no such disk, though its desktop has one. */
  cloud: CloudDisk | null;
}

export type StrayKind = "vm" | "network_interface";

export interface DisksResponse {
  /** By name. */
  disks: FleetDisk[];
  /** VMs and network interfaces no host accounts for. */
  strays: { kind: StrayKind; name: string }[];
}

export interface UserRow {
  user_pk: string;
  email: string | null;
  email_verified: boolean;
  /** On staging, who signed in to the staging gate to sign it up. */
  gate_email: string | null;
  admin: boolean;
  /** Its name, if the account is a sponsor. */
  sponsor_name: string | null;
  /** Who provides its desktop, if a sponsor does. */
  sponsored_by: Sponsor | null;
  /** USD cents. */
  balance_cents: number;
  desktops: number;
  /** Everything their desktops have sent, in bytes. */
  sent_bytes: number;
  created_at: Timestamp;
  /** When an admin froze the account, if they did. */
  frozen_at: Timestamp | null;
  disk_expiry?: DiskExpiry;
}

/** An invite, as an admin lists it, without its code. */
export interface InviteRow {
  /** The SHA-256 of its code, in hex, by which it is revoked. */
  id: string;
  created_at: Timestamp;
  /** The admin who made it. */
  created_by: string;
  /** When it lapses unused. */
  expires_at: Timestamp;
  note: string | null;
  /** The account its sign-up made, once used. */
  used_by: string | null;
  used_at: Timestamp | null;
  revoked_at: Timestamp | null;
}

/** A new invite, with its code, which only this answer holds. */
export interface NewInvite {
  id: string;
  /** 16 random bytes, base64url without padding. */
  code: string;
  created_at: Timestamp;
  expires_at: Timestamp;
  note: string | null;
}

export interface UsersResponse {
  counts: {
    total: number;
    last_day: number;
    last_week: number;
    with_email: number;
  };
  /** Newest first. */
  users: UserRow[];
}

// --- Errors --- //

/**
 * The error codes the client switches on, named after the backend's
 * `CloudErrorKind`s. `Rejection` and `AtCapacity` are lexe-api's, which
 * hostd's errors, relayed unchanged, share. Those from 200 are hostd's own
 * `HostdErrorKind`s.
 */
export const ErrorCode = {
  Rejection: 7,
  AtCapacity: 8,
  RateLimited: 103,
  UserExists: 104,
  AccountFrozen: 105,
  SleepingForBalance: 106,
  NotAwake: 107,
  TopupRequired: 108,
  TopupNotPending: 109,
  HostUnreachable: 110,
  UnknownRelease: 111,
  DesktopHeld: 112,
  NoKmsHost: 113,
  GateSignInRequired: 119,
  BadCode: 120,
  NoHostReady: 123,
  InviteNotValid: 127,
  WrongRootSecret: 202,
  ContainerNotFound: 203,
  Conflict: 204,
  NoFreeSlot: 205,
  ContainerFailed: 206,
  NotOwner: 209,
  NoProvisionKey: 213,
  NoSealingKey: 221,
  CacheFull: 223,
  KmsHost: 224,
  ContainerHost: 225,
} as const;

/** A non-2xx response. The message is human-readable. */
export class ApiError extends Error {
  readonly status: number;
  /** The body's `code`, if it has one. */
  readonly code: number | undefined;
  /** The body's `msg`, in the server's words, if it has one. */
  readonly msg: string | undefined;

  constructor(status: number, code: number | undefined, msg?: string) {
    super(describe(status, code, msg));
    this.status = status;
    this.code = code;
    this.msg = msg;
  }
}

function describe(
  status: number,
  code: number | undefined,
  msg: string | undefined,
): string {
  if (status === 500) return "Something went wrong on our side. Try again.";
  if (status === 429) return "Too many attempts. Wait a minute and try again.";
  switch (code) {
    case ErrorCode.AtCapacity:
      return "Too busy right now. Try again in a moment.";
    case ErrorCode.UserExists:
      return "This root secret already has an account.";
    case ErrorCode.GateSignInRequired:
      return "Only someone signed in to Lexe can do that here.";
    case ErrorCode.BadCode:
      return "That code is wrong or has expired.";
    case ErrorCode.NoHostReady:
      return "No host is ready to check right now. Try again in a minute.";
    case ErrorCode.InviteNotValid:
      return "This invite has been used, revoked or has lapsed. Ask for a new one.";
    case ErrorCode.AccountFrozen:
      return "This account is frozen. If that's a mistake, contact Lexe.";
    case ErrorCode.SleepingForBalance:
      return "Your desktop is asleep until you top up your credits.";
    case ErrorCode.NotAwake:
      return "Your desktop fell asleep. Wake it to open it again.";
    case ErrorCode.TopupRequired:
      return "Top up your credit to open your desktop for the first time.";
    case ErrorCode.HostUnreachable:
      return "Your desktop's host didn't answer. Try again in a moment.";
    case ErrorCode.UnknownRelease:
      return "Your desktop's host runs a release that isn't in the release log, so your browser won't open your desktop. Contact Lexe.";
    case ErrorCode.DesktopHeld:
      return "Whoever provides your desktop has put it on hold. Contact them to use it again.";
    case ErrorCode.WrongRootSecret:
      return "Your root secret doesn't unlock your desktop's disk: it isn't the root secret your desktop was set up with. Contact Lexe.";
    case ErrorCode.Conflict:
      return "Your desktop's host can't find your disk as it should. Put your desktop to sleep, then wake it and open it again. If that doesn't help, contact Lexe.";
    case ErrorCode.NoFreeSlot:
      return "Your desktop's host has no room for it right now. Try again in a few minutes.";
    case ErrorCode.ContainerFailed:
      return "Your desktop didn't start. Try again, and if it fails again, contact Lexe.";
    case ErrorCode.NotOwner:
      // The relay asks only for the owner, so the host doesn't know the
      // desktop, though the page gave it the root secret.
      return "Your desktop's host didn't take your root secret. Try opening your desktop again.";
    case ErrorCode.NoProvisionKey:
      return "Opening your desktop took too long, or was started again in another tab. Try again.";
    case ErrorCode.NoKmsHost:
      return "lexe.cloud's key service can't be reached right now, as while it moves to a new host. Try again in a few minutes.";
    case ErrorCode.NoSealingKey:
      return "That took too long, or was started again in another tab. Try again.";
    case ErrorCode.CacheFull:
      return "lexe.cloud's key service is full, so it takes no new desktops for now. Contact Lexe.";
    case ErrorCode.KmsHost:
      return "Your desktop was placed on lexe.cloud's key service's host, which runs no desktops. Put your desktop to sleep, wake it, and try again. If it happens again, contact Lexe.";
    case ErrorCode.ContainerHost:
      return "lexe.cloud's key service was reached on a host that runs desktops, which keeps no keys. Try again in a few minutes, and if it keeps failing, contact Lexe.";
  }
  return msg ?? `Something went wrong (${status}). Try again.`;
}

/**
 * `e`'s message. With `account`, whose request it answers, a held desktop
 * that no sponsor provides was held by a delete of the account that didn't
 * finish.
 */
export function errorMessage(e: unknown, account?: Account | null): string {
  const held = e instanceof ApiError && e.code === ErrorCode.DesktopHeld;
  if (held && account && !account.sponsored_by) {
    return "Deleting your account didn't finish. Delete your account again to finish it.";
  }
  return e instanceof Error ? e.message : String(e);
}

// --- Requests --- //

export async function request<T>(
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE",
  path: string,
  { body, token }: { body?: unknown; token?: string } = {},
): Promise<T> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (token !== undefined) headers.Authorization = `Bearer ${token}`;

  let resp: Response;
  try {
    resp = await fetch(`/api/v1${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    void checkBuild();
    throw new Error("Couldn't reach the server. Check your connection.");
  }

  if (resp.status === 204) return undefined as T;
  if (resp.ok) {
    return resp.json().catch(() => {
      throw new Error("Unexpected response from the server.");
    });
  }
  // The server may have a newer build than this tab, as after a deploy.
  void checkBuild();
  // `{ code, msg }`, as lexe-api renders errors.
  const error = await resp.json().catch(() => null);
  throw new ApiError(
    resp.status,
    typeof error?.code === "number" ? error.code : undefined,
    typeof error?.msg === "string" ? error.msg : undefined,
  );
}

/** Now, in unix seconds, as `issued_at`. */
function now(): Timestamp {
  return Math.floor(Date.now() / 1000);
}

// --- For anyone --- //

export function getSite(): Promise<Site> {
  return request("GET", "/site");
}

// --- Signed requests --- //

/**
 * The name of the site a signed request is sent to, which it names: the
 * page's own host and port, as the API is called at the page's own origin.
 */
function site(): string {
  return location.host;
}

/**
 * Creates the account for `key`, with an invite's code, which signs up a
 * key that sign-up's whitelist doesn't admit.
 */
export function signup(
  key: UserKey,
  email: string | null,
  invite: string | null,
): Promise<Account> {
  const fields: Record<string, string> = {};
  if (email) fields.email = email;
  if (invite) fields.invite = invite;
  const body: SignedRequest = signRequest(key, "signup", now(), fields, site());
  return request("POST", "/signup", { body });
}

/** The longest a token may live, `AuthRequest::MAX_LIFETIME_SECS`. */
const TOKEN_LIFETIME_SECS = 600;

/** A fresh bearer token for `key`. 404 if it has no account. */
export function auth(key: UserKey): Promise<AuthResponse> {
  const fields = { lifetime_secs: TOKEN_LIFETIME_SECS };
  const body = signRequest(key, "auth", now(), fields, site());
  return request("POST", "/auth", { body });
}

// --- With a token --- //

export function getMe(token: string): Promise<Account> {
  return request("GET", "/me", { token });
}

/**
 * Sets the account's email, unverified, and mails it a code, or with `null`
 * removes it.
 */
export function putEmail(
  token: string,
  email: string | null,
): Promise<Account> {
  const body = { email };
  return request("PUT", "/me/email", { body, token });
}

/** Mails the account's unverified email a new code. */
export function sendEmailCode(token: string): Promise<Account> {
  return request("POST", "/me/email/code", { token });
}

/** Verifies the account's email with the code mailed to it. */
export function verifyEmail(token: string, code: string): Promise<Account> {
  const body = { code };
  return request("POST", "/me/email/verify", { body, token });
}

export function getDesktop(token: string): Promise<Desktop> {
  return request("GET", "/desktop", { token });
}

/** Wakes the desktop, or keeps it awake. */
export function wakeDesktop(token: string): Promise<Desktop> {
  return request("POST", "/desktop/wake", { token });
}

export function sleepDesktop(token: string): Promise<Desktop> {
  return request("POST", "/desktop/sleep", { token });
}

/** Keeps whether the user wants unattended wakes, for their browsers. */
export function putUnattended(
  token: string,
  unattended: boolean,
): Promise<Desktop> {
  const body = { unattended };
  return request("PUT", "/desktop/unattended", { body, token });
}

export function getFleet(token: string): Promise<FleetResponse> {
  return request("GET", "/admin/fleet", { token });
}

export function getUsers(token: string): Promise<UsersResponse> {
  return request("GET", "/admin/users", { token });
}

/**
 * Every disk in the fleet's resource group or the database, with what it
 * belongs to, and whatever else is in the group that belongs to no host.
 */
export function getDisks(token: string): Promise<DisksResponse> {
  return request("GET", "/admin/disks", { token });
}

/** Every invite, newest first. */
export function getInvites(token: string): Promise<{ invites: InviteRow[] }> {
  return request("GET", "/admin/invites", { token });
}

/** `InviteRequest::MAX_NOTE_LEN`. */
export const MAX_INVITE_NOTE_LEN = 200;

/**
 * A new invite, which signs up one key that sign-up's whitelist doesn't
 * admit, for 7 days, with a note for the admin's own memory.
 */
export function createInvite(
  token: string,
  note: string | null,
): Promise<NewInvite> {
  const body = { note };
  return request("POST", "/admin/invites", { body, token });
}

/** Revokes an unused invite, so that no sign-up uses it. */
export function revokeInvite(token: string, id: string): Promise<void> {
  return request("DELETE", `/admin/invites/${id}`, { token });
}

/** `AdjustRequest::MAX_CENTS` and `MAX_NOTE_LEN`. */
export const MAX_ADJUST_CENTS = 1_000_000;
export const MAX_ADJUST_NOTE_LEN = 200;

/**
 * Credits the account `cents` by hand, or debits it if negative, with a
 * note it sees in its ledger.
 */
export function adjustCredit(
  token: string,
  userPk: string,
  cents: number,
  note: string,
): Promise<void> {
  const body = { cents, note };
  return request("POST", `/admin/accounts/${userPk}/adjust`, { body, token });
}

/**
 * Deletes a frozen account whose desktop is asleep, with its desktop and its
 * disk, and closes out its balance; its ledger and top-ups are kept.
 */
export function deleteAccount(token: string, userPk: string): Promise<void> {
  return request("DELETE", `/admin/accounts/${userPk}`, { token });
}

/**
 * Deletes the caller's own account, with its desktop and its disk, and
 * closes out its balance; its ledger and top-ups are kept. An awake desktop
 * is put to sleep first, which the request waits for: if it is still going
 * to sleep after 30 s, a 503 leaves the account held, and a second delete
 * finishes it.
 */
export function deleteMe(token: string): Promise<void> {
  return request("DELETE", "/me", { token });
}

/** `SponsorRequest::MAX_NAME_LEN`. */
export const MAX_SPONSOR_NAME_LEN = 64;

/** Makes the account a sponsor, by the name its users see, or renames it. */
export function setSponsor(
  token: string,
  userPk: string,
  name: string,
): Promise<void> {
  const body = { name };
  return request("POST", `/admin/accounts/${userPk}/sponsor`, { body, token });
}

/** Freezes the account, putting its desktop to sleep, or unfreezes it. */
export function setFrozen(
  token: string,
  userPk: string,
  frozen: boolean,
): Promise<void> {
  const action = frozen ? "freeze" : "unfreeze";
  return request("POST", `/admin/accounts/${userPk}/${action}`, { token });
}
