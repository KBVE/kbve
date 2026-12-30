import { describe, expect, it } from 'vitest';
import { platformView } from './platformView';

const feed = {
	schema: 1,
	generated_at: '2026-11-25T00:00:00Z',
	items: [
		{ name: 'b', current: '1.0.0', latest: '1.0.1', behind: 'patch', patch: null },
		{ name: 'ok', current: '1.0.0', latest: '1.0.0', behind: null, patch: null },
		{ name: 'a', current: '1.0.0', latest: '2.0.0', behind: 'major', patch: '1.0.4' },
		{ name: 'half', current: '1.0.0' },
	],
	unread: ['c', 3],
};

describe('platformView', () => {
	it('puts what is furthest behind first and drops what it cannot read', () => {
		const v = platformView(feed)!;
		expect(v.items.map((i) => i.name)).toEqual(['a', 'b', 'ok']);
		expect(v.behind).toEqual({ major: 1, minor: 0, patch: 1 });
		expect(v.total).toBe(3);
		expect(v.unread).toEqual(['c']);
	});

	it('is nothing for another shape', () => {
		for (const raw of [null, {}, { ...feed, schema: 2 }, { ...feed, items: 1 }]) expect(platformView(raw)).toBeNull();
	});
});
