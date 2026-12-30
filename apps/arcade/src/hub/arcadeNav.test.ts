import { ARCADE_NAV, ARCADE_ROOT, buildArcadeBreadcrumb } from './arcadeNav';
import type { NavHelpers } from './arcadeNav';

const helpers: NavHelpers = {
	buildBreadcrumbIn: (_nav, root) => [{ ...root }],
	findActiveIn: (nav, _root, pathname) => {
		for (const group of nav)
			for (const item of group.items)
				if (pathname.startsWith(item.href)) return { item };
		return undefined;
	},
};

describe('arcade nav', () => {
	it('groups live games before beta', () => {
		expect(ARCADE_NAV.map((g) => g.label)).toEqual(['Play now', 'In beta']);
	});

	it('leaves entries that point at the hub out of the rail', () => {
		const hrefs = ARCADE_NAV.flatMap((g) => g.items.map((i) => i.href));
		expect(hrefs).not.toContain(ARCADE_ROOT.href);
	});

	it('gives the hub a single crumb', () => {
		expect(buildArcadeBreadcrumb('/arcade/', helpers)).toEqual([
			ARCADE_ROOT,
		]);
	});

	it('names a page below a game from its path', () => {
		const crumbs = buildArcadeBreadcrumb('/arcade/tactics/help/', helpers);
		expect(crumbs.at(-1)).toEqual({
			label: 'Help',
			href: '/arcade/tactics/help/',
		});
	});
});
