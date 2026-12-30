import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import type { CubeQuery, CubeRow } from './cubeView';

// The proxy swaps the session for its own Cube token and only lets `load`
// through, so the browser never holds a Cube credential.
const LOAD = `${DASH_PROXY_BASE}/dashboard/cube/proxy/load`;
const TIMEOUT_MS = 20_000;
const WAIT_TRIES = 6;
const WAIT_MS = 1_000;

export class CubeHttpError extends Error {
	constructor(
		readonly status: number,
		message = `HTTP ${status}`,
	) {
		super(message);
		this.name = 'CubeHttpError';
	}
}

const sleep = (ms: number, signal?: AbortSignal) =>
	new Promise<void>((resolve, reject) => {
		const id = setTimeout(resolve, ms);
		signal?.addEventListener(
			'abort',
			() => {
				clearTimeout(id);
				reject(signal.reason);
			},
			{ once: true },
		);
	});

export interface LoadOpts {
	signal?: AbortSignal;
	fetch?: typeof fetch;
	waitMs?: number;
}

// Cube answers a query it has not finished with 200 and "Continue wait"
// rather than holding the request open; reading that as an empty result is
// how the old page showed no data on a cold cache.
export async function cubeLoad(token: string, query: CubeQuery, opts: LoadOpts = {}): Promise<CubeRow[]> {
	const go = opts.fetch ?? fetch;
	for (let attempt = 0; ; attempt++) {
		const res = await go(LOAD, {
			method: 'POST',
			headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
			body: JSON.stringify({ query }),
			signal: opts.signal
				? AbortSignal.any([opts.signal, AbortSignal.timeout(TIMEOUT_MS)])
				: AbortSignal.timeout(TIMEOUT_MS),
		});
		const body = (await res.json().catch(() => null)) as { data?: unknown; error?: unknown } | null;
		if (!res.ok) {
			const msg = typeof body?.error === 'string' ? body.error : undefined;
			throw new CubeHttpError(res.status, res.status === 503 ? 'Cube proxy not configured' : msg);
		}
		if (body?.error === 'Continue wait') {
			if (attempt + 1 >= WAIT_TRIES) throw new Error('Cube is still working on this; try again shortly');
			await sleep(opts.waitMs ?? WAIT_MS, opts.signal);
			continue;
		}
		if (typeof body?.error === 'string') throw new Error(body.error);
		return Array.isArray(body?.data) ? (body.data as CubeRow[]) : [];
	}
}
