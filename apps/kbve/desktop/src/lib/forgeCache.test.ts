import { describe, expect, it, vi } from 'vitest';
import { fetchedAgo, loadCached } from './forgeCache';

describe('forgeCache', () => {
	it('says how long ago a list was fetched', () => {
		vi.useFakeTimers();
		vi.setSystemTime(new Date('2026-12-14T12:00:00Z'));
		expect(fetchedAgo(null)).toBe('');
		expect(fetchedAgo('2026-12-14T11:59:50Z')).toBe('just now');
		expect(fetchedAgo('2026-12-14T11:45:00Z')).toBe('15m ago');
		expect(fetchedAgo('2026-12-14T09:00:00Z')).toBe('3h ago');
		expect(fetchedAgo('2026-12-11T12:00:00Z')).toBe('3d ago');
		vi.useRealTimers();
	});

	it('reads nothing rather than throwing when the store is unavailable', async () => {
		await expect(loadCached('issues', 'kbve/workspace')).resolves.toBeNull();
	});
});
