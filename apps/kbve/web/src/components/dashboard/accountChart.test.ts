import { describe, expect, it } from 'vitest';
import { chartPoints, chartSummary, chartSvg, layout, niceTicks } from './accountChart';
import type { CurrencyKindValue } from '@kbve/proto/wallet-schema';
import type { LedgerRow } from './accountView';

const row = (id: number, cur: CurrencyKindValue, delta: number, after: number, day: number): LedgerRow => ({
	ledger_id: id,
	currency: cur,
	delta,
	balance_after: after,
	source_kind: 'reward',
	reason: null,
	ref_type: null,
	ref_id: null,
	created_at: `2026-11-${String(day).padStart(2, '0')}T00:00:00Z`,
});

const rows = [
	row(3, 'credits', -50, 1150, 3),
	row(9, 'khash', 2, 2, 3),
	row(1, 'credits', 1000, 1000, 1),
	row(2, 'credits', 200, 1200, 2),
];

describe('accountChart', () => {
	it('keeps one currency, oldest first', () => {
		expect(chartPoints(rows, 'credits').map((p) => p.v)).toEqual([1000, 1200, 1150]);
	});

	it('picks whole-unit ticks that cover the range', () => {
		const t = niceTicks(1000, 1200);
		expect(t[0]).toBeLessThanOrEqual(1000);
		expect(t[t.length - 1]).toBeGreaterThanOrEqual(1200);
		expect(niceTicks(2, 3).every(Number.isInteger)).toBe(true);
		expect(niceTicks(5, 5).length).toBeGreaterThan(1);
	});

	it('sums the change across the window, first entry included', () => {
		expect(chartSummary(chartPoints(rows, 'credits'), 'credits')).toMatch(
			/^1,150 credits now, \+1,150 across 3 entries since/,
		);
	});

	it('draws a step line that runs on to now', () => {
		const pts = chartPoints(rows, 'credits');
		const L = layout(pts, 600, Date.parse('2026-11-10T00:00:00Z'));
		expect(L.x(pts[0]!.t)).toBe(L.left);
		const svg = chartSvg(pts, L, 'credits');
		expect(svg).toContain('class="ac-chart__line"');
		expect(svg).toMatch(/H588\.0"\/>/);
		expect(svg).toContain('aria-label="credits balance over 3 entries, now 1,150"');
	});
});
