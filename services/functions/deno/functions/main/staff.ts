import * as jose from "https://deno.land/x/jose@v4.14.4/index.ts";
import { logError } from "../_shared/logging.ts";

export interface Verified {
  token: string;
  claims: jose.JWTPayload;
}

/** The staff bitmask PostgREST gives the caller, 0 for anyone else. */
export async function staffPermissions(
  token: string,
  supabaseUrl: string,
  anonKey: string,
): Promise<number> {
  const res = await fetch(`${supabaseUrl}/rest/v1/rpc/staff_permissions`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      apikey: anonKey,
      Authorization: `Bearer ${token}`,
    },
    body: "{}",
  });
  const permissions = res.ok ? await res.json() : 0;
  return typeof permissions === "number" ? permissions : 0;
}

/** Null lets the caller through to a staff route. */
export async function staffGate(
  verified: Verified | null,
  permissions: (token: string) => Promise<number>,
): Promise<Response | null> {
  const refuse = (msg: string) =>
    new Response(JSON.stringify({ msg }), {
      status: 403,
      headers: { "Content-Type": "application/json" },
    });

  if (!verified) return refuse("Access denied");
  const { role } = verified.claims;
  if (role === "service_role") return null;
  // The anon key verifies as a JWT too, and the database refuses anon the question.
  if (role !== "authenticated") {
    return refuse("Access denied: staff or service_role required");
  }
  try {
    if (await permissions(verified.token) > 0) return null;
  } catch (e) {
    logError("main.staffGate", e);
    return refuse("Access denied");
  }
  return refuse("Access denied: staff or service_role required");
}
