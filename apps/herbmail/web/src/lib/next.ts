import { createReturnTo } from '@kbve/astro/auth/returnTo';

export const {
	safe: safeNext,
	hold: holdNext,
	take: takeNext,
} = createReturnTo({ key: 'hm-next', home: '/inbox/' });

export function loginHref(next: string): string {
	const to = safeNext(next);
	return to && to !== '/' ? `/login/?next=${encodeURIComponent(to)}` : '/login/';
}
