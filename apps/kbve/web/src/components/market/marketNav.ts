import type {
	BreadcrumbCrumb,
	DashboardNavEntry,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn } from '../dashboard/dashboardNav';

export const STORE_ROOT: DashboardNavItem = { label: 'Store', href: '/store/' };
export const MARKET_ROOT: DashboardNavItem = {
	label: 'Marketplace',
	href: '/market/',
};
export const STORE_ADMIN_ROOT: DashboardNavItem = {
	label: 'Store Admin',
	href: '/dashboard/store/',
};
export const MARKET_PROFILE_ROOT: DashboardNavItem = {
	label: 'My Marketplace',
	href: '/dashboard/market/',
};

export const MARKET_NAV: DashboardNavEntry[] = [
	{
		label: 'Commerce',
		eyebrow: 'Buy & trade',
		href: '/store/',
		icon: 'store',
		items: [
			{
				label: 'Store',
				href: '/store/',
				icon: 'store',
				copy: 'Spend credits on collectibles.',
			},
			{
				label: 'Marketplace',
				href: '/market/',
				icon: 'cart',
				copy: 'Player listings settled in KHash.',
			},
		],
	},
	{
		label: 'Wallet',
		visibility: 'auth',
		href: '/dashboard/account/',
		icon: 'wallet',
		items: [
			{
				label: 'Account & Credits',
				href: '/dashboard/account/',
				icon: 'creditCard',
			},
			{
				label: 'Orders',
				href: '/dashboard/orders/',
				icon: 'bag',
				copy: 'Receipts and shipped orders.',
			},
			{
				label: 'Inventory',
				href: '/dashboard/inventory/',
				icon: 'cube',
				copy: 'Everything you own.',
			},
		],
	},
	{
		label: 'Manage',
		visibility: 'auth',
		href: '/dashboard/market/',
		icon: 'settings',
		items: [
			{
				label: 'My Marketplace',
				href: '/dashboard/market/',
				icon: 'store',
				copy: 'Your listings, bids, and watchlist.',
			},
			{
				label: 'My Contracts',
				href: '/market/contracts/',
				icon: 'briefcase',
				copy: 'Paid work held in escrow, by milestone.',
			},
			{
				label: 'Store Admin',
				href: '/dashboard/store/',
				icon: 'briefcase',
				copy: 'Staff catalog + order queue.',
				visibility: 'staff',
			},
		],
	},
];

export const buildStoreBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(MARKET_NAV, STORE_ROOT, pathname);

export const buildMarketBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(MARKET_NAV, MARKET_ROOT, pathname);

export const buildStoreAdminBreadcrumb = (
	pathname: string,
): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(MARKET_NAV, STORE_ADMIN_ROOT, pathname);

export const buildMarketProfileBreadcrumb = (
	pathname: string,
): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(MARKET_NAV, MARKET_PROFILE_ROOT, pathname);
