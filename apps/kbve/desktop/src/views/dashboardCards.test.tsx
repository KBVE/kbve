import { describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import {
	cardView,
	monitor,
	summarizeArgo,
	type CardView,
	type ClusterOverview,
} from '@kbve/dash';

const h = vi.hoisted(() => ({ cluster: null as unknown, argo: null as unknown, errors: null as unknown }));
vi.mock('../bindings', () => ({
	commands: { getTriageIssues: async () => ({ status: 'ok', data: [] }) },
}));
vi.mock('@/lib/alertRefresh', () => ({ useAlertsWatched: () => true }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@/lib/kbveFetch', () => ({
	dashGet: () => new Promise(() => {}),
	metricsGet: () => new Promise(() => {}),
	feedGet: () => new Promise(() => {}),
}));
vi.mock('@/stores/auth', () => ({
	useAuthStore: Object.assign(
		(pick: (s: object) => unknown) => pick({ session: {} }),
		{ subscribe: () => () => {} },
	),
}));
vi.mock('@/hooks/useDashCard', () => ({
	useDashCard: (_fetch: unknown, statusOf: { name: string }) => ({
		reload: async () => undefined,
		state:
			statusOf.name === 'clusterStatus'
				? { status: 'ok', data: h.cluster }
				: statusOf.name === 'deploymentsStatus'
					? { status: 'degraded', data: h.argo }
					: statusOf.name === 'errorsStatus'
						? { status: 'ok', data: h.errors }
					: { status: 'unavailable', data: null },
	}),
}));

import { DashboardView } from './dashboard';

const overview = {
	nodes: [
		{
			name: 'talos',
			os_image: 'Talos (v1.14.5)',
			disk_used_bytes: 90,
			disk_bytes: 100,
			cpu_used_cores: 8,
			cpu_cores: 10,
			memory_used_bytes: 40,
			memory_bytes: 100,
			pods: 196,
		},
	],
	namespaces: [{ name: 'arc', pods: 3, ready_pods: 2, restarts: 0 }],
} as unknown as ClusterOverview;
const app = (name: string, health: string) => ({
	metadata: { name },
	status: { health: { status: health }, sync: { status: 'Synced' } },
});
const deployments = summarizeArgo(
	{ items: [app('ok', 'Healthy'), app('broken', 'Degraded')] },
	0,
);

const drawn = (title: string) => {
	const card = screen
		.getByRole('heading', { name: title })
		.closest('section')!;
	const figures = [...card.querySelectorAll('.dash-figure')].map((f) => {
		const value = f.querySelector<HTMLElement>('.dash-figure__value')!;
		return [
			f.querySelector('.dash-figure__label')!.textContent,
			value.textContent,
			value.dataset.tone,
		];
	});
	return { card, figures };
};
const expected = (v: CardView) =>
	v.metrics.map((m) => [m.label, `${m.value}${m.unit ?? ''}`, m.tone]);

describe('the Cluster and Deployments cards', () => {
	it("draw @kbve/dash's readings and no other figures", async () => {
		h.cluster = overview;
		h.argo = deployments;
		render(<DashboardView />);

		const cluster = drawn('Cluster Monitoring');
		expect(cluster.figures).toEqual(
			expected(cardView('grafana', 'ok', monitor(overview))),
		);
		expect(cluster.figures[1]).toEqual(['CPU', '80%', 'warn']);
		expect(within(cluster.card).getByText('2 of 3 ready')).toBeTruthy();
		expect(within(cluster.card).getByText('Talos (v1.14.5)')).toBeTruthy();
		expect(
			within(cluster.card)
				.getAllByRole('meter')
				.map((m) => [
					m.getAttribute('aria-label'),
					m.getAttribute('aria-valuenow'),
					m.firstElementChild!.className,
				]),
		).toEqual([
			['CPU', '80', 'ui-meter__fill ui-meter__fill--warn'],
			['Memory', '40', 'ui-meter__fill'],
			['Disk', '90', 'ui-meter__fill ui-meter__fill--bad'],
		]);

		const argo = drawn('Deployments');
		expect(argo.figures).toEqual(
			expected(cardView('argo', 'degraded', deployments)),
		);
		expect(within(argo.card).getByText('broken')).toBeTruthy();
	});
});

describe('the Deployments card on a partial answer', () => {
	it('says how many apps Argo could judge', () => {
		h.argo = summarizeArgo({ items: [app('ok', 'Healthy'), app('lost', 'Unknown')] }, 0);
		render(<DashboardView />);
		const { card } = drawn('Deployments');
		expect(within(card).getByText('Health read: 1 of 2 apps')).toBeTruthy();
	});
});

describe('the Errors card', () => {
	it('does not show the groups it asked for as all there are', () => {
		const group = (i: number) => ({
			pod_namespace: 'ns',
			service: `s${i}`,
			signature: 'boom',
			sample: 'boom',
			cnt: 2,
			first_seen: '2026-12-01 00:00:00',
			last_seen: '2026-12-22 00:00:00',
			trend: [],
		});
		h.errors = { minutes: 60, groups: Array.from({ length: 50 }, (_, i) => group(i)), capped: true };
		render(<DashboardView />);
		expect(drawn('Errors').figures).toEqual([
			['errors this hour', '100+', undefined],
			['kinds', '50+', undefined],
			['new', '0+', undefined],
		]);
	});
});
