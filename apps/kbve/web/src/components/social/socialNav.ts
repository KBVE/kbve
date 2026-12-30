import type {
	BreadcrumbCrumb,
	DashboardNavEntry,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { findActiveIn, isActiveIn } from '../dashboard/dashboardNav';

export const COMMUNITY_ROOT: DashboardNavItem = {
	label: 'Community',
	href: '/discord/',
};

export const COMMUNITY_NAV: DashboardNavEntry[] = [
	{
		label: 'Open source',
		eyebrow: 'Code',
		icon: 'code',
		items: [
			{ label: 'Source', href: '/git/' },
			{ label: 'Projects', href: '/project/' },
			{ label: 'Graph', href: '/graph/' },
		],
	},
	{
		label: 'Chat',
		eyebrow: 'Talk to us',
		icon: 'message',
		items: [
			{ label: 'Discord', href: '/discord/' },
			{ label: 'Chat', href: '/chat/' },
			{ label: 'Twitch', href: '/twitch/' },
		],
	},
	{
		label: 'Social',
		eyebrow: 'Follow along',
		icon: 'share',
		items: [
			{ label: 'Bluesky', href: '/bluesky/' },
			{ label: 'X / Twitter', href: '/twitter/' },
			{ label: 'YouTube', href: '/youtube/' },
			{ label: 'TikTok', href: '/tiktok/' },
		],
	},
	{
		label: 'Games',
		eyebrow: 'Play our stuff',
		icon: 'gamepad',
		items: [
			{ label: 'itch.io', href: '/itch/' },
			{ label: 'Steam', href: '/steam/' },
		],
	},
	{
		label: 'Support',
		eyebrow: 'Back the work',
		icon: 'lifeBuoy',
		items: [
			{ label: 'Donate', href: '/donate/' },
			{ label: 'About', href: '/about/' },
			{ label: 'Register', href: '/register/' },
		],
	},
];

/**
 * Rail links that deliberately do NOT render the rail on their own page.
 * /graph/ and /chat/ are full-bleed apps a 15rem gutter would squash (chat
 * already carries its own channel rail); /register/ is an auth flow, not a
 * browsable community page; /project/ keeps the project docs sidebar.
 */
const RAIL_EXCLUDED = new Set(['/graph/', '/chat/', '/register/', '/git/', '/project/']);

/** Every community page that renders the rail, derived from the nav itself. */
export const COMMUNITY_RAIL_SLUGS: ReadonlySet<string> = new Set(
	COMMUNITY_NAV.flatMap((entry) =>
		'items' in entry ? entry.items.map((i) => i.href) : [entry.href],
	).filter((href) => !RAIL_EXCLUDED.has(href)),
);

export const isCommunityActive = (pathname: string, href: string): boolean =>
	isActiveIn(COMMUNITY_ROOT.href, pathname, href);

/**
 * The root href is /discord/, so the shared builder would swallow the Discord
 * crumb as "the root itself". Always emit Community › Group › Page instead.
 */
export const buildCommunityBreadcrumb = (
	pathname: string,
): BreadcrumbCrumb[] => {
	const crumbs: BreadcrumbCrumb[] = [COMMUNITY_ROOT];
	const match = findActiveIn(COMMUNITY_NAV, COMMUNITY_ROOT.href, pathname);
	if (!match) return crumbs;
	if (match.group) {
		crumbs.push({
			label: match.group.label,
			href: match.group.href ?? match.item.href,
		});
	}
	crumbs.push({ label: match.item.label, href: match.item.href });
	return crumbs;
};

/**
 * /git/ carries its own file rail, so it joins the Community trail without the
 * Community rail. Past the repo the trail names only the page; the folders
 * between are the repo page's own path bar.
 */
export const buildGitBreadcrumb = (pathname: string): BreadcrumbCrumb[] => {
	const crumbs = [...buildCommunityBreadcrumb('/git/')];
	const m = /^\/git\/([^/]+)\/([^/]+)\/(.*)$/.exec(pathname);
	if (!m) return crumbs;
	const [, ns, repo, rest] = m;
	const repoHref = `/git/${ns}/${repo}/`;
	crumbs.push({ label: `${ns}/${repo}`, href: repoHref });
	const page = rest.replace(/\/$/, '');
	if (page === '-/history') {
		crumbs.push({ label: 'History', href: `${repoHref}-/history/` });
	} else if (page && !page.startsWith('-/')) {
		crumbs.push({ label: page.split('/').pop()!, href: `${repoHref}${page}/` });
	}
	return crumbs;
};
