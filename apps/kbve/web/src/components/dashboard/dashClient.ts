import { METRICS_ORIGIN, type DashGet } from '@kbve/dash';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { sessionToken } from './sessionFetch';

const TIMEOUT_MS = 15_000;

export const METRICS_BASE: string = import.meta.env.PUBLIC_METRICS_BASE ?? METRICS_ORIGIN;

const clientOf =
	(base: string) =>
	(token: string): DashGet =>
	(path, init) => {
		const timeout = AbortSignal.timeout(TIMEOUT_MS);
		return fetch(`${base}${path}`, {
			...init,
			headers: { ...init?.headers, Authorization: `Bearer ${token}` },
			signal: init?.signal ? AbortSignal.any([init.signal, timeout]) : timeout,
		});
	};

/** kbve.com's dashboard proxy as the holder of `token`. */
export const dashGetAs = clientOf(DASH_PROXY_BASE);

/** The metrics service as the holder of `token`; kbve.com is one of its allowed origins. */
export const metricsGetAs = clientOf(METRICS_BASE);

/** The same as whoever is signed in now; a visitor without a session is refused here. */
export const sessionDashGet: DashGet = async (path, init) => {
	const token = await sessionToken();
	return token ? dashGetAs(token)(path, init) : new Response(null, { status: 401 });
};
