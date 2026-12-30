import { describe, expect, it } from 'vitest';
import { DASHBOARD_NAV, flatItems, isGroup } from '../dashboard/dashboardNav';
import { dashboardNav, type NavNode } from './dashboardMenu';

const links = (nodes: NavNode[]): string[] =>
	nodes.flatMap((n) => [...(n.link ? [n.link] : []), ...links(n.items ?? [])]);

describe('the dashboard menu', () => {
	it('carries every rail link under the rail group', () => {
		expect(new Set(links(dashboardNav))).toEqual(
			new Set([
				...flatItems().map((i) => i.href),
				...DASHBOARD_NAV.flatMap((e) => (isGroup(e) && e.href ? [e.href] : [])),
			]),
		);
		expect(dashboardNav.map((n) => n.label)).toEqual(
			DASHBOARD_NAV.map((e) => e.label),
		);
	});

	it('keeps staff groups and rows staff', () => {
		const infra = dashboardNav.find((n) => n.label === 'Infrastructure');
		expect(infra?.staff).toBe(true);
		const reel = dashboardNav
			.find((n) => n.label === 'Media')
			?.items?.find((n) => n.label === 'Reel');
		expect(reel?.staff).toBe(true);
	});

	it('opens a group with its landing page', () => {
		const media = dashboardNav.find((n) => n.label === 'Media');
		expect(media?.items?.[0]).toEqual({ label: 'Overview', link: '/media/' });
	});
});
