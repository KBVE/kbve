import * as jose from "https://deno.land/x/jose@v4.14.4/index.ts";
import { verifyJWT } from "./jwt.ts";
import { staffGate, staffPermissions } from "./staff.ts";

const SECRET = "super-secret-jwt-token-with-at-least-32-characters-long";

function assertEquals<T>(actual: T, expected: T) {
  if (actual !== expected) {
    throw new Error(`expected ${expected}, got ${actual}`);
  }
}

async function verified(claims: jose.JWTPayload) {
  const token = await new jose.SignJWT(claims)
    .setProtectedHeader({ alg: "HS256" }).setExpirationTime("1h")
    .sign(new TextEncoder().encode(SECRET));
  const read = await verifyJWT(token, { secret: SECRET });
  return read && { token, claims: read };
}

const unasked = (): Promise<number> => {
  throw new Error("permissions were asked for");
};

// The name puts both base64url-only characters in the payload.
const user = {
  role: "authenticated",
  sub: "someone",
  name: "~~~???~~~ ???>>>",
  note: "é漢",
};

Deno.test("a staff session whose payload needs base64url is admitted", async () => {
  const session = await verified(user);
  if (!session) throw new Error("the session did not verify");
  const payload = session.token.split(".")[1];
  if (!payload.includes("-") || !payload.includes("_")) {
    throw new Error(`a base64url character is missing from ${payload}`);
  }
  assertEquals(session.claims.note, "é漢");

  const asked: string[] = [];
  const refused = await staffGate(session, (token) => {
    asked.push(token);
    return Promise.resolve(1);
  });
  assertEquals(refused, null);
  assertEquals(asked.join(), session.token);
});

Deno.test("a verified service_role is admitted without asking", async () => {
  const session = await verified({ role: "service_role" });
  assertEquals(await staffGate(session, unasked), null);
});

Deno.test("a request nothing verified is refused without asking", async () => {
  assertEquals((await staffGate(null, unasked))?.status, 403);
});

Deno.test("a verified anon key is refused without asking", async () => {
  const session = await verified({ role: "anon" });
  assertEquals((await staffGate(session, unasked))?.status, 403);
});

Deno.test("an unsigned service_role token is not a verified one", async () => {
  const token = new jose.UnsecuredJWT({ role: "service_role" }).encode();
  assertEquals(await verifyJWT(token, { secret: SECRET }), null);
});

Deno.test("a verified user with no permissions is refused", async () => {
  const session = await verified({ role: "authenticated" });
  const refused = await staffGate(session, () => Promise.resolve(0));
  assertEquals(refused?.status, 403);
});

Deno.test("a failed permissions check is refused", async () => {
  const session = await verified(user);
  const printed = console.error;
  const lines: string[] = [];
  console.error = (line: unknown) => void lines.push(String(line));
  let refused: Response | null;
  try {
    refused = await staffGate(
      session,
      () => Promise.reject(new Error("PostgREST is down")),
    );
  } finally {
    console.error = printed;
  }
  assertEquals(refused?.status, 403);
  const logged = lines.map((line) => {
    const { level, context, error } = JSON.parse(line);
    return [level, context, error.message];
  });
  assertEquals(
    JSON.stringify(logged),
    '[["error","main.staffGate","PostgREST is down"]]',
  );
});

async function answered(res: Response) {
  const real = globalThis.fetch;
  const sent: Request[] = [];
  globalThis.fetch = (input, init) => {
    sent.push(new Request(input, init));
    return Promise.resolve(res);
  };
  try {
    const bits = await staffPermissions("tok", "http://sb.test", "anon-key");
    return { bits, sent: sent[0] };
  } finally {
    globalThis.fetch = real;
  }
}

Deno.test("permissions are asked for as the caller", async () => {
  const { bits, sent } = await answered(Response.json(257));
  assertEquals(bits, 257);
  assertEquals(sent.url, "http://sb.test/rest/v1/rpc/staff_permissions");
  assertEquals(sent.headers.get("authorization"), "Bearer tok");
  assertEquals(sent.headers.get("apikey"), "anon-key");
});

for (
  const [what, res] of [
    ["an error status", Response.json(257, { status: 401 })],
    ["null", Response.json(null)],
    ["a string", Response.json("257")],
  ] as const
) {
  Deno.test(`${what} from PostgREST is no permissions`, async () => {
    assertEquals((await answered(res)).bits, 0);
  });
}
