// `deno test --allow-env functions/_shared/jwt-log.test.ts`

import { logVerifiedJwt } from "./jwt-log.ts";
import {
  exportJWK,
  generateKeyPair,
  SignJWT,
} from "https://deno.land/x/jose@v4.14.4/index.ts";

function assertEquals(actual: unknown, expected: unknown, label: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) throw new Error(`${label}: expected ${e}, got ${a}`);
}

async function capture(fn: () => unknown): Promise<string[]> {
  const original = console.log;
  const lines: string[] = [];
  console.log = (...args: unknown[]) => void lines.push(String(args[0]));
  try {
    await fn();
  } finally {
    console.log = original;
  }
  return lines;
}

const PRIVATE = {
  sub: "subject-uuid",
  email: "someone@example.com",
  user_metadata: { name: "Someone" },
};

Deno.test("only alg, role, kid and the service are recorded", async () => {
  const header = { alg: "ES256", kid: "key-1", typ: "JWT" };
  const payload = { role: "authenticated", ...PRIVATE };
  const lines = await capture(() =>
    logVerifiedJwt("shape", header, payload, "meme")
  );
  assertEquals(
    lines.map((l) => JSON.parse(l)),
    [{
      level: "info",
      context: "shape",
      alg: "ES256",
      role: "authenticated",
      kid: "key-1",
      service: "meme",
    }],
    "record",
  );
});

Deno.test("a non-string field is null and a long one is cut", async () => {
  const lines = await capture(() =>
    logVerifiedJwt("odd", { alg: "HS256", kid: "k".repeat(500) }, {
      role: { nested: "value" },
    })
  );
  const record = JSON.parse(lines[0]);
  assertEquals(record.role, null, "role");
  assertEquals(record.kid, "k".repeat(64), "kid");
});

Deno.test("a repeated use is logged once per interval", async () => {
  const use = (now: number) =>
    logVerifiedJwt("repeat", { alg: "HS256" }, { role: "anon" }, "mc", now);
  const first = await capture(() => {
    use(0);
    use(1);
    use(599_999);
  });
  assertEquals(first.length, 1, "inside the interval");
  assertEquals((await capture(() => use(600_000))).length, 1, "after it");
});

Deno.test("each alg, role, kid, service and context is its own use", async () => {
  const lines = await capture(() => {
    logVerifiedJwt("a", { alg: "HS256" }, { role: "anon" }, "mc");
    logVerifiedJwt("a", { alg: "ES256" }, { role: "anon" }, "mc");
    logVerifiedJwt("a", { alg: "ES256", kid: "1" }, { role: "anon" }, "mc");
    logVerifiedJwt("a", { alg: "HS256" }, { role: "service_role" }, "mc");
    logVerifiedJwt("a", { alg: "HS256" }, { role: "anon" }, "ows");
    logVerifiedJwt("b", { alg: "HS256" }, { role: "anon" }, "mc");
  });
  assertEquals(lines.length, 6, "distinct uses");
});

Deno.test("parseJwt records a token that verifies, not one that fails", async () => {
  const secret = "test-secret-with-at-least-thirty-two-characters";
  const { privateKey, publicKey } = await generateKeyPair("ES256");
  const jwk = { ...(await exportJWK(publicKey)), kid: "es-1", alg: "ES256" };
  // supabase.ts reads its config at load.
  Deno.env.set("JWT_SECRET", secret);
  Deno.env.set("SUPABASE_URL", "http://sb.test");
  const { parseJwt } = await import("./supabase.ts");
  Deno.env.delete("JWT_SECRET");
  Deno.env.delete("SUPABASE_URL");

  const token = (alg: string, role: string, kid?: string) =>
    new SignJWT({ ...PRIVATE, role })
      .setProtectedHeader({ alg, kid })
      .setExpirationTime("5m");
  const key = (text: string) => new TextEncoder().encode(text);
  const legacy = await token("HS256", "service_role").sign(key(secret));
  const modern = await token("ES256", "authenticated", "es-1").sign(privateKey);
  const forged = await token("HS256", "forged").sign(key("x".repeat(40)));

  const realFetch = globalThis.fetch;
  globalThis.fetch = () => Promise.resolve(Response.json({ keys: [jwk] }));
  try {
    const lines = await capture(async () => {
      await parseJwt(legacy);
      await parseJwt(modern);
      await parseJwt(forged).catch(() => {});
    });
    const base = { level: "info", context: "supabase.jwt" };
    assertEquals(lines.map((l) => JSON.parse(l)), [
      { ...base, alg: "HS256", role: "service_role", kid: null },
      { ...base, alg: "ES256", role: "authenticated", kid: "es-1" },
    ], "records");
  } finally {
    globalThis.fetch = realFetch;
  }
});
