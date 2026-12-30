import {
	DASHBOARD_NAV,
	isGroup,
	type DashboardNavItem,
} from '../dashboard/dashboardNav';

export interface NavNode {
	label: string;
	link?: string;
	staff?: boolean;
	items?: NavNode[];
}

const link = (item: DashboardNavItem): NavNode => ({
	label: item.label,
	link: item.href,
	...(item.visibility === 'staff' && { staff: true }),
});

/** The header's dashboard menu is the rail's groups, so the two never drift. */
export const dashboardNav: NavNode[] = DASHBOARD_NAV.map((entry) => {
	if (!isGroup(entry)) return link(entry);
	const landing =
		entry.href && !entry.items.some((i) => i.href === entry.href)
			? [{ label: 'Overview', link: entry.href }]
			: [];
	return {
		label: entry.label,
		...(entry.visibility === 'staff' && { staff: true }),
		items: [...landing, ...entry.items.map(link)],
	};
});

export const appsNav: NavNode[] = [
	{ label: 'Applications', link: '/application/' },
	{ label: 'Theory', link: '/theory/' },
	{ label: 'Projects', link: '/project/' },
	{ label: 'API', link: '/api/' },
];

export const gamingNav: NavNode[] = [
	{ label: 'Gaming', link: '/gaming/' },
	{ label: 'Arcade', link: '/arcade/' },
	{ label: 'Minecraft', link: '/mc/' },
	{ label: 'OSRS', link: '/osrs/' },
	{
		label: 'Databases',
		items: [
			{ label: 'ItemDB', link: '/itemdb/' },
			{ label: 'NpcDB', link: '/npcdb/' },
			{ label: 'QuestDB', link: '/questdb/' },
			{ label: 'SpellDB', link: '/spelldb/' },
		],
	},
];
