import type { IconName } from '../icons/Icon';
import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn, findActiveIn } from '../dashboard/dashboardNav';

export const MAP_ROOT: DashboardNavItem = {
	label: 'Map Database',
	href: '/mapdb/',
};

interface TypeMeta {
	key: string;
	label: string;
	eyebrow: string;
	icon: IconName;
}

export const TYPE_META: TypeMeta[] = [
	{
		key: 'settlement',
		label: 'Settlements',
		eyebrow: 'Populated',
		icon: 'home',
	},
	{
		key: 'building',
		label: 'Buildings',
		eyebrow: 'Structures',
		icon: 'building',
	},
	{
		key: 'arena',
		label: 'Arenas',
		eyebrow: 'Combat',
		icon: 'swords',
	},
	{
		key: 'field',
		label: 'Battle Fields',
		eyebrow: 'War Sim',
		icon: 'shield',
	},
	{
		key: 'landmark',
		label: 'Landmarks',
		eyebrow: 'Points of interest',
		icon: 'landmark',
	},
	{
		key: 'resource_node',
		label: 'Resource Nodes',
		eyebrow: 'Harvestable',
		icon: 'pickaxe',
	},
	{
		key: 'npc_marker',
		label: 'NPC Markers',
		eyebrow: 'Spawns',
		icon: 'mapPin',
	},
	{
		key: 'prop',
		label: 'Props',
		eyebrow: 'Decor',
		icon: 'lamp',
	},
	{
		key: 'container',
		label: 'Containers',
		eyebrow: 'Storage',
		icon: 'package',
	},
	{
		key: 'crafting_station',
		label: 'Crafting Stations',
		eyebrow: 'Workbenches',
		icon: 'hammer',
	},
	{
		key: 'portal',
		label: 'Portals',
		eyebrow: 'Transit',
		icon: 'orbit',
	},
];

const FALLBACK_META: TypeMeta = {
	key: 'custom',
	label: 'Other',
	eyebrow: 'Unsorted',
	icon: 'help',
};

interface MapEntry {
	id: string;
	data: { name?: string; type?: string; drafted?: boolean };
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

export const buildMapNav = (entries: MapEntry[]): DashboardNavGroup[] => {
	const buckets = new Map<string, DashboardNavItem[]>();

	for (const entry of entries) {
		if (isIndex(entry.id) || entry.data.drafted === true) continue;
		const slug = slugOf(entry.id);
		const type = entry.data.type ?? 'custom';
		const item: DashboardNavItem = {
			label: entry.data.name ?? titleCase(slug),
			href: `/mapdb/${slug}/`,
		};
		const list = buckets.get(type);
		if (list) list.push(item);
		else buckets.set(type, [item]);
	}

	const order = [...TYPE_META, FALLBACK_META];
	const groups: DashboardNavGroup[] = [];

	for (const meta of order) {
		const items = buckets.get(meta.key);
		if (!items || !items.length) continue;
		items.sort((a, b) => a.label.localeCompare(b.label));
		groups.push({
			label: meta.label,
			eyebrow: meta.eyebrow,
			href: `/mapdb/#${meta.key}`,
			icon: meta.icon,
			items,
		});
	}

	return groups;
};

export const buildMapBreadcrumb = (
	nav: DashboardNavGroup[],
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs = buildBreadcrumbIn(nav, MAP_ROOT, pathname);
	const match = findActiveIn(nav, MAP_ROOT.href, pathname);
	const path = normalize(pathname);
	if (match && normalize(match.item.href) !== path) {
		const leaf = path.replace(/\/$/, '').split('/').pop() ?? '';
		if (leaf) crumbs.push({ label: titleCase(leaf), href: path });
	}
	return crumbs;
};
