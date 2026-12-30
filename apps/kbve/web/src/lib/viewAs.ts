import { VIEW_AS_KEY } from '@kbve/droid/state/auth';

/**
 * Routes that answer staff only. Head.astro refuses them in the browser while
 * a tab views as a member; the server still decides for everyone.
 */
export const STAFF_API =
	/^(\/__dashproxy)?(\/dashboard\/[^/]+\/(proxy|v1|scale|launch|launch-url|stats|deployments|vnc|vnc-info|vnc-control)(\/|$)|\/api\/v1\/(store\/staff|me\/staff|groups|perf|events|product)(\/|$))/;

// Figures a staff view saved, which a member's browser would not hold.
const STAFF_CACHE = /^(argo:applications$|cache:(?!profile:me$|staff:perms$|portal:recent$))/;

export function setViewAs(
	as: 'member' | 'staff',
	reload: () => void = () => location.reload(),
): void {
	try {
		if (as === 'member') {
			sessionStorage.setItem(VIEW_AS_KEY, 'member');
			for (const key of Object.keys(localStorage))
				if (STAFF_CACHE.test(key)) localStorage.removeItem(key);
		} else {
			sessionStorage.removeItem(VIEW_AS_KEY);
		}
	} catch {
		return;
	}
	reload();
}
