// @vitest-environment node
import { expect, it } from 'vitest';
import { readFeed } from './dashboardFeed';

it('reads a committed feed, and is nothing for one that is not there or not that shape', () => {
	expect(readFeed('security', (raw) => typeof raw)).toBe('object');
	expect(readFeed('no-such-feed', (raw) => raw)).toBeNull();
	expect(
		readFeed('security', () => {
			throw new Error('shape');
		}),
	).toBeNull();
});
