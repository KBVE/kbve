import { describe, expect, it } from 'vitest';
import { EMPTY_SNAPSHOT, type Alert } from './grafanaService';
import {
	DASH,
	TILES,
	alertCounts,
	alertRow,
	alertRowHtml,
	axisMax,
	axisTicks,
	filterAlerts,
	formatBytesRate,
	grafanaView,
	linePath,
	tileValue,
	timePath,
	trendText,
	windowTicks,
} from './grafanaView';

const tile = (id: string) => TILES.find((t) => t.id === id)!;

describe('tileValue', () => {
	it('shows a dash for a missing reading', () => {
		expect(tileValue(tile('cpu'), EMPTY_SNAPSHOT).value).toBe(DASH);
	});

	it('colours load by threshold and leaves zero problems muted', () => {
		const snap = {
			...EMPTY_SNAPSHOT,
			cpu: 91.24,
			failedPods: 0,
			pendingPods: 2,
		};
		expect(tileValue(tile('cpu'), snap)).toMatchObject({
			value: '91.2',
			unit: '%',
		});
		expect(tileValue(tile('cpu'), snap).color).toContain('critical');
		expect(tileValue(tile('failedPods'), snap).color).toContain('gray');
		expect(tileValue(tile('pendingPods'), snap).color).toContain('warning');
	});

	it('scales byte rates', () => {
		expect(formatBytesRate(2_500_000)).toEqual({ value: '2.5', unit: 'MB/s' });
		expect(formatBytesRate(12)).toEqual({ value: '12', unit: 'B/s' });
	});
});

describe('trendText', () => {
	it('is blank without a previous reading', () => {
		expect(trendText({ direction: 'flat', percentChange: null })).toBe('');
		expect(trendText({ direction: 'down', percentChange: -4.21 })).toBe(
			'↓ 4.2%',
		);
	});
});

describe('linePath', () => {
	it('needs two points', () => {
		expect(linePath([5], 100, 20)).toBe('');
		expect(linePath([null, 3, null], 100, 20)).toBe('');
	});

	it('spans the width and respects a fixed domain', () => {
		const d = linePath([0, 50, 100], 100, 22, { min: 0, max: 100 });
		expect(d).toBe('M0.0 21.0L50.0 11.0L100.0 1.0');
	});

	it('skips gaps without moving later points', () => {
		expect(linePath([0, null, 10], 100, 22)).toBe('M0.0 21.0L100.0 1.0');
	});
});

describe('timePath', () => {
	const win = { start: 0, end: 100, step: 10 };
	const at = (...ts: number[]) => ts.map((t) => ({ t, v: t }));

	it('places a reading by its time, not its position', () => {
		expect(timePath(at(0, 10, 20), 100, 22, 100, win)).toBe('M0.0 21.0L10.0 19.0L20.0 17.0');
	});

	it('leaves an outage open instead of closing it up', () => {
		const d = timePath(at(0, 10, 80, 90, 100), 100, 22, 100, win);
		expect(d).toBe('M0.0 21.0L10.0 19.0M80.0 5.0L90.0 3.0L100.0 1.0');
	});

	it('breaks at a null reading, and keeps one reading on its own', () => {
		const d = timePath([{ t: 0, v: 0 }, { t: 10, v: null }, { t: 20, v: 0 }], 100, 22, 100, win);
		expect(d).toBe('M0.0 21.0h0M20.0 21.0h0');
	});

	it('draws nothing without a reading', () => {
		expect(timePath([], 100, 22, 100, win)).toBe('');
	});
});

describe('axes', () => {
	it('tops the scale at four even steps above the data', () => {
		expect(axisMax(187)).toBe(200);
		expect(axisMax(6_100_000)).toBe(8_000_000);
		expect(axisMax(0)).toBe(4);
		expect(axisMax(5, true)).toBe(8);
		expect(axisTicks(200)).toEqual([200, 150, 100, 50, 0]);
	});

	it('names the start, middle and end of the window, with the day once it spans one', () => {
		const day = windowTicks({ start: 0, end: 604_800, step: 3600 });
		expect(day).toHaveLength(3);
		expect(day[0]).not.toMatch(/:/);
		expect(windowTicks({ start: 0, end: 3600, step: 60 })[0]).toMatch(/\d:\d\d/);
	});
});

describe('alerts', () => {
	const alerts: Alert[] = [
		{
			labels: {
				alertname: 'NodeDown',
				severity: 'critical',
				namespace: 'kube-system',
				instance: 'n1',
			},
			annotations: { summary: 'node <b>gone</b>' },
			state: 'firing',
			activeAt: null,
			value: null,
		},
		{
			labels: { alertname: 'DiskSoon', severity: 'warning' },
			annotations: {},
			state: 'pending',
			activeAt: null,
			value: null,
		},
	];

	it('counts per filter', () => {
		expect(alertCounts(alerts)).toEqual({
			all: 2,
			firing: 1,
			pending: 1,
			critical: 1,
		});
		expect(
			filterAlerts(alerts, 'pending').map((a) => a.labels['alertname']),
		).toEqual(['DiskSoon']);
	});

	it('escapes alert text into the row markup', () => {
		const row = alertRow(alerts[0]!);
		expect(row.key).toBe('NodeDown:n1');
		expect(row.where).toBe('kube-system');
		const html = alertRowHtml(row);
		expect(html).toContain('node &lt;b&gt;gone&lt;/b&gt;');
		expect(html).not.toContain('<b>');
	});
});

describe('grafanaView', () => {
	it('maps service states to frames', () => {
		expect(grafanaView('authenticated')).toBe('ready');
		expect(grafanaView('forbidden')).toBe('forbidden');
		expect(grafanaView('loading')).toBe('loading');
	});
});
