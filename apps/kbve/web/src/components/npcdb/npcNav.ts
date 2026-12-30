import type { IconName } from '../icons/Icon';
import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn, findActiveIn } from '../dashboard/dashboardNav';

export const NPC_ROOT: DashboardNavItem = {
	label: 'NPC Database',
	href: '/npcdb/',
};

interface FamilyMeta {
	key: string;
	label: string;
	eyebrow: string;
	icon: IconName;
}

export const FAMILY_META: FamilyMeta[] = [
	{
		key: 'humanoid',
		label: 'Humanoid',
		eyebrow: 'Faction',
		icon: 'user',
	},
	{
		key: 'beast',
		label: 'Beast',
		eyebrow: 'Wildlife',
		icon: 'paw',
	},
	{
		key: 'undead',
		label: 'Undead',
		eyebrow: 'Necrotic',
		icon: 'skull',
	},
	{
		key: 'construct',
		label: 'Construct',
		eyebrow: 'Assembled',
		icon: 'brickWall',
	},
	{
		key: 'mechanical',
		label: 'Mechanical',
		eyebrow: 'Machine',
		icon: 'cog',
	},
	{
		key: 'elemental',
		label: 'Elemental',
		eyebrow: 'Primordial',
		icon: 'wind',
	},
	{
		key: 'spirit',
		label: 'Spirit',
		eyebrow: 'Ethereal',
		icon: 'ghost',
	},
	{
		key: 'demon',
		label: 'Demon',
		eyebrow: 'Infernal',
		icon: 'flame',
	},
	{
		key: 'dragon',
		label: 'Dragon',
		eyebrow: 'Wyrm',
		icon: 'egg',
	},
	{
		key: 'aberration',
		label: 'Aberration',
		eyebrow: 'Voidborn',
		icon: 'eye',
	},
	{
		key: 'plant',
		label: 'Plant',
		eyebrow: 'Flora',
		icon: 'leaf',
	},
];

const FAMILY_OTHER: FamilyMeta = {
	key: 'unspecified',
	label: 'Other',
	eyebrow: 'Unsorted',
	icon: 'help',
};

interface NpcEntry {
	id: string;
	data: { name?: string; family?: string; drafted?: boolean };
}

const titleCase = (value: string): string =>
	value.replace(/[-_]/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());

const normalize = (path: string): string => {
	const trimmed = path.split('?')[0].split('#')[0];
	return trimmed.endsWith('/') ? trimmed : `${trimmed}/`;
};

const slugOf = (id: string): string => id.replace(/\.(mdx|md)$/i, '');

const isIndex = (id: string): boolean =>
	id === 'index' || slugOf(id) === 'index';

export const buildNpcNav = (entries: NpcEntry[]): DashboardNavGroup[] => {
	const buckets = new Map<string, DashboardNavItem[]>();

	for (const entry of entries) {
		if (isIndex(entry.id) || entry.data.drafted === true) continue;
		const slug = slugOf(entry.id);
		const family = entry.data.family ?? 'unspecified';
		const item: DashboardNavItem = {
			label: entry.data.name ?? titleCase(slug),
			href: `/npcdb/${slug}/`,
		};
		const list = buckets.get(family);
		if (list) list.push(item);
		else buckets.set(family, [item]);
	}

	const order = [...FAMILY_META, FAMILY_OTHER];
	const groups: DashboardNavGroup[] = [];

	for (const meta of order) {
		const items = buckets.get(meta.key);
		if (!items || !items.length) continue;
		items.sort((a, b) => a.label.localeCompare(b.label));
		groups.push({
			label: meta.label,
			eyebrow: meta.eyebrow,
			href: `/npcdb/#${meta.key}`,
			icon: meta.icon,
			items,
		});
	}

	return groups;
};

export const buildNpcBreadcrumb = (
	nav: DashboardNavGroup[],
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs = buildBreadcrumbIn(nav, NPC_ROOT, pathname);
	const match = findActiveIn(nav, NPC_ROOT.href, pathname);
	const path = normalize(pathname);
	if (match && normalize(match.item.href) !== path) {
		const leaf = path.replace(/\/$/, '').split('/').pop() ?? '';
		if (leaf) crumbs.push({ label: titleCase(leaf), href: path });
	}
	return crumbs;
};
