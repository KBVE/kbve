import type { IconName } from '../icons/Icon';
import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn, findActiveIn } from '../dashboard/dashboardNav';

export const ITEM_ROOT: DashboardNavItem = {
	label: 'Item Database',
	href: '/itemdb/',
};

interface RarityMeta {
	key: string;
	label: string;
	eyebrow: string;
	icon: IconName;
}

export const RARITY_META: RarityMeta[] = [
	{
		key: 'mythic',
		label: 'Mythic',
		eyebrow: 'Tier VI',
		icon: 'sparkles',
	},
	{
		key: 'legendary',
		label: 'Legendary',
		eyebrow: 'Tier V',
		icon: 'crown',
	},
	{
		key: 'epic',
		label: 'Epic',
		eyebrow: 'Tier IV',
		icon: 'gem',
	},
	{
		key: 'rare',
		label: 'Rare',
		eyebrow: 'Tier III',
		icon: 'diamond',
	},
	{
		key: 'uncommon',
		label: 'Uncommon',
		eyebrow: 'Tier II',
		icon: 'star',
	},
	{
		key: 'common',
		label: 'Common',
		eyebrow: 'Tier I',
		icon: 'circle',
	},
];

interface ItemEntry {
	id: string;
	data: { name?: string; rarity?: string; key?: number };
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

export const buildItemNav = (entries: ItemEntry[]): DashboardNavGroup[] => {
	const buckets = new Map<string, DashboardNavItem[]>();

	for (const entry of entries) {
		if (isIndex(entry.id) || entry.data.key === 0) continue;
		const slug = slugOf(entry.id);
		const rarity = entry.data.rarity ?? 'common';
		const item: DashboardNavItem = {
			label: entry.data.name ?? titleCase(slug),
			href: `/itemdb/${slug}/`,
		};
		const list = buckets.get(rarity);
		if (list) list.push(item);
		else buckets.set(rarity, [item]);
	}

	const groups: DashboardNavGroup[] = [];
	for (const meta of RARITY_META) {
		const items = buckets.get(meta.key);
		if (!items || !items.length) continue;
		items.sort((a, b) => a.label.localeCompare(b.label));
		groups.push({
			label: meta.label,
			eyebrow: meta.eyebrow,
			href: `/itemdb/#${meta.key}`,
			icon: meta.icon,
			items,
		});
	}

	return groups;
};

export const buildItemBreadcrumb = (
	nav: DashboardNavGroup[],
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs = buildBreadcrumbIn(nav, ITEM_ROOT, pathname);
	const match = findActiveIn(nav, ITEM_ROOT.href, pathname);
	const path = normalize(pathname);
	if (match && normalize(match.item.href) !== path) {
		const leaf = path.replace(/\/$/, '').split('/').pop() ?? '';
		if (leaf) crumbs.push({ label: titleCase(leaf), href: path });
	}
	return crumbs;
};
