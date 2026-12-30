import type { IconName } from '../icons/paths';

export type NavVisibility = 'auth' | 'staff';

/** A key from the registry shared with the native app (`components/icons/paths.ts`). */
export type NavIcon = IconName;

export interface DashboardNavItem {
	label: string;
	href: string;
	/** Gates the link via `data-auth-visibility`; omit = always visible. */
	visibility?: NavVisibility;
	icon?: NavIcon;
	/** One-line blurb for card renderings (unused by the rail). */
	copy?: string;
}

export interface DashboardNavGroup {
	label: string;
	items: DashboardNavItem[];
	visibility?: NavVisibility;
	/** Group landing page; breadcrumb links the group crumb here when set. */
	href?: string;
	/** Shared by the group's cards (unused by the rail). */
	icon?: NavIcon;
	/** Section eyebrow for card renderings (unused by the rail). */
	eyebrow?: string;
}

export type DashboardNavEntry = DashboardNavItem | DashboardNavGroup;

export interface BreadcrumbCrumb {
	label: string;
	href: string;
}

export const DASHBOARD_ROOT: DashboardNavItem = {
	label: 'Dashboard',
	href: '/dashboard/',
};

export const DASHBOARD_NAV: DashboardNavEntry[] = [
	{
		label: 'General',
		icon: 'home',
		items: [
			{
				label: 'Overview',
				href: '/dashboard/',
				copy: 'Service status at a glance',
				icon: 'dashboard',
			},
			{
				label: 'Account',
				href: '/dashboard/account/',
				copy: 'Profile, wallet and forum posts',
				icon: 'user',
			},
			{
				label: 'Chat',
				href: '/chat/',
				copy: 'Talk to the community',
				icon: 'message',
			},
			{
				label: 'Mail',
				href: '/dashboard/mail/',
				copy: 'Your herbmail inbox',
				icon: 'inbox',
			},
			{
				label: 'Agents',
				href: '/dashboard/agents/',
				copy: 'Discord, GitHub and IRC bots',
				icon: 'bot',
			},
			{
				label: 'API',
				href: '/dashboard/api/',
				copy: 'Live OpenAPI reference',
				icon: 'code',
			},
		],
	},
	{
		label: 'Forum',
		icon: 'messages',
		items: [
			{
				label: 'All threads',
				href: '/forum/',
				copy: 'What people are talking about',
				icon: 'messages',
			},
			{
				label: 'New thread',
				href: '/forum/compose',
				copy: 'Start a conversation',
				icon: 'pen',
			},
			{
				label: 'Tags',
				href: '/forum/tags',
				copy: 'Every tag in use',
				icon: 'tag',
			},
		],
	},
	{
		label: 'Infrastructure',
		icon: 'server',
		visibility: 'staff',
		href: '/dashboard/infrastructure/',
		items: [
			{
				label: 'Portal',
				href: '/dashboard/portal/',
				copy: 'Every dashboard in one place',
				icon: 'compass',
			},
			{
				label: 'Argo',
				href: '/dashboard/argo/',
				copy: 'Deployments, sync and health',
				icon: 'gitBranch',
			},
			{
				label: 'Edge',
				href: '/dashboard/edge/',
				copy: 'Edge function health',
				icon: 'zap',
			},
			{
				label: 'Storage',
				href: '/dashboard/storage/',
				copy: 'Longhorn volumes and disks',
				icon: 'hardDrive',
			},
			{
				label: 'Machines',
				href: '/dashboard/vm/',
				copy: 'KubeVirt VMs and win-2-gmktec',
				icon: 'server',
			},
			{
				label: 'Work queue',
				href: '/dashboard/agents/queue/',
				copy: 'Agent tasks and the machines that take them',
				icon: 'kanban',
			},
			{
				label: 'IDE',
				href: '/dashboard/ide/',
				copy: 'Python in Firecracker microVMs',
				icon: 'terminal',
			},
			{
				label: 'ClickHouse',
				href: '/dashboard/clickhouse/',
				copy: 'Cluster logs and analytics',
				icon: 'database',
			},
			{
				label: 'Frontend health',
				href: '/dashboard/telemetry/',
				copy: 'Browser errors and page speed',
				icon: 'activity',
			},
			{
				label: 'Cube',
				href: '/dashboard/cube/',
				copy: 'Semantic-layer metrics',
				icon: 'cube',
			},
			{
				label: 'Grafana',
				href: '/dashboard/grafana/',
				copy: 'Cluster metrics and alerts',
				icon: 'chart',
			},
			{
				label: 'Forgejo',
				href: '/dashboard/forgejo/',
				copy: 'Git hosting',
				icon: 'gitFork',
			},
			{
				label: 'Workflows',
				href: '/dashboard/workflows/',
				copy: 'Windmill scripts and microVMs',
				icon: 'workflow',
			},
		],
	},
	{
		label: 'Store',
		icon: 'store',
		visibility: 'auth',
		href: '/store/',
		items: [
			{
				label: 'Orders',
				href: '/dashboard/orders/',
				copy: 'Receipts and shipped orders',
				icon: 'bag',
			},
			{
				label: 'Inventory',
				href: '/dashboard/inventory/',
				copy: 'Items you own',
				icon: 'cube',
			},
			{
				label: 'Marketplace',
				href: '/dashboard/market/',
				copy: 'Your listings and bids',
				icon: 'cart',
			},
		],
	},
	{
		label: 'Insights',
		icon: 'lightbulb',
		eyebrow: 'Reports',
		items: [
			{
				label: 'Kanban',
				href: '/dashboard/kanban/',
				copy: 'GitLab issues by status',
				icon: 'kanban',
			},
			{
				label: 'Dependency Graph',
				href: '/graph/',
				copy: 'How the projects build on each other',
				icon: 'graph',
			},
			{
				label: 'Security',
				href: '/dashboard/security/',
				copy: 'Advisories, versions and the workspace report',
				icon: 'shield',
			},
			{
				label: 'CI Health',
				href: '/dashboard/ci-health/',
				copy: 'Runners and pipeline health',
				icon: 'activity',
			},
			{
				label: 'Activity',
				href: '/dashboard/activity/',
				copy: 'Who shipped what',
				icon: 'users',
			},
			{
				label: 'Releases',
				href: '/dashboard/releases/',
				copy: 'Versions against git tags',
				icon: 'tag',
			},
		],
	},
	{
		label: 'Media',
		icon: 'tv',
		href: '/media/',
		items: [
			{
				label: 'Music',
				href: '/media/music/',
				copy: 'The jukebox',
				icon: 'music',
			},
			{
				label: 'Reel',
				href: '/media/reel/',
				copy: 'Find, fetch and stream',
				icon: 'video',
				visibility: 'staff',
			},
			{
				label: 'Live channel',
				href: '/media/live/',
				copy: 'Finished reels, back to back',
				icon: 'radio',
				visibility: 'staff',
			},
		],
	},
	{
		label: 'GameOps',
		icon: 'gamepad',
		visibility: 'staff',
		href: '/dashboard/gameops/',
		items: [
			{
				label: 'ChuckRPG',
				href: '/dashboard/gameops/rows/',
				copy: 'ROWS game services',
				icon: 'gamepad',
			},
			{
				label: 'Minecraft',
				href: '/dashboard/gameops/mc/',
				copy: 'Minecraft server',
				icon: 'pickaxe',
			},
			{
				label: 'win-2-gmktec',
				href: '/dashboard/vm/win-2-gmktec/',
				copy: 'Play the GMKtec in the browser',
				icon: 'cast',
			},
		],
	},
];

const isGroup = (entry: DashboardNavEntry): entry is DashboardNavGroup =>
	(entry as DashboardNavGroup).items !== undefined;

const normalize = (path: string): string => {
	if (!path) return '/';
	const trimmed = path.split('?')[0].split('#')[0];
	return trimmed.endsWith('/') ? trimmed : `${trimmed}/`;
};

export const isActiveIn = (
	rootHref: string,
	pathname: string,
	href: string,
): boolean => {
	const a = normalize(pathname);
	const b = normalize(href);
	if (a === b) return true;
	if (b === normalize(rootHref)) return false;
	return a.startsWith(b);
};

export const isActive = (pathname: string, href: string): boolean =>
	isActiveIn(DASHBOARD_ROOT.href, pathname, href);

const flatItems = (): DashboardNavItem[] => {
	const items: DashboardNavItem[] = [];
	for (const entry of DASHBOARD_NAV) {
		if (isGroup(entry)) items.push(...entry.items);
		else items.push(entry);
	}
	return items;
};

export interface ActiveMatch {
	item: DashboardNavItem;
	group?: DashboardNavGroup;
}

export const findActiveIn = (
	nav: DashboardNavEntry[],
	rootHref: string,
	pathname: string,
): ActiveMatch | undefined => {
	const path = normalize(pathname);
	let best: ActiveMatch | undefined;
	let bestLen = -1;
	for (const entry of nav) {
		if (isGroup(entry)) {
			for (const item of entry.items) {
				if (
					isActiveIn(rootHref, path, item.href) &&
					item.href.length > bestLen
				) {
					best = { item, group: entry };
					bestLen = item.href.length;
				}
			}
		} else if (
			isActiveIn(rootHref, path, entry.href) &&
			entry.href.length > bestLen
		) {
			best = { item: entry };
			bestLen = entry.href.length;
		}
	}
	return best;
};

export const findActive = (pathname: string): ActiveMatch | undefined =>
	findActiveIn(DASHBOARD_NAV, DASHBOARD_ROOT.href, pathname);

export const buildBreadcrumbIn = (
	nav: DashboardNavEntry[],
	root: DashboardNavItem,
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs: BreadcrumbCrumb[] = [root];
	const path = normalize(pathname);
	if (path === normalize(root.href)) return crumbs;
	for (const entry of nav) {
		if (isGroup(entry) && entry.href && normalize(entry.href) === path) {
			crumbs.push({ label: entry.label, href: entry.href });
			return crumbs;
		}
	}
	const match = findActiveIn(nav, root.href, pathname);
	if (!match) return crumbs;
	if (match.item.href === root.href) return crumbs;
	if (match.group) {
		crumbs.push({
			label: match.group.label,
			href: match.group.href ?? match.item.href,
		});
	}
	crumbs.push({ label: match.item.label, href: match.item.href });
	return crumbs;
};

export const buildBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(DASHBOARD_NAV, DASHBOARD_ROOT, pathname);

export { isGroup, flatItems };
