/**
 * In-memory sliding-window rate limiter.
 *
 * Per-worker only — state does not persist across worker restarts or span
 * multiple worker instances. This mirrors the existing in-memory ownership
 * cache in guild-vault and is sufficient to blunt single-worker abuse; a
 * durable limiter (Valkey) is a future upgrade.
 */

import { jsonResponse } from "./supabase.ts";

interface Window {
  count: number;
  resetAt: number;
}

const buckets = new Map<string, Window>();
let lastSweep = 0;

function sweep(now: number): void {
  if (now - lastSweep < 60_000) return;
  lastSweep = now;
  for (const [key, win] of buckets) {
    if (win.resetAt <= now) buckets.delete(key);
  }
}

export interface RateLimitOptions {
  /** Max requests allowed per window. */
  limit: number;
  /** Window length in milliseconds. */
  windowMs: number;
}

/**
 * Register a request against `key`. Returns a 429 Response when the caller has
 * exceeded `limit` within `windowMs`, otherwise null.
 */
export function rateLimit(
  key: string,
  { limit, windowMs }: RateLimitOptions,
): Response | null {
  const now = Date.now();
  sweep(now);

  const win = buckets.get(key);
  if (!win || win.resetAt <= now) {
    buckets.set(key, { count: 1, resetAt: now + windowMs });
    return null;
  }

  win.count++;
  if (win.count > limit) {
    const retryAfter = Math.ceil((win.resetAt - now) / 1000);
    return jsonResponse(
      { error: "Rate limit exceeded. Try again later." },
      429,
    );
  }
  return null;
}

/** <https://www.cloudflare.com/ips/>, the only peers whose cf-connecting-ip is believed. */
const CLOUDFLARE: readonly string[] = [
  "173.245.48.0/20",
  "103.21.244.0/22",
  "103.22.200.0/22",
  "103.31.4.0/22",
  "141.101.64.0/18",
  "108.162.192.0/18",
  "190.93.240.0/20",
  "188.114.96.0/20",
  "197.234.240.0/22",
  "198.41.128.0/17",
  "162.158.0.0/15",
  "104.16.0.0/13",
  "104.24.0.0/14",
  "172.64.0.0/13",
  "131.0.72.0/22",
  "2400:cb00::/32",
  "2606:4700::/32",
  "2803:f800::/32",
  "2405:b500::/32",
  "2405:8100::/32",
  "2a06:98c0::/29",
  "2c0f:f248::/32",
];

function ipBits(ip: string): { bits: bigint; width: number } | null {
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(ip)) {
    const parts = ip.split(".").map(Number);
    if (parts.some((p) => p > 255)) return null;
    return {
      bits: parts.reduce((acc, p) => (acc << 8n) | BigInt(p), 0n),
      width: 32,
    };
  }
  if (!/^[0-9a-f:]+$/i.test(ip) || (ip.match(/::/g) ?? []).length > 1) {
    return null;
  }
  const [head, tail] = ip.includes("::") ? ip.split("::") : [ip, undefined];
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  const fill = tail === undefined ? 0 : 8 - left.length - right.length;
  if (fill < 0 || (tail === undefined && left.length !== 8)) return null;
  const groups = [...left, ...Array(fill).fill("0"), ...right];
  if (groups.length !== 8 || groups.some((g) => !/^[0-9a-f]{1,4}$/i.test(g))) {
    return null;
  }
  return {
    bits: groups.reduce((acc, g) => (acc << 16n) | BigInt(parseInt(g, 16)), 0n),
    width: 128,
  };
}

export function isCloudflare(ip: string): boolean {
  const addr = ipBits(ip);
  if (!addr) return false;
  return CLOUDFLARE.some((cidr) => {
    const [net, len] = cidr.split("/");
    const range = ipBits(net);
    if (!range || range.width !== addr.width) return false;
    const shift = BigInt(addr.width - Number(len));
    return addr.bits >> shift === range.bits >> shift;
  });
}

/**
 * The caller's address. Functions sit behind kbve-gateway and then
 * supabase-gateway, each appending the peer it saw, so the second entry from
 * the right is the one kbve-gateway saw; everything left of it is written by
 * the client. cf-connecting-ip counts only when that peer is Cloudflare.
 */
export function clientIp(req: Request): string | null {
  const hops = (req.headers.get("x-forwarded-for") ?? "")
    .split(",")
    .map((h) => h.trim())
    .filter(Boolean);
  const peer = hops.length >= 2 ? hops[hops.length - 2] : hops[0];
  if (!peer || !ipBits(peer)) return null;
  if (!isCloudflare(peer)) return peer;
  const cf = req.headers.get("cf-connecting-ip")?.trim();
  return cf && ipBits(cf) ? cf : peer;
}

/**
 * Derive a stable rate-limit key from a request, preferring the authenticated
 * user id, then the client address, then a constant fallback.
 */
export function rateLimitKey(
  scope: string,
  req: Request,
  userId?: string,
): string {
  if (userId) return `${scope}:user:${userId}`;
  return `${scope}:ip:${clientIp(req) ?? "unknown"}`;
}
