import { profileLinkHref } from '@kbve/proto/profile-schema';

/**
 * The page's own check on member links, behind the database's and the
 * service's: a link stays only if its href is exactly what its kind and
 * handle build, and it opens without handing the site a referrer or opener.
 */
export function guardMemberLinks(root: ParentNode): number {
	let removed = 0;
	for (const a of root.querySelectorAll<HTMLAnchorElement>('a[data-member-link]')) {
		const want = profileLinkHref(a.dataset.kind ?? '', a.dataset.handle ?? '');
		if (!want || a.getAttribute('href') !== want) {
			const li = a.closest('li');
			(li && root.contains(li) ? li : a).remove();
			removed++;
			continue;
		}
		a.rel = 'me ugc nofollow noopener noreferrer';
		a.target = '_blank';
	}
	return removed;
}
