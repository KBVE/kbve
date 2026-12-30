import { serve } from "https://deno.land/std@0.168.0/http/server.ts";
import { corsHeaders } from "../_shared/cors.ts";
import { FUNCTIONS, VERSION } from "../_shared/manifest.ts";
import {
  checkStaffPermissions,
  extractToken,
  parseJwt,
} from "../_shared/supabase.ts";

// The router lets this route through unverified, so the token is checked here.
async function isStaff(req: Request): Promise<boolean> {
  if (!req.headers.has("authorization")) return false;
  try {
    const token = extractToken(req);
    const claims = await parseJwt(token);
    if (claims.role === "service_role") return true;
    return await checkStaffPermissions(token, claims) > 0;
  } catch {
    return false;
  }
}

serve(async (req) => {
  if (req.method === "OPTIONS") {
    return new Response("ok", { headers: corsHeaders });
  }

  const health = { status: "ok", timestamp: new Date().toISOString() };
  const body = await isStaff(req)
    ? { ...health, version: VERSION, functions: FUNCTIONS }
    : health;

  return new Response(JSON.stringify(body), {
    status: 200,
    headers: {
      ...corsHeaders,
      "Content-Type": "application/json",
      "Cache-Control": "no-store",
    },
  });
});
