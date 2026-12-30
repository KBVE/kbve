import * as jose from "https://deno.land/x/jose@v4.14.4/index.ts";
import { verifyJWT } from "./jwt.ts";

const SECRET = "super-secret-jwt-token-with-at-least-32-characters-long";
const secretBytes = new TextEncoder().encode(SECRET);
const claims = { role: "authenticated", sub: "someone" };

const token = (
  alg: string,
  key: jose.KeyLike | Uint8Array,
  kid?: string,
  exp: string | number = "1h",
) =>
  new jose.SignJWT(claims).setProtectedHeader({ alg, kid })
    .setIssuedAt().setExpirationTime(exp).sign(key);

const published: jose.JWK[] = [];

async function publish(alg: string) {
  const { publicKey, privateKey } = await jose.generateKeyPair(alg, {
    extractable: true,
  });
  published.push({ ...await jose.exportJWK(publicKey), kid: alg });
  return { publicKey, privateKey: privateKey as jose.KeyLike };
}

const es256 = await publish("ES256");
const es384 = await publish("ES384");
const rs256 = await publish("RS256");
const eddsa = await publish("EdDSA");
const octet = new TextEncoder().encode(
  "an octet key published by mistake here",
);
published.push({ kty: "oct", kid: "oct", k: jose.base64url.encode(octet) });

const keys = {
  secret: SECRET,
  jwks: jose.createLocalJWKSet({ keys: published }),
};

/** Runs `run` with console.error captured; a refusal must log its own cause. */
function verdict(
  name: string,
  expected: "admitted" | { logs: string[] },
  run: () => Promise<unknown>,
) {
  Deno.test(name, async () => {
    const printed = console.error;
    const lines: string[] = [];
    console.error = (line: unknown) => void lines.push(String(line));
    let admitted: boolean;
    try {
      admitted = await run() !== null;
    } finally {
      console.error = printed;
    }
    if (admitted !== (expected === "admitted")) {
      throw new Error(`admitted: ${admitted}, logged: ${lines}`);
    }
    const logged = JSON.stringify(lines.map((line) => {
      const { level, context, error } = JSON.parse(line);
      return [level, context, error.message];
    }));
    const wanted = JSON.stringify(
      (expected === "admitted" ? [] : expected.logs)
        .map((message) => ["error", "main.verifyJWT", message]),
    );
    if (logged !== wanted) {
      throw new Error(`expected log ${wanted}, got ${logged}`);
    }
  });
}

const BAD_ALG = { logs: ['"alg" (Algorithm) Header Parameter not allowed'] };
const BAD_SIGNATURE = { logs: ["signature verification failed"] };

verdict(
  "a session signed by the published ES256 key is admitted",
  "admitted",
  async () => verifyJWT(await token("ES256", es256.privateKey, "ES256"), keys),
);

verdict(
  "an HS256 key minted with the secret is admitted",
  "admitted",
  async () => verifyJWT(await token("HS256", secretBytes), keys),
);

verdict(
  "a published RS256 key is refused",
  BAD_ALG,
  async () => verifyJWT(await token("RS256", rs256.privateKey, "RS256"), keys),
);

verdict("a published RSA key used as PS256 is refused", BAD_ALG, async () => {
  const jwk = await jose.exportJWK(rs256.privateKey);
  const key = await jose.importJWK({ ...jwk, alg: "PS256" }, "PS256");
  return verifyJWT(await token("PS256", key, "RS256"), keys);
});

verdict(
  "a published ES384 key is refused",
  BAD_ALG,
  async () => verifyJWT(await token("ES384", es384.privateKey, "ES384"), keys),
);

verdict(
  "a published EdDSA key is refused",
  BAD_ALG,
  async () => verifyJWT(await token("EdDSA", eddsa.privateKey, "EdDSA"), keys),
);

verdict(
  "alg none is refused",
  BAD_ALG,
  () => verifyJWT(new jose.UnsecuredJWT(claims).encode(), keys),
);

verdict("alg none with a signature is refused", BAD_ALG, async () => {
  const [, payload, sig] = (await token("ES256", es256.privateKey, "ES256"))
    .split(".");
  const header = jose.base64url.encode('{"alg":"none","kid":"ES256"}');
  return verifyJWT(`${header}.${payload}.${sig}`, keys);
});

verdict(
  "an HS256 token signed with the public key's PEM is refused",
  BAD_SIGNATURE,
  async () => {
    const pem = await jose.exportSPKI(es256.publicKey as jose.KeyLike);
    return verifyJWT(
      await token("HS256", new TextEncoder().encode(pem), "ES256"),
      keys,
    );
  },
);

verdict(
  "an HS256 token signed with a published octet key is refused",
  BAD_SIGNATURE,
  async () => verifyJWT(await token("HS256", octet, "oct"), keys),
);

verdict("a token with no alg is refused", {
  logs: ['JWS "alg" (Algorithm) Header Parameter missing or invalid'],
}, () => {
  const part = (v: unknown) => jose.base64url.encode(JSON.stringify(v));
  return verifyJWT(`${part({ typ: "JWT" })}.${part(claims)}.AA`, keys);
});

verdict(
  "an expired session is refused",
  { logs: ['"exp" claim timestamp check failed'] },
  async () =>
    verifyJWT(await token("ES256", es256.privateKey, "ES256", 1), keys),
);

verdict(
  "an ES256 session is refused with no JWKS",
  { logs: [] },
  async () =>
    verifyJWT(await token("ES256", es256.privateKey, "ES256"), {
      secret: SECRET,
    }),
);

verdict(
  "an HS256 token is refused with no secret",
  { logs: [] },
  async () => verifyJWT(await token("HS256", secretBytes), { jwks: keys.jwks }),
);
