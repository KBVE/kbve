import { afterEach, describe, it, expect, beforeEach, vi } from 'vitest';
import {
	argoService,
	healthColor,
	syncColor,
	formatAge,
	detectAppStall,
	normalizeApp,
	detectResourceStall,
	fetchClusterHealth,
	isAutoSynced,
	rollbackApplication,
	ManageForbiddenError,
	CLUSTER_HEALTH_QUERIES,
	STALL_THRESHOLD_MS,
	type ArgoApplication,
	type ResourceNode,
	type ResourceSelector,
} from './argoService';

function makeApp(overrides: Partial<ArgoApplication> = {}): ArgoApplication {
	return {
		metadata: { name: 'demo-app', namespace: 'argocd' },
		spec: { project: 'default', source: { repoURL: '', path: '' } },
		status: {
			sync: { status: 'Synced', revision: 'abc' },
			health: { status: 'Healthy' },
			reconciledAt: new Date().toISOString(),
		},
		...overrides,
	} as ArgoApplication;
}

describe('argoService — healthColor', () => {
	it('returns green for Healthy', () => {
		expect(healthColor('Healthy')).toBe('#22c55e');
	});

	it('returns red for Degraded + Missing', () => {
		expect(healthColor('Degraded')).toBe('#ef4444');
		expect(healthColor('Missing')).toBe('#ef4444');
	});

	it('returns amber for Progressing', () => {
		expect(healthColor('Progressing')).toBe('#f59e0b');
	});

	it('returns grey for Suspended + unknown', () => {
		expect(healthColor('Suspended')).toBe('#6b7280');
		expect(healthColor('something-new')).toBe('#6b7280');
	});
});

describe('argoService — syncColor', () => {
	it('returns green for Synced', () => {
		expect(syncColor('Synced')).toBe('#22c55e');
	});

	it('returns amber for OutOfSync', () => {
		expect(syncColor('OutOfSync')).toBe('#f59e0b');
	});

	it('returns grey for unknown', () => {
		expect(syncColor('Unknown')).toBe('#6b7280');
		expect(syncColor('')).toBe('#6b7280');
	});
});

describe('argoService — formatAge', () => {
	it('seconds under 60s', () => {
		expect(formatAge(0)).toBe('0s');
		expect(formatAge(45_000)).toBe('45s');
	});

	it('minutes under 1h', () => {
		expect(formatAge(60_000)).toBe('1m');
		expect(formatAge(59 * 60_000)).toBe('59m');
	});

	it('hours under 1d', () => {
		expect(formatAge(60 * 60_000)).toBe('1h');
		expect(formatAge(23 * 3_600_000)).toBe('23h');
	});

	it('days', () => {
		expect(formatAge(24 * 3_600_000)).toBe('1d');
		expect(formatAge(7 * 86_400_000)).toBe('7d');
	});
});

describe('argoService — detectAppStall', () => {
	it('returns null when sync is Synced + health is Healthy', () => {
		expect(detectAppStall(makeApp())).toBeNull();
	});

	it('flags Sync running when operation Running > 5 min', () => {
		const startedAt = new Date(
			Date.now() - STALL_THRESHOLD_MS - 1_000,
		).toISOString();
		const stall = detectAppStall(
			makeApp({
				status: {
					sync: { status: 'Synced', revision: 'abc' },
					health: { status: 'Healthy' },
					operationState: { phase: 'Running', startedAt },
				},
			} as Partial<ArgoApplication>),
		);
		expect(stall?.reason).toBe('Sync running');
	});

	it('flags Progressing health when reconciled > 5 min ago', () => {
		const reconciledAt = new Date(
			Date.now() - STALL_THRESHOLD_MS - 1_000,
		).toISOString();
		const stall = detectAppStall(
			makeApp({
				status: {
					sync: { status: 'Synced', revision: 'abc' },
					health: { status: 'Progressing' },
					reconciledAt,
				},
			} as Partial<ArgoApplication>),
		);
		expect(stall?.reason).toBe('Progressing');
	});

	it('ages Progressing by when the health changed, not by the last reconcile', () => {
		const stall = detectAppStall(
			makeApp({
				status: {
					sync: { status: 'Synced', revision: 'abc' },
					health: {
						status: 'Progressing',
						lastTransitionTime: new Date(Date.now() - 3 * 3_600_000).toISOString(),
					},
					reconciledAt: new Date().toISOString(),
				},
			} as Partial<ArgoApplication>),
		);
		expect(stall?.reason).toBe('Progressing');
		expect(Math.round(stall!.ageMs / 3_600_000)).toBe(3);
	});

	it('claims no stall for drift, whose start Argo does not record', () => {
		const longAgo = new Date(Date.now() - 31 * 60_000).toISOString();
		expect(
			detectAppStall(
				makeApp({
					status: {
						sync: { status: 'OutOfSync', revision: 'abc' },
						health: { status: 'Healthy' },
						reconciledAt: longAgo,
					},
				} as Partial<ArgoApplication>),
			),
		).toBeNull();
	});
});

describe('argoService — detectResourceStall', () => {
	it('flags Degraded immediately regardless of age', () => {
		const node = { health: { status: 'Degraded' } } as ResourceNode;
		expect(detectResourceStall(node)?.reason).toBe('Degraded');
	});

	it('flags Missing immediately', () => {
		const node = { health: { status: 'Missing' } } as ResourceNode;
		expect(detectResourceStall(node)?.reason).toBe('Missing');
	});

	it('flags Progressing only after 5 min', () => {
		const recent = {
			health: { status: 'Progressing' },
			createdAt: new Date().toISOString(),
		} as ResourceNode;
		expect(detectResourceStall(recent)).toBeNull();

		const stale = {
			health: { status: 'Progressing' },
			createdAt: new Date(
				Date.now() - STALL_THRESHOLD_MS - 1_000,
			).toISOString(),
		} as ResourceNode;
		expect(detectResourceStall(stale)?.reason).toBe('Progressing');
	});

	it('returns null for Healthy node', () => {
		const node = { health: { status: 'Healthy' } } as ResourceNode;
		expect(detectResourceStall(node)).toBeNull();
	});
});

describe('argoService — expand / select / tab atoms', () => {
	beforeEach(() => {
		argoService.$expandedApp.set(null);
		argoService.$selectedResource.set(null);
		argoService.$appTab.set('resources');
	});

	it('toggleExpandedApp expands when nothing is open', () => {
		argoService.toggleExpandedApp('app-a');
		expect(argoService.$expandedApp.get()).toBe('app-a');
		expect(argoService.$appTab.get()).toBe('resources');
		expect(argoService.$selectedResource.get()).toBeNull();
	});

	it('toggleExpandedApp collapses when called with the same name', () => {
		argoService.toggleExpandedApp('app-a');
		argoService.toggleExpandedApp('app-a');
		expect(argoService.$expandedApp.get()).toBeNull();
		expect(argoService.$selectedResource.get()).toBeNull();
	});

	it('toggleExpandedApp switches between apps + clears selection', () => {
		argoService.toggleExpandedApp('app-a');
		argoService.$selectedResource.set({
			appName: 'app-a',
			kind: 'Deployment',
			namespace: 'ns',
			name: 'd',
		} as ResourceSelector);
		argoService.toggleExpandedApp('app-b');
		expect(argoService.$expandedApp.get()).toBe('app-b');
		expect(argoService.$selectedResource.get()).toBeNull();
	});

	it('selectResource sets the selection', () => {
		const sel = {
			appName: 'app-a',
			kind: 'Pod',
			namespace: 'ns',
			name: 'p1',
		} as ResourceSelector;
		argoService.selectResource(sel);
		expect(argoService.$selectedResource.get()).toEqual(sel);
	});

	it('selectResource called twice with the same selection clears it', () => {
		const sel = {
			appName: 'app-a',
			kind: 'Pod',
			namespace: 'ns',
			name: 'p1',
		} as ResourceSelector;
		argoService.selectResource(sel);
		argoService.selectResource(sel);
		expect(argoService.$selectedResource.get()).toBeNull();
	});

	it('selectResource with a different selection replaces, not clears', () => {
		argoService.selectResource({
			appName: 'app-a',
			kind: 'Pod',
			namespace: 'ns',
			name: 'p1',
		} as ResourceSelector);
		const next = {
			appName: 'app-a',
			kind: 'Pod',
			namespace: 'ns',
			name: 'p2',
		} as ResourceSelector;
		argoService.selectResource(next);
		expect(argoService.$selectedResource.get()).toEqual(next);
	});

	it('setAppTab updates the atom', () => {
		argoService.setAppTab('events');
		expect(argoService.$appTab.get()).toBe('events');
		argoService.setAppTab('history');
		expect(argoService.$appTab.get()).toBe('history');
		argoService.setAppTab('resources');
		expect(argoService.$appTab.get()).toBe('resources');
	});
});

describe('argoService — fetchClusterHealth', () => {
	it('keeps the figures that answered and nulls the rest', async () => {
		const h = await fetchClusterHealth('t', async (_t, expr) => {
			if (expr === CLUSTER_HEALTH_QUERIES.nodes) return 3;
			if (expr === CLUSTER_HEALTH_QUERIES.cpu) return Number.NaN;
			if (expr === CLUSTER_HEALTH_QUERIES.disk) throw new Error('502');
			return null;
		});
		expect(h).toMatchObject({ nodes: 3, cpu: null, disk: null, memory: null });
	});

	it('is null when nothing answered', async () => {
		expect(await fetchClusterHealth('t', async () => null)).toBeNull();
	});
});

describe('argoService — normalizeApp', () => {
	it('reads the sources and revisions of a multi-source app', () => {
		const s = normalizeApp({
			metadata: { name: 'cilium', namespace: 'argocd', creationTimestamp: '' },
			spec: {
				project: 'default',
				destination: { server: '', namespace: 'kube-system' },
				sources: [
					{ repoURL: 'https://helm.cilium.io', chart: 'cilium', targetRevision: '1.20.4' },
					{ repoURL: 'https://github.com/KBVE/kbve.git', ref: 'values', targetRevision: 'main' },
				],
			},
			status: {
				sync: { status: 'Synced', revisions: ['1.20.4', 'e69aa2abeaad7bff64836a1f50beeeea12b66667'] },
				health: { status: 'Healthy' },
			},
		});
		expect(s.revision).toBe('1.20.4 · e69aa2a');
		expect(s.repo_url).toBe('https://helm.cilium.io · https://github.com/KBVE/kbve.git');
		expect(s.path).toBe('cilium');
		expect(s.target_revision).toBe('1.20.4 · main');
	});
});

describe('argoService — rollback', () => {
	afterEach(() => vi.unstubAllGlobals());
	const answer = (status: number, body: string) =>
		vi.stubGlobal('fetch', vi.fn(async () => new Response(body, { status })));

	it('gives the reason Argo refused with', async () => {
		const why = 'rollback cannot be initiated when auto-sync is enabled';
		answer(400, JSON.stringify({ error: why, code: 9, message: why }));
		await expect(rollbackApplication('t', 'web', 1)).rejects.toThrow(`Rollback failed: ${why}`);
	});

	it('falls back to the status when the answer has no reason', async () => {
		answer(502, '<html>');
		await expect(rollbackApplication('t', 'web', 1)).rejects.toThrow('Rollback failed: 502');
	});

	it("tells the proxy's 403 from Argo's", async () => {
		answer(403, JSON.stringify({ error: 'Access restricted', message: 'm' }));
		await expect(rollbackApplication('t', 'web', 1)).rejects.toBeInstanceOf(ManageForbiddenError);
		answer(403, JSON.stringify({ error: 'permission denied', code: 7, message: 'permission denied' }));
		await expect(rollbackApplication('t', 'web', 1)).rejects.toThrow('Rollback failed: permission denied');
	});

	it('reads auto-sync from the sync policy', () => {
		const withPolicy = (syncPolicy?: object) =>
			({ spec: { project: '', destination: {}, syncPolicy } }) as unknown as ArgoApplication;
		expect(isAutoSynced(undefined)).toBe(false);
		expect(isAutoSynced(withPolicy())).toBe(false);
		expect(isAutoSynced(withPolicy({ syncOptions: [] }))).toBe(false);
		expect(isAutoSynced(withPolicy({ automated: {} }))).toBe(true);
		expect(isAutoSynced(withPolicy({ automated: { selfHeal: true } }))).toBe(true);
		expect(isAutoSynced(withPolicy({ automated: { enabled: false } }))).toBe(false);
	});
});
