import {
	AppHealthCodes,
	AppHealths,
	AppSyncCodes,
	AppSyncs,
	DeploymentsSchema,
	ServiceStatusCodes,
	type AppHealthCode,
	type AppSyncCode,
	type DeploymentApp,
	type Deployments,
} from '@kbve/proto/platform-schema';
import type { DashGet } from './client';
import { statusName, type ServiceStatus } from './status';

export type { DeploymentApp, Deployments };

export const DEPLOYMENTS = '/dashboard/cluster/v1/deployments';
const ARGO_APPS = '/dashboard/argo/proxy/api/v1/applications';

/** kbve.platform.v1.Deployments, summarised by dashboard-proxy and parsed by its generated schema. */
export async function fetchDeployments(
	get: DashGet,
): Promise<Deployments | null> {
	try {
		const resp = await get(DEPLOYMENTS, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: '{}',
		});
		if (resp.status === 404) return fromArgo(get);
		if (!resp.ok) return null;
		const parsed = DeploymentsSchema.safeParse(await resp.json());
		return parsed.success ? parsed.data : null;
	} catch {
		return null;
	}
}

/** How many apps came with a health and a sync state; Argo answers Unknown for one it could not judge. */
export function appsRead(d: Deployments): { health: number; sync: number } {
	const without = (unread: (a: DeploymentApp) => boolean) =>
		d.total - (d.attention ?? []).filter(unread).length;
	return {
		health: without(
			({ health }) =>
				health === AppHealthCodes.APP_HEALTH_UNKNOWN ||
				health === AppHealthCodes.APP_HEALTH_UNSPECIFIED,
		),
		sync: without(
			({ sync }) =>
				sync === AppSyncCodes.APP_SYNC_UNKNOWN ||
				sync === AppSyncCodes.APP_SYNC_UNSPECIFIED,
		),
	};
}

/** The server's word, except that apps nobody could judge are not healthy ones. */
export function deploymentsStatus(d: Deployments): ServiceStatus {
	const { health } = appsRead(d);
	if (health <= 0) return 'unavailable';
	const status = statusName(d.status);
	return status === 'ok' && health < d.total ? 'degraded' : status;
}

export const healthName = (c: AppHealthCode) => AppHealths[c];
export const syncName = (c: AppSyncCode) => AppSyncs[c];

/** Apps Argo calls Degraded or Missing, in the server's order. */
export function degradedNames(d: Deployments): string[] {
	return (d.attention ?? [])
		.filter(
			(a) =>
				a.health === AppHealthCodes.APP_HEALTH_DEGRADED ||
				a.health === AppHealthCodes.APP_HEALTH_MISSING,
		)
		.map((a) => a.name);
}

// Until every dashboard-proxy serves /deployments: the same summary as its
// deployments::summarize, from the raw Argo list. Delete with that release.
const HEALTH: Record<string, AppHealthCode> = {
	Healthy: AppHealthCodes.APP_HEALTH_HEALTHY,
	Progressing: AppHealthCodes.APP_HEALTH_PROGRESSING,
	Degraded: AppHealthCodes.APP_HEALTH_DEGRADED,
	Missing: AppHealthCodes.APP_HEALTH_MISSING,
	Suspended: AppHealthCodes.APP_HEALTH_SUSPENDED,
};
const SYNC: Record<string, AppSyncCode> = {
	Synced: AppSyncCodes.APP_SYNC_SYNCED,
	OutOfSync: AppSyncCodes.APP_SYNC_OUT_OF_SYNC,
};
const RANK: Record<number, number> = {
	[AppHealthCodes.APP_HEALTH_MISSING]: 0,
	[AppHealthCodes.APP_HEALTH_DEGRADED]: 1,
	[AppHealthCodes.APP_HEALTH_UNKNOWN]: 2,
	[AppHealthCodes.APP_HEALTH_UNSPECIFIED]: 2,
	[AppHealthCodes.APP_HEALTH_SUSPENDED]: 3,
	[AppHealthCodes.APP_HEALTH_PROGRESSING]: 4,
	[AppHealthCodes.APP_HEALTH_HEALTHY]: 5,
};

interface ArgoApp {
	metadata?: { name?: string };
	spec?: { destination?: { namespace?: string } };
	status?: { health?: { status?: string }; sync?: { status?: string } };
}

export function summarizeArgo(json: unknown, generatedAt: number): Deployments {
	const items: ArgoApp[] = (json as { items?: ArgoApp[] } | null)?.items ?? [];
	const apps: DeploymentApp[] = items.map((a) => ({
		name: a.metadata?.name ?? '?',
		namespace: a.spec?.destination?.namespace ?? '',
		health:
			HEALTH[a.status?.health?.status ?? ''] ??
			AppHealthCodes.APP_HEALTH_UNKNOWN,
		sync: SYNC[a.status?.sync?.status ?? ''] ?? AppSyncCodes.APP_SYNC_UNKNOWN,
	}));
	const count = (f: (a: DeploymentApp) => boolean) => apps.filter(f).length;
	const H = AppHealthCodes;
	const synced = (a: DeploymentApp) => a.sync === AppSyncCodes.APP_SYNC_SYNCED;
	const degraded = count(
		(a) =>
			a.health === H.APP_HEALTH_DEGRADED || a.health === H.APP_HEALTH_MISSING,
	);
	const judged = count((a) => a.health !== H.APP_HEALTH_UNKNOWN);
	const attention = apps
		.filter((a) => a.health !== H.APP_HEALTH_HEALTHY || !synced(a))
		.sort(
			(a, b) =>
				RANK[a.health] - RANK[b.health] ||
				Number(synced(a)) - Number(synced(b)) ||
				(a.name < b.name ? -1 : a.name > b.name ? 1 : 0),
		);
	return {
		total: apps.length,
		healthy: count((a) => a.health === H.APP_HEALTH_HEALTHY),
		synced: count(synced),
		out_of_sync: count((a) => a.sync === AppSyncCodes.APP_SYNC_OUT_OF_SYNC),
		degraded,
		progressing: count((a) => a.health === H.APP_HEALTH_PROGRESSING),
		attention,
		status: !judged
			? ServiceStatusCodes.SERVICE_STATUS_UNAVAILABLE
			: degraded || judged < apps.length
				? ServiceStatusCodes.SERVICE_STATUS_DEGRADED
				: ServiceStatusCodes.SERVICE_STATUS_OK,
		generated_at: generatedAt,
	};
}

async function fromArgo(get: DashGet): Promise<Deployments | null> {
	const resp = await get(ARGO_APPS);
	if (!resp.ok) return null;
	return summarizeArgo(await resp.json(), Math.floor(Date.now() / 1000));
}
