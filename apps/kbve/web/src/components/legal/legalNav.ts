import type {
	BreadcrumbCrumb,
	DashboardNavEntry,
	DashboardNavItem,
} from '../dashboard/dashboardNav';
import { buildBreadcrumbIn, isActiveIn } from '../dashboard/dashboardNav';

export const LEGAL_ROOT: DashboardNavItem = {
	label: 'Legal',
	href: '/legal/',
};

export const LEGAL_NAV: DashboardNavEntry[] = [
	{
		label: 'Policies',
		eyebrow: 'How we operate',
		icon: 'report',
		items: [
			{ label: 'Disclaimer', href: '/legal/disclaimer/' },
			{ label: 'Privacy Policy', href: '/legal/privacy/' },
			{ label: 'Terms of Service', href: '/legal/tos/' },
			{ label: 'EULA', href: '/legal/eula/' },
		],
	},
	{
		label: 'Permissive licenses',
		eyebrow: 'Use, modify, redistribute',
		icon: 'unlock',
		items: [
			{ label: 'MIT', href: '/legal/mit/' },
			{ label: 'Apache 2.0', href: '/legal/apache-2/' },
			{ label: 'BSD 2-Clause', href: '/legal/bsd-2/' },
			{ label: 'BSD 3-Clause', href: '/legal/bsd-3/' },
			{ label: 'ISC', href: '/legal/isc/' },
		],
	},
	{
		label: 'Copyleft licenses',
		eyebrow: 'Share-alike obligations',
		icon: 'copyleft',
		items: [
			{ label: 'GPL-3.0', href: '/legal/gpl-3/' },
			{ label: 'LGPL-3.0', href: '/legal/lgpl-3/' },
			{ label: 'MPL-2.0', href: '/legal/mpl-2/' },
		],
	},
	{
		label: 'Source-available licenses',
		eyebrow: 'Free to use, paid to ship',
		icon: 'briefcase',
		items: [
			{ label: 'Sustainable Use', href: '/legal/sul/' },
			{ label: 'KBVE Enterprise', href: '/legal/enterprise/' },
		],
	},
	{
		label: 'Content & public domain',
		eyebrow: 'Assets and docs',
		icon: 'creativeCommons',
		items: [
			{ label: 'CC BY 4.0', href: '/legal/cc-by-4/' },
			{ label: 'CC BY-SA 4.0', href: '/legal/cc-by-sa-4/' },
			{ label: 'Unlicense / CC0', href: '/legal/unlicense/' },
		],
	},
];

export const isLegalActive = (pathname: string, href: string): boolean =>
	isActiveIn(LEGAL_ROOT.href, pathname, href);

export const buildLegalBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(LEGAL_NAV, LEGAL_ROOT, pathname);
