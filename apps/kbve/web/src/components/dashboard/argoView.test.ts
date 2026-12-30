import { describe, expect, it } from 'vitest';
import { shortRevision, type AppSummary } from './argoService';
import {
	appRowHtml,
	healthTileValues,
	historyHtml,
	logsHtml,
	historyOf,
	infoValue,
	sortApps,
	summaryHtml,
	tileValues,
	trimDiff,
} from './argoView';

const app = (
	name: string,
	health = 'Healthy',
	sync = 'Synced',
	stalled = false,
): AppSummary =>
	({
		name,
		namespace: 'kbve',
		project: 'default',
		health: {
			status: health,
			message: health === 'Degraded' ? '<b>crash</b>' : '',
		},
		sync: { status: sync, revision: 'abcdef1234' },
		repo_url: '',
		target_revision: 'main',
		path: 'kube',
		revision: 'abcdef1',
		created_at: '',
		reconciled_at: '',
		last_sync_at: '',
		operation_phase: '',
		operation_message: '',
		stalled,
		stall_reason: '',
		stall_age_ms: 0,
	}) as AppSummary;

describe('argoView', () => {
	it('puts problems at the top of the list', () => {
		const order = sortApps([
			app('b'),
			app('a', 'Healthy', 'OutOfSync'),
			app('c', 'Degraded'),
			app('d', 'Healthy', 'Synced', true),
		]).map((a) => a.name);
		expect(order).toEqual(['c', 'd', 'a', 'b']);
	});

	it('tiles count healthy and synced out of the total', () => {
		expect(tileValues(null).total.value).toBe('—');
		const t = tileValues([app('a'), app('b', 'Degraded', 'OutOfSync')]);
		expect(t.healthy.value).toBe('1/2');
		expect(t.degraded).toEqual({ value: '1', tone: 'crit' });
		expect(t.outofsync).toEqual({ value: '1', tone: 'warn' });
	});

	it('escapes the health message in a row', () => {
		const html = appRowHtml(app('x', 'Degraded'));
		expect(html).toContain('&lt;b&gt;crash');
		expect(html).toContain('data-ar-app="x"');
	});

	it('offers rollback only below the current revision', () => {
		const entries = historyOf({
			status: {
				history: [
					{ id: 1, revision: 'aaa' },
					{ id: 2, revision: 'bbb' },
				],
			},
		} as never);
		expect(entries.map((e) => e.id)).toEqual([2, 1]);
		const html = historyHtml(entries);
		expect(html).toContain('data-ar-rollback="1"');
		expect(html).not.toContain('data-ar-rollback="2"');
	});

	it('offers no rollback while auto-sync is on, and says why', () => {
		const html = historyHtml([{ id: 2 }, { id: 1 }], Date.now(), true);
		expect(html).not.toContain('data-ar-rollback');
		expect(html).toContain('Auto-sync is on');
		expect(html).toContain('#1');
		expect(historyHtml([{ id: 1 }], Date.now(), true)).not.toContain('Auto-sync');
	});

	it('names every revision of a deployment made from several sources', () => {
		const html = historyHtml([
			{ id: 69, revisions: ['1.20.4', 'e69aa2abeaad7bff64836a1f50beeeea12b66667'] },
			{ id: 68, revisions: ['1.20.3', 'f77a8b2970000000000000000000000000000000'] },
			{ id: 67 },
		]);
		expect(html).toContain('1.20.4 · e69aa2a<');
		expect(html).toContain('data-ar-rollback="68"');
		expect(html).toContain('#67');
	});

	it('trims a diff to its changed hunks', () => {
		const lines = Array.from({ length: 20 }, (_, i) => ({
			op: i === 10 ? ('add' as const) : ('context' as const),
			text: String(i),
		}));
		const out = trimDiff(lines, 2);
		expect(out.map((l) => l.text)).toEqual(['8', '9', '10', '11', '12']);
	});
});

describe('drawer numbers', () => {
	const tally = (o: Partial<NonNullable<AppSummary['resources']>>) =>
		({
			total: 8,
			healthy: 0,
			degraded: 0,
			progressing: 0,
			missing: 0,
			suspended: 0,
			synced: 6,
			out_of_sync: 2,
			...o,
		}) as NonNullable<AppSummary['resources']>;

	it('leaves health out when no resource reports it', () => {
		const html = summaryHtml({ ...app('a'), resources: tally({}) });
		expect(html).toContain('8 total · 2 out of sync');
		expect(html).not.toContain('healthy');
	});

	it('counts health against the resources that report it', () => {
		const html = summaryHtml({
			...app('a'),
			resources: tally({ healthy: 3, progressing: 1 }),
		});
		expect(html).toContain('3/4 healthy');
	});

	it('reads requests from milli-units', () => {
		expect(infoValue('cpu', '530')).toBe('530m');
		expect(infoValue('cpu', '1500')).toBe('1.5 cores');
		expect(infoValue('memory', '268435456000')).toBe('256 MiB');
		expect(infoValue('memory', '1073741824000')).toBe('1 GiB');
		expect(infoValue('Status Reason', 'Running')).toBe('Running');
	});

	it('shortens a digest past its algorithm', () => {
		expect(shortRevision('sha256:0123456789abcdef')).toBe('0123456');
		expect(shortRevision('648083f17aaa8f85')).toBe('648083f');
		expect(shortRevision('3.10.0')).toBe('3.10.0');
		expect(shortRevision(undefined)).toBe('');
		expect(shortRevision('26.8.29.10')).toBe('26.8.29.10');
	});
});

describe('app row', () => {
	it('says an out-of-sync app last synced, not synced', () => {
		const now = Date.parse('2026-11-21T00:00:00Z');
		const at = '2026-09-15T00:00:00Z';
		expect(appRowHtml({ ...app('a', 'Healthy', 'OutOfSync'), last_sync_at: at }, now)).toContain('last synced 67d ago');
		expect(appRowHtml({ ...app('b'), last_sync_at: at }, now)).toContain('· synced 67d ago');
	});
});

describe('a failed sync', () => {
	const now = Date.parse('2026-12-22T01:00:00Z');
	const failed = {
		...app('kbve'),
		last_sync_at: '2026-12-21T23:00:00Z',
		operation_phase: 'Failed',
		operation_message: 'one or more <tasks> failed',
	};

	it('is called failed in the row, with the reason', () => {
		const html = appRowHtml(failed, now);
		expect(html).toContain('sync failed 2h ago');
		expect(html).not.toContain('· synced');
		expect(html).toContain('one or more &lt;tasks&gt; failed');
	});

	it('sorts above an app that only drifted', () => {
		const order = sortApps([app('a', 'Healthy', 'OutOfSync'), failed]).map((a) => a.name);
		expect(order).toEqual(['kbve', 'a']);
	});
});

describe('cluster health tiles', () => {
	it('dash every tile until the metrics answer', () => {
		expect(healthTileValues(null).cpu).toEqual({ value: '—', tone: 'muted' });
	});

	it('tone load, pending, failures and restarts by how much they matter', () => {
		const v = healthTileValues({
			nodes: 1,
			namespaces: 42,
			cpu: 91.26,
			memory: 70.04,
			disk: 12.5,
			podsRunning: 1234,
			podsPending: 2,
			podsFailed: 0,
			restarts: 4.6,
		});
		expect(v.cpu).toEqual({ value: '91.3%', tone: 'crit' });
		expect(v.memory).toEqual({ value: '70%', tone: 'warn' });
		expect(v.disk).toEqual({ value: '12.5%', tone: 'ok' });
		expect(v.podsRunning.value).toBe('1,234');
		expect(v.podsPending.tone).toBe('warn');
		expect(v.podsFailed).toEqual({ value: '0', tone: 'muted' });
		expect(v.restarts).toEqual({ value: '5', tone: 'warn' });
	});
});

describe('namespace links and logs', () => {
	it('links the summary to the namespace in Grafana and in the log page', () => {
		const html = summaryHtml(app('a'));
		expect(html).toContain('https://grafana.kbve.com/d/85a562078cdf77779eaa1add43ccec1e?var-namespace=kbve');
		expect(html).toContain('/dashboard/clickhouse/?range=1h&amp;ns=kbve');
		expect(summaryHtml({ ...app('a'), namespace: '' })).not.toContain('ar-links');
	});

	it('lists the newest line first, toned by level and escaped', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		const row = (timestamp: string, level: string, message: string) => ({
			timestamp,
			level,
			message,
			pod_namespace: 'kbve',
			pod_name: 'web-0',
			service: 'web',
			metadata: '',
		});
		const html = logsHtml(
			[row('2026-11-20 11:00:00', 'info', 'older'), row('2026-11-20 11:58:00', 'ERROR', '<b>boom</b>')],
			'kbve',
			now,
		);
		expect(html.indexOf('boom')).toBeLessThan(html.indexOf('older'));
		expect(html).toContain('data-tone="crit"');
		expect(html).toContain('&lt;b&gt;boom&lt;/b&gt;');
		expect(html).toContain('2m ago');
		expect(html).toContain('2 lines from kbve');
	});

	it('says so when the namespace was quiet', () => {
		expect(logsHtml([], 'kbve')).toContain('No log lines from kbve in the last hour');
	});
});
