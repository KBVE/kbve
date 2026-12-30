/**
 * What the nav offers, in one place.
 *
 * It used to be two: NavBar.astro hand-wrote three icon links and
 * ReactNavBar.tsx listed the same three for its drawer. They drifted -- the
 * desktop Docs link pointed at /docs, which does not exist, while the drawer
 * pointed at the guide that does.
 */
export type NavIconName = 'home' | 'docs' | 'dashboard' | 'chat';

export interface NavItem {
	label: string;
	href: string;
	icon: NavIconName;
	/** Prefix that lights the item up, when it is not `href` itself. */
	match?: string;
}

export const NAV_ITEMS: NavItem[] = [
	{ label: 'Home', href: '/', icon: 'home' },
	{
		label: 'Docs',
		href: '/guides/getting-started/',
		icon: 'docs',
		match: '/guides',
	},
	{ label: 'Chat', href: '/chat/', icon: 'chat' },
	{ label: 'Dashboard', href: '/dashboard/', icon: 'dashboard' },
];

export const USER_MENU_ITEMS: NavItem[] = [
	{ label: 'Profile', href: '/profile/', icon: 'home' },
	{ label: 'Dashboard', href: '/dashboard/', icon: 'dashboard' },
	{ label: 'Settings', href: '/settings/', icon: 'home' },
];

export function isActive(item: NavItem, path: string): boolean {
	if (item.href === '/') return path === '/' || path === '';
	return path.startsWith(item.match ?? item.href.replace(/\/$/, ''));
}
