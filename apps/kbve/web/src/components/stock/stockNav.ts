import type { IconName } from '../icons/Icon';
import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn, findActiveIn } from '../dashboard/dashboardNav';

export const STOCK_ROOT: DashboardNavItem = {
	label: 'Stock Analysis',
	href: '/stock/',
};

interface SectorMeta {
	key: string;
	label: string;
	eyebrow: string;
	icon: IconName;
}

export const SECTOR_META: SectorMeta[] = [
	{
		key: 'etf',
		label: 'ETFs & Funds',
		eyebrow: 'Basket',
		icon: 'pieChart',
	},
	{
		key: 'technology',
		label: 'Technology',
		eyebrow: 'Sector',
		icon: 'cpu',
	},
	{
		key: 'communication-services',
		label: 'Communication Services',
		eyebrow: 'Sector',
		icon: 'radio',
	},
	{
		key: 'consumer-discretionary',
		label: 'Consumer Discretionary',
		eyebrow: 'Sector',
		icon: 'bag',
	},
	{
		key: 'consumer-staples',
		label: 'Consumer Staples',
		eyebrow: 'Sector',
		icon: 'basket',
	},
	{
		key: 'financials',
		label: 'Financials',
		eyebrow: 'Sector',
		icon: 'landmark',
	},
	{
		key: 'health-care',
		label: 'Health Care',
		eyebrow: 'Sector',
		icon: 'heartPulse',
	},
	{
		key: 'industrials',
		label: 'Industrials',
		eyebrow: 'Sector',
		icon: 'factory',
	},
	{
		key: 'energy',
		label: 'Energy',
		eyebrow: 'Sector',
		icon: 'fuel',
	},
	{
		key: 'materials',
		label: 'Materials',
		eyebrow: 'Sector',
		icon: 'pickaxe',
	},
	{
		key: 'utilities',
		label: 'Utilities',
		eyebrow: 'Sector',
		icon: 'plugZap',
	},
	{
		key: 'real-estate',
		label: 'Real Estate',
		eyebrow: 'Sector',
		icon: 'building',
	},
];

const SECTOR_OTHER: SectorMeta = {
	key: 'unclassified',
	label: 'Unclassified',
	eyebrow: 'Unsorted',
	icon: 'help',
};

export interface StockNavEntry {
	id: string;
	data: {
		title?: string;
		draft?: boolean;
		sidebar?: { label?: string };
		stock?: { ticker?: string; sector?: string; name?: string };
	};
}

const titleCase = (value: string): string =>
	value.replace(/[-_]/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());

const normalize = (path: string): string => {
	const trimmed = path.split('?')[0].split('#')[0];
	return trimmed.endsWith('/') ? trimmed : `${trimmed}/`;
};

const slugOf = (id: string): string =>
	id.replace(/\.(mdx|md)$/i, '').replace(/^stock\//, '');

const sectorKey = (value: string | undefined): string =>
	value
		? value.trim().toLowerCase().replace(/&/g, '').replace(/\s+/g, '-')
		: SECTOR_OTHER.key;

export const buildStockNav = (
	entries: StockNavEntry[],
): DashboardNavGroup[] => {
	const buckets = new Map<string, DashboardNavItem[]>();

	for (const entry of entries) {
		const slug = slugOf(entry.id);
		if (!slug || slug === 'index' || entry.data.draft === true) continue;
		const key = sectorKey(entry.data.stock?.sector);
		const ticker = entry.data.stock?.ticker;
		const item: DashboardNavItem = {
			label:
				ticker ??
				entry.data.sidebar?.label ??
				entry.data.title ??
				slug.toUpperCase(),
			href: `/stock/${slug}/`,
			copy: entry.data.stock?.name ?? entry.data.title,
		};
		const list = buckets.get(key);
		if (list) list.push(item);
		else buckets.set(key, [item]);
	}

	const order = [...SECTOR_META, SECTOR_OTHER];
	const groups: DashboardNavGroup[] = [];

	for (const meta of order) {
		const items = buckets.get(meta.key);
		if (!items || !items.length) continue;
		items.sort((a, b) => a.label.localeCompare(b.label));
		groups.push({
			label: meta.label,
			eyebrow: meta.eyebrow,
			href: `/stock/#${meta.key}`,
			icon: meta.icon,
			items,
		});
	}

	return groups;
};

export const buildStockBreadcrumb = (
	nav: DashboardNavGroup[],
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs = buildBreadcrumbIn(nav, STOCK_ROOT, pathname);
	const match = findActiveIn(nav, STOCK_ROOT.href, pathname);
	const path = normalize(pathname);
	if (match && normalize(match.item.href) !== path) {
		const leaf = path.replace(/\/$/, '').split('/').pop() ?? '';
		if (leaf) crumbs.push({ label: titleCase(leaf), href: path });
	}
	return crumbs;
};
