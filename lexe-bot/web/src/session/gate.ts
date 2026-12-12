/**
 * The invite for the person at this page from the deployment's gate, if it
 * has one. A deployment behind a gate gives each person who passed it a
 * standing invite, so they need none of their own to sign up here. The
 * desktop and mobile apps can't pass the gate, so they still ask for one.
 */

/**
 * The person's standing invite, from `POST /gate/invite`. Null for any
 * answer but a 200 with one, as with no gate here or a revoked invite.
 */
export async function gateInvite(): Promise<string | null> {
  try {
    const response = await fetch("/gate/invite", { method: "POST" });
    if (response.status !== 200) return null;
    const { code } = await response.json();
    return typeof code === "string" && code ? code : null;
  } catch {
    return null;
  }
}
