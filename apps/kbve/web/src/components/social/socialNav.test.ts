import { describe, expect, it } from 'vitest';

import { COMMUNITY_RAIL_SLUGS, buildGitBreadcrumb } from './socialNav';

const labels = (path: string) => buildGitBreadcrumb(path).map((c) => c.label);

describe('buildGitBreadcrumb', () => {
	it('places the published repos under Community, Open source', () => {
		expect(labels('/git/')).toEqual(['Community', 'Open source', 'Source']);
	});

	it('names the repo, then only the page within it', () => {
		expect(labels('/git/kbve/proto/')).toEqual([
			'Community',
			'Open source',
			'Source',
			'kbve/proto',
		]);
		const file = buildGitBreadcrumb('/git/kbve/proto/kbve/item/v1/item.proto/');
		expect(file.at(-1)).toEqual({
			label: 'item.proto',
			href: '/git/kbve/proto/kbve/item/v1/item.proto/',
		});
		expect(labels('/git/kbve/proto/-/history/').at(-1)).toBe('History');
	});

	it('keeps /git/ off the Community rail, which it lays out itself', () => {
		expect(COMMUNITY_RAIL_SLUGS.has('/git/')).toBe(false);
		expect(COMMUNITY_RAIL_SLUGS.has('/discord/')).toBe(true);
	});
});
