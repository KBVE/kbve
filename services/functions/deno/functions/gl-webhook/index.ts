// GitLab issue and note webhooks into the gh.* queue, in the shape gh-webhook writes.
import { serve } from "https://deno.land/std@0.168.0/http/server.ts";
import { corsHeaders } from "../_shared/cors.ts";
import { createServiceClient, jsonResponse } from "../_shared/supabase.ts";
import { enforceBodySizeLimit } from "../_shared/validators.ts";
import { logError, logWarn } from "../_shared/logging.ts";
import { normalize, type GitlabPayload } from "./normalize.ts";

const SECRET = Deno.env.get("GL_WEBHOOK_SECRET") ?? "";
const ALLOWED = new Set(
  (Deno.env.get("GL_WEBHOOK_ALLOWED_PROJECTS") ?? "")
    .split(",")
    .map((s) => s.trim().toLowerCase())
    .filter((s) => s.includes("/")),
);
const SNOWFLAKE_RE = /^[0-9]{17,20}$/;

function timingSafeEqual(a: string, b: string): boolean {
  const ea = new TextEncoder().encode(a);
  const eb = new TextEncoder().encode(b);
  if (ea.length !== eb.length) return false;
  let diff = 0;
  for (let i = 0; i < ea.length; i++) diff |= ea[i] ^ eb[i];
  return diff === 0;
}

serve(async (req) => {
  if (req.method === "OPTIONS") {
    return new Response("ok", { headers: corsHeaders });
  }
  if (req.method !== "POST") {
    return jsonResponse({ error: "Only POST method is allowed" }, 405);
  }
  const sizeErr = enforceBodySizeLimit(req);
  if (sizeErr) return sizeErr;

  const segments = new URL(req.url).pathname.split("/").filter((s) => s);
  const guildId = segments[segments.length - 1] ?? "";
  if (!SNOWFLAKE_RE.test(guildId)) {
    return jsonResponse({ error: "use /functions/v1/gl-webhook/<discord_guild_snowflake>" }, 400);
  }
  if (!SECRET) {
    logWarn("gl-webhook.no_secret", { guild: guildId });
    return jsonResponse({ error: "webhook not configured" }, 503);
  }
  if (!timingSafeEqual(req.headers.get("x-gitlab-token") ?? "", SECRET)) {
    logWarn("gl-webhook.bad_token", { guild: guildId });
    return jsonResponse({ error: "invalid token" }, 401);
  }

  const event = req.headers.get("x-gitlab-event") ?? "";
  const deliveryId = req.headers.get("x-gitlab-event-uuid") ?? null;
  let payload: GitlabPayload;
  try {
    payload = JSON.parse(await req.text());
  } catch {
    return jsonResponse({ error: "invalid JSON" }, 400);
  }

  const n = normalize(event, payload);
  if ("skip" in n) {
    return jsonResponse({ ok: true, skipped: n.skip, guild: guildId }, 200);
  }
  const project = `${n.owner}/${n.repo}`.toLowerCase();
  if (ALLOWED.size > 0 && !ALLOWED.has(project)) {
    return jsonResponse({ ok: true, skipped: `project not allowed: ${project}` }, 200);
  }

  const sb = createServiceClient();
  const { error: upsertErr } = await sb.schema("gh").rpc("upsert_issue", n.issue);
  if (upsertErr) {
    logError("gl-webhook.upsert_issue", upsertErr.message);
    return jsonResponse({ error: "upsert failed" }, 500);
  }
  const { error: eventErr } = await sb.schema("gh").rpc("record_event", {
    p_owner: n.owner,
    p_repo: n.repo,
    p_number: n.issue.p_number,
    p_event_type: n.eventType,
    p_actor: n.actor,
    p_payload: n.payload,
    p_github_delivery_id: deliveryId,
  });
  if (eventErr) {
    logError("gl-webhook.record_event", eventErr.message);
    return jsonResponse({ error: "record failed" }, 500);
  }
  return jsonResponse(
    { ok: true, event: n.eventType, issue: `${project}#${n.issue.p_number}`, guild: guildId },
    200,
  );
});
