import { logInfo } from "./logging.ts";

const REPEAT_MS = 10 * 60 * 1000;
const MAX_SEEN = 256;
const seen = new Map<string, number>();

function label(value: unknown): string | null {
  return typeof value === "string" ? value.slice(0, 64) : null;
}

/**
 * Records which key a verified token used, at most once per interval for each
 * distinct use. Names its fields so no other claim can reach the log.
 */
export function logVerifiedJwt(
  context: string,
  header: { alg?: unknown; kid?: unknown },
  payload: Record<string, unknown>,
  service?: string,
  now = Date.now(),
): void {
  const use = {
    alg: label(header.alg),
    role: label(payload.role),
    kid: label(header.kid),
    ...(service === undefined ? {} : { service: label(service) }),
  };
  const key = JSON.stringify([context, use]);
  const last = seen.get(key);
  if (last !== undefined && now - last < REPEAT_MS) return;
  // The service is a request path, so callers could grow this without end.
  if (seen.size >= MAX_SEEN) seen.clear();
  seen.set(key, now);
  logInfo(context, use);
}
