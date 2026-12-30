import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ClusterAlert, ClusterApp, ClusterOverview } from '@kbve/proto/platform-schema';
import {
	appMark,
	appStall,
	argoAppUrl,
	canManage,
	errorShares,
	firingCount,
	grafanaUrl,
	logsUrl,
	podOf,
	workloadAlerts,
	worse,
	worstApp,
} from './clusterOverlay';

const app = (over: Partial<ClusterApp> = {}): ClusterApp => ({
	name: 'kbve-web',
	health: 'Healthy',
	sync: 'Synced',
	revision: 'abc1234def',
	synced_at: 0,
	operation: '',
	operation_started_at: 0,
	reconciled_at: 0,
	...over,
});

const alert = (over: Partial<ClusterAlert> = {}): ClusterAlert => ({
	name: 'KubePodCrashLooping',
	severity: 'warning',
	namespace: 'kbve',
	pod: '',
	workload_kind: '',
	workload: '',
	...over,
});

afterEach(() => vi.useRealTimers());

describe('app marks', () => {
	it('puts health before sync and sync before a rollout', () => {
		expect(appMark(app({ health: 'Missing', sync: 'OutOfSync' }))).toBe(
			'degraded',
		);
		expect(appMark(app({ sync: 'OutOfSync', health: 'Progressing' }))).toBe(
			'outofsync',
		);
		expect(appMark(app({ health: 'Progressing' }))).toBe('progressing');
		expect(appMark(app())).toBe('synced');
	});

	it('marks a namespace by its worst app, and not at all without one', () => {
		expect(worstApp(undefined)).toBeNull();
		expect(worstApp([])).toBeNull();
		expect(
			worstApp([
				app(),
				app({ sync: 'OutOfSync' }),
				app({ health: 'Progressing' }),
			]),
		).toBe('outofsync');
		expect(worstApp([app(), app({ health: 'Degraded' })])).toBe('degraded');
	});

	it('finds a stall the way the Argo page does', () => {
		vi.useFakeTimers();
		vi.setSystemTime(new Date('2026-12-16T07:00:00Z'));
		const t = (iso: string) => Date.parse(iso) / 1000;
		expect(
			appStall(
				app({
					operation: 'Running',
					operation_started_at: t('2026-12-16T06:50:00Z'),
				}),
			)?.reason,
		).toBe('Sync running');
		expect(
			appStall(
				app({
					operation: 'Running',
					operation_started_at: t('2026-12-16T06:58:00Z'),
				}),
			),
		).toBeNull();
		expect(
			appStall(
				app({
					health: 'Progressing',
					reconciled_at: t('2026-12-16T06:30:00Z'),
				}),
			)?.reason,
		).toBe('Progressing');
		expect(
			appStall(app({ reconciled_at: t('2026-12-16T05:00:00Z') })),
		).toBeNull();
	});
});

describe('alerts', () => {
	it('picks the worse severity', () => {
		expect(worse('warning', 'critical')).toBe('critical');
		expect(worse('info', 'warning')).toBe('warning');
		expect(worse('', 'info')).toBe('info');
	});

	it('gives a workload the alerts that name it or one of its pods', () => {
		const alerts = [
			alert({ workload_kind: 'Deployment', workload: 'kbve-web' }),
			alert({ workload_kind: 'StatefulSet', workload: 'kbve-web' }),
			alert({ pod: 'kbve-web-986d566bd-gwk2x' }),
			alert({ pod: 'kbve-webhooks-0' }),
			alert({}),
		];
		const mine = workloadAlerts(alerts, {
			kind: 'Deployment',
			name: 'kbve-web',
		});
		expect(mine).toEqual([alerts[0], alerts[2]]);
		expect(workloadAlerts(undefined, { kind: 'Pod', name: 'x' })).toEqual([]);
	});

	it('does not give a workload the pods of another whose name it prefixes', () => {
		const alerts = [
			alert({ pod: 'web-api-6f7d9c5b8-x2x4z' }),
			alert({ pod: 'web-6f7d9c5b8-x2x4z' }),
			alert({ pod: 'web-backend-x2x4z' }),
		];
		expect(workloadAlerts(alerts, { kind: 'Deployment', name: 'web' })).toEqual(
			[alerts[1]],
		);
		expect(
			workloadAlerts(alerts, { kind: 'DaemonSet', name: 'web-backend' }),
		).toEqual([alerts[2]]);
		expect(podOf('db-0', { kind: 'StatefulSet', name: 'db' })).toBe(true);
		expect(podOf('db-api-0', { kind: 'StatefulSet', name: 'db' })).toBe(false);
		expect(
			podOf('backup-29123400-k8t2x', { kind: 'CronJob', name: 'backup' }),
		).toBe(true);
	});
});

describe('error shares', () => {
	it('counts error lines and worse against every line, per namespace', () => {
		const m = errorShares([
			{ pod_namespace: 'kbve', service: 'web', level: 'info', cnt: 90 },
			{ pod_namespace: 'kbve', service: 'web', level: 'ERROR', cnt: 8 },
			{ pod_namespace: 'kbve', service: 'api', level: 'fatal', cnt: 2 },
			{ pod_namespace: 'quiet', service: 'x', level: 'debug', cnt: 5 },
			{ pod_namespace: '', service: 'x', level: 'error', cnt: 5 },
		]);
		expect(m.get('kbve')).toEqual({ errors: 10, lines: 100, share: 0.1 });
		expect(m.get('quiet')?.share).toBe(0);
		expect(m.has('')).toBe(false);
	});
});

describe('scoped links', () => {
	it('opens the app in Argo CD', () => {
		expect(argoAppUrl('kbve-web')).toBe(
			'https://argo.kbve.com/applications/argocd/kbve-web',
		);
	});

	it('opens Grafana on the namespace, or the workload, over the range', () => {
		const ns = new URL(grafanaUrl('kbve'));
		expect(ns.pathname).toBe('/d/85a562078cdf77779eaa1add43ccec1e');
		expect(ns.searchParams.get('var-namespace')).toBe('kbve');
		expect(ns.searchParams.get('from')).toBe('now-1h');
		const w = new URL(
			grafanaUrl('kbve', { kind: 'StatefulSet', name: 'db' }, '6h'),
		);
		expect(w.pathname).toBe('/d/a164a7f0339f99e89cea5cb47e9be617');
		expect(w.searchParams.get('var-type')).toBe('statefulset');
		expect(w.searchParams.get('var-workload')).toBe('db');
		expect(w.searchParams.get('from')).toBe('now-6h');
	});

	it('opens the logs filtered as the ClickHouse page reads them', () => {
		expect(logsUrl('kbve')).toBe('/dashboard/clickhouse/?range=1h&ns=kbve');
		expect(logsUrl('kbve', 'web-0')).toBe(
			'/dashboard/clickhouse/?range=1h&ns=kbve&pod=web-0',
		);
	});
});

describe('manage', () => {
	it('needs DASHBOARD_MANAGE or superadmin', () => {
		expect(canManage(0x100)).toBe(false);
		expect(canManage(0x100 | 0x200)).toBe(true);
		expect(canManage(0x40000000)).toBe(true);
		expect(canManage(0)).toBe(false);
	});
});

describe('firingCount', () => {
	const overview = (over: object) =>
		({ alerts: [alert()], namespaces: [{ alerts: [alert(), alert()] }, {}], ...over }) as unknown as ClusterOverview;

	it('adds the cluster-wide alerts to each namespace', () => {
		expect(firingCount(overview({}))).toBe(3);
		expect(firingCount(overview({ alerts: [], namespaces: [] }))).toBe(0);
	});

	it('is unknown, not zero, before the first answer and when the alerts could not be read', () => {
		expect(firingCount(null)).toBeNull();
		expect(firingCount(overview({ alerts: [], namespaces: [], alerts_error: 'prometheus query failed' }))).toBeNull();
	});
});
