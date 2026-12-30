import { flatItems, type DashboardNavItem } from './dashboardNav';

const ORDER = ['account', 'chat', 'mail', 'orders', 'inventory', 'market'];

/** What a member has here, in the rail's own words. */
export const memberLinks: DashboardNavItem[] = ORDER.map((slug) => {
	const item = flatItems().find((i) => i.href.endsWith(`/${slug}/`));
	if (!item) throw new Error(`no dashboard page for ${slug}`);
	return item;
});
