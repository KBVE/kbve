import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from './dashboardNav';
import { buildBreadcrumbIn, isActiveIn } from './dashboardNav';

export const THEORY_ROOT: DashboardNavItem = {
	label: 'Theory',
	href: '/theory/',
};

export const THEORY_NAV: DashboardNavGroup[] = [
	{
		label: 'Engineering & Systems',
		eyebrow: 'Build & preserve',
		href: '/theory/#engineering',
		icon: 'cpu',
		items: [
			{
				label: 'Programming',
				href: '/theory/programming/',
				copy: 'Notes and resources on the craft of writing code.',
			},
			{
				label: 'Inverse Kinematics',
				href: '/theory/ik/',
				copy: 'Solver theory, anatomical constraints, contact, and deformation for believable motion.',
			},
			{
				label: 'Automation',
				href: '/theory/automation/',
				copy: 'Turning manual work into workflows — efficiency, fewer errors, more room to build.',
			},
			{
				label: 'Emulation',
				href: '/theory/emulation/',
				copy: 'A quick reference to the emulator families across the eco-system.',
			},
			{
				label: 'DeadCode',
				href: '/theory/deadcode/',
				copy: 'Learning from archived code — what the graveyard still teaches.',
			},
		],
	},
	{
		label: 'Culture & Society',
		eyebrow: 'Society online',
		href: '/theory/#culture',
		icon: 'globe',
		items: [
			{
				label: 'Social Media Toxicity',
				href: '/theory/socialmedia/',
				copy: 'On the toxicity of social media and steps to reclaim the mind.',
			},
			{
				label: 'SolarPunk',
				href: '/theory/solarpunk/',
				copy: 'A hybrid tech-and-environment movement built on working with nature.',
			},
			{
				label: 'Guerilla Open Access Manifesto',
				href: '/theory/swartz-guerilla-manifesto/',
				copy: 'Aaron Swartz on open access — knowledge belongs to everyone.',
			},
		],
	},
];

export const isTheoryActive = (pathname: string, href: string): boolean =>
	isActiveIn(THEORY_ROOT.href, pathname, href);

export const buildTheoryBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(THEORY_NAV, THEORY_ROOT, pathname);
