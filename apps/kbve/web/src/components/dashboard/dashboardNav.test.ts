import { describe, it, expect } from 'vitest';
import { DASHBOARD_NAV, buildBreadcrumb, flatItems } from './dashboardNav';
import { buildApplicationBreadcrumb } from './applicationNav';
import { buildJournalBreadcrumb } from './journalNav';
import { memberLinks } from './memberLinks';
import { toStarlightEntries } from './starlightNav';

describe('dashboardNav', () => {
	it('claims no schedule for a group of weekly, daily and frozen pages', () => {
		expect(DASHBOARD_NAV.find((g) => g.label === 'Insights')).toMatchObject({ eyebrow: 'Reports' });
	});

	it('resolves a breadcrumb past the root for every navigable page', () => {
		// The gutter rail and the breadcrumb both read DASHBOARD_NAV, so a page
		// that ships without an entry here renders a lone "Dashboard" crumb and
		// no rail row — which is how /dashboard/orders/ and /dashboard/inventory/
		// went live unnavigable.
		for (const item of flatItems()) {
			const crumbs = buildBreadcrumb(item.href);
			if (item.href === '/dashboard/') {
				expect(crumbs).toHaveLength(1);
				continue;
			}
			expect(
				crumbs.length,
				`${item.href} resolved only to ${crumbs.map((c) => c.label).join(' / ')}`,
			).toBeGreaterThan(1);
			expect(crumbs[crumbs.length - 1]).toMatchObject({
				label: item.label,
				href: item.href,
			});
		}
	});

	it('gives the portal a trail under infrastructure', () => {
		expect(
			buildBreadcrumb('/dashboard/portal/').map((c) => c.label),
		).toEqual(['Dashboard', 'Infrastructure', 'Portal']);
	});

	it('places the store pages under their own group', () => {
		expect(
			buildBreadcrumb('/dashboard/orders/').map((c) => c.label),
		).toEqual(['Dashboard', 'Store', 'Orders']);
		expect(
			buildBreadcrumb('/dashboard/inventory/').map((c) => c.label),
		).toEqual(['Dashboard', 'Store', 'Inventory']);
	});

	it('keeps the media pages in the dashboard, hub included', () => {
		const trail = (path: string) =>
			buildBreadcrumb(path).map((c) => c.label);
		expect(trail('/media/')).toEqual(['Dashboard', 'Media']);
		expect(trail('/media/reel/')).toEqual(['Dashboard', 'Media', 'Reel']);
		expect(trail('/media/music/')).toEqual(['Dashboard', 'Media', 'Music']);
		expect(trail('/media/live/')).toEqual([
			'Dashboard',
			'Media',
			'Live channel',
		]);
	});

	it('opens media to everyone but its operator pages', () => {
		const media = DASHBOARD_NAV.find((e) => 'items' in e && e.label === 'Media');
		const items = media && 'items' in media ? media.items : [];
		expect(media && 'visibility' in media && media.visibility).toBeFalsy();
		expect(
			Object.fromEntries(items.map((i) => [i.label, i.visibility ?? 'all'])),
		).toEqual({ Music: 'all', Reel: 'staff', 'Live channel': 'staff' });
	});

	it('gates the store group behind auth rather than staff', () => {
		const store = DASHBOARD_NAV.find(
			(e) => 'items' in e && e.label === 'Store',
		);
		expect(store).toBeDefined();
		expect(store && 'visibility' in store && store.visibility).toBe('auth');
	});

	it('has no duplicate hrefs across groups', () => {
		const hrefs = flatItems().map((i) => i.href);
		expect(new Set(hrefs).size).toBe(hrefs.length);
	});

	it('crumbs a section hub as its root alone, not its first anchored group', () => {
		expect(buildApplicationBreadcrumb('/application/')).toHaveLength(1);
		expect(buildJournalBreadcrumb('/journal/')).toHaveLength(1);
	});
});

describe('toStarlightEntries', () => {
	const gateOf = (label: string) =>
		toStarlightEntries(DASHBOARD_NAV, '/dashboard/').find(
			(e) => e.label === label,
		)?.attrs?.['data-auth-visibility'];

	it('gates a group by who may see it', () => {
		expect(gateOf('Infrastructure')).toBe('staff');
		expect(gateOf('GameOps')).toBe('staff');
		expect(gateOf('Store')).toBe('auth');
		expect(gateOf('General')).toBeUndefined();
	});

	it('leaves the public reports to everyone, as the dashboard home does', () => {
		expect(gateOf('Insights')).toBeUndefined();
	});
});

describe('memberLinks', () => {
	it('are pages of the rail, none of them staff ones', () => {
		expect(memberLinks.map((l) => l.label)).toEqual([
			'Account',
			'Chat',
			'Mail',
			'Orders',
			'Inventory',
			'Marketplace',
		]);
		for (const l of memberLinks) {
			const group = DASHBOARD_NAV.find(
				(e) => 'items' in e && e.items.some((i) => i.href === l.href),
			);
			expect(group?.visibility, l.label).not.toBe('staff');
			expect(l.copy, l.label).toBeTruthy();
		}
	});
});
