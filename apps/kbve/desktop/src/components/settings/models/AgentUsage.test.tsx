import { describe, expect, it } from 'vitest';
import { untilText } from './AgentUsage';

describe('untilText', () => {
	const now = Date.parse('2026-12-15T12:00:00Z');
	it('reads a reset in minutes, hours or days', () => {
		expect(untilText('2026-12-15T12:30:00Z', now)).toBe('resets in 30m');
		expect(untilText('2026-12-15T14:15:00Z', now)).toBe('resets in 2h 15m');
		expect(untilText('2026-12-22T04:00:00Z', now)).toBe('resets in 7 days');
		expect(untilText('2026-12-15T11:00:00Z', now)).toBe('resets now');
		expect(untilText(null, now)).toBe('');
	});
});
