import * as jose from "https://deno.land/x/jose@v4.14.4/index.ts";
import { logVerifiedJwt } from "../_shared/jwt-log.ts";
import { logError } from "../_shared/logging.ts";

export interface JwtKeys {
  secret?: string;
  jwks?: jose.JWTVerifyGetKey;
}

/** The claims of a verified token: HS256 by secret, ES256 by JWKS. */
export async function verifyJWT(
  jwt: string,
  keys: JwtKeys,
  service?: string,
): Promise<jose.JWTPayload | null> {
  try {
    let verified: jose.JWTVerifyResult;
    const { alg } = jose.decodeProtectedHeader(jwt);
    if (alg === "HS256") {
      if (!keys.secret) return null;
      const key = new TextEncoder().encode(keys.secret);
      verified = await jose.jwtVerify(jwt, key, { algorithms: ["HS256"] });
    } else {
      if (!keys.jwks) return null;
      verified = await jose.jwtVerify(jwt, keys.jwks, {
        algorithms: ["ES256"],
      });
    }
    const { protectedHeader, payload } = verified;
    logVerifiedJwt("main.jwt", protectedHeader, payload, service);
    return payload;
  } catch (err) {
    logError("main.verifyJWT", err);
    return null;
  }
}
