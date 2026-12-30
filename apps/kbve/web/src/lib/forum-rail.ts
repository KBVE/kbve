import type { ForumSpaceSummary, ForumSpaces } from '@kbve/proto/forum-schema';
import { cacheThenLoad } from './idb-cache';

export type LiveSpace = Pick<
	ForumSpaceSummary,
	'slug' | 'name' | 'description' | 'allowed_types' | 'post_policy'
>;

// The service holds its own list five minutes.
const SHELF = { freshMs: 60_000, keepMs: 24 * 60 * 60_000 };

/** The forum's open spaces, from the browser's copy first and then the service. */
export const onLiveSpaces = (use: (spaces: LiveSpace[]) => void) =>
	cacheThenLoad<LiveSpace[]>(
		'forum:spaces',
		SHELF,
		async () => {
			const r = await fetch('/api/v1/forum/spaces');
			if (!r.ok) return null;
			const data = (await r.json()) as ForumSpaces;
			return data.spaces?.length ? data.spaces : null;
		},
		use,
	);

const norm = (p: string) => (p.endsWith('/') ? p : `${p}/`);

/** Brings the rail's spaces, baked at build, to the live list. */
export function syncRailSpaces(
	live: readonly Pick<LiveSpace, 'slug' | 'name'>[],
	root: ParentNode = document,
) {
	const rail = root.querySelector('[data-kbve-sidebar-root]');
	const compose = rail?.querySelector<HTMLAnchorElement>('a[data-kbve-link][href="/forum/compose"]');
	if (!rail || !compose) return;
	const rows = new Map(
		[...rail.querySelectorAll<HTMLAnchorElement>('a[data-kbve-link][href^="/forum/s/"]')].map(
			(a) => [a.getAttribute('href')!, a.closest('li')!],
		),
	);
	const proto = rows.values().next().value ?? compose.closest('li');
	if (!proto) return;
	const here = norm(location.pathname);
	let at = compose.closest('li')!;
	for (const s of live) {
		const href = `/forum/s/${s.slug}`;
		let li = rows.get(href);
		rows.delete(href);
		if (!li) {
			li = proto.cloneNode(true) as HTMLLIElement;
			const a = li.querySelector<HTMLAnchorElement>('a[data-kbve-link]')!;
			a.href = href;
			a.removeAttribute('title');
			a.querySelector('[data-kbve-label]')!.textContent = s.name;
		}
		const a = li.querySelector<HTMLAnchorElement>('a[data-kbve-link]')!;
		if (norm(href) === here) a.setAttribute('aria-current', 'page');
		else a.removeAttribute('aria-current');
		at.after(li);
		at = li;
	}
	for (const li of rows.values()) li.remove();
}
