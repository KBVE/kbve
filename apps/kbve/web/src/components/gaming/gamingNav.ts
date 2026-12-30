import {
	buildBreadcrumbIn,
	type BreadcrumbCrumb,
	type DashboardNavEntry,
	type DashboardNavItem,
} from '../dashboard/dashboardNav';

export const GAMING_ROOT: DashboardNavItem = {
	label: 'Gaming',
	href: '/gaming/',
};

// Games that own a top-level section (Minecraft, OSRS, Arcade) link to their
// canonical URL, NOT /gaming/<slug>/. In-house guides live under /gaming/.
export const GAMING_NAV: DashboardNavEntry[] = [
	{ label: 'Overview', href: '/gaming/', icon: 'grid' },
	{ label: 'Minecraft', href: '/mc/', icon: 'pickaxe' },
	{ label: 'Old School RuneScape', href: '/osrs/', icon: 'crown' },
	{ label: 'Arcade', href: '/arcade/', icon: 'joystick' },
	{ label: 'Palworld', href: '/palworld/', icon: 'paw' },
	{ label: 'League of Legends', href: '/gaming/lol/', icon: 'sword' },
	{ label: 'RimWorld', href: '/gaming/rimworld/', icon: 'map' },
	{ label: 'World of Warcraft', href: '/gaming/wow/', icon: 'castle' },
];

export const buildGamingBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(GAMING_NAV, GAMING_ROOT, pathname);
