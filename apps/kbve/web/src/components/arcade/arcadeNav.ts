import {
	ARCADE_NAV as ARCADE_GROUPS,
	ARCADE_ROOT as ROOT,
	buildArcadeBreadcrumb as buildCrumbs,
} from '@kbve/arcade/hub/arcadeNav';
import {
	buildBreadcrumbIn,
	findActiveIn,
	type BreadcrumbCrumb,
	type DashboardNavGroup,
	type DashboardNavItem,
} from '../dashboard/dashboardNav';

// The arcade names its icons as plain strings; every one is a key of the site's registry.
export const ARCADE_NAV = ARCADE_GROUPS as DashboardNavGroup[];

export const ARCADE_ROOT = ROOT as DashboardNavItem;

export const buildArcadeBreadcrumb = (pathname: string): BreadcrumbCrumb[] =>
	buildCrumbs(pathname, {
		buildBreadcrumbIn: (nav, root, path) =>
			buildBreadcrumbIn(
				nav as DashboardNavGroup[],
				root as DashboardNavItem,
				path,
			),
		findActiveIn: (nav, rootHref, path) =>
			findActiveIn(nav as DashboardNavGroup[], rootHref, path),
	});
