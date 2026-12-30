import { corsHeaders } from "../_shared/cors.ts";
import { logError } from "../_shared/logging.ts";
import { type JwtClaims, parseJwt } from "../_shared/supabase.ts";

function denied(error: string, status: 401 | 403): Response {
  return new Response(JSON.stringify({ error }), {
    status,
    headers: { ...corsHeaders, "Content-Type": "application/json" },
  });
}

/** The caller's claims, or the refusal to send back. */
export async function authorizeServiceRole(
  req: Request,
): Promise<JwtClaims | Response> {
  // Header only: a browser's session cookie must never reach a secret.
  const authHeader = req.headers.get("authorization");
  if (!authHeader || !authHeader.startsWith("Bearer ")) {
    return denied("Authorization header required", 401);
  }

  let claims: JwtClaims;
  try {
    claims = await parseJwt(authHeader.slice("Bearer ".length));
  } catch (err) {
    logError("vault-reader", err);
    return denied("Invalid or expired token", 401);
  }

  if (claims.role !== "service_role") {
    return denied("Access denied: Service role required", 403);
  }
  return claims;
}
