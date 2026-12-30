// `deno test --allow-env functions/vault-reader/auth.test.ts`

import {
  base64url,
  exportJWK,
  exportSPKI,
  generateKeyPair,
  type JWTPayload,
  type KeyLike,
  SignJWT,
} from "https://deno.land/x/jose@v4.14.4/index.ts";

const SECRET = "test-secret-with-at-least-thirty-two-characters";
const secretKey = new TextEncoder().encode(SECRET);
const octKey = new TextEncoder().encode(
  "another-secret-of-thirty-two-characters!",
);

const es = await generateKeyPair("ES256");
const stranger = await generateKeyPair("ES256");
const es384 = await generateKeyPair("ES384");
const rsa = await generateKeyPair("RS256");
const esJwk = await exportJWK(es.publicKey);

// Only es-1 may verify a token; the rest must be unusable even when published.
const published = {
  keys: [
    { ...esJwk, kid: "es-1", alg: "ES256" },
    { ...(await exportJWK(es384.publicKey)), kid: "es384-1", alg: "ES384" },
    { ...(await exportJWK(rsa.publicKey)), kid: "rsa-1", alg: "RS256" },
    { kty: "oct", k: base64url.encode(octKey), kid: "oct-1", alg: "HS256" },
  ],
};

let jwksUp = true;
let jwksPath = "";
globalThis.fetch = (input, init) => {
  jwksPath = new URL(new Request(input, init).url).pathname;
  return Promise.resolve(
    jwksUp ? Response.json(published) : new Response("down", { status: 503 }),
  );
};

// supabase.ts reads its config at load.
Deno.env.set("JWT_SECRET", SECRET);
Deno.env.set("SUPABASE_URL", "http://sb.test");
const { authorizeServiceRole } = await import("./auth.ts");
Deno.env.delete("JWT_SECRET");
Deno.env.delete("SUPABASE_URL");

type Header = { alg: string; kid?: string; [key: string]: unknown };
const SERVICE: JWTPayload = { role: "service_role", sub: "svc" };
const ES: Header = { alg: "ES256", kid: "es-1" };
const HS: Header = { alg: "HS256" };

function sign(
  header: Header,
  key: KeyLike | Uint8Array,
  payload: JWTPayload = SERVICE,
  exp: string | number = "5m",
): Promise<string> {
  return new SignJWT(payload).setProtectedHeader(header).setExpirationTime(exp)
    .sign(key);
}

function part(value: unknown): string {
  return base64url.encode(JSON.stringify(value));
}

function inAnHour(): number {
  return Math.floor(Date.now() / 1000) + 3600;
}

/** An HMAC-signed token whose header may claim anything. */
async function forge(header: unknown, hmacKey: Uint8Array): Promise<string> {
  const input = `${part(header)}.${part({ ...SERVICE, exp: inAnHour() })}`;
  const key = await crypto.subtle.importKey(
    "raw",
    hmacKey,
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const mac = await crypto.subtle.sign(
    "HMAC",
    key,
    new TextEncoder().encode(input),
  );
  return `${input}.${base64url.encode(new Uint8Array(mac))}`;
}

async function authorize(headers: HeadersInit) {
  const original = console.error;
  console.error = () => {};
  try {
    return await authorizeServiceRole(
      new Request("http://edge/vault-reader", { method: "POST", headers }),
    );
  } finally {
    console.error = original;
  }
}

async function assertAllowed(token: string): Promise<void> {
  const result = await authorize({ authorization: `Bearer ${token}` });
  if (result instanceof Response) {
    throw new Error(`refused: ${result.status} ${await result.text()}`);
  }
  if (result.role !== "service_role" || result.sub !== "svc") {
    throw new Error(`claims: ${JSON.stringify(result)}`);
  }
}

const INVALID = "Invalid or expired token";
const NOT_SERVICE = "Access denied: Service role required";
const NO_HEADER = "Authorization header required";

async function assertRefused(
  headers: HeadersInit,
  status: number,
  error: string,
): Promise<void> {
  const result = await authorize(headers);
  if (!(result instanceof Response)) throw new Error("token was accepted");
  const body = await result.json();
  if (result.status !== status || body.error !== error) {
    throw new Error(`got ${result.status} ${JSON.stringify(body)}`);
  }
}

function assertInvalid(token: string): Promise<void> {
  return assertRefused({ authorization: `Bearer ${token}` }, 401, INVALID);
}

function test(name: string, fn: () => Promise<void>): void {
  Deno.test(`vault-reader: ${name}`, fn);
}

// First, while no key is cached yet.
test("an unreachable JWKS refuses ES256 and leaves HS256 working", async () => {
  jwksUp = false;
  try {
    await assertInvalid(await sign(ES, es.privateKey));
    await assertAllowed(await sign(HS, secretKey));
  } finally {
    jwksUp = true;
  }
});

test("an ES256 service_role token is accepted through the JWKS", async () => {
  await assertAllowed(await sign(ES, es.privateKey));
  if (jwksPath !== "/auth/v1/.well-known/jwks.json") {
    throw new Error(`JWKS read from ${jwksPath}`);
  }
});

test("an HS256 service_role token is still accepted", async () => {
  await assertAllowed(await sign(HS, secretKey));
});

for (
  const [label, header, key] of [
    ["ES256", ES, es.privateKey],
    ["HS256", HS, secretKey],
  ] as const
) {
  for (
    const role of [
      "authenticated",
      "anon",
      "SERVICE_ROLE",
      "service_role ",
      ["service_role"],
      undefined,
    ]
  ) {
    test(`${label} with role ${JSON.stringify(role)} is refused`, async () => {
      const token = await sign(header, key, { sub: "svc", role });
      await assertRefused(
        { authorization: `Bearer ${token}` },
        403,
        NOT_SERVICE,
      );
    });
  }

  test(`${label} with the role only in metadata is refused`, async () => {
    const token = await sign(header, key, {
      sub: "svc",
      role: "authenticated",
      user_role: "service_role",
      app_metadata: { role: "service_role" },
    });
    await assertRefused({ authorization: `Bearer ${token}` }, 403, NOT_SERVICE);
  });

  test(`an expired ${label} token is refused`, async () => {
    const past = Math.floor(Date.now() / 1000) - 60;
    await assertInvalid(await sign(header, key, SERVICE, past));
  });

  test(`${label} with a swapped payload is refused`, async () => {
    const token = await sign(header, key, { role: "anon" });
    const [head, , signature] = token.split(".");
    const payload = part({ ...SERVICE, exp: inAnHour() });
    await assertInvalid(`${head}.${payload}.${signature}`);
  });
}

for (const alg of ["none", "None", "NONE", "nOnE", ""]) {
  test(`alg "${alg}" is refused, signed or not`, async () => {
    const header = { alg, kid: "es-1" };
    const payload = part({ ...SERVICE, exp: inAnHour() });
    await assertInvalid(`${part(header)}.${payload}.`);
    await assertInvalid(`${part(header)}.${payload}`);
    await assertInvalid(await forge(header, secretKey));
  });
}

test("a header without an alg is refused", async () => {
  await assertInvalid(await forge({ typ: "JWT" }, secretKey));
});

test("HS256 keyed with the published ES256 key is refused", async () => {
  const encoder = new TextEncoder();
  const raw = new Uint8Array(
    await crypto.subtle.exportKey("raw", es.publicKey as CryptoKey),
  );
  const pem = await exportSPKI(es.publicKey);
  for (
    const key of [
      encoder.encode(pem),
      encoder.encode(pem.trim()),
      encoder.encode(JSON.stringify(esJwk)),
      encoder.encode(JSON.stringify(published.keys[0])),
      encoder.encode(esJwk.x),
      raw,
    ]
  ) {
    await assertInvalid(await forge({ alg: "HS256", kid: "es-1" }, key));
  }
});

test("ES256 in the header over an HMAC signature is refused", async () => {
  await assertInvalid(await forge(ES, secretKey));
});

test("HS256 in the header over an ES256 signature is refused", async () => {
  const [, payload, signature] = (await sign(ES, es.privateKey)).split(".");
  const header = part({ alg: "HS256", kid: "es-1" });
  await assertInvalid(`${header}.${payload}.${signature}`);
});

test("an HMAC key in the JWKS is not a signing key", async () => {
  for (const alg of ["HS256", "HS384", "HS512"]) {
    await assertInvalid(await sign({ alg, kid: "oct-1" }, octKey));
  }
});

test("HS384 and HS512 with the right secret are refused", async () => {
  for (const alg of ["HS384", "HS512"]) {
    await assertInvalid(await sign({ alg }, secretKey));
  }
});

test("HS256 with the wrong secret is refused", async () => {
  await assertInvalid(await sign(HS, octKey));
});

test("other algorithms are refused even with a published key", async () => {
  await assertInvalid(
    await sign({ alg: "ES384", kid: "es384-1" }, es384.privateKey),
  );
  await assertInvalid(
    await sign({ alg: "RS256", kid: "rsa-1" }, rsa.privateKey),
  );
});

test("ES256 from an unpublished key is refused", async () => {
  await assertInvalid(await sign(ES, stranger.privateKey));
  await assertInvalid(
    await sign({ alg: "ES256", kid: "unknown" }, stranger.privateKey),
  );
  await assertInvalid(await sign({ alg: "ES256" }, stranger.privateKey));
});

test("a key the token brings along is ignored", async () => {
  const jwk = await exportJWK(stranger.publicKey);
  await assertInvalid(
    await sign(
      { ...ES, jwk, jku: "https://attacker.example/jwks.json" },
      stranger.privateKey,
    ),
  );
});

test("a malformed token is refused", async () => {
  for (const token of ["x", "a.b.c", "..", "null.null.null"]) {
    await assertInvalid(token);
  }
});

test("only a bearer header carries a token", async () => {
  const token = await sign(ES, es.privateKey);
  for (
    const headers of [
      {},
      { cookie: `sb-access-token=${token}` },
      { apikey: token },
      { authorization: token },
      { authorization: `Basic ${token}` },
      { authorization: "Bearer" },
    ] as Record<string, string>[]
  ) {
    await assertRefused(headers, 401, NO_HEADER);
  }
});
