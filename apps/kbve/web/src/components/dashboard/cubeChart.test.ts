import { describe, expect, it } from 'vitest';
import { H, columnLayout, columnsSvg, tipHtml } from './cubeChart';
import { logStack } from './cubeView';

const day = (d: number) => `2026-11-${String(d).padStart(2, '0')}T00:00:00.000`;
const stack = logStack(
	[
		{ 'ch_logs.timestamp.day': day(1), 'ch_logs.level': 'error', 'ch_logs.count': 10 },
		{ 'ch_logs.timestamp.day': day(1), 'ch_logs.level': 'info', 'ch_logs.count': 30 },
		{ 'ch_logs.timestamp.day': day(2), 'ch_logs.level': 'info', 'ch_logs.count': 80 },
		{ 'ch_logs.timestamp.day': day(3), 'ch_logs.level': 'warn', 'ch_logs.count': 5 },
	],
	'day',
);

describe('cubeChart', () => {
	it('scales the axis from zero to cover the tallest column', () => {
		const L = columnLayout(stack, 600);
		expect(L.ticks[0]).toBe(0);
		expect(L.ticks[L.ticks.length - 1]).toBeGreaterThanOrEqual(80);
		expect(L.y(0)).toBe(H - 24);
		expect(L.band * 3).toBeCloseTo(600 - L.left - 12);
	});

	it('stacks one rect per non-zero level with errors on the baseline', () => {
		const L = columnLayout(stack, 600);
		const svg = columnsSvg(stack, L, 'day', 'Log lines');
		expect(svg.match(/class="cb-chart__seg"/g)).toHaveLength(4);
		expect(svg.indexOf('data-level="error"')).toBeLessThan(svg.indexOf('data-level="info"'));
		expect(svg).toContain('aria-label="Log lines"');
		expect(svg).toContain('>Nov 1<');
		expect(svg).toContain('>Nov 3<');
	});

	it('tooltip breaks a bucket down by level', () => {
		const html = tipHtml(stack, 0, 'day');
		expect(html).toContain('<strong>40</strong>');
		expect(html).toContain('data-level="warn"');
		expect(html).toContain('Nov 1');
	});
});
