import { getSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';

const TIMEOUT_MS = 15_000;

/** `code` is the service's `error` field, which callers can put in their own words. */
export class RequestError extends Error {
	constructor(
		message: string,
		readonly status: number,
		readonly code?: string,
	) {
		super(message);
	}
}

export async function sessionToken(): Promise<string | null> {
	const res = await Promise.race([
		getSupa().getSession(),
		new Promise<null>((r) => setTimeout(() => r(null), TIMEOUT_MS)),
	]).catch(() => null);
	return (res?.session?.access_token as string | undefined) ?? null;
}

export async function get<T>(path: string, token: string): Promise<T> {
	const res = await fetch(`${DASH_PROXY_BASE}${path}`, {
		headers: { Authorization: `Bearer ${token}` },
		signal: AbortSignal.timeout(TIMEOUT_MS),
	});
	if (!res.ok) throw new RequestError(`HTTP ${res.status}`, res.status);
	return (await res.json()) as T;
}

/** A refusal throws the service's own message, which is the one worth showing. */
export async function post<T>(path: string, token: string, body: unknown): Promise<T> {
	const res = await fetch(`${DASH_PROXY_BASE}${path}`, {
		method: 'POST',
		headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(TIMEOUT_MS),
	});
	const text = await res.text().catch(() => '');
	let json: unknown;
	try {
		json = text ? JSON.parse(text) : undefined;
	} catch {
		json = undefined;
	}
	if (!res.ok) {
		const j = (json ?? {}) as { message?: string; error?: string; detail?: string };
		throw new RequestError(j.message || j.error || j.detail || text || `HTTP ${res.status}`, res.status, j.error);
	}
	return json as T;
}
