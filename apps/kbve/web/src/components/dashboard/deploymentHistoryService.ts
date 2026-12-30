import { atom } from 'nanostores';
import {
	DeploymentStatsResponseSchema,
	DeploymentsResponseSchema,
	type Deployment,
	type DeploymentStats,
	type DeploymentsRequest,
} from '@kbve/proto/vm-schema';

const BASE = '/api/v1/wallet/me/deployments';

class DeploymentHistoryService {
	public readonly $loading = atom<boolean>(false);
	public readonly $error = atom<string | null>(null);
	public readonly $rows = atom<Deployment[]>([]);
	public readonly $stats = atom<DeploymentStats | null>(null);
	public readonly $offset = atom<number>(0);
	public readonly $liveOnly = atom<boolean>(false);
	public readonly $limit = atom<number>(25);

	public async refresh(token: string): Promise<void> {
		this.$loading.set(true);
		this.$error.set(null);
		try {
			const limit = this.$limit.get();
			const offset = this.$offset.get();
			const liveOnly = this.$liveOnly.get();
			const [rows, stats] = await Promise.all([
				this.fetchDeployments(token, limit, offset, liveOnly),
				this.fetchStats(token),
			]);
			this.$rows.set(rows);
			this.$stats.set(stats);
		} catch (e) {
			this.$error.set(e instanceof Error ? e.message : String(e));
		} finally {
			this.$loading.set(false);
		}
	}

	private async fetchDeployments(
		token: string,
		limit: number,
		offset: number,
		liveOnly: boolean,
	): Promise<Deployment[]> {
		const req: DeploymentsRequest = { limit, offset, live_only: liveOnly };
		const params = new URLSearchParams(
			Object.entries(req).map(([k, v]) => [k, String(v)]),
		);
		const body = await get(token, `${BASE}?${params}`, 'deployments');
		return DeploymentsResponseSchema.parse(body).deployments;
	}

	private async fetchStats(token: string): Promise<DeploymentStats> {
		const body = await get(token, `${BASE}/stats`, 'stats');
		return DeploymentStatsResponseSchema.parse(body).stats;
	}
}

async function get(token: string, url: string, what: string): Promise<unknown> {
	const resp = await fetch(url, {
		headers: { Authorization: `Bearer ${token}` },
		signal: AbortSignal.timeout(20000),
	});
	if (!resp.ok) {
		const text = await resp.text().catch(() => '');
		throw new Error(`${what} ${resp.status}: ${text.slice(0, 200)}`);
	}
	return resp.json();
}

export const deploymentHistoryService = new DeploymentHistoryService();
