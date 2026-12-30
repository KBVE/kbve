import {
	buildBreadcrumbIn,
	type BreadcrumbCrumb,
	type DashboardNavGroup,
	type DashboardNavItem,
} from '../dashboard/dashboardNav';

export const PALWORLD_ROOT: DashboardNavItem = {
	label: 'Palworld',
	href: '/palworld/',
};

export const PALWORLD_NAV: DashboardNavGroup[] = [
	{
		label: 'Server',
		eyebrow: 'Live',
		href: '/palworld/',
		icon: 'server',
		items: [
			{
				label: 'Overview',
				href: '/palworld/',
				icon: 'home',
				copy: 'Palworld server hub.',
			},
			{
				label: 'Map',
				href: '/palworld/map/',
				icon: 'map',
				copy: 'Interactive Palpagos Islands map.',
			},
			{
				label: 'Village Shop',
				href: '/palworld/palshop/village/',
				icon: 'store',
				copy: 'Fixed-price general store.',
			},
		],
	},
	{
		label: 'Technical',
		eyebrow: 'Reference',
		icon: 'book',
		items: [
			{
				label: 'Technical notes',
				href: '/project/agones-palworld/',
				copy: 'Docker build, Agones fleet, prestop shim.',
			},
			{
				label: 'Relay bridge',
				href: '/project/agones-palworld-relay/',
				copy: 'REST-primary relay, RCON, IRC bridge.',
			},
			{
				label: 'Save tool',
				href: '/project/agones-palworld-savetool/',
				copy: 'Save intel behind the map’s guild bases.',
			},
		],
	},
];

export const buildPalworldBreadcrumb = (
	pathname: string,
): BreadcrumbCrumb[] => [
	{ label: 'Gaming', href: '/gaming/' },
	...buildBreadcrumbIn(PALWORLD_NAV, PALWORLD_ROOT, pathname),
];
