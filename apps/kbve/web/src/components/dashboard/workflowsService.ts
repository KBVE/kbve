import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import type { EngineDef, EngineRun, RunDetail } from './workflowEngineView';
import type {
	EdgeFunction,
	FcEndpoint,
	FcVm,
	WindmillJob,
	WindmillScript,
} from './workflowsView';

export const WINDMILL = `${DASH_PROXY_BASE}/dashboard/workflows/proxy/api/w/kbve`;
export const EDGE = `${DASH_PROXY_BASE}/dashboard/edge/proxy`;
export const FIRECRACKER = `${DASH_PROXY_BASE}/dashboard/firecracker/proxy`;
export const ENGINE = `${DASH_PROXY_BASE}/api/workflows`;

export interface EngineOverview {
	definitions: EngineDef[];
	runtimes: Record<string, boolean>;
	errors: string[];
}

const TIMEOUT_MS = 10_000;
export const POLL_MS = 1500;
export const POLL_TRIES = 40;

export class HttpError extends Error {
	constructor(
		readonly status: number,
		message: string,
	) {
		super(message);
	}
}

export interface WorkflowsDeps {
	token: () => Promise<string | null>;
	fetch: typeof fetch;
	sleep: (ms: number) => Promise<void>;
}

export function client(deps: WorkflowsDeps) {
	const call = async (
		url: string,
		init: RequestInit = {},
	): Promise<Response> => {
		const token = await deps.token();
		if (!token) throw new HttpError(401, 'Sign in to use workflows');
		const res = await deps.fetch(url, {
			...init,
			headers: {
				...(init.headers ?? {}),
				Authorization: `Bearer ${token}`,
			},
			signal: AbortSignal.timeout(TIMEOUT_MS),
		});
		if (!res.ok) {
			const detail = (await res.text().catch(() => '')).slice(0, 200);
			throw new HttpError(
				res.status,
				res.status === 403
					? 'Your account is not allowed to do this'
					: `HTTP ${res.status}${detail ? `: ${detail}` : ''}`,
			);
		}
		return res;
	};
	const json = async <T>(url: string, init?: RequestInit) =>
		(await (await call(url, init)).json()) as T;

	// Windmill takes named arguments; a card gives one, so it goes to the
	// script's first declared parameter.
	const firstParam = async (path: string): Promise<string | null> => {
		const script = await json<{
			schema?: { order?: string[]; properties?: Record<string, unknown> };
		}>(`${WINDMILL}/scripts/get/p/${path}`);
		const order = script.schema?.order ?? [];
		const props = Object.keys(script.schema?.properties ?? {});
		return order.find((k) => props.includes(k)) ?? props[0] ?? null;
	};

	return {
		scripts: () =>
			json<WindmillScript[]>(`${WINDMILL}/scripts/list?per_page=100`),
		jobs: () => json<WindmillJob[]>(`${WINDMILL}/jobs/list?per_page=25`),

		async run(path: string, arg: string): Promise<unknown> {
			const name = arg ? await firstParam(path) : null;
			const body = name ? { [name]: arg } : {};
			const id = (
				await (
					await call(`${WINDMILL}/jobs/run/p/${path}`, {
						method: 'POST',
						headers: { 'Content-Type': 'application/json' },
						body: JSON.stringify(body),
					})
				).text()
			)
				.trim()
				.replace(/^"|"$/g, '');
			for (let i = 0; i < POLL_TRIES; i++) {
				await deps.sleep(POLL_MS);
				const r = await json<{
					completed?: boolean;
					result?: unknown;
					success?: boolean;
				}>(`${WINDMILL}/jobs_u/completed/get_result_maybe/${id}`);
				if (!r.completed) continue;
				if (r.success === false) {
					const err = (r.result as { error?: { message?: string } } | null)
						?.error?.message;
					throw new Error(err ?? 'The job failed');
				}
				return r.result;
			}
			throw new Error(
				`Still running after ${(POLL_TRIES * POLL_MS) / 1000} s; see recent jobs`,
			);
		},

		edge: async () =>
			(
				await json<{ version?: string; functions?: EdgeFunction[] }>(
					`${EDGE}/health`,
				)
			).functions ?? [],

		vms: async () => (await json<{ vms?: FcVm[] }>(`${FIRECRACKER}/vm`)).vms ?? [],
		endpoints: async () =>
			(await json<{ endpoints?: FcEndpoint[] }>(`${FIRECRACKER}/fc/list`))
				.endpoints ?? [],
		logs: async (name: string) =>
			(await call(`${FIRECRACKER}/fc/${encodeURIComponent(name)}/logs`)).text(),

		engine: () => json<EngineOverview>(ENGINE),
		engineRuns: async () =>
			(await json<{ runs?: EngineRun[] }>(`${ENGINE}/runs?limit=25`)).runs ?? [],
		engineRun: (id: string) =>
			json<RunDetail>(`${ENGINE}/runs/${encodeURIComponent(id)}`),
		engineStart: async (slug: string, input: Record<string, unknown>) =>
			(
				await json<{ id: string }>(`${ENGINE}/runs`, {
					method: 'POST',
					headers: { 'Content-Type': 'application/json' },
					body: JSON.stringify({ slug, input }),
				})
			).id,
		engineCancel: async (id: string) => {
			await call(`${ENGINE}/runs/${encodeURIComponent(id)}/cancel`, {
				method: 'POST',
			});
		},
	};
}

export type WorkflowsClient = ReturnType<typeof client>;
