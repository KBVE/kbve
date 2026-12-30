import { describe, expect, it } from 'vitest';
import {
	fnHealth,
	fnRowHtml,
	median,
	sortFns,
	tileValues,
	type EdgeFn,
} from './edgeView';

const fn = (
	name: string,
	p: 'ok' | 'error',
	d: 'ok' | 'error',
	ms = 50,
): EdgeFn => ({
	name,
	label: name,
	description: `<${name}>`,
	proxy: { status: p, ms },
	direct: { status: d, ms },
});

describe('edgeView', () => {
	it('grades a function by its two checks', () => {
		expect(fnHealth(fn('a', 'ok', 'ok'))).toBe('up');
		expect(fnHealth(fn('a', 'ok', 'error'))).toBe('degraded');
		expect(fnHealth(fn('a', 'error', 'error'))).toBe('down');
	});

	it('sorts problems first', () => {
		expect(
			sortFns([
				fn('b', 'ok', 'ok'),
				fn('a', 'error', 'error'),
				fn('c', 'ok', 'error'),
			]).map((f) => f.name),
		).toEqual(['a', 'c', 'b']);
	});

	it('tiles count states and take the median proxy latency', () => {
		expect(median([30, 10, 20])).toBe(20);
		const t = tileValues(
			[
				fn('a', 'ok', 'ok', 10),
				fn('b', 'error', 'ok', 30),
				fn('c', 'ok', 'ok', 20),
			],
			'0.1.55',
		);
		expect(t.up.value).toBe('2/3');
		expect(t.degraded).toEqual({ value: '1', tone: 'warn' });
		expect(t.latency.value).toBe('20 ms');
		expect(t.version.value).toBe('v0.1.55');
		expect(tileValues(null, null).total.value).toBe('—');
	});

	it('escapes descriptions', () => {
		expect(fnRowHtml(fn('x', 'ok', 'ok'))).toContain('&lt;x&gt;');
	});
});
